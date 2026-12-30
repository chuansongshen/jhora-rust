//! JHora 8.0 Shadbala 分项修正、Ishta/Kashta Phala、Ashtakavarga Pinda 与 Bhava Bala（十二宫力量）。

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use vedic_primitives::calendar::{house_planet_list, jd_to_gregorian, BodyPosition, Place};
use vedic_primitives::charts;
use vedic_primitives::constants::{
    daily_mean_motion, ABDAHIPATHI_WEEKDAYS, ASHTAKAVARGA_GRAHAMANA_MULTIPLIERS,
    ASHTAKAVARGA_RASIMANA_MULTIPLIERS, CHATUSHPADA_RASIS, HORA_BALA_HORA_ORDER,
    JALACHARA_RASI_LONGITUDES, JUPITER_ID, KEETA_RASIS, MARS_ID, MERCURY_ID, MOON_ID,
    MOOLA_TRIKONA_OF_PLANETS, NARA_RASI_LONGITUDES, PLANET_DEEP_DEBILITATION_LONGITUDES,
    PLANET_MEAN_POSITIONS_EPOCH_UJJAIN_1900, SAPTHAVARGAJA_FACTORS, SATURN_ID, SHAD_BALA_FACTORS,
    SUN_ID, SWE_JUPITER, SWE_MARS, SWE_MERCURY, SWE_SATURN, SWE_VENUS, VENUS_ID, VIRGO,
};
use vedic_primitives::drik;
use vedic_primitives::house;
use vedic_primitives::strength;

use crate::error::{CoreError, Result};
use crate::planet_states::PLANETS;

const SIGN_LORDS: [usize; 12] = [2, 5, 3, 1, 0, 3, 5, 2, 4, 6, 6, 4];
const HOUSE_LABELS: [&str; 12] = [
    "1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "8th", "9th", "10th", "11th", "12th",
];
const DIG_BALA_POWERLESS_OFFSETS: [f64; 7] = [90.0, 270.0, 90.0, 180.0, 180.0, 270.0, 0.0];

/// JHora 8 的 D1 Moola Trikona 精确黄经区间（度）。
const MOOLA_TRIKONA_LONGITUDE_RANGES: [(f64, f64); 7] = [
    (120.0, 140.0), // Sun: Leo 0°-20°
    (34.0, 50.0),   // Moon: Taurus 4°-20°
    (0.0, 12.0),    // Mars: Aries 0°-12°
    (166.0, 170.0), // Mercury: Virgo 16°-20°
    (240.0, 250.0), // Jupiter: Sagittarius 0°-10°
    (180.0, 195.0), // Venus: Libra 0°-15°
    (300.0, 320.0), // Saturn: Aquarius 0°-20°
];

/// Ashtakavarga Pinda 三列结果（sodhya / rasi / graha）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PindaResult {
    pub sodhya: BTreeMap<String, i32>,
    pub rasi: BTreeMap<String, i32>,
    pub graha: BTreeMap<String, i32>,
}

/// 单颗行星的 Shadbala 完整条目（与 Python `chart["shadbala"][p]` 字段一一对应）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadbalaPlanetEntry {
    pub sthana: f64,
    pub kaala: f64,
    pub dig: f64,
    pub chesta: f64,
    pub cheshta_bala: f64,
    pub naisargika: f64,
    pub drik: f64,
    pub rupas: f64,
    pub virupas: f64,
    pub in_rupas: f64,
    pub strength: f64,
    pub strength_percent: f64,
    pub ishta_phala: f64,
    pub kashta_phala: f64,
}

/// 单个宫位的 Bhava Bala 明细。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BhavaHouseEntry {
    pub house: usize,
    pub label: String,
    pub sign: usize,
    pub lord: usize,
    pub bhava_bala: f64,
    pub in_rupas: f64,
    pub lords_bala: f64,
    pub lords_bala_rupas: f64,
    pub digbala: f64,
    pub digbala_rupas: f64,
    pub drigbala: f64,
    pub drigbala_rupas: f64,
}

/// 十二宫 Bhava Bala 汇总结构。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BhavaBalaResult {
    pub houses: Vec<BhavaHouseEntry>,
    pub bhava_bala: Vec<f64>,
    pub in_rupas: Vec<f64>,
    pub lords_bala: Vec<f64>,
    pub digbala: Vec<f64>,
    pub drigbala: Vec<f64>,
}

/// 对七曜与 Lagna 的每一行独立做 Trikona 与 Ekadhipatya 两次削减，计算 Pinda。
pub fn compute_pindas(
    bhinna: &BTreeMap<String, Vec<i32>>,
    planet_longitudes: &BTreeMap<String, f64>,
) -> PindaResult {
    let mut signs = [0usize; 7];
    for (i, &name) in PLANETS[..7].iter().enumerate() {
        let lon = planet_longitudes.get(name).copied().unwrap_or(0.0).rem_euclid(360.0);
        signs[i] = ((lon / 30.0).floor() as usize) % 12;
    }

    let mut weights = ASHTAKAVARGA_RASIMANA_MULTIPLIERS;
    weights[VIRGO] = 5;
    let graha_weights = ASHTAKAVARGA_GRAHAMANA_MULTIPLIERS;
    const DUAL_OWNERS: [(usize, usize); 5] = [(0, 7), (2, 5), (8, 11), (1, 6), (9, 10)];

    let mut sodhya = BTreeMap::new();
    let mut rasi_map = BTreeMap::new();
    let mut graha_map = BTreeMap::new();

    for (name, row) in bhinna {
        if row.len() < 12 {
            continue;
        }
        let mut minima = [0i32; 4];
        for start in 0..4 {
            minima[start] = row[start].min(row[start + 4]).min(row[start + 8]);
        }
        let mut reduced = [0i32; 12];
        for i in 0..12 {
            reduced[i] = row[i] - minima[i % 4];
        }

        for (left, right) in DUAL_OWNERS {
            if reduced[left] == 0 || reduced[right] == 0 {
                continue;
            }
            let left_occ = signs.contains(&left);
            let right_occ = signs.contains(&right);
            if left_occ && right_occ {
                continue;
            }
            if !left_occ && !right_occ {
                let a = reduced[left];
                let b = reduced[right];
                let v = if a != b { a.min(b) } else { 0 };
                reduced[left] = v;
                reduced[right] = v;
            } else {
                let (occupied, empty) = if left_occ { (left, right) } else { (right, left) };
                let value = reduced[occupied];
                reduced[empty] = if reduced[empty] > value { value } else { 0 };
            }
        }

        let rasi_val: i32 = (0..12).map(|i| reduced[i] * weights[i]).sum();
        let graha_val: i32 = (0..7).map(|i| reduced[signs[i]] * graha_weights[i]).sum();
        sodhya.insert(name.clone(), rasi_val + graha_val);
        rasi_map.insert(name.clone(), rasi_val);
        graha_map.insert(name.clone(), graha_val);
    }

    PindaResult {
        sodhya,
        rasi: rasi_map,
        graha: graha_map,
    }
}

fn arc_strength(longitude: f64, origin: f64) -> f64 {
    ((longitude - origin + 180.0).rem_euclid(360.0) - 180.0).abs() / 3.0
}

fn jhora_natonnata_bala(ascendant_longitude: f64, sun_longitude: f64) -> [f64; 7] {
    let angle = (ascendant_longitude - sun_longitude + 90.0).rem_euclid(360.0);
    let day_strength = angle.min(360.0 - angle) / 3.0;
    let night_strength = 60.0 - day_strength;
    [
        day_strength,
        night_strength,
        night_strength,
        60.0,
        day_strength,
        day_strength,
        night_strength,
    ]
}

fn jhora_planet_dig_bala(ascendant_longitude: f64, planet_longitudes: &[f64; 7]) -> [f64; 7] {
    let mut values = [0.0_f64; 7];
    for p in 0..7 {
        let powerless = (ascendant_longitude + DIG_BALA_POWERLESS_OFFSETS[p]).rem_euclid(360.0);
        let sep = (planet_longitudes[p] - powerless).rem_euclid(360.0);
        values[p] = sep.min(360.0 - sep) / 3.0;
    }
    values
}

fn jhora_bhava_dig_bala(ascendant_longitude: f64) -> Result<[f64; 12]> {
    let ranges_by_anchor: [(i32, &[(f64, f64)]); 4] = [
        (0, &NARA_RASI_LONGITUDES),
        (3, &JALACHARA_RASI_LONGITUDES),
        (9, &CHATUSHPADA_RASIS),
        (6, &KEETA_RASIS),
    ];
    let mut values = [0.0_f64; 12];
    for house_idx in 0..12 {
        let midpoint = (ascendant_longitude + (house_idx as f64) * 30.0).rem_euclid(360.0);
        let mut found: Vec<i32> = Vec::new();
        for &(anchor, ranges) in &ranges_by_anchor {
            if ranges.iter().any(|&(s, e)| midpoint >= s && midpoint < e) {
                found.push(anchor);
            }
        }
        if found.len() != 1 {
            return Err(CoreError::Calculation(format!(
                "宫位中点 {midpoint:.9}° 的 DigBala 方向分类不唯一: {found:?}"
            )));
        }
        let offset = ((house_idx as i32 - found[0] + 6).rem_euclid(12)) - 6;
        values[house_idx] = (60.0 - (offset.abs() as f64) * 10.0).abs();
    }
    Ok(values)
}

fn jhora_benefics_and_malefics(
    sun_longitude: f64,
    moon_longitude: f64,
    all_planet_longitudes: &[f64; 9],
) -> (Vec<usize>, Vec<usize>) {
    let phase = (moon_longitude - sun_longitude).rem_euclid(360.0);
    let mut signs = [
        -1i32,
        if (90.0..=270.0).contains(&phase) { 1 } else { -1 },
        -1,
        1,
        1,
        1,
        -1,
        -1,
        -1,
    ];

    let mercury_lon = all_planet_longitudes[MERCURY_ID];
    let mut score = 0.0_f64;
    let mut influenced = false;
    for planet in 0..9 {
        if planet == MERCURY_ID {
            continue;
        }
        let angle = (mercury_lon - all_planet_longitudes[planet]).rem_euclid(360.0);
        if angle.min(360.0 - angle) <= 15.0 || (angle - 180.0).abs() <= 15.0 {
            score += signs[planet] as f64;
            influenced = true;
        }
        let special_centers: &[f64] = match planet {
            MARS_ID => &[90.0, 210.0],
            JUPITER_ID => &[120.0, 240.0],
            SATURN_ID => &[60.0, 270.0],
            _ => &[],
        };
        for &center in special_centers {
            if (angle - center).abs() <= 15.0 {
                score += 0.75 * (signs[planet] as f64);
                influenced = true;
            }
        }
    }
    signs[MERCURY_ID] = if score > 0.0 || !influenced { 1 } else { -1 };

    let benefics = (0..7).filter(|&p| signs[p] > 0).collect();
    let malefics = (0..7).filter(|&p| signs[p] < 0).collect();
    (benefics, malefics)
}

fn jhora_paksha_bala(
    sun_longitude: f64,
    moon_longitude: f64,
    benefics: &[usize],
    malefics: &[usize],
) -> [f64; 7] {
    let sep = (moon_longitude - sun_longitude).rem_euclid(360.0);
    let shortest = sep.min(360.0 - sep);
    let base = shortest / 3.0;
    let mut values = [base; 7];
    for &p in benefics {
        if p < 7 {
            values[p] = base;
        }
    }
    for &p in malefics {
        if p < 7 {
            values[p] = 60.0 - base;
        }
    }
    values[1] *= 2.0;
    values
}

/// 按星期索引（Sun=0..Sat=6）和日出后经过秒数计算行星小时主星（0..7）。
pub fn hora_lord(weekday: usize, elapsed_seconds: f64) -> usize {
    const WEEKDAY_START: [usize; 7] = [3, 6, 2, 5, 1, 4, 0];
    let hours = (elapsed_seconds / 3600.0).trunc() as isize;
    let idx = (WEEKDAY_START[weekday % 7] as isize + hours).rem_euclid(7) as usize;
    HORA_BALA_HORA_ORDER[idx]
}

fn jhora_hora_bala(jd: f64, place: &Place) -> Result<[f64; 7]> {
    let mut weekday = ((jd + 1.5).floor() as i64).rem_euclid(7) as usize;
    let mut birth_hour = jd_to_gregorian(jd).3;
    let mut sunrise_hour = drik::sunrise(jd, place)?.0;
    if birth_hour < sunrise_hour {
        weekday = (weekday + 6) % 7;
        birth_hour += 24.0;
        sunrise_hour = drik::sunrise(jd - 1.0, place)?.0;
    }
    let lord = hora_lord(weekday, (birth_hour - sunrise_hour) * 3600.0);
    let mut values = [0.0_f64; 7];
    values[lord] = 60.0;
    Ok(values)
}

fn jhora_sthana_bala(
    rasi_positions: &[BodyPosition],
    varga_methods: &BTreeMap<usize, usize>,
) -> Result<[f64; 7]> {
    let h2p = house_planet_list(rasi_positions);
    let comp = house::compound_relationships(&h2p);

    let mut positions_by_factor: BTreeMap<usize, Vec<BodyPosition>> = BTreeMap::new();
    positions_by_factor.insert(1, rasi_positions.to_vec());
    for factor in SAPTHAVARGAJA_FACTORS {
        if factor == 1 {
            continue;
        }
        let method = *varga_methods.get(&factor).ok_or_else(|| {
            CoreError::Validation(format!("Sthana Bala 缺少分盘方法: D{factor}"))
        })?;
        let divided = charts::divisional_positions_from_rasi(rasi_positions, factor, method)
            .map_err(|e| CoreError::Calculation(e.to_string()))?;
        positions_by_factor.insert(factor, divided);
    }

    let mut sapta_components: Vec<[f64; 7]> = SAPTHAVARGAJA_FACTORS
        .iter()
        .map(|&f| strength::sapthavargaja_bala_single(&positions_by_factor[&f], f, &comp))
        .collect();

    // JHora 8 D1 Moola Trikona 精确黄经区间修正
    let d1_fallback = strength::sapthavargaja_bala_single(rasi_positions, 2, &comp);
    for (planet, &(start, end)) in MOOLA_TRIKONA_LONGITUDE_RANGES.iter().enumerate() {
        let pos = rasi_positions[planet + 1];
        let lon = (pos.sign as f64) * 30.0 + pos.degree;
        if pos.sign == MOOLA_TRIKONA_OF_PLANETS[planet] && !(start <= lon && lon <= end) {
            sapta_components[0][planet] = d1_fallback[planet];
        }
    }

    let mut sapta_total = [0.0_f64; 7];
    for comp_row in &sapta_components {
        for p in 0..7 {
            sapta_total[p] += comp_row[p];
        }
    }

    const DRESHKON_OFFSETS: [usize; 7] = [0, 8, 0, 4, 0, 8, 4];
    let oja = strength::ojayugama_bala(rasi_positions, &positions_by_factor[&9]);
    let kendra = strength::kendra_bala(rasi_positions);

    let mut sthana = [0.0_f64; 7];
    for p in 0..7 {
        let pos = rasi_positions[p + 1];
        let uccha = arc_strength(
            (pos.sign as f64) * 30.0 + pos.degree,
            PLANET_DEEP_DEBILITATION_LONGITUDES[p],
        );
        let dreshkon = if positions_by_factor[&3][p + 1].sign
            == (pos.sign + DRESHKON_OFFSETS[p]) % 12
        {
            15.0
        } else {
            0.0
        };
        sthana[p] = uccha + sapta_total[p] + oja[p] + kendra[p] + dreshkon;
    }
    Ok(sthana)
}

fn jhora_ayana_bala(planet_longitudes: &[f64; 7]) -> [f64; 7] {
    const BASES: [f64; 6] = [0.0, 362.0, 703.0, 1002.0, 1238.0, 1388.0];
    const INCS: [f64; 6] = [362.0, 341.0, 299.0, 236.0, 150.0, 52.0];
    const DIRS: [f64; 7] = [1.0, -1.0, 1.0, 1.0, 1.0, 1.0, -1.0];

    let mut values = [0.0_f64; 7];
    for p in 0..7 {
        let tropical = (planet_longitudes[p] + 23.0).rem_euclid(360.0);
        let hemisphere = if tropical < 180.0 { 1.0 } else { -1.0 };
        let half_circle = tropical.min(360.0 - tropical);
        let quadrant = half_circle.min(180.0 - half_circle);
        let segment = ((quadrant / 15.0).floor() as usize).min(5);
        let mut declination =
            (BASES[segment] + (quadrant - (segment as f64) * 15.0) * INCS[segment] / 15.0) / 60.0;
        declination *= hemisphere * DIRS[p];
        if p == 3 {
            declination = declination.abs();
        }
        let s = (24.0 + declination) * 1.25;
        values[p] = if p == 0 { s * 2.0 } else { s };
    }
    values
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn jhora_cheshta_bala(jd: f64, place: &Place, rasi_positions: &[BodyPosition]) -> [f64; 7] {
    let true_lons: [f64; 7] = std::array::from_fn(|p| {
        let pos = rasi_positions[p + 1];
        (pos.sign as f64) * 30.0 + pos.degree
    });
    let (year, month, _, hour) = jd_to_gregorian(jd);
    // 按原版 HH.MM、DD.MM 口径补回小数分差值
    let minutes = ((hour * 60.0 * 1e6).round_ties_even() / 1e6).rem_euclid(60.0);
    let degree_fraction = place.longitude.fract();
    let mut days = strength::days_from_epoch(jd, place)
        - minutes / 3600.0
        + degree_fraction * (1.0 - 60.0 / 100.0) / 360.0;

    let elapsed = (year - 1900) as f64;
    if year < 1900 {
        let y1900 = NaiveDate::from_ymd_opt(1900, 1, 1).unwrap();
        let ycur = NaiveDate::from_ymd_opt(year, 1, 1).unwrap();
        days += (y1900 - ycur).num_days() as f64;
        if month > 2 && is_leap_year(year) {
            days -= 1.0;
        }
    }

    let epoch = PLANET_MEAN_POSITIONS_EPOCH_UJJAIN_1900;
    let sun_mean = (epoch[0] + days * 0.9856028).rem_euclid(360.0);
    let corrections = [
        0.0,
        6.67 - 0.0013 * elapsed,
        -3.33 - 0.0067 * elapsed,
        -5.0 - 0.001 * elapsed,
        5.0 + 0.001 * elapsed,
    ];
    let swe_planets = [SWE_MARS, SWE_MERCURY, SWE_JUPITER, SWE_VENUS, SWE_SATURN];

    let mut values = [0.0_f64; 7];
    values[1] = arc_strength(true_lons[1], true_lons[0]);

    for (offset, &swe_id) in swe_planets.iter().enumerate() {
        let i = offset + 2;
        let motion = if swe_id == SWE_MERCURY {
            4.092318
        } else if swe_id == SWE_VENUS {
            1.60214607
        } else {
            daily_mean_motion(swe_id).unwrap_or(0.0)
        };
        let mut mean = (epoch[i] + days * motion + corrections[offset]).rem_euclid(360.0);
        let mut apex = sun_mean;
        if swe_id == SWE_MERCURY || swe_id == SWE_VENUS {
            std::mem::swap(&mut apex, &mut mean);
        }
        values[i] = arc_strength(apex, (true_lons[i] + mean) / 2.0);
    }
    values
}

/// 返回 JHora 8.0 有向 Parasara 相位强度（virupa）。
pub fn jhora_parasara_aspect_virupas(angle_deg: f64, planet: usize) -> f64 {
    let angle = angle_deg.rem_euclid(360.0);
    let mut value = if angle < 30.0 {
        0.0
    } else if angle < 60.0 {
        0.5 * (angle - 30.0)
    } else if angle < 90.0 {
        angle - 45.0
    } else if angle < 120.0 {
        0.5 * (120.0 - angle) + 30.0
    } else if angle < 150.0 {
        150.0 - angle
    } else if angle < 180.0 {
        2.0 * (angle - 150.0)
    } else if angle < 300.0 {
        0.5 * (300.0 - angle)
    } else {
        0.0
    };

    match planet {
        2 => {
            // Mars
            if (60.0..90.0).contains(&angle) {
                value = 15.0 + 1.5 * (angle - 60.0);
            } else if (90.0..120.0).contains(&angle) {
                value = 60.0 - (angle - 90.0);
            } else if (180.0..210.0).contains(&angle) {
                value = 60.0;
            } else if (210.0..240.0).contains(&angle) {
                value = 60.0 - (angle - 210.0);
            }
        }
        4 => {
            // Jupiter
            if (90.0..120.0).contains(&angle) {
                value = 45.0 + 0.5 * (angle - 90.0);
            } else if (120.0..150.0).contains(&angle) {
                value = 2.0 * (150.0 - angle);
            } else if (210.0..240.0).contains(&angle) {
                value = 45.0 + 0.5 * (angle - 210.0);
            } else if (240.0..270.0).contains(&angle) {
                value = 60.0 - 1.5 * (angle - 240.0);
            }
        }
        6 => {
            // Saturn
            if (30.0..60.0).contains(&angle) {
                value = 2.0 * (angle - 30.0);
            } else if (60.0..90.0).contains(&angle) {
                value = 60.0 - 0.5 * (angle - 60.0);
            } else if (240.0..270.0).contains(&angle) {
                value = 30.0 + (angle - 240.0);
            } else if (270.0..300.0).contains(&angle) {
                value = 2.0 * (300.0 - angle);
            }
        }
        _ => {}
    }

    value.clamp(0.0, 60.0)
}

fn jhora_planet_drig_bala(
    all_longitudes: &[f64; 9],
    benefics: &[usize],
    malefics: &[usize],
) -> [f64; 7] {
    let mut out = [0.0_f64; 7];
    for aspected in 0..7 {
        let ben_sum: f64 = benefics
            .iter()
            .map(|&p| jhora_parasara_aspect_virupas(all_longitudes[aspected] - all_longitudes[p], p))
            .sum();
        let mal_sum: f64 = malefics
            .iter()
            .map(|&p| jhora_parasara_aspect_virupas(all_longitudes[aspected] - all_longitudes[p], p))
            .sum();
        out[aspected] = (ben_sum - mal_sum) / 4.0;
    }
    out
}

/// 日月运动力（用于附表显示与 Ishta/Kashta Phala，不计入 Shadbala 总分）。
pub fn display_cheshta(longitudes: &BTreeMap<String, f64>, cheshta: &[f64; 7]) -> [f64; 7] {
    let mut motion = *cheshta;
    let sun = longitudes.get("Sun").copied().unwrap_or(0.0);
    let moon = longitudes.get("Moon").copied().unwrap_or(0.0);
    motion[0] = arc_strength(sun + 23.0, 270.0);
    motion[1] = arc_strength(moon, sun);
    motion
}

/// 计算七曜 Ishta Phala 与 Kashta Phala。
pub fn ishta_kashta_phala(
    longitudes: &BTreeMap<String, f64>,
    cheshta: &[f64; 7],
) -> [(f64, f64); 7] {
    let motion = display_cheshta(longitudes, cheshta);
    let mut out = [(0.0_f64, 0.0_f64); 7];
    for i in 0..7 {
        let lon = longitudes.get(PLANETS[i]).copied().unwrap_or(0.0);
        let uccha = arc_strength(lon, PLANET_DEEP_DEBILITATION_LONGITUDES[i]);
        let ishta = (uccha * motion[i]).max(0.0).sqrt();
        let kashta = ((60.0 - uccha) * (60.0 - motion[i])).max(0.0).sqrt();
        out[i] = (ishta, kashta);
    }
    out
}

/// Shewchuk 精确浮点求和（对齐 Python `math.fsum`）。
fn fsum(values: &[f64]) -> f64 {
    let mut partials: Vec<f64> = Vec::with_capacity(values.len());
    for &mut_x in values {
        let mut x = mut_x;
        let mut i = 0;
        for j in 0..partials.len() {
            let mut y = partials[j];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0.0 {
                partials[i] = lo;
                i += 1;
            }
            x = hi;
        }
        partials.truncate(i);
        partials.push(x);
    }
    partials.into_iter().sum()
}

/// 按 JHora 8.0 规则计算修正后的七曜 Shadbala 矩阵（9×7）。
pub fn compute_jhora_shadbala(
    jd: f64,
    place: &Place,
    rasi_positions: &[BodyPosition],
    varga_methods: &BTreeMap<usize, usize>,
    use_parasara_aspects: bool,
    solar_period: Option<(f64, f64, f64)>,
) -> Result<[[f64; 7]; 9]> {
    let asc_lon = (rasi_positions[0].sign as f64) * 30.0 + rasi_positions[0].degree;
    let all_lons: [f64; 9] = std::array::from_fn(|p| {
        (rasi_positions[p + 1].sign as f64) * 30.0 + rasi_positions[p + 1].degree
    });
    let planet_lons: [f64; 7] = std::array::from_fn(|p| all_lons[p]);
    let sun_lon = planet_lons[0];
    let moon_lon = planet_lons[1];

    let (benefics, malefics) = jhora_benefics_and_malefics(sun_lon, moon_lon, &all_lons);
    let new_sthana = jhora_sthana_bala(rasi_positions, varga_methods)?;

    let (tribhaga, week, new_hora) = if let Some((sunrise, sunset, following)) = solar_period {
        let utc = jd - place.timezone / 24.0;
        let weekday = ((sunrise + place.timezone / 24.0 + 1.5).floor() as i64).rem_euclid(7) as usize;
        let mut wk = [0.0_f64; 7];
        wk[weekday] = 45.0;
        let (start, end, lords) = if utc <= sunset {
            (sunrise, sunset, [3usize, 0, 6])
        } else {
            (sunset, following, [1usize, 5, 2])
        };
        let third = (((utc - start) * 3.0 / (end - start)).max(0.0).floor() as usize).min(2);
        let mut trib = [0.0_f64; 7];
        trib[lords[third]] = 60.0;
        trib[4] = 60.0;
        let lord = hora_lord(weekday, (utc - sunrise) * 86400.0);
        let mut hr = [0.0_f64; 7];
        hr[lord] = 60.0;
        (trib, wk, hr)
    } else {
        (
            strength::tribhaga_bala(jd, place)?,
            strength::vaaradhipathi(jd, place)?,
            jhora_hora_bala(jd, place)?,
        )
    };

    let (y, m, d, _) = jd_to_gregorian(jd);
    let civil_day = NaiveDate::from_ymd_opt(y, m as u32, d as u32)
        .ok_or_else(|| CoreError::Calculation(format!("无效日期: {y}-{m}-{d}")))?;
    let base = NaiveDate::from_ymd_opt(1951, 12, 31).unwrap();
    let days = 174_i64 + (civil_day - base).num_days();
    let year_lord = ABDAHIPATHI_WEEKDAYS[((days.div_euclid(360) * 3 + 1).rem_euclid(7)) as usize];
    let month_lord = ABDAHIPATHI_WEEKDAYS[((days.div_euclid(30) * 2 + 1).rem_euclid(7)) as usize];

    let mut fixed_kaala = [0.0_f64; 7];
    for p in 0..7 {
        fixed_kaala[p] = tribhaga[p]
            + week[p]
            + if p == year_lord { 15.0 } else { 0.0 }
            + if p == month_lord { 30.0 } else { 0.0 };
    }

    let new_natonnata = jhora_natonnata_bala(asc_lon, sun_lon);
    let new_dig = jhora_planet_dig_bala(asc_lon, &planet_lons);
    let new_paksha = jhora_paksha_bala(sun_lon, moon_lon, &benefics, &malefics);
    let new_ayana = jhora_ayana_bala(&planet_lons);
    let new_cheshta = jhora_cheshta_bala(jd, place, rasi_positions);
    let new_drig = if use_parasara_aspects {
        jhora_planet_drig_bala(&all_lons, &benefics, &malefics)
    } else {
        strength::planet_drik_bala(&drik::rasi_chart(jd, place)?)
    };

    const NAISARGIKA: [f64; 7] = [60.0, 51.43, 17.14, 25.70, 34.28, 42.85, 8.57];

    let mut out = [[0.0_f64; 7]; 9];
    for p in 0..7 {
        out[0][p] = new_sthana[p];
        out[1][p] = fixed_kaala[p] + new_natonnata[p] + new_paksha[p] + new_hora[p] + new_ayana[p];
        out[2][p] = new_dig[p];
        out[3][p] = if p >= 2 { new_cheshta[p] } else { 0.0 };
        out[4][p] = NAISARGIKA[p];
        out[5][p] = new_drig[p];
        out[6][p] = fsum(&[out[0][p], out[1][p], out[2][p], out[3][p], out[4][p], out[5][p]]);
        out[7][p] = out[6][p] / 60.0;
        out[8][p] = out[7][p] / SHAD_BALA_FACTORS[p];
    }
    Ok(out)
}

fn jhora_bhava_aspect_strength(angle: f64, planet: usize, use_parasara: bool) -> f64 {
    if !use_parasara {
        return strength::bhava_drik_bala_curve(angle, planet);
    }
    let val = jhora_parasara_aspect_virupas(angle, planet);
    if planet == MERCURY_ID || planet == JUPITER_ID {
        val
    } else {
        val * 0.25
    }
}

fn compute_drigbala(
    ascendant_longitude: f64,
    rasi_positions: &[BodyPosition],
    use_parasara_aspects: bool,
) -> [f64; 12] {
    let planet_lons: [f64; 7] = std::array::from_fn(|p| {
        (rasi_positions[p + 1].sign as f64) * 30.0 + rasi_positions[p + 1].degree
    });
    let moon_phase = (planet_lons[MOON_ID] - planet_lons[SUN_ID]).rem_euclid(360.0);
    let moon_is_benefic = (90.0..=270.0).contains(&moon_phase);

    let mut dkp = [0.0_f64; 12];
    let mut dkm = [0.0_f64; 12];
    for h in 0..12 {
        let h_mid = (ascendant_longitude + (h as f64) * 30.0).rem_euclid(360.0);
        for p in 0..7 {
            let ang = (360.0 + h_mid - planet_lons[p]).rem_euclid(360.0);
            let val = jhora_bhava_aspect_strength(ang, p, use_parasara_aspects);
            let is_benefic =
                matches!(p, MERCURY_ID | JUPITER_ID | VENUS_ID) || (p == MOON_ID && moon_is_benefic);
            if is_benefic {
                dkp[h] += val;
            } else {
                dkm[h] += val;
            }
        }
    }
    std::array::from_fn(|i| dkp[i] - dkm[i])
}

/// 计算 12 宫 Bhava Bala 表。
pub fn compute_bhava_bala(
    shadbala: &BTreeMap<usize, ShadbalaPlanetEntry>,
    ascendant_longitude: f64,
    rasi_positions: &[BodyPosition],
    use_parasara_aspects: bool,
) -> Result<BhavaBalaResult> {
    let dig_list = jhora_bhava_dig_bala(ascendant_longitude)?;
    let drig_list = compute_drigbala(ascendant_longitude, rasi_positions, use_parasara_aspects);

    let lagna_sign = ((ascendant_longitude.rem_euclid(360.0) / 30.0).floor() as usize) % 12;
    let mut houses = Vec::with_capacity(12);
    let mut bhava_bala = Vec::with_capacity(12);
    let mut in_rupas = Vec::with_capacity(12);
    let mut lords_bala_vec = Vec::with_capacity(12);
    let mut digbala_vec = Vec::with_capacity(12);
    let mut drigbala_vec = Vec::with_capacity(12);

    for house_idx in 0..12 {
        let sign = (lagna_sign + house_idx) % 12;
        let lord = SIGN_LORDS[sign];
        let lords_bala = shadbala.get(&lord).map(|e| e.rupas).unwrap_or(0.0);
        let dig = dig_list[house_idx];
        let drig = drig_list[house_idx];
        let total = lords_bala + dig + drig;

        bhava_bala.push(total);
        in_rupas.push(total / 60.0);
        lords_bala_vec.push(lords_bala);
        digbala_vec.push(dig);
        drigbala_vec.push(drig);
        houses.push(BhavaHouseEntry {
            house: house_idx + 1,
            label: HOUSE_LABELS[house_idx].to_string(),
            sign,
            lord,
            bhava_bala: total,
            in_rupas: total / 60.0,
            lords_bala,
            lords_bala_rupas: lords_bala / 60.0,
            digbala: dig,
            digbala_rupas: dig / 60.0,
            drigbala: drig,
            drigbala_rupas: drig / 60.0,
        });
    }

    Ok(BhavaBalaResult {
        houses,
        bhava_bala,
        in_rupas,
        lords_bala: lords_bala_vec,
        digbala: digbala_vec,
        drigbala: drigbala_vec,
    })
}
