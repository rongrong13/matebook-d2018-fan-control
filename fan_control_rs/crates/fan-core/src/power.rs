use serde::{Deserialize, Serialize};

pub const PL1_OFFSET: usize = 0x10;
pub const IMON_OFFSET: usize = 0x148;
pub const CPU_SETUP_SIZE: usize = 0x204;
pub const CUSTOM_MIN_WATTS: f64 = 15.0;
pub const CUSTOM_MAX_WATTS: f64 = 40.0;

#[derive(Clone, Copy, Debug)]
pub struct PowerPreset {
    pub key: &'static str,
    pub label: &'static str,
    pub pl1_mw: u32,
    pub imon_byte: u8,
}

pub const POWER_PRESETS: [PowerPreset; 7] = [
    PowerPreset { key: "1.0", label: "1.0×（出厂 15 W）", pl1_mw: 15000, imon_byte: 0x00 },
    PowerPreset { key: "1.33", label: "1.33×（约 20 W）", pl1_mw: 20160, imon_byte: 0x4B },
    PowerPreset { key: "1.5", label: "1.5×（约 22.4 W）", pl1_mw: 22500, imon_byte: 0x43 },
    PowerPreset { key: "1.67", label: "1.67×（约 25 W）", pl1_mw: 25000, imon_byte: 0x3C },
    PowerPreset { key: "2.0", label: "2.0×（约 30 W）", pl1_mw: 30000, imon_byte: 0x32 },
    PowerPreset { key: "2.33", label: "2.33×（约 35 W）", pl1_mw: 35000, imon_byte: 0x2B },
    PowerPreset { key: "2.67", label: "2.67×（约 40 W）", pl1_mw: 40000, imon_byte: 0x26 },
];

#[derive(Clone, Debug)]
pub struct PowerTarget {
    pub label: String,
    pub pl1_mw: u32,
    pub imon_byte: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PowerPresetInfo {
    pub key: String,
    pub label: String,
    pub pl1_mw: u32,
    pub imon_pct: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PowerStatus {
    pub pl1_mw: u32,
    pub imon_bytes: Vec<String>,
    pub imon_pct: Option<i32>,
    pub preset: String,
    pub ratio: f64,
    pub ratio_label: String,
    pub effective_w: Option<f64>,
    pub supported_presets: Vec<PowerPresetInfo>,
}

/// 与 Python `round()` 一致的银行家舍入（保留 `digits` 位小数）。
fn round_half_even_to(value: f64, digits: i32) -> f64 {
    let factor = 10f64.powi(digits);
    (value * factor).round_ties_even() / factor
}

pub fn preset_info() -> Vec<PowerPresetInfo> {
    POWER_PRESETS
        .iter()
        .map(|p| PowerPresetInfo {
            key: p.key.to_string(),
            label: p.label.to_string(),
            pl1_mw: p.pl1_mw,
            imon_pct: if p.imon_byte == 0 { 100 } else { p.imon_byte as i32 },
        })
        .collect()
}

pub fn describe_power(data: &[u8]) -> PowerStatus {
    let pl1_mw = if data.len() >= PL1_OFFSET + 4 {
        u32::from_le_bytes([
            data[PL1_OFFSET],
            data[PL1_OFFSET + 1],
            data[PL1_OFFSET + 2],
            data[PL1_OFFSET + 3],
        ])
    } else {
        0
    };
    let imon_slice = if data.len() >= IMON_OFFSET + 4 {
        &data[IMON_OFFSET..IMON_OFFSET + 4]
    } else {
        &[]
    };
    let imon_bytes: Vec<String> = imon_slice.iter().map(|b| format!("0x{b:02X}")).collect();
    let (imon_byte, imon_pct) = if !imon_slice.iter().any(|&b| b != 0) {
        (Some(0x00u8), Some(100))
    } else if imon_slice.iter().all(|&b| b == imon_slice[0]) {
        (Some(imon_slice[0]), Some(imon_slice[0] as i32))
    } else {
        (None, None)
    };
    let mut preset_key = String::new();
    for preset in POWER_PRESETS {
        if pl1_mw != preset.pl1_mw {
            continue;
        }
        if imon_byte == Some(preset.imon_byte) {
            preset_key = preset.key.to_string();
            break;
        }
    }
    let ratio = round_half_even_to(pl1_mw as f64 / 15000.0, 3);
    let ratio_label = if !preset_key.is_empty() {
        format!("{preset_key}×")
    } else {
        format!("{ratio:.2}×")
    };
    let effective_w = imon_pct.and_then(|pct| {
        if pct == 0 {
            None
        } else {
            Some(round_half_even_to(15000.0 * 100.0 / pct as f64 / 1000.0, 1))
        }
    });

    PowerStatus {
        pl1_mw,
        imon_bytes,
        imon_pct,
        preset: preset_key,
        ratio,
        ratio_label,
        effective_w,
        supported_presets: preset_info(),
    }
}

/// 返回 (applied_key, PowerTarget)，移植 `_build_power_target`。
pub fn build_power_target(preset_key: &str, watts: Option<f64>) -> Result<(String, PowerTarget), String> {
    if let Some(target_watts) = watts {
        if !(CUSTOM_MIN_WATTS..=CUSTOM_MAX_WATTS).contains(&target_watts) {
            return Err(format!(
                "自定义目标功率需在 {}–{} W 之间",
                CUSTOM_MIN_WATTS as i32, CUSTOM_MAX_WATTS as i32
            ));
        }
        // 有效功耗 ≈ 15 W ÷ (IMON% / 100)，所以 IMON% = 1500 / 目标瓦数
        let pct = (1500.0 / target_watts).round_ties_even() as i32;
        let pct = pct.clamp(1, 100);
        let imon_byte = if pct >= 100 { 0x00 } else { pct as u8 };
        let pl1_mw = (target_watts * 1000.0).round_ties_even() as u32;
        let label = format!("自定义 {target_watts} W（IMON {pct}%）");
        return Ok((
            "custom".to_string(),
            PowerTarget {
                label,
                pl1_mw,
                imon_byte,
            },
        ));
    }
    let preset = POWER_PRESETS
        .iter()
        .find(|p| p.key == preset_key)
        .ok_or_else(|| format!("未知功耗档位: {preset_key}"))?;
    Ok((
        preset_key.to_string(),
        PowerTarget {
            label: preset.label.to_string(),
            pl1_mw: preset.pl1_mw,
            imon_byte: preset.imon_byte,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_data(pl1: u32, imon: u8) -> Vec<u8> {
        let mut data = vec![0u8; CPU_SETUP_SIZE];
        data[PL1_OFFSET..PL1_OFFSET + 4].copy_from_slice(&pl1.to_le_bytes());
        data[IMON_OFFSET..IMON_OFFSET + 4].copy_from_slice(&[imon; 4]);
        data
    }

    #[test]
    fn presets_match_expected_numbers() {
        let expectations = [
            ("1.0", None, 15000u32, 0x00u8, 100, 15.0),
            ("1.33", None, 20160, 0x4B, 75, 20.0),
            ("1.5", None, 22500, 0x43, 67, 22.4),
            ("1.67", None, 25000, 0x3C, 60, 25.0),
            ("2.0", None, 30000, 0x32, 50, 30.0),
            ("2.33", None, 35000, 0x2B, 43, 34.9),
            ("2.67", None, 40000, 0x26, 38, 39.5),
        ];
        for (key, watts, pl1, imon, pct, eff) in expectations {
            let (_, target) = build_power_target(key, watts).unwrap();
            assert_eq!(target.pl1_mw, pl1, "pl1 for {key}");
            assert_eq!(target.imon_byte, imon, "imon for {key}");
            let status = describe_power(&make_data(target.pl1_mw, target.imon_byte));
            assert_eq!(status.preset, key);
            assert_eq!(status.imon_pct, Some(pct));
            assert!((status.effective_w.unwrap() - eff).abs() < 0.05, "eff {key}");
        }
    }

    #[test]
    fn custom_formula() {
        let cases = [
            (22.5, 22500u32, 0x43u8, 67),
            (30.0, 30000, 0x32, 50),
            (40.0, 40000, 0x26, 38),
            (15.0, 15000, 0x00, 100),
            (20.0, 20000, 0x4B, 75),
        ];
        for (watts, pl1, imon, pct) in cases {
            let (key, target) = build_power_target("", Some(watts)).unwrap();
            assert_eq!(key, "custom");
            assert_eq!(target.pl1_mw, pl1, "watts {watts}");
            assert_eq!(target.imon_byte, imon, "watts {watts}");
            let status = describe_power(&make_data(target.pl1_mw, target.imon_byte));
            assert_eq!(status.imon_pct, Some(pct));
        }
    }

    #[test]
    fn rejects_out_of_range_and_unknown() {
        assert!(build_power_target("custom", Some(10.0)).is_err());
        assert!(build_power_target("custom", Some(50.0)).is_err());
        assert!(build_power_target("bogus", None).is_err());
    }

    #[test]
    fn auto_imon_zero_means_100_percent() {
        let status = describe_power(&make_data(15000, 0));
        assert_eq!(status.imon_pct, Some(100));
        assert_eq!(status.effective_w, Some(15.0));
        assert_eq!(status.ratio_label, "1.0×");
    }
}
