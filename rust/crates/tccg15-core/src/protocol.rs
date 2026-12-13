//! AWCC protocol: argument bit-fields, return-value interpretation, id ranges.
//!
//! Every rule below mirrors the verified UEFI-WMI behaviour of the Dell G15
//! (`root\WMI:AWCCWmiMethodFunction`). The argument layout is:
//!
//! ```text
//! 31      24 23      16 15       8 7        0
//! +---------+---------+----------+----------+
//! |  arg2   |  arg1   |    id    | selector |
//! +---------+---------+----------+----------+
//! ```

/// `Thermal_Information`, `GetFanSensors`, `Thermal_Control`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AwccMethod {
    ThermalInformation,
    FanSensors,
    ThermalControl,
}

impl AwccMethod {
    pub const fn wmi_name(self) -> &'static str {
        match self {
            AwccMethod::ThermalInformation => "Thermal_Information",
            AwccMethod::FanSensors => "GetFanSensors",
            AwccMethod::ThermalControl => "Thermal_Control",
        }
    }
}

pub const SENSOR_FIRST: u32 = 0x01;
pub const SENSOR_LAST: u32 = 0x30; // 48
pub const FAN_FIRST: u32 = 0x31;
pub const FAN_LAST: u32 = 0x63; // 99
pub const KNOWN_CPU_SENSOR: u32 = 1;
pub const KNOWN_GPU_SENSOR: u32 = 6;

#[inline]
pub const fn is_valid_sensor(id: u32) -> bool {
    id >= SENSOR_FIRST && id <= SENSOR_LAST
}
#[inline]
pub const fn is_valid_fan(id: u32) -> bool {
    id >= FAN_FIRST && id <= FAN_LAST
}

#[inline]
const fn select(id: u32, selector: u32) -> u32 {
    ((id & 0xFF) << 8) | (selector & 0xFF)
}

pub const fn sensor_temperature_arg(sensor_id: u32) -> u32 {
    select(sensor_id, 0x04)
}
pub const fn fan_rpm_arg(fan_id: u32) -> u32 {
    select(fan_id, 0x05)
}
pub const fn fan_percent_arg(fan_id: u32) -> u32 {
    select(fan_id, 0x06)
}
pub const fn fan_sensor_count_arg(fan_id: u32) -> u32 {
    select(fan_id, 0x01)
}
pub const fn fan_sensor_at_arg(fan_id: u32, index: u32) -> u32 {
    ((index & 0xFF) << 16) | select(fan_id, 0x02)
}
pub const fn mode_arg(mode: ThermalMode) -> u32 {
    select(mode as u32, 0x01)
}
pub const fn fan_speed_arg(fan_id: u32, speed: u32) -> u32 {
    let clamped = if speed > 0xFF { 0xFF } else { speed };
    (clamped << 16) | select(fan_id, 0x02)
}

pub const INVALID: u32 = 0xFFFF_FFFF;
pub const UNSUPPORTED: u32 = 0xFFFF_FFFE;

#[inline]
pub const fn is_invalid(raw: u32) -> bool {
    raw == INVALID
}
#[inline]
pub const fn is_unsupported(raw: u32) -> bool {
    raw == INVALID || raw == UNSUPPORTED
}
#[inline]
pub const fn is_success(raw: u32) -> bool {
    raw == 0
}
/// Read result: `0xFFFFFFFF` means "no value"; everything else is interpreted
/// as a signed 32-bit value (so `0xFFFFFFFE` is `-2`).
#[inline]
pub const fn value_of(raw: u32) -> Option<i32> {
    if raw == INVALID {
        None
    } else {
        Some(raw as i32)
    }
}

/// Thermal mode values (byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum ThermalMode {
    #[default]
    Custom = 0,
    Quiet = 150,
    Balanced = 151,
    Performance = 152,
    FullSpeed = 153,
    UsttBalanced = 160,
    UsttPerformance = 161,
    UsttCool = 162,
    UsttQuiet = 163,
    UsttFullSpeed = 164,
    UsttBatterySaver = 165,
    GMode = 171,
}

impl ThermalMode {
    pub const fn value(self) -> u8 {
        self as u8
    }

    pub fn from_raw(raw: u32) -> Option<Self> {
        Some(match raw {
            0 => ThermalMode::Custom,
            150 => ThermalMode::Quiet,
            151 => ThermalMode::Balanced,
            152 => ThermalMode::Performance,
            153 => ThermalMode::FullSpeed,
            160 => ThermalMode::UsttBalanced,
            161 => ThermalMode::UsttPerformance,
            162 => ThermalMode::UsttCool,
            163 => ThermalMode::UsttQuiet,
            164 => ThermalMode::UsttFullSpeed,
            165 => ThermalMode::UsttBatterySaver,
            171 => ThermalMode::GMode,
            _ => return None,
        })
    }

    pub fn is_user_selectable(self) -> bool {
        matches!(
            self,
            ThermalMode::Custom | ThermalMode::Balanced | ThermalMode::GMode
        )
    }

    /// Display name used in the UI and logs (stable English names for modes).
    pub fn display_name(self) -> &'static str {
        match self {
            ThermalMode::Custom => "自定义",
            ThermalMode::Balanced => "均衡",
            ThermalMode::GMode => "G 模式",
            ThermalMode::Quiet => "静音",
            ThermalMode::Performance => "性能",
            ThermalMode::FullSpeed => "全速",
            ThermalMode::UsttBalanced => "USTT 均衡",
            ThermalMode::UsttPerformance => "USTT 性能",
            ThermalMode::UsttCool => "USTT 制冷",
            ThermalMode::UsttQuiet => "USTT 静音",
            ThermalMode::UsttFullSpeed => "USTT 全速",
            ThermalMode::UsttBatterySaver => "USTT 省电",
        }
    }

    /// Old QSettings used `G_Mode`.
    pub fn legacy_name(self) -> &'static str {
        match self {
            ThermalMode::GMode => "G_Mode",
            _ => self.name(),
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            ThermalMode::Custom => "Custom",
            ThermalMode::Balanced => "Balanced",
            ThermalMode::GMode => "GMode",
            ThermalMode::Quiet => "Quiet",
            ThermalMode::Performance => "Performance",
            ThermalMode::FullSpeed => "FullSpeed",
            ThermalMode::UsttBalanced => "UsttBalanced",
            ThermalMode::UsttPerformance => "UsttPerformance",
            ThermalMode::UsttCool => "UsttCool",
            ThermalMode::UsttQuiet => "UsttQuiet",
            ThermalMode::UsttFullSpeed => "UsttFullSpeed",
            ThermalMode::UsttBatterySaver => "UsttBatterySaver",
        }
    }

    pub fn parse_legacy(text: &str) -> Option<Self> {
        match text.trim() {
            "Balanced" => Some(ThermalMode::Balanced),
            "G_Mode" | "GMode" | "G Mode" => Some(ThermalMode::GMode),
            "Custom" => Some(ThermalMode::Custom),
            _ => None,
        }
    }

    /// Tolerant name parse for JSON (case-insensitive, defined names only).
    pub fn parse_name(text: &str) -> Option<Self> {
        let t = text.trim();
        for m in [
            ThermalMode::Custom,
            ThermalMode::Quiet,
            ThermalMode::Balanced,
            ThermalMode::Performance,
            ThermalMode::FullSpeed,
            ThermalMode::UsttBalanced,
            ThermalMode::UsttPerformance,
            ThermalMode::UsttCool,
            ThermalMode::UsttQuiet,
            ThermalMode::UsttFullSpeed,
            ThermalMode::UsttBatterySaver,
            ThermalMode::GMode,
        ] {
            if m.name().eq_ignore_ascii_case(t) {
                return Some(m);
            }
        }
        None
    }

    pub const USER_SELECTABLE: [ThermalMode; 3] = [
        ThermalMode::Custom,
        ThermalMode::Balanced,
        ThermalMode::GMode,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arg_encoding() {
        assert_eq!(sensor_temperature_arg(1), 0x0104);
        assert_eq!(fan_rpm_arg(50), 0x3205);
        assert_eq!(fan_percent_arg(50), 0x3206);
        assert_eq!(fan_sensor_count_arg(50), 0x3201);
        assert_eq!(fan_sensor_at_arg(50, 1), 0x0001_3202);
        assert_eq!(mode_arg(ThermalMode::Balanced), 0x9701);
        assert_eq!(fan_speed_arg(50, 120), 0x0078_3202);
    }

    #[test]
    fn fan_speed_clamps() {
        assert_eq!(fan_speed_arg(50, 300) >> 16, 0xFF);
        assert_eq!(fan_speed_arg(50, 0) >> 16, 0);
    }

    #[test]
    fn result_semantics() {
        assert!(is_invalid(INVALID));
        assert!(is_unsupported(UNSUPPORTED));
        assert_eq!(value_of(INVALID), None);
        assert_eq!(value_of(UNSUPPORTED), Some(-2));
        assert!(is_success(0));
        assert!(!is_success(1));
    }

    #[test]
    fn mode_roundtrip() {
        for m in [
            ThermalMode::Custom,
            ThermalMode::Balanced,
            ThermalMode::GMode,
            ThermalMode::UsttBalanced,
        ] {
            assert_eq!(ThermalMode::from_raw(m.value() as u32), Some(m));
        }
        assert_eq!(ThermalMode::parse_legacy("G_Mode"), Some(ThermalMode::GMode));
        assert_eq!(ThermalMode::parse_name("gmode"), Some(ThermalMode::GMode));
    }
}
