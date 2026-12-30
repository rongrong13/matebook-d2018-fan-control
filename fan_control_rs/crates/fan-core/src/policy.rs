use crate::settings::{AppSettings, clamp_rpm, interpolate};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Temperatures {
    pub cpu: i32,
    pub system: i32,
    pub gpu: i32,
    pub pch: i32,
}

impl Temperatures {
    pub fn max(&self) -> i32 {
        self.cpu.max(self.system).max(self.gpu).max(self.pch)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesiredTarget {
    pub target: Option<i32>,
    pub policy: String,
    pub firmware_floor: bool,
    pub hard_safety: bool,
}

/// 逐行移植 `FanController.DesiredTarget`。
pub fn desired_target(
    settings: &AppSettings,
    temperatures: &Temperatures,
    firmware_target: i32,
) -> DesiredTarget {
    if settings.mode == "firmware" {
        return DesiredTarget {
            target: None,
            policy: "firmware".to_string(),
            firmware_floor: false,
            hard_safety: false,
        };
    }

    let max_temp = temperatures.max();
    let firmware_target_clamped = clamp_rpm(firmware_target);
    let (mut requested, policy) = if settings.mode == "manual" {
        (clamp_rpm(settings.manual_rpm), "manual".to_string())
    } else {
        let profile_key = if settings.profiles.contains_key(&settings.selected_profile) {
            settings.selected_profile.clone()
        } else {
            "office".to_string()
        };
        let curve_profile = &settings.profiles[&profile_key];
        (interpolate(curve_profile, max_temp), profile_key)
    };

    let mut firmware_floor_active = false;
    let mut hard_safety_active = false;
    let safety = &settings.safety;

    if max_temp >= safety.warning_temp
        && firmware_target > 0
        && firmware_target_clamped > requested
    {
        requested = firmware_target_clamped;
        firmware_floor_active = true;
    }

    if max_temp >= safety.hard_temp {
        requested = requested.max(clamp_rpm(safety.hard_rpm));
        if firmware_target > 0 {
            requested = requested.max(firmware_target_clamped);
        }
        hard_safety_active = true;
    }

    if max_temp >= safety.critical_temp {
        requested = requested.max(clamp_rpm(safety.critical_rpm));
        hard_safety_active = true;
    }

    DesiredTarget {
        target: Some(clamp_rpm(requested)),
        policy,
        firmware_floor: firmware_floor_active,
        hard_safety: hard_safety_active,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_settings() -> AppSettings {
        let mut s = AppSettings::default();
        s.mode = "profile".to_string();
        s.selected_profile = "gaming".to_string();
        s
    }

    #[test]
    fn firmware_mode_never_writes() {
        let mut s = profile_settings();
        s.mode = "firmware".to_string();
        let d = desired_target(&s, &Temperatures { cpu: 50, ..Default::default() }, 3000);
        assert_eq!(d.target, None);
        assert_eq!(d.policy, "firmware");
    }

    #[test]
    fn max_of_all_four_temperatures_drives_curve() {
        let s = profile_settings();
        let temps = Temperatures {
            cpu: 93,
            system: 40,
            gpu: 40,
            pch: 40,
        };
        let d = desired_target(&s, &temps, 0);
        assert_eq!(d.target, Some(5500));
        assert!(d.hard_safety);
    }

    #[test]
    fn cpu_only_heat_raises_fan() {
        let s = profile_settings();
        let temps = Temperatures {
            cpu: 90,
            system: 40,
            gpu: 40,
            pch: 40,
        };
        let d = desired_target(&s, &temps, 3800);
        // gaming curve at 90°C = 5450
        assert_eq!(d.target, Some(5450));
    }

    #[test]
    fn firmware_floor_applies_at_warning_temp() {
        let s = profile_settings();
        let temps = Temperatures {
            cpu: 81,
            system: 41,
            gpu: 41,
            pch: 41,
        };
        // gaming at 81°C ~ 5315; firmware target 5500 > requested
        let d = desired_target(&s, &temps, 5500);
        assert_eq!(d.target, Some(5500));
        assert!(d.firmware_floor);
    }

    #[test]
    fn hard_and_critical_floors() {
        let s = profile_settings();
        let temps = Temperatures {
            cpu: 89,
            ..Default::default()
        };
        let d = desired_target(&s, &temps, 0);
        assert!(d.target.unwrap() >= 4800);
        assert!(d.hard_safety);

        let mut s2 = profile_settings();
        s2.selected_profile = "eco".to_string();
        let d2 = desired_target(
            &s2,
            &Temperatures {
                cpu: 93,
                ..Default::default()
            },
            0,
        );
        assert_eq!(d2.target, Some(5500));
    }
}
