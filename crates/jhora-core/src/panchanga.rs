//! 由已对齐的太阳、月亮黄经计算出生时 Panchanga 分类（Tithi / Nakshatra / Yoga / Karana）。

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

pub const TITHI_NAMES: [&str; 30] = [
    "Sukla Pratipat",
    "Sukla Dwitiya",
    "Sukla Tritiya",
    "Sukla Chaturthi",
    "Sukla Panchami",
    "Sukla Shashthi",
    "Sukla Sapthami",
    "Sukla Ashtami",
    "Sukla Navami",
    "Sukla Dasami",
    "Sukla Ekadasi",
    "Sukla Dwadasi",
    "Sukla Trayodasi",
    "Sukla Chaturdasi",
    "Pournimasya",
    "Krishna Pratipat",
    "Krishna Dwitiya",
    "Krishna Tritiya",
    "Krishna Chaturthi",
    "Krishna Panchami",
    "Krishna Shashthi",
    "Krishna Sapthami",
    "Krishna Ashtami",
    "Krishna Navami",
    "Krishna Dasami",
    "Krishna Ekadasi",
    "Krishna Dwadasi",
    "Krishna Trayodasi",
    "Krishna Chaturdasi",
    "Amavasya",
];

pub const NAKSHATRA_NAMES: [&str; 27] = [
    "Aswini",
    "Bharani",
    "Krittika",
    "Rohini",
    "Mrigasira",
    "Ardra",
    "Punarvasu",
    "Pushya",
    "Aslesha",
    "Magha",
    "Poorva Phalguni",
    "Uttara Phalguni",
    "Hastha",
    "Chitra",
    "Swati",
    "Visakha",
    "Anuradha",
    "Jyeshtha",
    "Moola",
    "Poorvashadha",
    "Uttarashadha",
    "Sravanam",
    "Dhanishta",
    "Satabhisha",
    "Poorvabhadra",
    "Uttarabhadra",
    "Revati",
];

pub const YOGA_NAMES: [&str; 27] = [
    "Vishkambha",
    "Priti",
    "Ayushman",
    "Saubhagya",
    "Sobhana",
    "Atiganda",
    "Sukarman",
    "Dhriti",
    "Soola",
    "Ganda",
    "Vriddhi",
    "Dhruva",
    "Vyaghata",
    "Harshana",
    "Vajra",
    "Siddhi",
    "Vyatipata",
    "Variyan",
    "Parigha",
    "Siva",
    "Siddha",
    "Sadhya",
    "Subha",
    "Sukla",
    "Brahma",
    "Indra",
    "Vaidhriti",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PanchangaSegment {
    pub number: usize,
    pub fraction_left: f64,
    pub percent_left: f64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BirthPanchanga {
    pub tithi: PanchangaSegment,
    pub nakshatra: PanchangaSegment,
    pub yoga: PanchangaSegment,
    pub karana: PanchangaSegment,
}

fn karana_name(number: usize) -> &'static str {
    match number {
        1 => "Kimstughna",
        58 => "Sakuna",
        59 => "Chatushpada",
        60 => "Naga",
        _ => {
            const REPEATING: [&str; 7] = [
                "Bava", "Balava", "Kaulava", "Taitila", "Garija", "Vanija", "Vishti",
            ];
            REPEATING[(number - 2) % 7]
        }
    }
}

fn norm_longitude(value: f64, label: &str) -> Result<f64> {
    if !value.is_finite() {
        return Err(CoreError::Validation(format!("{label}经度不是有限值")));
    }
    Ok(value.rem_euclid(360.0))
}

fn segment(value: f64, size: f64, name_fn: impl FnOnce(usize) -> &'static str) -> PanchangaSegment {
    let number = (value / size).floor() as usize + 1;
    let rem = value.rem_euclid(size);
    let fraction_left = (size - rem) / size;
    PanchangaSegment {
        number,
        fraction_left,
        percent_left: fraction_left * 100.0,
        name: name_fn(number).to_string(),
    }
}

/// 计算出生时 Tithi、Nakshatra、Yoga 和 Karana。
pub fn compute_birth_panchanga(sun_longitude: f64, moon_longitude: f64) -> Result<BirthPanchanga> {
    let sun = norm_longitude(sun_longitude, "太阳")?;
    let moon = norm_longitude(moon_longitude, "月亮")?;
    let phase = (moon - sun).rem_euclid(360.0);

    let tithi = segment(phase, 12.0, |n| TITHI_NAMES[(n - 1).min(29)]);
    let nakshatra = segment(moon, 360.0 / 27.0, |n| NAKSHATRA_NAMES[(n - 1).min(26)]);
    let yoga = segment((moon + sun).rem_euclid(360.0), 360.0 / 27.0, |n| {
        YOGA_NAMES[(n - 1).min(26)]
    });
    let karana = segment(phase, 6.0, karana_name);

    Ok(BirthPanchanga {
        tithi,
        nakshatra,
        yoga,
        karana,
    })
}
