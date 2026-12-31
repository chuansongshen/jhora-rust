//! 本命盘扩展分析模块：
//! 1. 行星实际落宫（等宫边界 / 通用宫界 Bhava Chalit）
//! 2. 行星顺逆行与速度状态
//! 3. Graha Drishti（完整整宫照射关系与连续 Parasara 照射强度矩阵）
//! 4. 燃烧判定（Surya Siddhanta 分行星顺/逆行阈值 + 可选 JHora 8 特殊规则对照）
//! 5. 行星战争（Graha Yuddha：1° 触发、主判据胜负及 Shadbala 六力破平）
//! 6. 尊贵度分类（D1 九档、分盘六档）
//! 7. Vargottama（D1 与 D9 同座自动识别）
//! 8. Karakamsha（AK 在 D9 的自动定位及其相对 D1/D9 的落宫视图）

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vedic_primitives::constants::{
    HOUSE_OWNERS, JUPITER_ID, KETU_ID, MARS_ID, MERCURY_ID, MOON_ID,
    PLANET_DEEP_DEBILITATION_LONGITUDES, PLANET_DEEP_EXALTATION_LONGITUDES, RAHU_ID, SATURN_ID,
    SUN_ID, VENUS_ID,
};

use crate::bala::{jhora_parasara_aspect_virupas, ShadbalaPlanetEntry};
use crate::planet_states::{dignity as basic_dignity, is_home, relationships, PLANETS};
use crate::varga::{VargaEntry, SIGN_ABBR};

// ============================================================================
// 1. 行星实际落宫（Bhava Houses / Equal House Boundaries）
// ============================================================================

/// 单个宫位的边界信息。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HouseBoundary {
    pub house: usize,
    pub start: f64,
    pub cusp: f64,
    pub end: f64,
    pub rasi: String,
}

/// 单颗天体的实际落宫（Bhava）与整宫（Rasi）对照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BhavaPlacement {
    pub house: usize,
    pub rasi_house: usize,
    pub shifted: bool,
    pub offset_from_cusp: f64,
}

/// 12 宫边界与各星实际落宫汇总。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BhavaHousesResult {
    pub cusps_in_middle: bool,
    pub boundaries: Vec<HouseBoundary>,
    pub planet_houses: BTreeMap<String, BhavaPlacement>,
    pub house_occupants: BTreeMap<usize, Vec<String>>,
}

/// 计算两个黄经的有符号最短角距 `(lon - ref_lon) ∈ [-180, 180)`。
#[inline]
pub fn signed_angle_diff(lon: f64, ref_lon: f64) -> f64 {
    ((lon - ref_lon + 180.0).rem_euclid(360.0)) - 180.0
}

/// 计算两个黄经的无符号最短角距 `∈ [0, 180]`。
#[inline]
pub fn angular_separation(lon_a: f64, lon_b: f64) -> f64 {
    signed_angle_diff(lon_a, lon_b).abs()
}

/// 按等宫边界计算 12 宫区间与各星实际落宫（支持宫头居中 `±15°` 或宫头居首 `+30°`）。
pub fn compute_bhava_houses(
    lagna_lon: f64,
    planet_longitudes: &BTreeMap<String, f64>,
    cusps_in_middle: bool,
) -> BhavaHousesResult {
    let asc = lagna_lon.rem_euclid(360.0);
    let asc_sign = ((asc / 30.0).floor() as usize) % 12;

    let mut boundaries = Vec::with_capacity(12);
    for h in 0..12 {
        let cusp = (asc + (h as f64) * 30.0).rem_euclid(360.0);
        let (start, end) = if cusps_in_middle {
            ((cusp - 15.0).rem_euclid(360.0), (cusp + 15.0).rem_euclid(360.0))
        } else {
            (cusp, (cusp + 30.0).rem_euclid(360.0))
        };
        let rasi = SIGN_ABBR[((cusp / 30.0).floor() as usize) % 12].to_string();
        boundaries.push(HouseBoundary {
            house: h + 1,
            start,
            cusp,
            end,
            rasi,
        });
    }

    let mut planet_houses = BTreeMap::new();
    let mut house_occupants: BTreeMap<usize, Vec<String>> =
        (1..=12).map(|h| (h, Vec::new())).collect();

    let mut ordered_bodies: Vec<&str> = Vec::with_capacity(10);
    ordered_bodies.push("Lagna");
    ordered_bodies.extend_from_slice(&PLANETS);

    for body in ordered_bodies {
        let Some(&raw_lon) = planet_longitudes.get(body) else {
            continue;
        };
        let lon = raw_lon.rem_euclid(360.0);
        let rel = (lon - asc).rem_euclid(360.0);
        let house_idx = if cusps_in_middle {
            (((rel + 15.0).rem_euclid(360.0)) / 30.0).floor() as usize % 12
        } else {
            (rel / 30.0).floor() as usize % 12
        };
        let house = house_idx + 1;
        let sign = ((lon / 30.0).floor() as usize) % 12;
        let rasi_house = ((sign + 12 - asc_sign) % 12) + 1;
        let cusp = boundaries[house_idx].cusp;
        let offset_from_cusp = signed_angle_diff(lon, cusp);

        planet_houses.insert(
            body.to_string(),
            BhavaPlacement {
                house,
                rasi_house,
                shifted: house != rasi_house,
                offset_from_cusp,
            },
        );
        if body != "Lagna" {
            house_occupants.get_mut(&house).unwrap().push(body.to_string());
        }
    }

    BhavaHousesResult {
        cusps_in_middle,
        boundaries,
        planet_houses,
        house_occupants,
    }
}

// ============================================================================
// 2. 行星顺逆行与速度状态（Planet Motion / Retrograde）
// ============================================================================

/// 九曜的平均日行量（度/天，用于判定停滞 Stationary 阈值）。
const MEAN_DAILY_SPEED: [f64; 9] = [
    0.9856, 13.1764, 0.5240, 1.3833, 0.0831, 1.2000, 0.0334, 0.05295, 0.05295,
];

/// 单颗行星的运动状态（速度、黄纬、顺逆行、停滞与 JHora `(R)` 标识）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanetMotion {
    pub speed_deg_per_day: f64,
    pub latitude_deg: f64,
    pub is_retrograde: bool,
    pub is_stationary: bool,
    pub motion: String,
    /// 与 JHora 8 排盘展示一致的 `(R)` 标记：仅五大行星（火/水/木/金/土）速度为负时为 true。
    pub jhora_retrograde_mark: bool,
}

/// 根据星历 6 维状态 `[lon, lat, dist, v_lon, v_lat, v_dist]` 构建九曜顺逆行状态表。
pub fn compute_planet_motions(states: &BTreeMap<String, [f64; 6]>) -> BTreeMap<String, PlanetMotion> {
    let mut out = BTreeMap::new();
    for (idx, &name) in PLANETS.iter().enumerate() {
        let Some(st) = states.get(name) else {
            continue;
        };
        let speed = st[3];
        let latitude_deg = st[1];
        let is_luminary = idx == SUN_ID || idx == MOON_ID;
        let is_five_planet = (MARS_ID..=SATURN_ID).contains(&idx);
        let is_retrograde = !is_luminary && speed < 0.0;
        let is_stationary = is_five_planet && speed.abs() < MEAN_DAILY_SPEED[idx] * 0.01;
        let motion = if is_retrograde {
            "retrograde"
        } else {
            "direct"
        };
        out.insert(
            name.to_string(),
            PlanetMotion {
                speed_deg_per_day: speed,
                latitude_deg,
                is_retrograde,
                is_stationary,
                motion: motion.to_string(),
                jhora_retrograde_mark: is_five_planet && speed < 0.0,
            },
        );
    }
    out
}

// ============================================================================
// 3. Graha Drishti（完整行星照射关系）
// ============================================================================

/// 单条整宫照射目标（某行星照射某星座/宫位）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AspectTargetSign {
    pub house_from_planet: usize,
    pub target_sign: String,
    pub target_house: usize,
    pub aspect_type: String,
    pub strength_ratio: f64,
}

/// 行星对行星的整宫照射明细。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanetToPlanetAspect {
    pub from: String,
    pub to: String,
    pub house_from_planet: usize,
    pub aspect_type: String,
    pub angle_deg: f64,
    /// Parasara 连续照射强度（0..=60 virupa，罗计不计入 Shadbala）。
    pub parasara_virupas: f64,
    pub parasara_percent: f64,
}

/// 某颗行星的完整照射汇总。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanetDrishtiSummary {
    pub sign: String,
    pub house: usize,
    pub aspected_signs: Vec<AspectTargetSign>,
    pub aspected_planets: Vec<PlanetToPlanetAspect>,
}

/// 全盘 Graha Drishti 汇总（整宫照射 + 反向索引 + 九曜连续 Parasara 强度矩阵）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GrahaDrishtiResult {
    pub by_planet: BTreeMap<String, PlanetDrishtiSummary>,
    pub planet_aspected_by: BTreeMap<String, Vec<PlanetToPlanetAspect>>,
    pub house_aspected_by: BTreeMap<usize, Vec<String>>,
    /// 九曜对上升点和其他八曜的连续 Parasara 照射强度（virupa，0..=60）。
    pub parasara_virupa_matrix: BTreeMap<String, BTreeMap<String, f64>>,
}

/// 返回某颗行星的满照（Full Graha Drishti）宫位偏移与类型标签（1-based 宫距）。
pub fn full_graha_aspect_offsets(planet_id: usize) -> Vec<(usize, &'static str)> {
    match planet_id {
        MARS_ID => vec![
            (4, "special_mars_4th"),
            (7, "full_7th"),
            (8, "special_mars_8th"),
        ],
        JUPITER_ID => vec![
            (5, "special_jupiter_5th"),
            (7, "full_7th"),
            (9, "special_jupiter_9th"),
        ],
        SATURN_ID => vec![
            (3, "special_saturn_3rd"),
            (7, "full_7th"),
            (10, "special_saturn_10th"),
        ],
        RAHU_ID | KETU_ID => vec![
            (5, "special_node_5th"),
            (7, "full_7th"),
            (9, "special_node_9th"),
        ],
        _ => vec![(7, "full_7th")],
    }
}

/// 生成完整 Graha Drishti 照射关系与连续 Parasara 强度矩阵。
pub fn compute_graha_drishti(planet_longitudes: &BTreeMap<String, f64>) -> GrahaDrishtiResult {
    let lagna_lon = planet_longitudes.get("Lagna").copied().unwrap_or(0.0).rem_euclid(360.0);
    let asc_sign = ((lagna_lon / 30.0).floor() as usize) % 12;

    let mut lons = [0.0_f64; 9];
    let mut signs = [0usize; 9];
    for (idx, &name) in PLANETS.iter().enumerate() {
        let lon = planet_longitudes.get(name).copied().unwrap_or(0.0).rem_euclid(360.0);
        lons[idx] = lon;
        signs[idx] = ((lon / 30.0).floor() as usize) % 12;
    }

    let mut by_planet = BTreeMap::new();
    let mut planet_aspected_by: BTreeMap<String, Vec<PlanetToPlanetAspect>> = PLANETS
        .iter()
        .map(|&name| (name.to_string(), Vec::new()))
        .collect();
    let mut house_aspected_by: BTreeMap<usize, Vec<String>> =
        (1..=12).map(|h| (h, Vec::new())).collect();

    for (p_idx, &p_name) in PLANETS.iter().enumerate() {
        let src_sign = signs[p_idx];
        let src_house = ((src_sign + 12 - asc_sign) % 12) + 1;
        let offsets = full_graha_aspect_offsets(p_idx);

        let mut aspected_signs = Vec::with_capacity(offsets.len());
        let mut aspected_planets = Vec::new();

        for (house_offset, aspect_type) in offsets {
            let target_sign_idx = (src_sign + house_offset - 1) % 12;
            let target_house = ((target_sign_idx + 12 - asc_sign) % 12) + 1;
            aspected_signs.push(AspectTargetSign {
                house_from_planet: house_offset,
                target_sign: SIGN_ABBR[target_sign_idx].to_string(),
                target_house,
                aspect_type: aspect_type.to_string(),
                strength_ratio: 1.0,
            });
            house_aspected_by
                .get_mut(&target_house)
                .unwrap()
                .push(p_name.to_string());

            for (t_idx, &t_name) in PLANETS.iter().enumerate() {
                if t_idx == p_idx || signs[t_idx] != target_sign_idx {
                    continue;
                }
                let angle_deg = (lons[t_idx] - lons[p_idx]).rem_euclid(360.0);
                let virupas = jhora_parasara_aspect_virupas(angle_deg, p_idx);
                let entry = PlanetToPlanetAspect {
                    from: p_name.to_string(),
                    to: t_name.to_string(),
                    house_from_planet: house_offset,
                    aspect_type: aspect_type.to_string(),
                    angle_deg,
                    parasara_virupas: virupas,
                    parasara_percent: virupas * 100.0 / 60.0,
                };
                aspected_planets.push(entry.clone());
                planet_aspected_by.get_mut(t_name).unwrap().push(entry);
            }
        }

        by_planet.insert(
            p_name.to_string(),
            PlanetDrishtiSummary {
                sign: SIGN_ABBR[src_sign].to_string(),
                house: src_house,
                aspected_signs,
                aspected_planets,
            },
        );
    }

    // 原版 D1 照射表也列出罗计的连续强度，独立于整宫照射和六力。
    let mut parasara_virupa_matrix = BTreeMap::new();
    let targets: Vec<(&str, f64)> = std::iter::once(("Lagna", lagna_lon))
        .chain(PLANETS.iter().enumerate().map(|(i, &n)| (n, lons[i])))
        .collect();
    for (p_idx, &p_name) in PLANETS.iter().enumerate() {
        let mut row = BTreeMap::new();
        for &(t_name, t_lon) in &targets {
            if t_name == p_name {
                continue;
            }
            let ang = (t_lon - lons[p_idx]).rem_euclid(360.0);
            row.insert(
                t_name.to_string(),
                jhora_parasara_aspect_virupas(ang, p_idx),
            );
        }
        parasara_virupa_matrix.insert(p_name.to_string(), row);
    }

    GrahaDrishtiResult {
        by_planet,
        planet_aspected_by,
        house_aspected_by,
        parasara_virupa_matrix,
    }
}

// ============================================================================
// 4. 燃烧判定（Combustion / Asta）
// ============================================================================

/// 分行星燃烧阈值配置（默认采用经典 Surya Siddhanta 标准阈值）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CombustionConfig {
    pub moon: f64,
    pub mars: f64,
    pub mercury_direct: f64,
    pub mercury_retrograde: f64,
    pub jupiter: f64,
    pub venus_direct: f64,
    pub venus_retrograde: f64,
    pub saturn: f64,
    pub deep_combust_orb: f64,
    /// 原版 `CombustionSpecialRuleVenusMercury` 开关，启用时逆行水星与顺行金星豁免。
    pub jhora_special_rule_venus_mercury: bool,
}

impl Default for CombustionConfig {
    fn default() -> Self {
        Self {
            moon: 12.0,
            mars: 17.0,
            mercury_direct: 14.0,
            mercury_retrograde: 12.0,
            jupiter: 11.0,
            venus_direct: 10.0,
            venus_retrograde: 8.0,
            saturn: 15.0,
            deep_combust_orb: 3.0,
            jhora_special_rule_venus_mercury: true,
        }
    }
}

/// 单颗行星的燃烧判定结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombustionEntry {
    pub applicable: bool,
    pub angular_distance_deg: f64,
    pub threshold_deg: Option<f64>,
    pub is_retrograde: bool,
    pub is_combust: bool,
    pub is_deep_combust: bool,
    pub severity: String,
    /// 燃烧强度（0.0 = 未燃烧，1.0 = 与太阳精确合相）。
    pub intensity: f64,
    /// JHora 8 的 Combust 表只列火、水、木、金、土，其余天体为 false。
    pub is_combust_jhora: bool,
}

/// 计算九曜燃烧状态。
pub fn compute_combustion(
    planet_longitudes: &BTreeMap<String, f64>,
    motions: &BTreeMap<String, PlanetMotion>,
    cfg: &CombustionConfig,
) -> BTreeMap<String, CombustionEntry> {
    let sun_lon = planet_longitudes.get("Sun").copied().unwrap_or(0.0).rem_euclid(360.0);
    let mut out = BTreeMap::new();

    for (idx, &name) in PLANETS.iter().enumerate() {
        let lon = planet_longitudes.get(name).copied().unwrap_or(0.0).rem_euclid(360.0);
        let dist = if idx == SUN_ID {
            0.0
        } else {
            angular_separation(lon, sun_lon)
        };
        let is_retro = motions.get(name).map(|m| m.is_retrograde).unwrap_or(false);

        let threshold = match idx {
            MOON_ID => Some(cfg.moon),
            MARS_ID => Some(cfg.mars),
            MERCURY_ID => Some(if is_retro {
                cfg.mercury_retrograde
            } else {
                cfg.mercury_direct
            }),
            JUPITER_ID => Some(cfg.jupiter),
            VENUS_ID => Some(if is_retro {
                cfg.venus_retrograde
            } else {
                cfg.venus_direct
            }),
            SATURN_ID => Some(cfg.saturn),
            _ => None, // Sun / Rahu / Ketu 不参与燃烧
        };

        let (applicable, is_combust, is_deep_combust, severity, intensity, is_combust_jhora) =
            if let Some(th) = threshold {
                let combust = dist <= th;
                let deep = combust && dist <= cfg.deep_combust_orb;
                let sev = if deep {
                    "deep_combust"
                } else if combust {
                    "combust"
                } else {
                    "none"
                };
                let inten = if combust && th > 0.0 {
                    (1.0 - dist / th).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let exempt_jhora = cfg.jhora_special_rule_venus_mercury
                    && ((idx == MERCURY_ID && is_retro) || (idx == VENUS_ID && !is_retro));
                // 原版五星表使用统一的日距界线，经典分星阈值仅用于 is_combust 等字段。
                let jhora = (MARS_ID..=SATURN_ID).contains(&idx) && dist < 6.0 && !exempt_jhora;
                (true, combust, deep, sev, inten, jhora)
            } else {
                (false, false, false, "not_applicable", 0.0, false)
            };

        out.insert(
            name.to_string(),
            CombustionEntry {
                applicable,
                angular_distance_deg: dist,
                threshold_deg: threshold,
                is_retrograde: is_retro,
                is_combust,
                is_deep_combust,
                severity: severity.to_string(),
                intensity,
                is_combust_jhora,
            },
        );
    }
    out
}

// ============================================================================
// 5. 行星战争（Graha Yuddha：胜负判定及六力破平）
// ============================================================================

/// 行星战争胜负主判据（平局时统一以 Shadbala 六力总分破平）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlanetaryWarRule {
    /// JHora 8 对照盘中，沿黄经增加方向领先者胜。
    HigherLongitude,
    /// BPHS 常见软件口径：黄经度数较小者胜；黄经差在容差内平局时以六力破平。
    LowerLongitude,
    /// Surya Siddhanta 天文口径：黄纬更偏北者胜；黄纬差在容差内平局时以六力破平。
    NorthernLatitude,
}

/// 行星战争配置参数。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlanetaryWarConfig {
    /// 触发容许度（默认 `1.0°`）。
    pub orb_deg: f64,
    /// 主判据平局容差（默认 `1e-4° ≈ 0.36″`），进入该容差时触发 Shadbala 六力破平。
    pub tie_tolerance_deg: f64,
    pub primary_rule: PlanetaryWarRule,
}

impl Default for PlanetaryWarConfig {
    fn default() -> Self {
        Self {
            orb_deg: 1.0,
            tie_tolerance_deg: 1e-4,
            primary_rule: PlanetaryWarRule::HigherLongitude,
        }
    }
}

/// 单场行星战争结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanetaryWarPair {
    pub planet_a: String,
    pub planet_b: String,
    pub separation_deg: f64,
    pub lon_a: f64,
    pub lon_b: f64,
    pub lat_a: f64,
    pub lat_b: f64,
    pub shadbala_rupas_a: f64,
    pub shadbala_rupas_b: f64,
    pub winner: String,
    pub loser: String,
    /// `"longitude"` / `"latitude"` / `"shadbala_tiebreak"` / `"fallback_order"`
    pub decided_by: String,
    /// 按配置的黄经方向比较，未破平。使用黄纬规则时按默认的黄经增加方向。
    pub winner_by_longitude: String,
    pub winner_by_latitude: String,
}

/// 检测五星（火/水/木/金/土）行星战争，判定胜负并在主判据平局时以 Shadbala 六力破平。
pub fn compute_planetary_war(
    planet_longitudes: &BTreeMap<String, f64>,
    motions: &BTreeMap<String, PlanetMotion>,
    shadbala: &BTreeMap<usize, ShadbalaPlanetEntry>,
    cfg: &PlanetaryWarConfig,
) -> Vec<PlanetaryWarPair> {
    planetary_war_tables(planet_longitudes, motions, shadbala, cfg).0
}

/// JHora 的逐星表分别记录是否有过胜、负，同一颗星可以两者兼有。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetaryWarStatus {
    pub wins: bool,
    pub loses: bool,
}

pub(crate) fn planetary_war_tables(
    planet_longitudes: &BTreeMap<String, f64>,
    motions: &BTreeMap<String, PlanetMotion>,
    shadbala: &BTreeMap<usize, ShadbalaPlanetEntry>,
    cfg: &PlanetaryWarConfig,
) -> (
    Vec<PlanetaryWarPair>,
    BTreeMap<&'static str, PlanetaryWarStatus>,
) {
    let mut wars = Vec::new();
    let mut status = [PlanetaryWarStatus::default(); PLANETS.len()];
    for (p1, &name_a) in PLANETS.iter().enumerate() {
        for (p2, &name_b) in PLANETS.iter().enumerate().skip(p1 + 1) {
            let Some(&raw_a) = planet_longitudes.get(name_a) else {
                continue;
            };
            let Some(&raw_b) = planet_longitudes.get(name_b) else {
                continue;
            };
            let lon_a = raw_a.rem_euclid(360.0);
            let lon_b = raw_b.rem_euclid(360.0);
            let signed = signed_angle_diff(lon_a, lon_b);
            let sep = signed.abs();
            if sep > cfg.orb_deg {
                continue;
            }

            let lat_a = motions.get(name_a).map(|m| m.latitude_deg).unwrap_or(0.0);
            let lat_b = motions.get(name_b).map(|m| m.latitude_deg).unwrap_or(0.0);
            let sb_a = shadbala.get(&p1).map(|e| e.in_rupas).unwrap_or(0.0);
            let sb_b = shadbala.get(&p2).map(|e| e.in_rupas).unwrap_or(0.0);

            // 用最短有向角距处理跨白羊零度的交会。
            let lon_diff = match cfg.primary_rule {
                PlanetaryWarRule::LowerLongitude => -signed,
                _ => signed,
            };
            let (difference, criterion) = match cfg.primary_rule {
                PlanetaryWarRule::NorthernLatitude => (lat_a - lat_b, "latitude"),
                _ => (lon_diff, "longitude"),
            };
            let (a_wins, decided_by) = if difference.abs() > cfg.tie_tolerance_deg {
                (difference > 0.0, criterion)
            } else if (sb_a - sb_b).abs() > 1e-12 {
                (sb_a > sb_b, "shadbala_tiebreak")
            } else {
                (true, "fallback_order")
            };
            let (winner, loser) = if a_wins { (p1, p2) } else { (p2, p1) };
            status[winner].wins = true;
            status[loser].loses = true;

            // 原版 Wins/Loses 涵盖九曜，既有逐对明细只列火、水、木、金、土。
            if p1 < MARS_ID || p2 > SATURN_ID {
                continue;
            }
            wars.push(PlanetaryWarPair {
                planet_a: name_a.to_string(),
                planet_b: name_b.to_string(),
                separation_deg: sep,
                lon_a,
                lon_b,
                lat_a,
                lat_b,
                shadbala_rupas_a: sb_a,
                shadbala_rupas_b: sb_b,
                winner: PLANETS[winner].to_string(),
                loser: PLANETS[loser].to_string(),
                decided_by: decided_by.to_string(),
                winner_by_longitude: if lon_diff >= 0.0 { name_a } else { name_b }.to_string(),
                winner_by_latitude: if lat_a >= lat_b { name_a } else { name_b }.to_string(),
            });
        }
    }
    (wars, PLANETS.into_iter().zip(status).collect())
}

// ============================================================================
// 6. 尊贵度分类（D1 九档、分盘六档）
// ============================================================================

/// BPHS 经典 D1 本垣（Moola Trikona）宫内度数区间（`(sign_idx, start_deg, end_deg)`）。
const D1_MOOLATRIKONA_DEGREE_RANGES: [(usize, f64, f64); 7] = [
    (4, 0.0, 20.0),  // Sun: Leo 0°–20°
    (1, 3.0, 30.0),  // Moon: Taurus 3°–30°（0°–3° 为擢升）
    (0, 0.0, 12.0),  // Mars: Aries 0°–12°
    (5, 15.0, 20.0), // Mercury: Virgo 15°–20°（0°–15° 为擢升，20°–30° 为入庙）
    (8, 0.0, 10.0),  // Jupiter: Sagittarius 0°–10°
    (6, 0.0, 15.0),  // Venus: Libra 0°–15°
    (10, 0.0, 20.0), // Saturn: Aquarius 0°–20°
];

/// D1 九档尊贵度枚举（9=最高擢升 .. 1=最低落陷）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum D1DignityTier {
    Exalted,
    Moolatrikona,
    OwnSign,
    GreatFriend,
    Friend,
    Neutral,
    Enemy,
    GreatEnemy,
    Debilitated,
}

impl D1DignityTier {
    pub fn rank(self) -> u8 {
        match self {
            Self::Exalted => 9,
            Self::Moolatrikona => 8,
            Self::OwnSign => 7,
            Self::GreatFriend => 6,
            Self::Friend => 5,
            Self::Neutral => 4,
            Self::Enemy => 3,
            Self::GreatEnemy => 2,
            Self::Debilitated => 1,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Exalted => "擢升",
            Self::Moolatrikona => "本垣",
            Self::OwnSign => "入庙",
            Self::GreatFriend => "大友",
            Self::Friend => "友",
            Self::Neutral => "中立",
            Self::Enemy => "敌",
            Self::GreatEnemy => "大敌",
            Self::Debilitated => "落陷",
        }
    }
}

/// 分盘六档尊贵度枚举（6=最高擢升 .. 1=最低落陷）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VargaDignityTier {
    Exalted,
    OwnSign,
    Friend,
    Neutral,
    Enemy,
    Debilitated,
}

impl VargaDignityTier {
    pub fn rank(self) -> u8 {
        match self {
            Self::Exalted => 6,
            Self::OwnSign => 5,
            Self::Friend => 4,
            Self::Neutral => 3,
            Self::Enemy => 2,
            Self::Debilitated => 1,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Exalted => "擢升",
            Self::OwnSign => "入庙",
            Self::Friend => "友",
            Self::Neutral => "中立",
            Self::Enemy => "敌",
            Self::Debilitated => "落陷",
        }
    }
}

/// D1 单星九档尊贵度明细。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct D1DignityEntry {
    pub sign: String,
    pub degree_in_sign: f64,
    pub dispositor: String,
    pub tier: D1DignityTier,
    pub rank: u8,
    pub label_zh: String,
    pub is_deep_exaltation: bool,
    pub is_deep_debilitation: bool,
    pub natural_relation: i32,
    pub compound_relation: i32,
}

/// 分盘单星六档尊贵度明细。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VargaDignityEntry {
    pub sign: String,
    pub dispositor: String,
    pub tier: VargaDignityTier,
    pub rank: u8,
    pub label_zh: String,
    pub natural_relation: i32,
}

/// 全盘尊贵度汇总（D1 九档 + 全部已计算分盘六档）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DignityResult {
    pub d1: BTreeMap<String, D1DignityEntry>,
    pub vargas: BTreeMap<String, BTreeMap<String, VargaDignityEntry>>,
}

/// 分类单颗行星在 D1 中的九档尊贵度。
pub fn classify_d1_dignity(
    planet_id: usize,
    lon: f64,
    all_d1_signs: &[usize; 9],
) -> D1DignityEntry {
    let lon_norm = lon.rem_euclid(360.0);
    let sign = ((lon_norm / 30.0).floor() as usize) % 12;
    let deg = lon_norm.rem_euclid(30.0);
    let owner = HOUSE_OWNERS[sign];
    let (natural, compound) = relationships(planet_id, owner, all_d1_signs);
    let dig = basic_dignity(planet_id, sign);

    let is_deep_ex = planet_id < 7
        && angular_separation(lon_norm, PLANET_DEEP_EXALTATION_LONGITUDES[planet_id]) <= 1.0;
    let is_deep_deb = planet_id < 7
        && angular_separation(lon_norm, PLANET_DEEP_DEBILITATION_LONGITUDES[planet_id]) <= 1.0;

    let tier = if dig == -1 {
        D1DignityTier::Debilitated
    } else if planet_id == MOON_ID && sign == 1 {
        // BPHS: 月亮在金牛 0°–3° 为擢升，3°–30° 为本垣
        if deg <= 3.0 {
            D1DignityTier::Exalted
        } else {
            D1DignityTier::Moolatrikona
        }
    } else if planet_id == MERCURY_ID && sign == 5 {
        // BPHS: 水星在处女 0°–15° 为擢升，15°–20° 为本垣，20°–30° 为入庙
        if deg <= 15.0 {
            D1DignityTier::Exalted
        } else if deg <= 20.0 {
            D1DignityTier::Moolatrikona
        } else {
            D1DignityTier::OwnSign
        }
    } else if dig == 1 {
        D1DignityTier::Exalted
    } else if planet_id < 7
        && sign == D1_MOOLATRIKONA_DEGREE_RANGES[planet_id].0
        && deg >= D1_MOOLATRIKONA_DEGREE_RANGES[planet_id].1
        && deg <= D1_MOOLATRIKONA_DEGREE_RANGES[planet_id].2
    {
        D1DignityTier::Moolatrikona
    } else if is_home(planet_id, sign) {
        D1DignityTier::OwnSign
    } else {
        match compound {
            4 => D1DignityTier::GreatFriend,
            3 => D1DignityTier::Friend,
            2 => D1DignityTier::Neutral,
            1 => D1DignityTier::Enemy,
            _ => D1DignityTier::GreatEnemy,
        }
    };

    D1DignityEntry {
        sign: SIGN_ABBR[sign].to_string(),
        degree_in_sign: deg,
        dispositor: PLANETS[owner].to_string(),
        tier,
        rank: tier.rank(),
        label_zh: tier.label_zh().to_string(),
        is_deep_exaltation: is_deep_ex,
        is_deep_debilitation: is_deep_deb,
        natural_relation: natural,
        compound_relation: compound,
    }
}

/// 分类单颗行星在任意分盘（D2–D150）中的六档尊贵度。
pub fn classify_varga_dignity(
    planet_id: usize,
    sign: usize,
    varga_signs: &[usize; 9],
) -> VargaDignityEntry {
    let s = sign % 12;
    let owner = HOUSE_OWNERS[s];
    let (natural, _) = relationships(planet_id, owner, varga_signs);
    let dig = basic_dignity(planet_id, s);

    // 优先级：擢升（水星处女归擢升） > 入庙 > 落陷 > 自然友/中/敌
    let tier = if dig == 1 {
        VargaDignityTier::Exalted
    } else if is_home(planet_id, s) {
        VargaDignityTier::OwnSign
    } else if dig == -1 {
        VargaDignityTier::Debilitated
    } else if natural >= 3 {
        VargaDignityTier::Friend
    } else if natural == 2 {
        VargaDignityTier::Neutral
    } else {
        VargaDignityTier::Enemy
    };

    VargaDignityEntry {
        sign: SIGN_ABBR[s].to_string(),
        dispositor: PLANETS[owner].to_string(),
        tier,
        rank: tier.rank(),
        label_zh: tier.label_zh().to_string(),
        natural_relation: natural,
    }
}

/// 计算 D1 九档与全部分盘六档尊贵度。
pub fn compute_dignities(
    planet_longitudes: &BTreeMap<String, f64>,
    vargas: &BTreeMap<String, BTreeMap<String, VargaEntry>>,
) -> DignityResult {
    let mut d1_signs = [0usize; 9];
    for (p, &name) in PLANETS.iter().enumerate() {
        let lon = planet_longitudes.get(name).copied().unwrap_or(0.0).rem_euclid(360.0);
        d1_signs[p] = ((lon / 30.0).floor() as usize) % 12;
    }

    let mut d1 = BTreeMap::new();
    for (p, &name) in PLANETS.iter().enumerate() {
        let lon = planet_longitudes.get(name).copied().unwrap_or(0.0);
        d1.insert(name.to_string(), classify_d1_dignity(p, lon, &d1_signs));
    }

    let mut varga_keys: Vec<String> = vargas
        .get("Sun")
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    varga_keys.sort();

    let mut vargas_out = BTreeMap::new();
    for vkey in varga_keys {
        let mut signs = [0usize; 9];
        for (p, &name) in PLANETS.iter().enumerate() {
            let lon = vargas
                .get(name)
                .and_then(|m| m.get(&vkey))
                .map(|e| e.longitude)
                .unwrap_or(0.0);
            signs[p] = ((lon.rem_euclid(360.0) / 30.0).floor() as usize) % 12;
        }
        let mut table = BTreeMap::new();
        for (p, &name) in PLANETS.iter().enumerate() {
            table.insert(name.to_string(), classify_varga_dignity(p, signs[p], &signs));
        }
        vargas_out.insert(vkey, table);
    }

    DignityResult {
        d1,
        vargas: vargas_out,
    }
}

// ============================================================================
// 7. Vargottama（自动识别 D1 与 D9 同座）
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VargottamaEntry {
    pub d1_sign: String,
    pub d9_sign: String,
    pub is_vargottama: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VargottamaResult {
    pub bodies: BTreeMap<String, VargottamaEntry>,
    pub vargottama_list: Vec<String>,
}

/// 自动识别 Lagna 及九曜在 D1 与 D9 中的同座（Vargottama）状态。
pub fn compute_vargottama(
    planet_longitudes: &BTreeMap<String, f64>,
    vargas: &BTreeMap<String, BTreeMap<String, VargaEntry>>,
) -> VargottamaResult {
    let mut bodies = BTreeMap::new();
    let mut list = Vec::new();

    for &name in std::iter::once(&"Lagna").chain(PLANETS.iter()) {
        let Some(&lon) = planet_longitudes.get(name) else {
            continue;
        };
        let d1_sign = SIGN_ABBR[((lon.rem_euclid(360.0) / 30.0).floor() as usize) % 12].to_string();
        let d9_sign = vargas
            .get(name)
            .and_then(|m| m.get("D9"))
            .map(|e| e.rasi.clone())
            .unwrap_or_else(|| {
                let seg = (((lon.rem_euclid(360.0) * 3.0) / 10.0).floor() as usize) % 108;
                SIGN_ABBR[seg % 12].to_string()
            });
        let is_vargottama = d1_sign == d9_sign;
        if is_vargottama {
            list.push(name.to_string());
        }
        bodies.insert(
            name.to_string(),
            VargottamaEntry {
                d1_sign,
                d9_sign,
                is_vargottama,
            },
        );
    }

    VargottamaResult {
        bodies,
        vargottama_list: list,
    }
}

// ============================================================================
// 8. Karakamsha（自动定位与落宫）
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KarakamshaResult {
    pub atmakaraka: String,
    pub karakamsha_sign: String,
    pub karakamsha_sign_index: usize,
    /// Karakamsha 相对 D1 Lagna 落入的宫位（1..=12）。
    pub house_from_d1_lagna: usize,
    /// D1 盘中各天体相对 Karakamsha Lagna 的落宫（1..=12）。
    pub d1_planets_from_karakamsha: BTreeMap<String, usize>,
    /// D9 盘中各天体相对 Karakamsha（Swamsa）的落宫（1..=12）。
    pub d9_planets_from_karakamsha: BTreeMap<String, usize>,
    /// D1 中以 Karakamsha 为 1 宫的 12 宫星曜分布。
    pub d1_houses: BTreeMap<usize, Vec<String>>,
    /// D9（Swamsa）中以 Karakamsha 为 1 宫的 12 宫星曜分布。
    pub d9_houses: BTreeMap<usize, Vec<String>>,
}

/// 根据 Chara Karaka（AK）和 D9 分盘自动定位 Karakamsha，并给出 D1 与 D9 两种落宫视图。
pub fn compute_karakamsha(
    chara_karakas: &BTreeMap<String, String>,
    planet_longitudes: &BTreeMap<String, f64>,
    vargas: &BTreeMap<String, BTreeMap<String, VargaEntry>>,
) -> Option<KarakamshaResult> {
    let ak = chara_karakas.get("AK")?.clone();
    let ak_d9_sign_idx = vargas
        .get(&ak)
        .and_then(|m| m.get("D9"))
        .map(|e| ((e.longitude.rem_euclid(360.0) / 30.0).floor() as usize) % 12)
        .or_else(|| {
            planet_longitudes.get(&ak).map(|&lon| {
                let seg = (((lon.rem_euclid(360.0) * 3.0) / 10.0).floor() as usize) % 108;
                seg % 12
            })
        })?;

    let lagna_sign = ((planet_longitudes.get("Lagna").copied().unwrap_or(0.0).rem_euclid(360.0)
        / 30.0)
        .floor() as usize)
        % 12;
    let house_from_d1_lagna = ((ak_d9_sign_idx + 12 - lagna_sign) % 12) + 1;

    let mut d1_planets_from_karakamsha = BTreeMap::new();
    let mut d9_planets_from_karakamsha = BTreeMap::new();
    let mut d1_houses: BTreeMap<usize, Vec<String>> = (1..=12).map(|h| (h, Vec::new())).collect();
    let mut d9_houses: BTreeMap<usize, Vec<String>> = (1..=12).map(|h| (h, Vec::new())).collect();

    for &name in std::iter::once(&"Lagna").chain(PLANETS.iter()) {
        if let Some(&lon) = planet_longitudes.get(name) {
            let s1 = ((lon.rem_euclid(360.0) / 30.0).floor() as usize) % 12;
            let h1 = ((s1 + 12 - ak_d9_sign_idx) % 12) + 1;
            d1_planets_from_karakamsha.insert(name.to_string(), h1);
            d1_houses.get_mut(&h1).unwrap().push(name.to_string());
        }
        if let Some(entry) = vargas.get(name).and_then(|m| m.get("D9")) {
            let s9 = ((entry.longitude.rem_euclid(360.0) / 30.0).floor() as usize) % 12;
            let h9 = ((s9 + 12 - ak_d9_sign_idx) % 12) + 1;
            d9_planets_from_karakamsha.insert(name.to_string(), h9);
            d9_houses.get_mut(&h9).unwrap().push(name.to_string());
        }
    }

    Some(KarakamshaResult {
        atmakaraka: ak,
        karakamsha_sign: SIGN_ABBR[ak_d9_sign_idx].to_string(),
        karakamsha_sign_index: ak_d9_sign_idx,
        house_from_d1_lagna,
        d1_planets_from_karakamsha,
        d9_planets_from_karakamsha,
        d1_houses,
        d9_houses,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_longitudes() -> BTreeMap<String, f64> {
        let mut m = BTreeMap::new();
        m.insert("Lagna".into(), 25.0); // Aries 25°
        m.insert("Sun".into(), 125.0); // Leo 5° (Moolatrikona 0–20°)
        m.insert("Moon".into(), 32.0); // Taurus 2° (Exalted 0–3°)
        m.insert("Mars".into(), 110.0); // Cancer 20° (Debilitated)
        m.insert("Mercury".into(), 167.0); // Virgo 17° (Moolatrikona 15–20°)
        m.insert("Jupiter".into(), 110.0); // Exact tie with Mars for war test
        m.insert("Venus".into(), 132.0); // Leo 12° (7° from Sun -> combust if direct, not if retro <8°)
        m.insert("Saturn".into(), 305.0); // Aquarius 5° (Moolatrikona 0–20°)
        m.insert("Rahu".into(), 35.0); // Taurus 5° (Exalted)
        m.insert("Ketu".into(), 215.0); // Scorpio 5° (Exalted)
        m
    }

    #[test]
    fn equal_house_boundaries_handle_middle_and_start_modes() {
        let mut lons = BTreeMap::new();
        lons.insert("Lagna".into(), 25.0); // H1 middle: [10°, 40°), start: [25°, 55°)
        lons.insert("Sun".into(), 35.0); // Taurus 5° (Rasi house 2, middle Bhava house 1!)
        lons.insert("Moon".into(), 5.0); // Aries 5° (Rasi house 1, middle Bhava house 12!)

        let mid = compute_bhava_houses(25.0, &lons, true);
        assert_eq!(mid.planet_houses["Sun"].house, 1);
        assert_eq!(mid.planet_houses["Sun"].rasi_house, 2);
        assert!(mid.planet_houses["Sun"].shifted);
        assert_eq!(mid.planet_houses["Moon"].house, 12);
        assert_eq!(mid.planet_houses["Moon"].rasi_house, 1);
        assert!(mid.planet_houses["Moon"].shifted);

        let start = compute_bhava_houses(25.0, &lons, false);
        assert_eq!(start.planet_houses["Sun"].house, 1);
        assert_eq!(start.planet_houses["Moon"].house, 12);
    }

    #[test]
    fn combustion_uses_per_planet_direct_and_retrograde_orbs() {
        let mut lons = BTreeMap::new();
        lons.insert("Sun".into(), 100.0);
        lons.insert("Mercury".into(), 113.0); // 13°: combust when direct (14°), NOT when retro (12°)
        lons.insert("Venus".into(), 109.0); // 9°: combust when direct (10°), NOT when retro (8°)
        lons.insert("Mars".into(), 116.5); // 16.5° <= 17°: combust
        lons.insert("Jupiter".into(), 111.5); // 11.5° > 11°: not combust
        lons.insert("Moon".into(), 102.0); // 2° <= 3°: deep combust
        lons.insert("Saturn".into(), 114.0); // 14° <= 15°: combust
        lons.insert("Rahu".into(), 100.5); // not applicable
        lons.insert("Ketu".into(), 280.5);

        let mut states = BTreeMap::new();
        for (k, v) in [
            ("Sun", 1.0),
            ("Moon", 13.0),
            ("Mars", 0.5),
            ("Mercury", -0.5), // retrograde
            ("Jupiter", 0.1),
            ("Venus", 1.1), // direct
            ("Saturn", 0.03),
            ("Rahu", -0.05),
            ("Ketu", -0.05),
        ] {
            states.insert(k.to_string(), [lons[k], 0.0, 1.0, v, 0.0, 0.0]);
        }
        let motions = compute_planet_motions(&states);
        let comb = compute_combustion(&lons, &motions, &CombustionConfig::default());

        assert!(!comb["Sun"].applicable);
        assert!(!comb["Rahu"].applicable);
        assert!(comb["Moon"].is_deep_combust);
        assert!(comb["Mars"].is_combust);
        assert!(!comb["Jupiter"].is_combust);
        assert!(comb["Saturn"].is_combust);
        // 水星逆行阈值 12°，距太阳 13° -> 不燃烧
        assert!(!comb["Mercury"].is_combust);
        assert_eq!(comb["Mercury"].threshold_deg, Some(12.0));
        // 金星顺行阈值 10°，距太阳 9° -> 标准燃烧，但 JHora 特殊规则豁免
        assert!(comb["Venus"].is_combust);
        assert!(!comb["Venus"].is_combust_jhora);
    }

    #[test]
    fn planetary_war_resolves_primary_and_shadbala_tiebreak() {
        let lons = sample_longitudes();
        let mut states = BTreeMap::new();
        for (i, &p) in PLANETS.iter().enumerate() {
            let lat = if i == MARS_ID { 0.5 } else { -0.2 };
            states.insert(p.to_string(), [lons[p], lat, 1.0, 0.5, 0.0, 0.0]);
        }
        let motions = compute_planet_motions(&states);

        let dummy = |rupas: f64| ShadbalaPlanetEntry {
            sthana: 0.0,
            kaala: 0.0,
            dig: 0.0,
            chesta: 0.0,
            cheshta_bala: 0.0,
            naisargika: 0.0,
            drik: 0.0,
            rupas: rupas * 60.0,
            virupas: rupas * 60.0,
            in_rupas: rupas,
            strength: 1.0,
            strength_percent: 100.0,
            ishta_phala: 0.0,
            kashta_phala: 0.0,
        };
        let mut sb = BTreeMap::new();
        sb.insert(MARS_ID, dummy(6.5));
        sb.insert(JUPITER_ID, dummy(7.8));

        // 精确同度 -> 触发 Shadbala 六力破平，木星胜
        let wars = compute_planetary_war(&lons, &motions, &sb, &PlanetaryWarConfig::default());
        assert_eq!(wars.len(), 1);
        assert_eq!(wars[0].winner, "Jupiter");
        assert_eq!(wars[0].loser, "Mars");
        assert_eq!(wars[0].decided_by, "shadbala_tiebreak");

        // 火星 109.5°，木星 110.0°，由黄经判定木星胜。
        let mut lons2 = lons.clone();
        lons2.insert("Mars".into(), 109.5);
        let wars2 = compute_planetary_war(&lons2, &motions, &sb, &PlanetaryWarConfig::default());
        assert_eq!(wars2[0].winner, "Jupiter");
        assert_eq!(wars2[0].decided_by, "longitude");
    }

    #[test]
    fn dignity_d1_nine_tiers_and_varga_six_tiers() {
        let lons = sample_longitudes();
        let d1_signs: [usize; 9] = std::array::from_fn(|p| ((lons[PLANETS[p]] / 30.0) as usize) % 12);

        // Sun Leo 5° -> Moolatrikona
        assert_eq!(
            classify_d1_dignity(SUN_ID, 125.0, &d1_signs).tier,
            D1DignityTier::Moolatrikona
        );
        // Sun Leo 25° -> OwnSign
        assert_eq!(
            classify_d1_dignity(SUN_ID, 145.0, &d1_signs).tier,
            D1DignityTier::OwnSign
        );
        // Moon Taurus 2° -> Exalted; Moon Taurus 10° -> Moolatrikona
        assert_eq!(
            classify_d1_dignity(MOON_ID, 32.0, &d1_signs).tier,
            D1DignityTier::Exalted
        );
        assert_eq!(
            classify_d1_dignity(MOON_ID, 40.0, &d1_signs).tier,
            D1DignityTier::Moolatrikona
        );
        // Mercury Virgo 10° -> Exalted; 17° -> Moolatrikona; 25° -> OwnSign
        assert_eq!(
            classify_d1_dignity(MERCURY_ID, 160.0, &d1_signs).tier,
            D1DignityTier::Exalted
        );
        assert_eq!(
            classify_d1_dignity(MERCURY_ID, 167.0, &d1_signs).tier,
            D1DignityTier::Moolatrikona
        );
        assert_eq!(
            classify_d1_dignity(MERCURY_ID, 175.0, &d1_signs).tier,
            D1DignityTier::OwnSign
        );
        // Mars Cancer -> Debilitated
        assert_eq!(
            classify_d1_dignity(MARS_ID, 110.0, &d1_signs).tier,
            D1DignityTier::Debilitated
        );

        // 分盘六档验证（无 Moolatrikona，无 GreatFriend/GreatEnemy）
        assert_eq!(
            classify_varga_dignity(MERCURY_ID, 5, &d1_signs).tier,
            VargaDignityTier::Exalted
        );
        assert_eq!(
            classify_varga_dignity(SUN_ID, 4, &d1_signs).tier,
            VargaDignityTier::OwnSign
        );
        assert_eq!(
            classify_varga_dignity(MARS_ID, 3, &d1_signs).tier,
            VargaDignityTier::Debilitated
        );
    }

    #[test]
    fn graha_drishti_covers_special_aspects_and_reverse_index() {
        let mut lons = BTreeMap::new();
        lons.insert("Lagna".into(), 0.0); // Aries
        lons.insert("Sun".into(), 5.0); // Ar (H1) -> 7th Li (H7)
        lons.insert("Moon".into(), 185.0); // Li (H7)
        lons.insert("Mars".into(), 10.0); // Ar (H1) -> 4th Cn, 7th Li, 8th Sc
        lons.insert("Mercury".into(), 95.0); // Cn (H4)
        lons.insert("Jupiter".into(), 15.0); // Ar (H1) -> 5th Le, 7th Li, 9th Sg
        lons.insert("Venus".into(), 125.0); // Le (H5)
        lons.insert("Saturn".into(), 20.0); // Ar (H1) -> 3rd Ge, 7th Li, 10th Cp
        lons.insert("Rahu".into(), 65.0); // Ge (H3)
        lons.insert("Ketu".into(), 245.0); // Sg (H9)

        let res = compute_graha_drishti(&lons);
        // 火星照射第 4 宫巨蟹座的水星
        assert!(res.by_planet["Mars"]
            .aspected_planets
            .iter()
            .any(|a| a.to == "Mercury" && a.house_from_planet == 4));
        // 木星照射第 5 宫狮子座的金星、第 9 宫射手座的计都
        assert!(res.by_planet["Jupiter"]
            .aspected_planets
            .iter()
            .any(|a| a.to == "Venus" && a.house_from_planet == 5));
        assert!(res.by_planet["Jupiter"]
            .aspected_planets
            .iter()
            .any(|a| a.to == "Ketu" && a.house_from_planet == 9));
        // 土星照射第 3 宫双子座的罗睺
        assert!(res.by_planet["Saturn"]
            .aspected_planets
            .iter()
            .any(|a| a.to == "Rahu" && a.house_from_planet == 3));
        // 反向索引：金星受木星照射
        assert!(res.planet_aspected_by["Venus"]
            .iter()
            .any(|a| a.from == "Jupiter"));
    }
}
