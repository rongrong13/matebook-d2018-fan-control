use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const CURRENT_VERSION: u32 = 4;
pub const MIN_RPM: i32 = 3000;
pub const MAX_RPM: i32 = 5500;
pub const TEMPERATURE_NODES: [i32; 6] = [50, 60, 70, 80, 90, 95];

pub fn clamp_rpm(rpm: i32) -> i32 {
    rpm.clamp(MIN_RPM, MAX_RPM)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CurvePoint {
    pub temperature: i32,
    pub rpm: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProfileConfig {
    #[serde(default = "default_profile_name")]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub built_in: bool,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub curve: Vec<CurvePoint>,
}

fn default_profile_name() -> String {
    "自定义档位".to_string()
}

fn default_color() -> String {
    "#2F6FB0".to_string()
}

impl Default for ProfileConfig {
    fn default() -> Self {
        Self {
            name: default_profile_name(),
            description: String::new(),
            built_in: false,
            color: default_color(),
            curve: TEMPERATURE_NODES
                .iter()
                .map(|t| CurvePoint {
                    temperature: *t,
                    rpm: 4200,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SafetyConfig {
    #[serde(default = "default_warning_temp")]
    pub warning_temp: i32,
    #[serde(default = "default_hard_temp")]
    pub hard_temp: i32,
    #[serde(default = "default_hard_rpm")]
    pub hard_rpm: i32,
    #[serde(default = "default_critical_temp")]
    pub critical_temp: i32,
    #[serde(default = "default_critical_rpm")]
    pub critical_rpm: i32,
}

fn default_warning_temp() -> i32 {
    80
}
fn default_hard_temp() -> i32 {
    88
}
fn default_hard_rpm() -> i32 {
    4800
}
fn default_critical_temp() -> i32 {
    93
}
fn default_critical_rpm() -> i32 {
    5500
}

impl Default for SafetyConfig {
    fn default() -> Self {
        Self {
            warning_temp: 80,
            hard_temp: 88,
            hard_rpm: 4800,
            critical_temp: 93,
            critical_rpm: 5500,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AppSettings {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_selected_profile")]
    pub selected_profile: String,
    #[serde(default = "default_manual_rpm")]
    pub manual_rpm: i32,
    #[serde(default = "default_poll_ms")]
    pub poll_ms: u64,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_auto_start")]
    pub auto_start: bool,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileConfig>,
    #[serde(default)]
    pub profile_order: Vec<String>,
    #[serde(default)]
    pub safety: SafetyConfig,
}

fn default_version() -> u32 {
    CURRENT_VERSION
}
fn default_mode() -> String {
    "profile".to_string()
}
fn default_selected_profile() -> String {
    "office".to_string()
}
fn default_manual_rpm() -> i32 {
    4200
}
fn default_poll_ms() -> u64 {
    100
}
fn default_theme() -> String {
    "system".to_string()
}
fn default_auto_start() -> bool {
    true
}

pub fn built_in_profiles() -> BTreeMap<String, ProfileConfig> {
    let make = |name: &str, desc: &str, color: &str, curve: [i32; 6]| ProfileConfig {
        name: name.to_string(),
        description: desc.to_string(),
        built_in: true,
        color: color.to_string(),
        curve: TEMPERATURE_NODES
            .iter()
            .zip(curve.iter())
            .map(|(t, rpm)| CurvePoint {
                temperature: *t,
                rpm: *rpm,
            })
            .collect(),
    };
    let mut map = BTreeMap::new();
    map.insert(
        "eco".to_string(),
        make(
            "省电档",
            "夜间安静办公、文档处理；低转速优先，温度升高后自动接管。",
            "#1F8A70",
            [3000, 3050, 3150, 3450, 4600, 5100],
        ),
    );
    map.insert(
        "office".to_string(),
        make(
            "办公档",
            "日常办公、网页、聊天；兼顾噪音与散热。",
            "#3B7F8E",
            [3300, 3450, 3650, 4050, 4700, 5200],
        ),
    );
    map.insert(
        "video".to_string(),
        make(
            "影音档",
            "在线视频、4K 播放与轻度 GPU 解码；比办公档略积极。",
            "#6D5AA8",
            [3450, 3650, 3950, 4350, 4800, 5300],
        ),
    );
    map.insert(
        "gaming".to_string(),
        make(
            "游戏档",
            "游戏与持续 GPU 负载；中高温段明显提速。",
            "#B8551C",
            [4200, 4600, 5000, 5300, 5450, 5500],
        ),
    );
    map.insert(
        "performance".to_string(),
        make(
            "高性能档",
            "渲染、编译和短时高负载；接近硬件最高转速。",
            "#C04B35",
            [4600, 5000, 5250, 5450, 5500, 5500],
        ),
    );
    map
}

pub const DEFAULT_PROFILE_ORDER: [&str; 5] = ["eco", "office", "video", "gaming", "performance"];

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            mode: "profile".to_string(),
            selected_profile: "office".to_string(),
            manual_rpm: 4200,
            poll_ms: 100,
            theme: "system".to_string(),
            auto_start: true,
            profiles: built_in_profiles(),
            profile_order: DEFAULT_PROFILE_ORDER.iter().map(|s| s.to_string()).collect(),
            safety: SafetyConfig::default(),
        }
    }
}

fn as_i32(value: &Value) -> Option<i32> {
    value.as_i64().and_then(|v| i32::try_from(v).ok())
}

fn as_u64(value: &Value) -> Option<u64> {
    value.as_u64()
}

fn parse_profile(key: &str, raw: &Value) -> ProfileConfig {
    let obj = match raw.as_object() {
        Some(obj) => obj,
        None => return ProfileConfig::default(),
    };
    let mut profile = ProfileConfig {
        name: obj
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| key.to_string()),
        description: obj
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        built_in: obj
            .get("built_in")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        color: obj
            .get("color")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(default_color),
        curve: Vec::new(),
    };
    if let Some(curve) = obj.get("curve").and_then(|v| v.as_array()) {
        for point in curve {
            let parsed = if let Some(arr) = point.as_array() {
                if arr.len() >= 2 {
                    match (as_i32(&arr[0]), as_i32(&arr[1])) {
                        (Some(t), Some(r)) => Some((t, r)),
                        _ => None,
                    }
                } else {
                    None
                }
            } else if let Some(pobj) = point.as_object() {
                match (
                    pobj.get("temperature").and_then(as_i32),
                    pobj.get("rpm").and_then(as_i32),
                ) {
                    (Some(t), Some(r)) => Some((t, r)),
                    _ => None,
                }
            } else {
                None
            };
            if let Some((t, r)) = parsed {
                profile.curve.push(CurvePoint {
                    temperature: t,
                    rpm: clamp_rpm(r),
                });
            }
        }
    }
    normalize_profile(key, &mut profile);
    profile
}

pub fn normalize_profile(key: &str, profile: &mut ProfileConfig) {
    if profile.name.trim().is_empty() {
        profile.name = "自定义档位".to_string();
    }
    let built_in = built_in_profiles();
    if let Some(base) = built_in.get(key) {
        profile.built_in = true;
        if profile.description.trim().is_empty() {
            profile.description = base.description.clone();
        }
        if profile.color.trim().is_empty()
            || profile.color.eq_ignore_ascii_case("#2F6FB0")
        {
            profile.color = base.color.clone();
        }
    }
    let existing: BTreeMap<i32, i32> = profile
        .curve
        .iter()
        .map(|p| (p.temperature, p.rpm))
        .collect();
    profile.curve = TEMPERATURE_NODES
        .iter()
        .map(|t| CurvePoint {
            temperature: *t,
            rpm: clamp_rpm(*existing.get(t).unwrap_or(&4200)),
        })
        .collect();
}

/// 按 `native_app/SettingsStore.cs` 的 `Load()` 语义解析设置文本，做 v3/v4 迁移与归一化。
pub fn load_settings_from_str(text: &str) -> AppSettings {
    let value: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(_) => return AppSettings::default(),
    };
    let obj = match value.as_object() {
        Some(obj) => obj,
        None => return AppSettings::default(),
    };
    let mut settings = AppSettings::default();

    if let Some(mode) = obj.get("mode").and_then(|v| v.as_str()) {
        if matches!(mode, "profile" | "manual" | "firmware") {
            settings.mode = mode.to_string();
        }
    }
    if let Some(selected) = obj.get("selected_profile").and_then(|v| v.as_str()) {
        settings.selected_profile = selected.to_string();
    }
    if settings.selected_profile == "balanced" {
        settings.selected_profile = "office".to_string();
    }
    if let Some(manual) = obj.get("manual_rpm").and_then(as_i32) {
        settings.manual_rpm = clamp_rpm(manual);
    }
    if let Some(poll) = obj.get("poll_ms").and_then(as_u64) {
        settings.poll_ms = poll.clamp(50, 1000);
    }
    if let Some(theme) = obj.get("theme").and_then(|v| v.as_str()) {
        if matches!(theme, "light" | "dark" | "system") {
            settings.theme = theme.to_string();
        }
    }
    if let Some(auto_start) = obj.get("auto_start").and_then(|v| v.as_bool()) {
        settings.auto_start = auto_start;
    }
    if let Some(profiles) = obj.get("profiles").and_then(|v| v.as_object()) {
        for (key, raw) in profiles {
            let profile = parse_profile(key, raw);
            settings.profiles.insert(key.clone(), profile);
        }
    }
    if let Some(order) = obj.get("profile_order").and_then(|v| v.as_array()) {
        let mut items: Vec<String> = order
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .collect();
        for key in settings.profiles.keys() {
            if !items.contains(key) {
                items.push(key.clone());
            }
        }
        settings.profile_order = items
            .into_iter()
            .filter(|key| settings.profiles.contains_key(key))
            .collect();
    } else {
        let mut items: Vec<String> = DEFAULT_PROFILE_ORDER
            .iter()
            .map(|s| s.to_string())
            .collect();
        for key in settings.profiles.keys() {
            if !items.contains(key) {
                items.push(key.clone());
            }
        }
        settings.profile_order = items;
    }
    if !settings.profiles.contains_key(&settings.selected_profile) {
        settings.selected_profile = "office".to_string();
    }
    if let Some(safety) = obj.get("safety") {
        if let Ok(parsed) = serde_json::from_value::<SafetyConfig>(safety.clone()) {
            settings.safety = parsed;
        }
    }

    let saved_version = obj.get("version").and_then(as_i32).unwrap_or(0);
    if saved_version < 3 {
        for (key, profile) in built_in_profiles() {
            settings.profiles.insert(key, profile);
        }
        settings.safety = SafetyConfig::default();
    }
    if saved_version < 4 {
        settings.poll_ms = 100;
    }
    settings.version = CURRENT_VERSION;

    for (key, profile) in built_in_profiles() {
        settings.profiles.entry(key).or_insert(profile);
    }
    for key in settings.profile_order.clone() {
        if let Some(profile) = settings.profiles.get_mut(&key) {
            normalize_profile(&key, profile);
        }
    }
    // 也归一化未出现在 profile_order 里的档位
    let order_keys: Vec<String> = settings.profiles.keys().cloned().collect();
    for key in order_keys {
        if let Some(profile) = settings.profiles.get_mut(&key) {
            normalize_profile(&key, profile);
        }
    }
    settings
}

pub fn save_settings_to_str(settings: &AppSettings) -> String {
    let mut normalized = settings.clone();
    normalized.version = CURRENT_VERSION;
    if !normalized.profiles.contains_key(&normalized.selected_profile) {
        normalized.selected_profile = "office".to_string();
    }
    normalized.manual_rpm = clamp_rpm(normalized.manual_rpm);
    normalized.poll_ms = normalized.poll_ms.clamp(50, 1000);
    let keys: Vec<String> = normalized.profiles.keys().cloned().collect();
    for key in keys {
        if let Some(profile) = normalized.profiles.get_mut(&key) {
            normalize_profile(&key, profile);
        }
    }
    serde_json::to_string_pretty(&normalized).unwrap_or_else(|_| "{}".to_string())
}

/// 单调三次（PCHIP）曲线求值，逐行移植 `SettingsStore.EvaluateCurve`。
pub fn evaluate_curve(curve: &[CurvePoint], temperature: f64) -> f64 {
    let mut points = curve.to_vec();
    points.sort_by_key(|p| p.temperature);
    if points.is_empty() {
        return 4200.0;
    }
    if points.len() == 1 {
        return points[0].rpm as f64;
    }
    if temperature <= points[0].temperature as f64 {
        return points[0].rpm as f64;
    }
    if temperature >= points[points.len() - 1].temperature as f64 {
        return points[points.len() - 1].rpm as f64;
    }
    let n = points.len();
    let mut intervals = vec![0.0f64; n - 1];
    let mut slopes = vec![0.0f64; n - 1];
    let mut tangents = vec![0.0f64; n];
    for i in 0..n - 1 {
        intervals[i] = (points[i + 1].temperature - points[i].temperature) as f64;
        slopes[i] = (points[i + 1].rpm as f64 - points[i].rpm as f64) / intervals[i];
    }
    tangents[0] = slopes[0];
    tangents[n - 1] = slopes[n - 2];
    for i in 1..n - 1 {
        if slopes[i - 1] * slopes[i] <= 0.0 {
            tangents[i] = 0.0;
            continue;
        }
        let previous_interval = intervals[i - 1];
        let next_interval = intervals[i];
        let weight_previous = 2.0 * next_interval + previous_interval;
        let weight_next = next_interval + 2.0 * previous_interval;
        tangents[i] = (weight_previous + weight_next)
            / (weight_previous / slopes[i - 1] + weight_next / slopes[i]);
    }
    for i in 0..n - 1 {
        let left = points[i].clone();
        let right = points[i + 1].clone();
        if temperature > right.temperature as f64 {
            continue;
        }
        let interval = intervals[i];
        let ratio = (temperature - left.temperature as f64) / interval;
        let ratio2 = ratio * ratio;
        let ratio3 = ratio2 * ratio;
        let value = (2.0 * ratio3 - 3.0 * ratio2 + 1.0) * left.rpm as f64
            + (ratio3 - 2.0 * ratio2 + ratio) * interval * tangents[i]
            + (-2.0 * ratio3 + 3.0 * ratio2) * right.rpm as f64
            + (ratio3 - ratio2) * interval * tangents[i + 1];
        let lower = left.rpm.min(right.rpm) as f64;
        let upper = left.rpm.max(right.rpm) as f64;
        return value.clamp(lower, upper);
    }
    points[n - 1].rpm as f64
}

/// 与 C# `Math.Round` 一致的银行家舍入后 clamp 到 3000–5500。
pub fn interpolate(profile: &ProfileConfig, temperature: i32) -> i32 {
    clamp_rpm(evaluate_curve(&profile.curve, temperature as f64).round_ties_even() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profiles_are_normalized_and_sorted() {
        let settings = AppSettings::default();
        assert_eq!(settings.profile_order, vec!["eco", "office", "video", "gaming", "performance"]);
        let gaming = &settings.profiles["gaming"];
        assert_eq!(gaming.curve.len(), 6);
        assert_eq!(gaming.curve[0].temperature, 50);
        assert_eq!(gaming.curve[5].temperature, 95);
        assert!(gaming.built_in);
    }

    #[test]
    fn curve_hits_nodes_and_clamps() {
        let profile = &built_in_profiles()["gaming"];
        for (i, node) in profile.curve.iter().enumerate() {
            let expected = node.rpm;
            assert_eq!(interpolate(profile, node.temperature), expected, "node {i}");
        }
        assert_eq!(interpolate(profile, 30), 4200);
        assert_eq!(interpolate(profile, 120), 5500);
    }

    #[test]
    fn curve_is_monotonic_between_nodes() {
        let profile = &built_in_profiles()["gaming"];
        let mut prev = interpolate(profile, 45);
        for temp in 46..=100 {
            let now = interpolate(profile, temp);
            assert!(now >= prev, "temp {temp}: {now} < {prev}");
            prev = now;
        }
    }

    #[test]
    fn curve_intermediate_values_match_reference() {
        let profile = &built_in_profiles()["office"];
        // Reference computed with the C# algorithm.
        let cases = [
            (50, 3300),
            (55, 3372),
            (60, 3450),
            (65, 3538),
            (70, 3650),
            (75, 3821),
            (80, 4050),
            (85, 4336),
            (90, 4700),
            (92, 4886),
            (95, 5200),
        ];
        for (temp, expected) in cases {
            assert_eq!(interpolate(profile, temp), expected, "temp {temp}");
        }
    }

    #[test]
    fn migrate_v2_refreshes_builtins_and_v4_poll() {
        let old = r##"{
            "version": 2,
            "mode": "profile",
            "selected_profile": "gaming",
            "manual_rpm": 4000,
            "poll_ms": 250,
            "profiles": {
                "gaming": {"name":"我的游戏","description":"x","built_in":true,"color":"#B8551C","curve":[{"temperature":50,"rpm":3000},{"temperature":95,"rpm":5000}]},
                "quiet": {"name":"自定义静音","description":"","built_in":false,"color":"#112233","curve":[[50,3200],[95,5000]]}
            }
        }"##;
        let settings = load_settings_from_str(old);
        assert_eq!(settings.version, 4);
        assert_eq!(settings.poll_ms, 100);
        // v2 迁移：内置档位刷新为新默认（含自定义过的同名档位），自定义档位保留。
        assert_eq!(settings.profiles["gaming"].curve[5].rpm, 5500);
        assert_eq!(settings.profiles["gaming"].name, "游戏档");
        assert_eq!(settings.profiles["quiet"].name, "自定义静音");
        assert_eq!(settings.profiles["quiet"].curve[0].rpm, 3200);
        assert_eq!(settings.safety.critical_rpm, 5500);
        assert_eq!(settings.profile_order.len(), 6);
    }

    #[test]
    fn roundtrip_preserves_custom_profiles() {
        let mut settings = AppSettings::default();
        let mut custom = ProfileConfig {
            name: "自定义静音".to_string(),
            description: "test".to_string(),
            built_in: false,
            color: "#112233".to_string(),
            curve: TEMPERATURE_NODES
                .iter()
                .map(|t| CurvePoint { temperature: *t, rpm: 3200 })
                .collect(),
        };
        normalize_profile("silent", &mut custom);
        settings.profiles.insert("silent".to_string(), custom);
        settings.profile_order.push("silent".to_string());
        settings.selected_profile = "silent".to_string();
        let text = save_settings_to_str(&settings);
        let loaded = load_settings_from_str(&text);
        assert!(loaded.profiles.contains_key("silent"));
        assert_eq!(loaded.profiles["silent"].name, "自定义静音");
        assert_eq!(loaded.selected_profile, "silent");
        assert_eq!(loaded.profiles["silent"].curve[0].rpm, 3200);
    }
}
