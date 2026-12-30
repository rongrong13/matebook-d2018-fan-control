//! 功耗墙：通过 H2OUVE 读写 BIOS NVRAM 的 CpuSetup（PL1 与 IMON Slope）。
//! 逐项移植 `rw_elevated_broker.py` 的安全逻辑。

use fan_core::power::{
    CPU_SETUP_SIZE, IMON_OFFSET, PL1_OFFSET, PowerStatus, build_power_target, describe_power,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub const H2OUVE_DIR: &str = r"C:\t\h2ouve";
const H2OUVE_EXE: &str = r"C:\t\h2ouve\H2OUVE-W-CONSOLEx64.exe";
const BASELINE_FILE: &str = r"C:\t\h2ouve\power_baseline_original.txt";
const FACTORY_SOURCE: &str = r"C:\t\h2ouve\CpuSetup_factory_1x.txt";
const CPU_SETUP_NAME: &str = "CpuSetup";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug)]
struct ParsedCpuSetup {
    lines: Vec<String>,
    line_index: HashMap<usize, usize>,
    data: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PowerApplyResult {
    pub applied: String,
    pub label: String,
    pub reboot_required: bool,
    pub backup: String,
    pub baseline: String,
    pub pl1_mw: u32,
    pub imon_bytes: Vec<String>,
    pub imon_pct: Option<i32>,
    pub preset: String,
    pub ratio: f64,
    pub ratio_label: String,
    pub effective_w: Option<f64>,
}

fn h2ouve(args: &[&str]) -> Result<String, String> {
    let exe = Path::new(H2OUVE_EXE);
    if !exe.exists() {
        return Err(format!("找不到 H2OUVE 工具: {H2OUVE_EXE}"));
    }
    let output = Command::new(exe)
        .args(args)
        .current_dir(H2OUVE_DIR)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|err| format!("启动 H2OUVE 失败: {err}"))?;
    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = |s: &str| {
            let bytes = s.as_bytes();
            if bytes.len() > 400 {
                String::from_utf8_lossy(&bytes[bytes.len() - 400..]).to_string()
            } else {
                s.to_string()
            }
        };
        return Err(format!(
            "H2OUVE 失败 rc={}: {}{}",
            output
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "?".to_string()),
            tail(&stdout),
            tail(&stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn parse_cpu_setup_line(line: &str) -> Option<(usize, Vec<u8>)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let offset_start = i;
    while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
        i += 1;
    }
    if i - offset_start != 8 || i >= bytes.len() || bytes[i] != b':' {
        return None;
    }
    let offset = usize::from_str_radix(&line[offset_start..i], 16).ok()?;
    i += 1;
    let rest = &line[i..];
    if rest.is_empty() || !rest.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.is_empty() || tokens.len() > 16 {
        return None;
    }
    let mut values = Vec::with_capacity(tokens.len());
    for token in tokens {
        if token.len() != 2 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        values.push(u8::from_str_radix(token, 16).ok()?);
    }
    // 行尾只允许空白
    Some((offset, values))
}

fn parse_cpu_setup(path: &Path) -> Result<ParsedCpuSetup, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("读取 CpuSetup 导出文件失败 {}: {err}", path.display()))?;
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let mut line_index = HashMap::new();
    let mut data = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some((offset, values)) = parse_cpu_setup_line(line) else {
            continue;
        };
        if offset != data.len() {
            return Err(format!(
                "CpuSetup 行偏移不连续: 期望 0x{:X} 实际 0x{offset:X}",
                data.len()
            ));
        }
        line_index.insert(offset, index);
        data.extend_from_slice(&values);
    }
    if data.len() != CPU_SETUP_SIZE {
        return Err(format!(
            "CpuSetup 数据长度异常: {} 字节（应为 {CPU_SETUP_SIZE}）",
            data.len()
        ));
    }
    for start in [PL1_OFFSET & !0xF, IMON_OFFSET & !0xF] {
        if !line_index.contains_key(&start) {
            return Err("CpuSetup 缺少 PL1 或 IMON 所在行".to_string());
        }
    }
    Ok(ParsedCpuSetup {
        lines,
        line_index,
        data,
    })
}

fn temp_path(prefix: &str) -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Path::new(H2OUVE_DIR).join(format!(".{prefix}_{}_{}.txt", std::process::id(), millis))
}

fn read_cpu_setup_live(prefix: &str) -> Result<ParsedCpuSetup, String> {
    let _ = fs::create_dir_all(H2OUVE_DIR);
    let path = temp_path(prefix);
    let result = h2ouve(&["-gv", &path.to_string_lossy(), "-n", CPU_SETUP_NAME])
        .and_then(|_| parse_cpu_setup(&path));
    let _ = fs::remove_file(&path);
    result
}

pub fn power_read() -> Result<PowerStatus, String> {
    let parsed = read_cpu_setup_live("power_read")?;
    Ok(describe_power(&parsed.data))
}

fn ensure_baseline_backup() -> Result<String, String> {
    let baseline = Path::new(BASELINE_FILE);
    if baseline.exists() {
        return Ok(BASELINE_FILE.to_string());
    }
    let _ = fs::create_dir_all(H2OUVE_DIR);
    let factory = Path::new(FACTORY_SOURCE);
    if factory.exists() {
        fs::copy(factory, baseline)
            .map_err(|err| format!("复制出厂基线失败: {err}"))?;
    } else {
        h2ouve(&["-gv", BASELINE_FILE, "-n", CPU_SETUP_NAME])?;
    }
    Ok(BASELINE_FILE.to_string())
}

pub fn power_apply(preset_key: &str, watts: Option<f64>) -> Result<PowerApplyResult, String> {
    let (applied_key, preset) = build_power_target(preset_key, watts)?;
    let parsed = read_cpu_setup_live("power_apply_live")?;
    let baseline = ensure_baseline_backup()?;

    let expected_pl1 = preset.pl1_mw;
    let expected_imon = preset.imon_byte;
    let mut patched = parsed.data.clone();
    patched[PL1_OFFSET..PL1_OFFSET + 4].copy_from_slice(&expected_pl1.to_le_bytes());
    patched[IMON_OFFSET..IMON_OFFSET + 4].copy_from_slice(&[expected_imon; 4]);

    let mut lines = parsed.lines.clone();
    for line_start in [PL1_OFFSET & !0xF, IMON_OFFSET & !0xF] {
        let index = parsed.line_index[&line_start];
        let line = &lines[index];
        let leading_len = line.len() - line.trim_start().len();
        let leading = &line[..leading_len];
        let old_count = parse_cpu_setup_line(line).map(|(_, v)| v.len()).unwrap_or(16);
        let end = (line_start + old_count).min(patched.len());
        let values = &patched[line_start..end];
        let mut rebuilt = format!("{leading}{line_start:08X}:");
        for b in values {
            rebuilt.push_str(&format!(" {b:02X}"));
        }
        lines[index] = rebuilt;
    }

    let patched_path = temp_path("power_apply");
    let verify_path = temp_path("power_verify");
    let text = format!("{}\n", lines.join("\n"));
    let result = (|| -> Result<PowerApplyResult, String> {
        fs::write(&patched_path, text)
            .map_err(|err| format!("写入临时 CpuSetup 文件失败: {err}"))?;
        h2ouve(&["-sv", &patched_path.to_string_lossy()])?;
        h2ouve(&["-gv", &verify_path.to_string_lossy(), "-n", CPU_SETUP_NAME])?;
        let verified = parse_cpu_setup(&verify_path)?;
        let verified_pl1 = u32::from_le_bytes([
            verified.data[PL1_OFFSET],
            verified.data[PL1_OFFSET + 1],
            verified.data[PL1_OFFSET + 2],
            verified.data[PL1_OFFSET + 3],
        ]);
        let verified_imon = &verified.data[IMON_OFFSET..IMON_OFFSET + 4];
        if verified_pl1 != expected_pl1 || verified_imon != [expected_imon; 4] {
            return Err(format!(
                "写入后回读不一致: 期望 PL1={expected_pl1} mW / IMON=0x{expected_imon:02X}，实际 PL1={verified_pl1} mW / IMON={verified_imon:?}"
            ));
        }
        let status = describe_power(&verified.data);
        Ok(PowerApplyResult {
            applied: applied_key,
            label: preset.label.clone(),
            reboot_required: true,
            backup: baseline.clone(),
            baseline,
            pl1_mw: status.pl1_mw,
            imon_bytes: status.imon_bytes,
            imon_pct: status.imon_pct,
            preset: status.preset,
            ratio: status.ratio,
            ratio_label: status.ratio_label,
            effective_w: status.effective_w,
        })
    })();

    let _ = fs::remove_file(&patched_path);
    let _ = fs::remove_file(&verify_path);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_temp_path(prefix: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{prefix}_{}.txt", std::process::id()))
    }

    #[test]
    fn parses_reference_cpu_setup() {
        let data: Vec<u8> = (0..CPU_SETUP_SIZE).map(|i| (i % 256) as u8).collect();
        let mut text = String::new();
        for (row, chunk) in data.chunks(16).enumerate() {
            text.push_str(&format!("{:08X}:", row * 16));
            for b in chunk {
                text.push_str(&format!(" {b:02X}"));
            }
            text.push('\n');
        }
        let path = test_temp_path("unit_test_cpu_setup");
        fs::write(&path, &text).unwrap();
        let parsed = parse_cpu_setup(&path).unwrap();
        let _ = fs::remove_file(&path);
        assert_eq!(parsed.data, data);
        assert!(parsed.line_index.contains_key(&0x10));
        assert!(parsed.line_index.contains_key(&0x140));
    }

    #[test]
    fn rejects_wrong_length() {
        let path = test_temp_path("unit_test_short");
        fs::write(&path, "00000000: 00 01\n").unwrap();
        let result = parse_cpu_setup(&path);
        let _ = fs::remove_file(&path);
        assert!(result.is_err());
    }
}
