//! 按 JHora 8 配置变体计算 23 套标准分盘、Chandra Kala Nadi 非等分 D150 附表与 Vimsopaka 分盘评分。

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use vedic_primitives::calendar::{BodyId, BodyPosition};
use vedic_primitives::charts;
use vedic_primitives::constants::{
    DHASAVARGA_AMSA_VIMSOPAKA, HOUSE_OWNERS, MOOLA_TRIKONA_OF_PLANETS, SAPTHAVARGA_AMSA_VIMSOPAKA,
    SHADVARGA_AMSA_VIMSOPAKA, SHODHASA_VARGA_AMSA_VIMSOPAKA, VIMSOPAKA_BALA_SCORES,
};

use crate::config::ConfigResult;
use crate::error::{CoreError, Result};
use crate::planet_states::{dignity, is_home, relationships, PLANETS};

pub const SIGN_ABBR: [&str; 12] = [
    "Ar", "Ta", "Ge", "Cn", "Le", "Vi", "Li", "Sc", "Sg", "Cp", "Aq", "Pi",
];

pub const VARGA_FACTORS: [usize; 23] = [
    2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 16, 20, 24, 27, 30, 40, 45, 60, 81, 108, 144, 150,
];

/// 单颗天体在单个分盘中的落座结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VargaEntry {
    pub longitude: f64,
    pub rasi: String,
    pub method: usize,
}

/// D150 非等分（Chandra Kala Nadi）单条记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NadyamsaEntry {
    pub division: usize,
    pub index: usize,
    pub name: String,
}

/// Vimsopaka 单星条目：`[favorable_count, "D1/...", weighted_score]`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VimsopakaScore(pub usize, pub String, pub f64);

/// Varnada 星座计数（奇座自白羊顺数，偶座自双鱼逆数；同向相加，反向取差）。
pub fn varnada_sign(asc: usize, hora: usize, offset: usize) -> usize {
    let lagna = (asc + offset) % 12;
    let h_sign = (hora + offset) % 12;
    let a = if lagna % 2 == 0 {
        (lagna + 1) as isize
    } else {
        (12 - lagna) as isize
    };
    let h = if h_sign % 2 == 0 {
        (h_sign + 1) as isize
    } else {
        (12 - h_sign) as isize
    };
    let count = if lagna % 2 == h_sign % 2 {
        a + h
    } else {
        (a - h).abs()
    };
    let raw = if lagna % 2 == 0 { count - 1 } else { -count };
    raw.rem_euclid(12) as usize
}

/// JHora 8 非等分表按 Index 1～150 列名。
pub const NADI_NAMES: [&str; 150] = [
    "Vasudha", "Vaishnavi", "Braahmi", "Kaalakoota", "Sankari", "Sudhakarasama", "Saumya",
    "Suraa", "Maayaa", "Manohara", "Maadhavi", "Manjuswana", "Ghora", "Kumbhini", "Kutila",
    "Prabhaa", "Paraa", "Payaswini", "Maalaa", "Jagati", "Jarjhari", "Dhruva", "Musala",
    "Mudgala", "Paasaa", "Chambaka", "Daamini", "Mahi", "Kalusha", "Kamala", "Kaantaa",
    "Kaalaa", "Karikara", "Kshamaa", "Durdharaa", "Durbhagaa", "Viswa", "Visirna", "Vihwala",
    "Anilaa", "Bheema", "Sukhaprada", "Snigdha", "Sodara", "Surasundari", "Amritapraasini",
    "Kaalaa/Karaalaa", "Kaamadrikkara Veerini", "Gahwaraa", "Kundini", "Kaanthaa",
    "Vishaakhya (Visha)", "Vishanaasini", "Nirmada", "Seetala", "Nimnaa", "Preeta",
    "Priyavivardhini", "Manaadha (Maanaghna)", "Durbhaga", "Chitra", "Vichitra",
    "Chiranjeevini", "Bhoopa", "Gadaaharaa", "Naalaa", "Gaalavee", "Nirmalaa", "Nadee",
    "Sudhaa", "Mritamsuga", "Kaali", "Kaalikaa", "Kalushaankuraa", "Trailokya Mohanakari",
    "Mahaamaayaa", "Suseetalaa", "Sukhadaa", "Suprabhaa", "Sobhaa", "Sobhana", "Sivadaa",
    "Sivaa", "Balaa", "Jwaalaa", "Gadaa", "Gaadaa", "Sootana (Nootana)", "Sumanoharaa",
    "Somavalli", "Somalataa", "Mangala", "Mudrikaa", "Sudhaa", "Melaa", "Apavargaa",
    "Pasyathaa", "Navaneetaa", "Nisaachari", "Nivriti", "Nirgatha", "Saaraa", "Saamagaa",
    "Saamadaa", "Samaa", "Viswambharaa", "Kumaari", "Kokilaa", "Kunjarakriti", "Indra",
    "Swaahaa", "Swadhaa", "Vahni", "Peetha", "Yakshi", "Achalaprabhaa", "Saarini", "Madhuraa",
    "Maitri", "Harini", "Haarini", "Marutaa", "Dhananjaya", "Dhanakari", "Dhanadaa",
    "Kachchapaa", "Ambujaa", "Isaani", "Soolini", "Roudri", "Sivaasivakari", "Kalaa", "Kunda",
    "Mukunda", "Bharata", "Kadali", "Smaraa", "Basita", "Kodala", "Kokilamsa", "Kaamini",
    "Kalasodbhava", "Viraprasoo", "Sangaraa", "Satayajnaa", "Sataavari", "Sragvi", "Paatalini",
    "Naagapankaja", "Parameswari",
];

fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a
}

/// Chandra Kala Nadi 150 个非等分起点（由十六分盘全部分界按精确有理数去重并排序得到）。
fn nadi_starts() -> &'static [f64] {
    static STARTS: OnceLock<Vec<f64>> = OnceLock::new();
    STARTS.get_or_init(|| {
        const SHODASAVARGA: [u64; 16] = [1, 2, 3, 4, 7, 9, 10, 12, 16, 20, 24, 27, 30, 40, 45, 60];
        let mut fracs: Vec<(u64, u64)> = Vec::new();
        for factor in SHODASAVARGA {
            for i in 0..factor {
                let num = 30 * i;
                let g = gcd(num, factor);
                fracs.push((num / g, factor / g));
            }
        }
        fracs.sort_by(|&(n1, d1), &(n2, d2)| (n1 * d2).cmp(&(n2 * d1)));
        fracs.dedup();
        assert_eq!(fracs.len(), 150);
        fracs.into_iter().map(|(n, d)| (n as f64) / (d as f64)).collect()
    })
}

/// 计算 D150 专表的 Division、Index 和名称（独立于通用等分盘的星座）。
pub fn nadyamsa(
    longitudes: &BTreeMap<String, f64>,
    recommended: bool,
) -> BTreeMap<String, NadyamsaEntry> {
    let starts = nadi_starts();
    let mut divisions: BTreeMap<String, usize> = longitudes
        .iter()
        .map(|(k, &v)| {
            let deg = v.rem_euclid(30.0);
            // bisect_right: 首个严格大于 deg 的位置
            let part = starts.partition_point(|&s| s <= deg);
            let div = if recommended && part == 150 { 1 } else { part };
            (k.clone(), div)
        })
        .collect();

    if !recommended {
        if let (Some(&lagna_div), Some(&hora_div)) =
            (divisions.get("Lagna"), divisions.get("Hora Lagna"))
        {
            for offset in 0..12 {
                let key = if offset == 0 {
                    "Varnada Lagna".to_string()
                } else {
                    format!("V{}", offset + 1)
                };
                if divisions.contains_key(&key) {
                    let sign = varnada_sign(lagna_div - 1, hora_div - 1, offset);
                    divisions.insert(key, 1 + sign);
                }
            }
        }
    }

    let mut result = BTreeMap::new();
    for (key, division) in divisions {
        let lon = longitudes.get(&key).copied().unwrap_or(0.0).rem_euclid(360.0);
        let modality = ((lon / 30.0).floor() as usize) % 3;
        let index = match modality {
            0 => division,
            1 => 151 - division,
            _ => (division + 74) % 150 + 1,
        };
        result.insert(
            key,
            NadyamsaEntry {
                division,
                index,
                name: NADI_NAMES[index - 1].to_string(),
            },
        );
    }
    result
}

/// 根据 INI 配置返回指定分盘因子的计算方法编号。
pub fn method_for_factor(factor: usize, cfg: &ConfigResult) -> Result<usize> {
    let pref: Option<(&str, &[(i64, usize)])> = match factor {
        2 => Some(("HoraPreference", &[(6, 1)])),
        3 => Some(("D3Preference", &[(4, 5), (0, 1)])),
        4 => Some(("D4Preference", &[(0, 1)])),
        5 => Some(("D5Preference", &[(0, 1)])),
        7 => Some(("D7Preference", &[(1, 2), (0, 1)])),
        8 => Some(("D8Preference", &[(0, 1)])),
        9 => Some(("D9Preference", &[(0, 1)])),
        10 => Some(("D10Preference", &[(4, 3), (0, 1)])),
        11 => Some(("D11Preference", &[(0, 1)])),
        12 => Some(("D12Preference", &[(0, 1)])),
        16 => Some(("D16Preference", &[(1, 2), (0, 1)])),
        20 => Some(("D20Preference", &[(0, 1)])),
        24 => Some(("D24Preference", &[(0, 2), (1, 1)])),
        27 => Some(("D27Preference", &[(0, 1)])),
        30 => Some(("D30Preference", &[(0, 1)])),
        60 => Some(("D60Preference", &[(2, 3), (0, 1)])),
        108 => Some(("D108Preference", &[(1, 1)])),
        _ => None,
    };

    let Some((key, methods)) = pref else {
        return Ok(1);
    };
    let Some(val) = cfg.numeric.get(key) else {
        return Err(CoreError::Validation(format!("配置缺少分盘偏好 {key}")));
    };
    let Some(raw) = val.as_i64() else {
        return Err(CoreError::Validation(format!(
            "暂不支持 {key}={} 的 JHora 分盘变体",
            val.display_raw()
        )));
    };
    for &(pref_val, method) in methods {
        if raw == pref_val {
            return Ok(method);
        }
    }
    Err(CoreError::Validation(format!(
        "暂不支持 {key}={raw} 的 JHora 分盘变体"
    )))
}

/// 计算全部 23 套已配置分盘，保留分盘内黄经、星座缩写和所用方法编号。
pub fn compute_vargas(
    planet_longitudes: &BTreeMap<String, f64>,
    cfg: &ConfigResult,
    traditional: bool,
) -> Result<BTreeMap<String, BTreeMap<String, VargaEntry>>> {
    let mut bodies: Vec<String> = Vec::with_capacity(planet_longitudes.len());
    let mut positions: Vec<BodyPosition> = Vec::with_capacity(planet_longitudes.len());

    for (idx, (body, &raw_lon)) in planet_longitudes.iter().enumerate() {
        if !raw_lon.is_finite() {
            return Err(CoreError::Validation(format!("{body} 经度不是有限值")));
        }
        let lon = raw_lon.rem_euclid(360.0);
        bodies.push(body.clone());
        positions.push(BodyPosition::from_longitude(BodyId::Planet(idx), lon));
    }

    let mut result: BTreeMap<String, BTreeMap<String, VargaEntry>> = bodies
        .iter()
        .map(|b| (b.clone(), BTreeMap::new()))
        .collect();

    for factor in VARGA_FACTORS {
        let method = if traditional {
            1
        } else {
            method_for_factor(factor, cfg)?
        };
        let divided = charts::divisional_positions_from_rasi(&positions, factor, method)
            .map_err(|e| CoreError::Calculation(format!("D{factor} 分盘计算失败: {e}")))?;
        let d_key = format!("D{factor}");
        for (body, pos) in bodies.iter().zip(divided) {
            let sign_idx = pos.sign % 12;
            result.get_mut(body).unwrap().insert(
                d_key.clone(),
                VargaEntry {
                    longitude: (sign_idx as f64) * 30.0 + pos.degree,
                    rasi: SIGN_ABBR[sign_idx].to_string(),
                    method,
                },
            );
        }
    }

    Ok(result)
}

/// 复用当前 INI 的分盘落座，计算四套 Vimsopaka 评分（shadvarga / sapthavarga / dhasavarga / shodhasavarga）。
pub fn compute_vimsopaka(
    longitudes: &BTreeMap<String, f64>,
    vargas: &BTreeMap<String, BTreeMap<String, VargaEntry>>,
    from_rasi: bool,
) -> BTreeMap<String, BTreeMap<usize, VimsopakaScore>> {
    let mut signs_by_factor: BTreeMap<usize, [usize; 9]> = BTreeMap::new();
    let mut d1_signs = [0usize; 9];
    for (p, &name) in PLANETS.iter().enumerate() {
        let lon = longitudes.get(name).copied().unwrap_or(0.0).rem_euclid(360.0);
        d1_signs[p] = ((lon / 30.0).floor() as usize) % 12;
    }
    signs_by_factor.insert(1, d1_signs);

    let all_factors: [usize; 15] = [2, 3, 4, 7, 9, 10, 12, 16, 20, 24, 27, 30, 40, 45, 60];
    for factor in all_factors {
        let key = format!("D{factor}");
        let mut s = [0usize; 9];
        for (p, &name) in PLANETS.iter().enumerate() {
            let lon = vargas
                .get(name)
                .and_then(|m| m.get(&key))
                .map(|e| e.longitude)
                .unwrap_or(0.0);
            s[p] = ((lon.rem_euclid(360.0) / 30.0).floor() as usize) % 12;
        }
        signs_by_factor.insert(factor, s);
    }

    let schemes: [(&str, &[(usize, f64)]); 4] = [
        ("shadvarga", &SHADVARGA_AMSA_VIMSOPAKA),
        ("sapthavarga", &SAPTHAVARGA_AMSA_VIMSOPAKA),
        ("dhasavarga", &DHASAVARGA_AMSA_VIMSOPAKA),
        ("shodhasavarga", &SHODHASA_VARGA_AMSA_VIMSOPAKA),
    ];

    let mut result = BTreeMap::new();
    for (scheme_name, weights) in schemes {
        let mut scores = BTreeMap::new();
        for planet in 0..9 {
            let mut favorable: Vec<String> = Vec::new();
            let mut total = 0.0_f64;
            for &(factor, weight) in weights {
                let sign = signs_by_factor[&factor][planet];
                if sign == MOOLA_TRIKONA_OF_PLANETS[planet]
                    || is_home(planet, sign)
                    || dignity(planet, sign) == 1
                {
                    favorable.push(format!("D{factor}"));
                }
                let owner = HOUSE_OWNERS[sign];
                let points = if owner == planet {
                    20.0
                } else {
                    let chart_signs = if from_rasi {
                        &signs_by_factor[&1]
                    } else {
                        &signs_by_factor[&factor]
                    };
                    let (_, compound) = relationships(planet, owner, chart_signs);
                    VIMSOPAKA_BALA_SCORES[compound.clamp(0, 4) as usize] as f64
                };
                total += weight * points;
            }
            scores.insert(
                planet,
                VimsopakaScore(favorable.len(), favorable.join("/"), total / 20.0),
            );
        }
        result.insert(scheme_name.to_string(), scores);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonuniform_nadyamsa_edges_and_recommended_wrap() {
        let mut map = BTreeMap::new();
        map.insert("first".into(), 0.21);
        map.insert("second".into(), 0.5);
        map.insert("before".into(), 75.0 - 1e-7);
        map.insert("after".into(), 75.0);
        map.insert("last".into(), 360.0 - 1e-7);
        map.insert("wrap".into(), 360.0);

        let res = nadyamsa(&map, false);
        assert_eq!(res["first"], NadyamsaEntry { division: 1, index: 1, name: "Vasudha".into() });
        assert_eq!(res["second"], NadyamsaEntry { division: 2, index: 2, name: "Vaishnavi".into() });
        assert_eq!(res["before"], NadyamsaEntry { division: 75, index: 150, name: "Parameswari".into() });
        assert_eq!(res["after"], NadyamsaEntry { division: 76, index: 1, name: "Vasudha".into() });
        assert_eq!(res["last"], NadyamsaEntry { division: 150, index: 75, name: "Trailokya Mohanakari".into() });
        assert_eq!(res["wrap"], res["first"]);

        let mut edges = BTreeMap::new();
        edges.insert("a_before".into(), 29.5 - 1e-7);
        edges.insert("b_edge".into(), 29.5);
        edges.insert("c_after".into(), 30.0 - 1e-7);
        edges.insert("d_next".into(), 30.0);
        let trad = nadyamsa(&edges, false);
        let rec = nadyamsa(&edges, true);
        assert_eq!(
            [trad["a_before"].division, trad["b_edge"].division, trad["c_after"].division, trad["d_next"].division],
            [149, 150, 150, 1]
        );
        assert_eq!(
            [rec["a_before"].division, rec["b_edge"].division, rec["c_after"].division, rec["d_next"].division],
            [149, 1, 1, 1]
        );
    }
}
