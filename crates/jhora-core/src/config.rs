//! JHora 8.0 `jhora.ini` 配置解析与强类型访问（对齐 `config.py` 与 `jhora_config.py`）。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// 随仓库内嵌的默认 `config/jhora.ini`（作者推荐设置 B），供移动端无文件系统配置时直接复用。
pub const DEFAULT_JHORA_INI: &str = include_str!("../../../config/jhora.ini");

const BOOL_KEYS: &[&str] = &[
    "DivLongFromEndToo",
    "Use1DegInD30ForDivLong",
    "MandiInSaturnPortion",
    "GulikaInSaturnPortion",
    "TrueTajaka",
];

const ENUM_KEYS: &[&str] = &["HouseTypeWanted", "HouseCuspsInMiddle"];

/// JHora 8.0 `HouseTypeWanted` 宫位系统编号。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum HouseTypeWanted {
    EachRasi = 0,
    Equal = 1,
    NakshatraPadaEqual = 2,
    PorphyrySripathi = 3,
    Placidus = 4,
    Koch = 5,
    Regiomontanus = 6,
    Campanus = 7,
    AxialRotation = 8,
    PolichPageTopocentric = 9,
    Alcabitius = 10,
    SriSuryaSiddhanta = 11,
}

impl HouseTypeWanted {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::EachRasi),
            1 => Some(Self::Equal),
            2 => Some(Self::NakshatraPadaEqual),
            3 => Some(Self::PorphyrySripathi),
            4 => Some(Self::Placidus),
            5 => Some(Self::Koch),
            6 => Some(Self::Regiomontanus),
            7 => Some(Self::Campanus),
            8 => Some(Self::AxialRotation),
            9 => Some(Self::PolichPageTopocentric),
            10 => Some(Self::Alcabitius),
            11 => Some(Self::SriSuryaSiddhanta),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::EachRasi => "EACH_RASI",
            Self::Equal => "EQUAL",
            Self::NakshatraPadaEqual => "NAKSHATRA_PADA_EQUAL",
            Self::PorphyrySripathi => "PORPHYRY_SRIPATHI",
            Self::Placidus => "PLACIDUS",
            Self::Koch => "KOCH",
            Self::Regiomontanus => "REGIOMONTANUS",
            Self::Campanus => "CAMPANUS",
            Self::AxialRotation => "AXIAL_ROTATION",
            Self::PolichPageTopocentric => "POLICH_PAGE_TOPOCENTRIC",
            Self::Alcabitius => "ALCABITIUS",
            Self::SriSuryaSiddhanta => "SRI_SURYA_SIDDHANTA",
        }
    }
}

/// 宫主位是否位于宫中间（1=是，0=否）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum HouseCuspsInMiddle {
    False = 0,
    True = 1,
}

/// 配置值联合类型（保持整数、浮点、布尔与原始字符串的区分）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfigValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

impl ConfigValue {
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Bool(b) => Some(if *b { 1 } else { 0 }),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Float(v) => Some(*v),
            Self::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Self::String(s) => s.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
        }
    }

    pub fn as_bool_truthy(&self) -> bool {
        match self {
            Self::Bool(b) => *b,
            Self::Int(v) => *v != 0,
            Self::Float(v) => *v != 0.0,
            Self::String(s) => matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"),
        }
    }

    pub fn display_raw(&self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            Self::Int(v) => v.to_string(),
            Self::Float(v) => v.to_string(),
            Self::String(s) => s.clone(),
        }
    }
}

/// 结构化的 INI 配置解析结果，与 Python `ConfigResult` 字段一一对应。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ConfigResult {
    pub bools: BTreeMap<String, ConfigValue>,
    pub enums: BTreeMap<String, ConfigValue>,
    pub numeric: BTreeMap<String, ConfigValue>,
    pub strings: BTreeMap<String, ConfigValue>,
}

impl ConfigResult {
    /// 读取数值或字符串配置并按整数解析（若缺省返回 `default`）。
    pub fn get_opt(&self, key: &str) -> Option<&ConfigValue> {
        self.numeric.get(key).or_else(|| self.strings.get(key))
    }

    pub fn get_numeric_i64(&self, key: &str) -> Option<i64> {
        self.numeric.get(key).and_then(ConfigValue::as_i64)
    }

    pub fn get_bool_option(&self, key: &str, default: bool) -> bool {
        self.numeric
            .get(key)
            .or_else(|| self.strings.get(key))
            .map(ConfigValue::as_bool_truthy)
            .unwrap_or(default)
    }

    pub fn get_f64_option(&self, key: &str, default: f64) -> Result<f64> {
        match self.numeric.get(key).or_else(|| self.strings.get(key)) {
            None => Ok(default),
            Some(v) => v
                .as_f64()
                .ok_or_else(|| CoreError::Calculation(format!("配置 {key} 不是有效数值: {v:?}"))),
        }
    }

    pub fn house_type_id(&self) -> i32 {
        self.enums
            .get("HouseTypeWanted")
            .and_then(ConfigValue::as_i64)
            .unwrap_or(1) as i32
    }

    pub fn house_cusps_in_middle(&self) -> bool {
        self.enums
            .get("HouseCuspsInMiddle")
            .and_then(ConfigValue::as_i64)
            .map(|v| v != 0)
            .unwrap_or(true)
    }
}

fn convert_value(raw: &str) -> ConfigValue {
    let trimmed = raw.trim();
    if let Ok(i) = trimmed.parse::<i64>() {
        return ConfigValue::Int(i);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        if f.is_finite() {
            return ConfigValue::Float(f);
        }
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => ConfigValue::Bool(true),
        "false" | "no" | "0" => ConfigValue::Bool(false),
        _ => ConfigValue::String(trimmed.to_string()),
    }
}

fn canonical_key<'a>(raw_key: &str, table: &'a [&'a str]) -> Option<&'a str> {
    table
        .iter()
        .copied()
        .find(|k| k.eq_ignore_ascii_case(raw_key))
}

/// 从内存文本解析 JHora INI 配置（严格校验节头、混用 `YearDefinition` 及必需键）。
pub fn parse_config_str(text: &str) -> Result<ConfigResult> {
    let mut current_section: Option<String> = None;
    let mut sections_seen: BTreeSet<String> = BTreeSet::new();
    let mut calc_entries: BTreeMap<String, String> = BTreeMap::new();
    let mut year_defs: BTreeSet<String> = BTreeSet::new();

    for (line_no, raw_line) in text.lines().enumerate() {
        // 去除 UTF-8 BOM
        let line = if line_no == 0 {
            raw_line.trim_start_matches('\u{feff}').trim()
        } else {
            raw_line.trim()
        };
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') {
            if let Some(end) = line.find(']') {
                let sec = line[1..end].trim().to_string();
                if sec.is_empty() {
                    return Err(CoreError::ConfigLoad(format!(
                        "Failed to parse configuration file: empty section header at line {}",
                        line_no + 1
                    )));
                }
                sections_seen.insert(sec.clone());
                current_section = Some(sec);
                continue;
            }
            return Err(CoreError::ConfigLoad(format!(
                "Failed to parse configuration file: malformed section header at line {}",
                line_no + 1
            )));
        }

        let Some(ref sec) = current_section else {
            return Err(CoreError::ConfigLoad(format!(
                "Failed to parse configuration file: missing section header at line {}",
                line_no + 1
            )));
        };

        let Some((k, v)) = line.split_once('=') else {
            // 与 Python ConfigParser 行为一致：遇到无 '=' 的非续行内容即报解析错误
            return Err(CoreError::ConfigLoad(format!(
                "Failed to parse configuration file: invalid line {}",
                line_no + 1
            )));
        };
        let key = k.trim();
        let val = v.trim();
        if sec == "CalculationPreferences" {
            if key == "YearDefinition" {
                let last = val.split_whitespace().last().unwrap_or("");
                year_defs.insert(last.to_string());
            }
            calc_entries.insert(key.to_string(), val.to_string());
        }
    }

    if year_defs.len() > 1 {
        return Err(CoreError::ConfigLoad(
            "尚不支持同一 INI 混用多种 YearDefinition".to_string(),
        ));
    }

    let mut result = ConfigResult::default();
    for (raw_key, raw_val) in calc_entries {
        if let Some(orig_key) = canonical_key(&raw_key, BOOL_KEYS) {
            result
                .bools
                .insert(orig_key.to_string(), convert_value(&raw_val));
            continue;
        }
        if let Some(orig_key) = canonical_key(&raw_key, ENUM_KEYS) {
            let value = raw_val.parse::<i32>().map_err(|_| {
                CoreError::ConfigLoad(format!("配置 {orig_key} 需要整数，实际值为 {raw_val:?}"))
            })?;
            result
                .enums
                .insert(orig_key.to_string(), ConfigValue::Int(i64::from(value)));
            continue;
        }
        let converted = convert_value(&raw_val);
        match converted {
            ConfigValue::Int(_) | ConfigValue::Float(_) => {
                result.numeric.insert(raw_key, converted);
            }
            _ => {
                result.strings.insert(raw_key, converted);
            }
        }
    }

    if !sections_seen.contains("DisplayPreferences") {
        result.strings.insert(
            "DisplayMode".to_string(),
            ConfigValue::String("standard".to_string()),
        );
    }
    if !sections_seen.contains("CurrentState") {
        result.strings.insert(
            "CurrentState".to_string(),
            ConfigValue::String("unknown".to_string()),
        );
    }

    let mut missing = Vec::new();
    for &key in BOOL_KEYS.iter().chain(ENUM_KEYS.iter()) {
        if !result.bools.contains_key(key) && !result.enums.contains_key(key) {
            missing.push(key);
        }
    }
    if !missing.is_empty() {
        return Err(CoreError::ConfigLoad(format!(
            "Missing required configuration keys: {}",
            missing.join(", ")
        )));
    }

    Ok(result)
}

/// 解析配置文件路径并读取 `jhora.ini`。
///
/// - 显式传入 `Some(path)` 时必须存在，否则返回 `ConfigNotFound`；
/// - 传入 `None` 时依次检查环境变量 `JHORA_CONFIG_PATH`、`./config/jhora.ini`、仓库默认路径，
///   最后回退至内嵌默认 INI（支持移动端零外部文件离线排盘）。
pub fn load_config(ini_path: Option<&Path>) -> Result<ConfigResult> {
    if let Some(path) = ini_path {
        if !path.is_file() {
            return Err(CoreError::ConfigNotFound(path.display().to_string()));
        }
        let text = std::fs::read_to_string(path).map_err(|e| {
            CoreError::ConfigLoad(format!(
                "Failed to read configuration file {}: {e}",
                path.display()
            ))
        })?;
        return parse_config_str(&text);
    }

    if let Ok(env_path) = std::env::var("JHORA_CONFIG_PATH") {
        if !env_path.is_empty() {
            let p = PathBuf::from(env_path);
            if !p.is_file() {
                return Err(CoreError::ConfigNotFound(p.display().to_string()));
            }
            let text = std::fs::read_to_string(&p).map_err(|e| {
                CoreError::ConfigLoad(format!(
                    "Failed to read configuration file {}: {e}",
                    p.display()
                ))
            })?;
            return parse_config_str(&text);
        }
    }

    let cwd_default = PathBuf::from("config/jhora.ini");
    if cwd_default.is_file() {
        let text = std::fs::read_to_string(&cwd_default).map_err(|e| {
            CoreError::ConfigLoad(format!(
                "Failed to read configuration file {}: {e}",
                cwd_default.display()
            ))
        })?;
        return parse_config_str(&text);
    }

    parse_config_str(DEFAULT_JHORA_INI)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_embedded_ini_parses_cleanly() {
        let cfg = parse_config_str(DEFAULT_JHORA_INI).unwrap();
        assert_eq!(cfg.house_type_id(), 1);
        assert!(cfg.house_cusps_in_middle());
        assert_eq!(cfg.get_numeric_i64("UserSelectedAyanamsa"), Some(21));
        assert_eq!(cfg.get_numeric_i64("TrueNodes"), Some(1));
        assert_eq!(cfg.get_numeric_i64("D3Preference"), Some(4));
    }

    #[test]
    fn invalid_house_settings_identify_key_and_value() {
        for key in ENUM_KEYS {
            let ini = DEFAULT_JHORA_INI.replace(&format!("{key}=1"), &format!("{key}=bad"));
            let error = parse_config_str(&ini).unwrap_err().to_string();
            assert!(error.contains(key) && error.contains("bad"), "{error}");
        }
    }

    #[test]
    fn mixed_year_definition_is_rejected() {
        let mixed = DEFAULT_JHORA_INI.replacen("YearDefinition=0 7", "YearDefinition=0 3", 1);
        let err = parse_config_str(&mixed).unwrap_err();
        assert!(err.to_string().contains("YearDefinition"));
    }

    #[test]
    fn missing_section_header_is_rejected() {
        let err = parse_config_str("missing section header").unwrap_err();
        assert!(err.to_string().to_ascii_lowercase().contains("parse"));
    }
}
