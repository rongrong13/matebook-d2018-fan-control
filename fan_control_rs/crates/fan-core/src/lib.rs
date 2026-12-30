pub mod policy;
pub mod power;
pub mod settings;

pub use policy::{DesiredTarget, Temperatures, desired_target};
pub use power::{POWER_PRESETS, PowerPreset, PowerStatus, PowerTarget, build_power_target, describe_power};
pub use settings::{
    AppSettings, CurvePoint, ProfileConfig, SafetyConfig, clamp_rpm, evaluate_curve, interpolate,
    load_settings_from_str, normalize_profile, save_settings_to_str, TEMPERATURE_NODES,
};
