//! 历法儒略日换算与盘面位置数据结构工具。

use ephemeris::ffi::SE_GREG_CAL;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// 天体标识符：上升点（`'L'`）或星体编号（`0..=8`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BodyId {
    Ascendant,
    Planet(usize),
}

/// 单颗天体在某张盘中的落座（`0..12`）与宫内度数（`0.0..30.0`）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BodyPosition {
    pub body: BodyId,
    pub sign: usize,
    pub degree: f64,
}

impl BodyPosition {
    pub fn from_longitude(body: BodyId, longitude: f64) -> Self {
        let norm = longitude.rem_euclid(360.0);
        let sign = ((norm / 30.0).floor() as usize) % 12;
        let degree = norm - (sign as f64) * 30.0;
        Self { body, sign, degree }
    }

    pub fn longitude(&self) -> f64 {
        ((self.sign % 12) as f64) * 30.0 + self.degree
    }
}

/// 地理观测点与时区信息。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: f64,
    pub elevation: f64,
}

impl Place {
    pub fn new(
        name: impl Into<String>,
        latitude: f64,
        longitude: f64,
        timezone: f64,
        elevation: f64,
    ) -> Self {
        Self {
            name: name.into(),
            latitude,
            longitude,
            timezone,
            elevation,
        }
    }
}

/// 公历日期。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CivilDate {
    pub year: i32,
    pub month: i32,
    pub day: i32,
}

/// 由当地日期与 `(时, 分, 秒)` 计算当地儒略日（未扣除时区）。
pub fn julian_day_number(date: CivilDate, hour: f64, minute: f64, second: f64) -> f64 {
    let dec_hour = hour + minute / 60.0 + second / 3600.0;
    ephemeris::julday(date.year, date.month, date.day, dec_hour, SE_GREG_CAL)
}

/// 由公历日期计算当日 00:00 对应的儒略日。
pub fn gregorian_to_jd(date: CivilDate) -> f64 {
    ephemeris::julday(date.year, date.month, date.day, 0.0, SE_GREG_CAL)
}

/// 由儒略日反算 `(year, month, day, decimal_hour)`。
pub fn jd_to_gregorian(jd: f64) -> (i32, i32, i32, f64) {
    ephemeris::revjul(jd, SE_GREG_CAL)
}

/// 顺时针计宫（含首尾）：`count_rasis(0, 3) == 4`，`count_rasis(3, 3) == 1`。
pub fn count_rasis(from_sign: usize, to_sign: usize) -> usize {
    ((to_sign + 12 - (from_sign % 12)) % 12) + 1
}

/// 将盘面位置列表转为 12 宫字符串数组（如 `["", "0/6", ..., "L"]`），供兼容接口使用。
pub fn house_planet_list(positions: &[BodyPosition]) -> [String; 12] {
    let mut houses: [Vec<String>; 12] = std::array::from_fn(|_| Vec::new());
    for pos in positions {
        let label = match pos.body {
            BodyId::Ascendant => "L".to_string(),
            BodyId::Planet(id) => id.to_string(),
        };
        houses[pos.sign % 12].push(label);
    }
    std::array::from_fn(|i| houses[i].join("/"))
}

/// 将盘面位置列表转为 `BodyId -> sign` 映射。
pub fn planet_house_map(positions: &[BodyPosition]) -> HashMap<BodyId, usize> {
    let mut map = HashMap::with_capacity(positions.len());
    for pos in positions {
        map.insert(pos.body, pos.sign % 12);
    }
    map
}

/// 从 12 宫字符串数组解析各宫包含的行星编号（不含 `'L'`）与上升星座。
pub fn parse_house_planet_list(houses: &[String; 12]) -> ([Vec<usize>; 12], Option<usize>) {
    let mut parsed: [Vec<usize>; 12] = std::array::from_fn(|_| Vec::new());
    let mut asc = None;
    for (sign, cell) in houses.iter().enumerate() {
        for token in cell.split('/').map(str::trim).filter(|s| !s.is_empty()) {
            if token == "L" {
                asc = Some(sign);
            } else if let Ok(id) = token.parse::<usize>() {
                parsed[sign].push(id);
            }
        }
    }
    (parsed, asc)
}

/// 将小时小数格式化为 `"HH:MM:SS"`。
pub fn format_hms(hours: f64) -> String {
    let total_sec = (hours.rem_euclid(24.0) * 3600.0).round() as i64;
    let h = (total_sec / 3600) % 24;
    let m = (total_sec % 3600) / 60;
    let s = total_sec % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jd_roundtrip_and_rasi_count() {
        let d = CivilDate {
            year: 1990,
            month: 1,
            day: 1,
        };
        assert!((gregorian_to_jd(d) - 2447892.5).abs() < 1e-12);
        assert!((julian_day_number(d, 12.0, 0.0, 0.0) - 2447893.0).abs() < 1e-12);
        let (y, m, day, h) = jd_to_gregorian(2447893.0);
        assert_eq!((y, m, day), (1990, 1, 1));
        assert!((h - 12.0).abs() < 1e-9);
        assert_eq!(count_rasis(0, 3), 4);
        assert_eq!(count_rasis(10, 1), 4);
        assert_eq!(count_rasis(3, 3), 1);
    }
}
