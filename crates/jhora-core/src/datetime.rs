//! 出生资料结构定义、ISO-8601 日期时间解析与 IANA 时区/夏令时严格校验。

use chrono::{Datelike, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Timelike};
use chrono_tz::Tz;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::{CoreError, Result};

/// 时区表示：支持 UTC 小时偏移（如 `8.0`、`5.75`、`-3.5`）或标准 IANA 时区名（如 `"Asia/Shanghai"`）。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum TimezoneSpec {
    OffsetHours(f64),
    Iana(String),
}

impl<'de> Deserialize<'de> for TimezoneSpec {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Number(n) => n
                .as_f64()
                .map(TimezoneSpec::OffsetHours)
                .ok_or_else(|| serde::de::Error::custom("Invalid numeric timezone")),
            serde_json::Value::String(s) => Ok(TimezoneSpec::Iana(s)),
            other => Err(serde::de::Error::custom(format!(
                "Invalid timezone value: {other}"
            ))),
        }
    }
}

/// 兼容 Python 侧可传布尔、整数 `0/1` 或字符串 `"true"/"false"/"1"/"0"/"yes"/"no"` 的开关字段。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum FlexBool {
    Bool(bool),
    Int(i64),
    String(String),
}

impl<'de> Deserialize<'de> for FlexBool {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        match value {
            serde_json::Value::Bool(b) => Ok(FlexBool::Bool(b)),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Ok(FlexBool::Int(i))
                } else {
                    Err(serde::de::Error::custom(format!("Unsupported bool value: {n}")))
                }
            }
            serde_json::Value::String(s) => Ok(FlexBool::String(s)),
            other => Err(serde::de::Error::custom(format!(
                "Unsupported bool value: {other}"
            ))),
        }
    }
}

impl FlexBool {
    /// 严格布尔解析（用于 `true_nodes`），拒绝非 `0/1/true/false/yes/no` 值。
    pub fn parse_strict(&self, field_name: &str) -> Result<bool> {
        match self {
            Self::Bool(b) => Ok(*b),
            Self::Int(0) => Ok(false),
            Self::Int(1) => Ok(true),
            Self::Int(other) => Err(CoreError::Calculation(format!(
                "不支持的 {field_name}={other}"
            ))),
            Self::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" => Ok(true),
                "0" | "false" | "no" => Ok(false),
                _ => Err(CoreError::Calculation(format!(
                    "不支持的 {field_name}={s}"
                ))),
            },
        }
    }

    /// 宽松布尔解析（用于 `include_extended_metrics`、`strict_ephemeris`）。
    pub fn parse_lenient(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Int(v) => *v != 0,
            Self::String(s) => matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes"
            ),
        }
    }
}

/// 排盘输入数据结构，字段名与 Python `generate_chart(birth_data)` 完全一致。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BirthData {
    pub date: String,
    pub time: String,
    pub timezone: TimezoneSpec,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub altitude: f64,
    #[serde(default)]
    pub ayanamsa: Option<f64>,
    #[serde(default)]
    pub true_nodes: Option<FlexBool>,
    #[serde(default)]
    pub include_extended_metrics: Option<FlexBool>,
    #[serde(default)]
    pub ephemeris_path: Option<String>,
    #[serde(default)]
    pub strict_ephemeris: Option<FlexBool>,
    #[serde(default)]
    pub jhora_compatibility: Option<String>,
    #[serde(default)]
    pub jhora_profile: Option<String>,
}

/// 校验并解析后的标准出生时间与坐标。
#[derive(Debug, Clone)]
pub struct ValidatedBirth {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub microsecond: u32,
    pub timezone_hours: f64,
    pub lat: f64,
    pub lon: f64,
    pub altitude: f64,
    pub ayanamsa: Option<f64>,
    pub true_nodes: Option<FlexBool>,
    pub include_extended_metrics: bool,
    pub ephemeris_path: Option<String>,
    pub strict_ephemeris: bool,
    pub jhora_compatibility: String,
    pub jhora_profile: String,
}

/// 解析时间字符串与可选尾缀偏移（如 `"01:30:00"`, `"12:00"`, `"01:30:00-05:00"`, `"12:00:00.250+09:00"`, `"12:00:00Z"`）。
fn parse_iso_time_with_optional_offset(raw: &str) -> Result<(NaiveTime, Option<i32>)> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(CoreError::Validation(
            "date and time must be ISO8601 strings".to_string(),
        ));
    }

    let (time_part, offset_secs) = if let Some(stripped) = s.strip_suffix(['Z', 'z']) {
        (stripped, Some(0i32))
    } else if let Some(pos) = s.rfind(['+', '-']) {
        let sign = if &s[pos..pos + 1] == "-" { -1 } else { 1 };
        let off_str = &s[pos + 1..];
        let secs = parse_offset_hms(off_str)?;
        (&s[..pos], Some(sign * secs))
    } else {
        (s, None)
    };

    let (hms, micros) = if let Some((main, frac)) = time_part.split_once(['.', ',']) {
        let digits: String = frac.chars().take(6).collect();
        if digits.is_empty() || !frac.chars().all(|c| c.is_ascii_digit()) {
            return Err(CoreError::Validation(
                "date and time must be ISO8601 strings".to_string(),
            ));
        }
        let padded = format!("{digits:0<6}");
        let m: u32 = padded.parse().map_err(|_| {
            CoreError::Validation("date and time must be ISO8601 strings".to_string())
        })?;
        (main, m)
    } else {
        (time_part, 0u32)
    };

    let [hour, minute, second] = parse_hms(hms)?;
    let naive = NaiveTime::from_hms_micro_opt(hour, minute, second, micros).ok_or_else(|| {
        CoreError::Validation("date and time must be ISO8601 strings".to_string())
    })?;
    Ok((naive, offset_secs))
}

fn parse_hms(value: &str) -> Result<[u32; 3]> {
    let err = || CoreError::Validation("date and time must be ISO8601 strings".to_string());
    if !value.is_ascii() {
        return Err(err());
    }
    let mut parts = [0; 3];
    let separated = value.contains(':');
    let stride = if separated { 3 } else { 2 };
    if !(matches!(value.len(), 2 | 4 | 6) && !separated
        || matches!(value.len(), 5 | 8) && separated)
    {
        return Err(err());
    }
    for (index, start) in (0..value.len()).step_by(stride).enumerate() {
        if separated && start > 0 && value.as_bytes()[start - 1] != b':' {
            return Err(err());
        }
        let pair = &value[start..start + 2];
        if !pair.bytes().all(|b| b.is_ascii_digit()) {
            return Err(err());
        }
        parts[index] = pair.parse().map_err(|_| err())?;
    }
    if parts[0] >= 24 || parts[1] >= 60 || parts[2] >= 60 {
        return Err(err());
    }
    Ok(parts)
}

fn parse_offset_hms(off: &str) -> Result<i32> {
    let [h, m, s] = parse_hms(off)?;
    Ok((h * 3600 + m * 60 + s) as i32)
}

/// 校验出生资料并解析实际 UTC 偏移（小时），完整对齐 Python `_validate_birth_data` 语义。
pub fn validate_birth_data(input: &BirthData) -> Result<ValidatedBirth> {
    if !input.lat.is_finite() || !input.lon.is_finite() {
        return Err(CoreError::Validation(
            "Latitude and longitude must be numeric".to_string(),
        ));
    }
    if !input.altitude.is_finite() {
        return Err(CoreError::Validation(
            "Altitude must be numeric".to_string(),
        ));
    }
    if let Some(a) = input.ayanamsa {
        if !a.is_finite() {
            return Err(CoreError::Validation(
                "Ayanamsa must be numeric".to_string(),
            ));
        }
    }

    let profile = input
        .jhora_profile
        .as_deref()
        .unwrap_or("ini")
        .to_string();
    if profile != "ini" && profile != "traditional" {
        return Err(CoreError::Validation(
            "jhora_profile 必须为 ini 或 traditional".to_string(),
        ));
    }

    let date = input.date.trim();
    let pattern = if date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()) {
        "%Y%m%d"
    } else {
        "%Y-%m-%d"
    };
    let naive_date = NaiveDate::parse_from_str(date, pattern)
        .map_err(|_| CoreError::Validation("date and time must be ISO8601 strings".to_string()))?;
    let (naive_time, explicit_offset_secs) = parse_iso_time_with_optional_offset(&input.time)?;
    let wall = NaiveDateTime::new(naive_date, naive_time);

    let timezone_hours = match &input.timezone {
        TimezoneSpec::OffsetHours(hours) => {
            if !hours.is_finite() || hours.abs() >= 24.0 {
                return Err(CoreError::Validation(format!(
                    "Invalid timezone value: {hours}"
                )));
            }
            if let Some(exp_secs) = explicit_offset_secs {
                let target_secs = (*hours * 3600.0).round() as i32;
                if exp_secs != target_secs {
                    return Err(CoreError::Validation(
                        "出生时间的 UTC 偏移与指定时区不一致".to_string(),
                    ));
                }
            }
            *hours
        }
        TimezoneSpec::Iana(name) => {
            let tz: Tz = name.trim().parse().map_err(|_| {
                CoreError::Validation(format!("Invalid timezone identifier: {name}"))
            })?;
            match tz.from_local_datetime(&wall) {
                LocalResult::None => {
                    return Err(CoreError::Validation(format!(
                        "指定时区不存在该本地时间: {wall} {name}"
                    )));
                }
                LocalResult::Single(dt) => {
                    let off_secs = dt.offset().fix().local_minus_utc();
                    if let Some(exp_secs) = explicit_offset_secs {
                        if exp_secs != off_secs {
                            return Err(CoreError::Validation(
                                "出生时间的 UTC 偏移与指定时区不一致".to_string(),
                            ));
                        }
                    }
                    (off_secs as f64) / 3600.0
                }
                LocalResult::Ambiguous(first, second) => {
                    let off1 = first.offset().fix().local_minus_utc();
                    let off2 = second.offset().fix().local_minus_utc();
                    let chosen = if let Some(exp_secs) = explicit_offset_secs {
                        if exp_secs == off1 {
                            off1
                        } else if exp_secs == off2 {
                            off2
                        } else {
                            return Err(CoreError::Validation(
                                "出生时间的 UTC 偏移与指定时区不一致".to_string(),
                            ));
                        }
                    } else {
                        // 重叠时刻未显式指定偏移时默认取第一次出现（fold=0）
                        off1
                    };
                    (chosen as f64) / 3600.0
                }
            }
        }
    };

    Ok(ValidatedBirth {
        year: naive_date.year(),
        month: naive_date.month(),
        day: naive_date.day(),
        hour: naive_time.hour(),
        minute: naive_time.minute(),
        second: naive_time.second(),
        microsecond: naive_time.nanosecond() / 1_000,
        timezone_hours,
        lat: input.lat,
        lon: input.lon,
        altitude: input.altitude,
        ayanamsa: input.ayanamsa,
        true_nodes: input.true_nodes.clone(),
        include_extended_metrics: input
            .include_extended_metrics
            .as_ref()
            .map(FlexBool::parse_lenient)
            .unwrap_or(false),
        ephemeris_path: input.ephemeris_path.clone(),
        strict_ephemeris: input
            .strict_ephemeris
            .as_ref()
            .map(FlexBool::parse_lenient)
            .unwrap_or(false),
        jhora_compatibility: input
            .jhora_compatibility
            .clone()
            .unwrap_or_else(|| "JHORA_8".to_string()),
        jhora_profile: profile,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_birth(date: &str, time: &str, tz: TimezoneSpec) -> BirthData {
        BirthData {
            date: date.into(),
            time: time.into(),
            timezone: tz,
            lat: 39.9,
            lon: 116.4,
            altitude: 0.0,
            ayanamsa: None,
            true_nodes: None,
            include_extended_metrics: None,
            ephemeris_path: None,
            strict_ephemeris: None,
            jhora_compatibility: None,
            jhora_profile: None,
        }
    }

    #[test]
    fn compact_iso_and_invalid_offset() {
        let birth = |time| sample_birth("20250322", time, TimezoneSpec::OffsetHours(8.0));
        let v = validate_birth_data(&birth("020303.25+0800")).unwrap();
        assert_eq!((v.year, v.month, v.day), (2025, 3, 22));
        assert_eq!(
            (v.hour, v.minute, v.second, v.microsecond),
            (2, 3, 3, 250000)
        );
        for time in ["12:00:00+中1", "12:00+08:60", "02:0", "0203:03", "240000"] {
            assert!(matches!(
                validate_birth_data(&birth(time)),
                Err(CoreError::Validation(_))
            ));
        }
    }

    #[test]
    fn iana_dst_fold_gap_and_mismatch() {
        let summer = validate_birth_data(&sample_birth(
            "2020-07-01",
            "12:00:00",
            TimezoneSpec::Iana("America/New_York".into()),
        ))
        .unwrap();
        assert_eq!(summer.timezone_hours, -4.0);

        let winter = validate_birth_data(&sample_birth(
            "2020-01-01",
            "12:00:00",
            TimezoneSpec::Iana("America/New_York".into()),
        ))
        .unwrap();
        assert_eq!(winter.timezone_hours, -5.0);

        let ktm = validate_birth_data(&sample_birth(
            "2020-01-01",
            "12:00:00",
            TimezoneSpec::Iana("Asia/Kathmandu".into()),
        ))
        .unwrap();
        assert!((ktm.timezone_hours - 5.75).abs() < 1e-12);

        // 重叠时间默认取第一次(-4)，显式 -05:00 取第二次(-5)
        let amb1 = validate_birth_data(&sample_birth(
            "2020-11-01",
            "01:30:00",
            TimezoneSpec::Iana("America/New_York".into()),
        ))
        .unwrap();
        assert_eq!(amb1.timezone_hours, -4.0);

        let amb2 = validate_birth_data(&sample_birth(
            "2020-11-01",
            "01:30:00-05:00",
            TimezoneSpec::Iana("America/New_York".into()),
        ))
        .unwrap();
        assert_eq!(amb2.timezone_hours, -5.0);

        // 夏令时跳过的本地时间报错
        let gap = validate_birth_data(&sample_birth(
            "2020-03-08",
            "02:10:00",
            TimezoneSpec::Iana("America/New_York".into()),
        ));
        assert!(gap.unwrap_err().to_string().contains("不存在"));

        // 显式偏移与时区不一致报错
        let mismatch = validate_birth_data(&sample_birth(
            "2020-01-01",
            "12:00:00+09:00",
            TimezoneSpec::Iana("Asia/Shanghai".into()),
        ));
        assert!(mismatch.unwrap_err().to_string().contains("偏移与指定时区不一致"));
    }
}
