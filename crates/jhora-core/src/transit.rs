//! 行星过运（Gochara）模块：
//! - 单时刻过运盘（相对本命 Lagna 与本命月亮的落宫、顺逆行、当前 Sade Sati 与双过运）
//! - 精确换座时间（Sign Ingress：自适应步长扫描 + 二分求根至亚秒级，完整支持逆行反复跨界）
//! - Sade Sati（土星七年半：经典星座版 + 精确 ±45° 弧度版，含逆行回退分段与周期归组）
//! - 双过运（Double Transit：木星 1/5/7/9 与土星 1/3/7/10 精确交集时间窗口）

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{Datelike, Duration, NaiveDate};
use ephemeris::ffi;
use serde::{Deserialize, Serialize};
use vedic_primitives::drik;

use crate::analysis::signed_angle_diff;
use crate::config::{load_config, parse_config_str, ConfigResult, DEFAULT_JHORA_INI};
use crate::dasa_ext::{local_timestamp, NAKSHATRA_ABBR};
use crate::datetime::{validate_birth_data, BirthData, FlexBool, TimezoneSpec, ValidatedBirth};
use crate::engine::lock_engine;
use crate::ephemeris_compat::{
    align_jhora8_lunar_positions, configure_ephemeris, jhora8_delta_t_override, jhora8_pushya,
};
use crate::error::{CoreError, Result};
use crate::planet_states::PLANETS;
use crate::varga::SIGN_ABBR;

/// 单时刻过运中的单颗行星状态。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitPlanetEntry {
    pub longitude: f64,
    pub speed_deg_per_day: f64,
    pub latitude_deg: f64,
    pub is_retrograde: bool,
    pub rasi: String,
    pub rasi_index: usize,
    pub nakshatra: String,
    pub pada: usize,
    pub house_from_lagna: usize,
    pub house_from_moon: usize,
}

/// 单时刻过运盘结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitSnapshot {
    pub timestamp: String,
    pub timezone_hours: f64,
    pub ayanamsa_degrees: f64,
    pub natal_lagna_sign: String,
    pub natal_moon_sign: String,
    pub natal_moon_longitude: f64,
    pub planets: BTreeMap<String, TransitPlanetEntry>,
    pub sade_sati_phase_sign: Option<u8>,
    pub sade_sati_phase_degree: Option<u8>,
    pub double_transit_houses: Vec<usize>,
}

/// 单次行星换座事件。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignIngressEvent {
    pub planet: String,
    pub from_sign: String,
    pub to_sign: String,
    pub boundary_deg: f64,
    pub timestamp: String,
    pub jd_utc: f64,
    /// `"direct"`（顺行进入下一座）或 `"retrograde"`（逆行退回上一座）。
    pub direction: String,
    pub speed_deg_per_day: f64,
}

/// Sade Sati 单阶段区间（1=入相/12宫，2=中相/本命月宫，3=出相/2宫）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SadeSatiSegment {
    pub phase: u8,
    pub phase_name: String,
    pub sign: Option<String>,
    pub start: String,
    pub end: String,
    pub duration_days: f64,
    pub is_retrograde_reentry: bool,
}

/// 归组后的完整 Sade Sati 周期（约 7.5 年）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SadeSatiCycle {
    pub cycle_index: usize,
    pub start: String,
    pub end: String,
    pub duration_years: f64,
    pub segments: Vec<SadeSatiSegment>,
}

/// Sade Sati 完整报告（同时提供星座版与精确 ±45° 弧度版）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SadeSatiReport {
    pub natal_moon_sign: String,
    pub natal_moon_longitude: f64,
    pub sade_sati_signs: [String; 3],
    pub window_start: String,
    pub window_end: String,
    pub sign_based_segments: Vec<SadeSatiSegment>,
    pub sign_based_cycles: Vec<SadeSatiCycle>,
    pub degree_based_segments: Vec<SadeSatiSegment>,
    pub degree_based_cycles: Vec<SadeSatiCycle>,
}

/// 木土双过运（Double Transit）单段精确激活窗口。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoubleTransitWindow {
    pub house: usize,
    pub sign: String,
    pub start: String,
    pub end: String,
    pub duration_days: f64,
    pub jupiter_sign: String,
    pub jupiter_relation: String,
    pub saturn_sign: String,
    pub saturn_relation: String,
}

/// 双过运报告。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoubleTransitReport {
    pub natal_lagna_sign: String,
    pub window_start: String,
    pub window_end: String,
    pub target_houses: Vec<usize>,
    pub windows: Vec<DoubleTransitWindow>,
    pub by_house: BTreeMap<usize, Vec<DoubleTransitWindow>>,
}

/// 过运综合查询请求（供 Rust 与 C ABI 统一调用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitQuery {
    pub birth: BirthData,
    /// 过运快照时刻（可选，默认取 `start_date 00:00:00`）。
    #[serde(default)]
    pub transit_date: Option<String>,
    #[serde(default)]
    pub transit_time: Option<String>,
    #[serde(default)]
    pub transit_timezone: Option<TimezoneSpec>,
    /// 区间扫描起始日期（`YYYY-MM-DD`，用于换座/Sade Sati/双过运）。
    #[serde(default)]
    pub start_date: Option<String>,
    /// 区间扫描结束日期（`YYYY-MM-DD`）。
    #[serde(default)]
    pub end_date: Option<String>,
    /// 换座扫描目标行星列表（默认 `["Jupiter", "Saturn", "Rahu", "Ketu"]`）。
    #[serde(default)]
    pub ingress_planets: Option<Vec<String>>,
    /// 双过运目标宫位（1..=12，默认全部 12 宫）。
    #[serde(default)]
    pub target_houses: Option<Vec<usize>>,
    /// 是否输出 Sade Sati（默认 true）。
    #[serde(default)]
    pub include_sade_sati: Option<FlexBool>,
    /// 是否输出双过运（默认 true）。
    #[serde(default)]
    pub include_double_transit: Option<FlexBool>,
    /// 是否输出换座时间表（默认 true）。
    #[serde(default)]
    pub include_ingresses: Option<FlexBool>,
}

/// 过运综合查询结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitReport {
    pub snapshot: TransitSnapshot,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ingresses: Option<Vec<SignIngressEvent>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sade_sati: Option<SadeSatiReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub double_transit: Option<DoubleTransitReport>,
}

#[derive(Debug, Clone)]
enum AyanamsaEvaluator {
    Manual { epoch: f64, value: f64 },
    Jhora8Pushya { ephe_path: String, delta: f64 },
    Standard { sidm: i32, delta: f64 },
}

#[derive(Debug, Clone)]
struct TransitContext {
    jhora8: bool,
    true_nodes: bool,
    ayanamsa: AyanamsaEvaluator,
    moon_backend_swieph: bool,
}

impl TransitContext {
    fn ayanamsa_at(&self, jd_utc: f64) -> Result<f64> {
        let delta = if self.jhora8 {
            jhora8_delta_t_override(jd_utc)
        } else {
            None
        };
        let dt_opt = delta.map(|s| s / 86400.0).or_else(|| {
            if self.jhora8 {
                Some(ffi::SE_DELTAT_AUTOMATIC)
            } else {
                None
            }
        });
        ephemeris::with_delta_t(dt_opt, || match &self.ayanamsa {
            AyanamsaEvaluator::Manual { epoch, value } => {
                ephemeris::set_sid_mode(ffi::SE_SIDM_USER, *epoch, *value)?;
                Ok(ephemeris::get_ayanamsa_ex_ut(
                    jd_utc,
                    ffi::SEFLG_SWIEPH | ffi::SEFLG_NONUT,
                )?
                .1)
            }
            AyanamsaEvaluator::Jhora8Pushya { ephe_path, delta } => {
                Ok(jhora8_pushya(jd_utc, ephe_path)? + *delta)
            }
            AyanamsaEvaluator::Standard { sidm, delta } => {
                ephemeris::set_sid_mode(*sidm, 0.0, 0.0)?;
                Ok(ephemeris::get_ayanamsa_ex_ut(
                    jd_utc,
                    ffi::SEFLG_SWIEPH | ffi::SEFLG_TRUEPOS | ffi::SEFLG_NONUT,
                )?
                .1 + *delta)
            }
        })
    }

    /// 返回指定行星在 `jd_utc` 的 `[sidereal_lon, lat, dist, v_lon, v_lat, v_dist]`。
    fn planet_state(&self, jd_utc: f64, planet_idx: usize) -> Result<[f64; 6]> {
        let ayan = self.ayanamsa_at(jd_utc)?;
        let delta = if self.jhora8 {
            jhora8_delta_t_override(jd_utc)
        } else {
            None
        };
        let dt_opt = delta.map(|s| s / 86400.0).or_else(|| {
            if self.jhora8 {
                Some(ffi::SE_DELTAT_AUTOMATIC)
            } else {
                None
            }
        });

        ephemeris::with_delta_t(dt_opt, || {
            let epoch = if self.jhora8 {
                jd_utc + ephemeris::deltat_ex(jd_utc, ffi::SEFLG_SWIEPH)?
            } else {
                jd_utc
            };
            drik::set_ayanamsa_mode("SIDM_USER", Some(ayan), Some(epoch))?;
            drik::set_planet_list(self.true_nodes);

            let swe_id = swe_id_for_planet(planet_idx, self.true_nodes);
            let mut st = drik::sidereal_state(jd_utc, swe_id)?;

            if self.jhora8
                && self.moon_backend_swieph
                && (planet_idx == 1 || (self.true_nodes && (planet_idx == 7 || planet_idx == 8)))
            {
                let mut lons = BTreeMap::new();
                if planet_idx == 1 {
                    lons.insert("Moon".to_string(), st[0]);
                } else {
                    let rahu_st = drik::sidereal_state(jd_utc, ffi::SE_TRUE_NODE)?;
                    lons.insert("Rahu".to_string(), rahu_st[0]);
                    lons.insert("Ketu".to_string(), (rahu_st[0] + 180.0).rem_euclid(360.0));
                }
                align_jhora8_lunar_positions(jd_utc, ayan, &mut lons, self.true_nodes)?;
                if let Some(&aligned) = lons.get(PLANETS[planet_idx]) {
                    st[0] = aligned;
                }
            }
            Ok(st)
        })
    }
}

fn swe_id_for_planet(planet_idx: usize, true_nodes: bool) -> i32 {
    match planet_idx {
        0 => ffi::SE_SUN,
        1 => ffi::SE_MOON,
        2 => ffi::SE_MARS,
        3 => ffi::SE_MERCURY,
        4 => ffi::SE_JUPITER,
        5 => ffi::SE_VENUS,
        6 => ffi::SE_SATURN,
        7 => {
            if true_nodes {
                ffi::SE_TRUE_NODE
            } else {
                ffi::SE_MEAN_NODE
            }
        }
        8 => -10,
        _ => ffi::SE_SUN,
    }
}

fn planet_index_by_name(name: &str) -> Result<usize> {
    PLANETS
        .iter()
        .position(|p| p.eq_ignore_ascii_case(name.trim()))
        .ok_or_else(|| CoreError::Validation(format!("未知行星名称: {name}")))
}

fn parse_date_ymd(raw: &str) -> Result<NaiveDate> {
    let s = raw.trim();
    let pat = if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        "%Y%m%d"
    } else {
        "%Y-%m-%d"
    };
    NaiveDate::parse_from_str(s, pat)
        .map_err(|_| CoreError::Validation(format!("日期格式无效（期望 YYYY-MM-DD）: {raw}")))
}

fn parse_true_nodes_cfg(validated: &ValidatedBirth, cfg: &ConfigResult) -> Result<bool> {
    if let Some(ref explicit) = validated.true_nodes {
        return explicit.parse_strict("TrueNodes");
    }
    Ok(cfg.get_bool_option("TrueNodes", true))
}

fn build_transit_context_and_natal_refs(
    validated: &ValidatedBirth,
    cfg: &ConfigResult,
) -> Result<(
    TransitContext,
    crate::ephemeris_compat::EphemerisGuard,
    f64,
    usize,
    f64,
    usize,
)> {
    let frac_sec = (validated.second as f64) + (validated.microsecond as f64) / 1_000_000.0;
    let birth_jd_utc = ephemeris::julday(
        validated.year,
        validated.month as i32,
        validated.day as i32,
        (validated.hour as f64)
            + (validated.minute as f64) / 60.0
            + frac_sec / 3600.0
            - validated.timezone_hours,
        ffi::SE_GREG_CAL,
    );
    let true_nodes = parse_true_nodes_cfg(validated, cfg)?;
    drik::set_planet_list(true_nodes);

    let (ephe_meta, ephe_guard) = configure_ephemeris(
        birth_jd_utc,
        true_nodes,
        validated.ephemeris_path.as_deref(),
        validated.strict_ephemeris,
        &validated.jhora_compatibility,
    )?;
    let jhora8 = ephe_meta.compatibility == "JHORA_8";

    let ayanamsa = if let Some(manual) = validated.ayanamsa {
        let epoch = if jhora8 {
            birth_jd_utc + ephemeris::deltat_ex(birth_jd_utc, ffi::SEFLG_SWIEPH)?
        } else {
            birth_jd_utc
        };
        AyanamsaEvaluator::Manual {
            epoch,
            value: manual,
        }
    } else {
        let selection = cfg.get_numeric_i64("UserSelectedAyanamsa").unwrap_or(21);
        let delta = cfg.get_f64_option("DeltaFromUserSelectedAyanamsa", 0.0)?;
        if jhora8 && selection == 21 {
            AyanamsaEvaluator::Jhora8Pushya {
                ephe_path: ephe_meta.path.clone(),
                delta,
            }
        } else {
            let sidm = if selection == 17 {
                ffi::SE_SIDM_TRUE_CITRA
            } else {
                ffi::SE_SIDM_TRUE_PUSHYA
            };
            AyanamsaEvaluator::Standard { sidm, delta }
        }
    };

    let ctx = TransitContext {
        jhora8,
        true_nodes,
        ayanamsa,
        moon_backend_swieph: ephe_meta.moon_backend == "SWIEPH",
    };

    // 本命 Lagna 与本命月亮（与 engine.rs 口径对齐）
    let birth_ayan = ctx.ayanamsa_at(birth_jd_utc)?;
    let epoch = if jhora8 {
        birth_jd_utc + ephemeris::deltat_ex(birth_jd_utc, ffi::SEFLG_SWIEPH)?
    } else {
        birth_jd_utc
    };
    drik::set_ayanamsa_mode("SIDM_USER", Some(birth_ayan), Some(epoch))?;
    let lagna_ayan = if jhora8 {
        ephemeris::get_ayanamsa_ex(birth_jd_utc, ffi::SEFLG_SWIEPH | ffi::SEFLG_NONUT)?.1
    } else {
        birth_ayan
    };
    let (_, angles) = ephemeris::houses_ex(
        birth_jd_utc,
        validated.lat,
        validated.lon,
        b'P',
        ffi::SEFLG_SWIEPH,
    )?;
    let mut natal_lagna = (angles[0] - lagna_ayan).rem_euclid(360.0);
    if validated.ayanamsa.is_none()
        && jhora8
        && cfg.get_numeric_i64("UserSelectedAyanamsa").unwrap_or(21) == 21
        && cfg.get_f64_option("DeltaFromUserSelectedAyanamsa", 0.0)? == 0.0
    {
        natal_lagna = (natal_lagna - 0.000001 / 3600.0).rem_euclid(360.0);
    }
    let natal_lagna_sign = ((natal_lagna / 30.0).floor() as usize) % 12;
    let natal_moon = ctx.planet_state(birth_jd_utc, 1)?[0];
    let natal_moon_sign = ((natal_moon / 30.0).floor() as usize) % 12;

    Ok((
        ctx,
        ephe_guard,
        birth_jd_utc,
        natal_lagna_sign,
        natal_moon,
        natal_moon_sign,
    ))
}

#[cfg(feature = "backend-open")]
fn check_transit_coverage(start_utc: f64, end_utc: f64) -> Result<()> {
    let (cov_start, cov_end) = ephemeris::open::solar_coverage_jd()?;
    if start_utc < cov_start || end_utc > cov_end {
        let fmt = |jd: f64| {
            let (y, m, d, _) = ephemeris::revjul(jd, ffi::SE_GREG_CAL);
            format!("{y:04}-{m:02}-{d:02}")
        };
        return Err(CoreError::EphemerisConfig(format!(
            "过运查询区间 {} 至 {} 超出当前 BSP 星历覆盖范围 {} 至 {}",
            fmt(start_utc),
            fmt(end_utc),
            fmt(cov_start),
            fmt(cov_end)
        )));
    }
    Ok(())
}

/// 判断木星从 `jup_sign` 是否激活目标星座 `target_sign`（占宫 1、照射 5/7/9）。
pub fn jupiter_activation_relation(jup_sign: usize, target_sign: usize) -> Option<&'static str> {
    let house_from_jup = ((target_sign + 12 - jup_sign) % 12) + 1;
    match house_from_jup {
        1 => Some("conjunct_1st"),
        5 => Some("aspect_5th"),
        7 => Some("aspect_7th"),
        9 => Some("aspect_9th"),
        _ => None,
    }
}

/// 判断土星从 `sat_sign` 是否激活目标星座 `target_sign`（占宫 1、照射 3/7/10）。
pub fn saturn_activation_relation(sat_sign: usize, target_sign: usize) -> Option<&'static str> {
    let house_from_sat = ((target_sign + 12 - sat_sign) % 12) + 1;
    match house_from_sat {
        1 => Some("conjunct_1st"),
        3 => Some("aspect_3rd"),
        7 => Some("aspect_7th"),
        10 => Some("aspect_10th"),
        _ => None,
    }
}

fn sade_sati_phase_from_sign(saturn_sign: usize, natal_moon_sign: usize) -> Option<u8> {
    let rel = (saturn_sign + 12 - natal_moon_sign) % 12;
    match rel {
        11 => Some(1), // 第 12 宫：入相（Rising）
        0 => Some(2),  // 第 1 宫：中相（Peak / Janma Shani）
        1 => Some(3),  // 第 2 宫：出相（Setting）
        _ => None,
    }
}

fn sade_sati_phase_from_offset(diff: f64) -> Option<u8> {
    if (-45.0..-15.0).contains(&diff) {
        Some(1)
    } else if (-15.0..15.0).contains(&diff) {
        Some(2)
    } else if (15.0..=45.0).contains(&diff) {
        Some(3)
    } else {
        None
    }
}

fn sade_sati_phase_from_degree(saturn_lon: f64, natal_moon_lon: f64) -> Option<u8> {
    sade_sati_phase_from_offset(signed_angle_diff(saturn_lon, natal_moon_lon))
}

fn phase_label(phase: u8) -> &'static str {
    match phase {
        1 => "Phase 1 - Rising (12th from Moon)",
        2 => "Phase 2 - Peak / Janma Shani (1st from Moon)",
        _ => "Phase 3 - Setting (2nd from Moon)",
    }
}

/// 扫描单颗行星在 `[start_utc, end_utc]` 内的全部精确换座事件（自适应步长 + 二分求根至 < 0.01s）。
fn scan_planet_ingresses(
    ctx: &TransitContext,
    planet_idx: usize,
    start_utc: f64,
    end_utc: f64,
    timezone_hours: f64,
) -> Result<Vec<SignIngressEvent>> {
    // 粗扫步长（天）与边界细扫触发距离（度）
    let (coarse_step, fine_step, near_band) = match planet_idx {
        1 => (0.25, 0.05, 5.0),               // Moon
        0 | 3 | 5 => (1.0, 0.1, 3.0),         // Sun, Mercury, Venus
        2 => (2.0, 0.2, 2.0),                 // Mars
        4 => (4.0, 0.25, 1.5),                // Jupiter
        6 => (5.0, 0.25, 1.2),                // Saturn
        7 | 8 if ctx.true_nodes => (1.0, 0.1, 0.8), // True Node
        _ => (5.0, 0.5, 0.8),                 // Mean Node
    };

    let eval_lon = |t: f64| -> Result<f64> { Ok(ctx.planet_state(t, planet_idx)?[0]) };

    let mut events = Vec::new();
    let mut t = start_utc;
    let mut lon = eval_lon(t)?;

    while t < end_utc - 1e-9 {
        let deg_in_sign = lon.rem_euclid(30.0);
        let dist_edge = deg_in_sign.min(30.0 - deg_in_sign);
        let step = if dist_edge < near_band {
            fine_step
        } else {
            coarse_step
        };
        let next_t = (t + step).min(end_utc);
        let next_lon = eval_lon(next_t)?;

        let s0 = ((lon / 30.0).floor() as usize) % 12;
        let s1 = ((next_lon / 30.0).floor() as usize) % 12;
        if s0 != s1 {
            // 若单步跨多座（极端情况）则强制缩小；正常情况下必为相邻两座
            let diff = signed_angle_diff(next_lon, lon);
            let (boundary_deg, direction) = if diff >= 0.0 {
                let b = (((s0 + 1) % 12) as f64) * 30.0;
                (b, "direct")
            } else {
                let b = (s0 as f64) * 30.0;
                (b, "retrograde")
            };

            // 二分求根：f(t) = signed_angle_diff(lon(t), boundary_deg)
            let mut lo = t;
            let mut hi = next_t;
            let f_lo = signed_angle_diff(lon, boundary_deg);
            for _ in 0..36 {
                let mid = 0.5 * (lo + hi);
                let lon_mid = eval_lon(mid)?;
                let f_mid = signed_angle_diff(lon_mid, boundary_deg);
                if (f_lo < 0.0 && f_mid < 0.0) || (f_lo >= 0.0 && f_mid >= 0.0) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let cross_utc = 0.5 * (lo + hi);
            let st_cross = ctx.planet_state(cross_utc, planet_idx)?;
            let ts = local_timestamp(cross_utc + timezone_hours / 24.0, false)?;
            events.push(SignIngressEvent {
                planet: PLANETS[planet_idx].to_string(),
                from_sign: SIGN_ABBR[s0].to_string(),
                to_sign: SIGN_ABBR[s1].to_string(),
                boundary_deg,
                timestamp: ts,
                jd_utc: cross_utc,
                direction: direction.to_string(),
                speed_deg_per_day: st_cross[3],
            });
        }

        t = next_t;
        lon = next_lon;
    }

    Ok(events)
}

/// 扫描土星相对本命月亮穿过目标角度边界集合（`-45°, -15°, +15°, +45°`）的精确时刻。
fn scan_saturn_moon_offset_crossings(
    ctx: &TransitContext,
    natal_moon_lon: f64,
    start_utc: f64,
    end_utc: f64,
) -> Result<Vec<(f64, Option<u8>, Option<u8>)>> {
    let thresholds: [f64; 4] = [-45.0, -15.0, 15.0, 45.0];
    let eval_offset = |t: f64| -> Result<f64> {
        let sat_lon = ctx.planet_state(t, 6)?[0];
        Ok(signed_angle_diff(sat_lon, natal_moon_lon))
    };

    let mut crossings = Vec::new();
    let mut t = start_utc;
    let mut off = eval_offset(t)?;
    let mut ph = sade_sati_phase_from_offset(off);

    while t < end_utc - 1e-9 {
        let near = thresholds.iter().any(|&th| (off - th).abs() < 1.5);
        let step = if near { 0.25 } else { 5.0 };
        let next_t = (t + step).min(end_utc);
        let next_off = eval_offset(next_t)?;
        let next_ph = sade_sati_phase_from_offset(next_off);

        if ph != next_ph {
            // 定位穿越的阈值
            let mut lo = t;
            let mut hi = next_t;
            for _ in 0..36 {
                let mid = 0.5 * (lo + hi);
                let off_mid = eval_offset(mid)?;
                let ph_mid = sade_sati_phase_from_offset(off_mid);
                if ph_mid == ph {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let cross_utc = 0.5 * (lo + hi);
            crossings.push((cross_utc, ph, next_ph));
        }

        t = next_t;
        off = next_off;
        ph = next_ph;
    }

    Ok(crossings)
}

fn group_sade_sati_cycles(segments: &[SadeSatiSegment], tz_hours: f64, seg_jds: &[(f64, f64)]) -> Vec<SadeSatiCycle> {
    if segments.is_empty() {
        return Vec::new();
    }
    let mut cycles = Vec::new();
    let mut cur_segs = vec![segments[0].clone()];
    let mut cur_start_jd = seg_jds[0].0;
    let mut cur_end_jd = seg_jds[0].1;

    for i in 1..segments.len() {
        // 同一轮 Sade Sati 内逆行回出再回入通常不超过 1.5 年；新一轮间隔约 22 年
        let gap_days = seg_jds[i].0 - cur_end_jd;
        if gap_days > 365.25 * 5.0 {
            let idx = cycles.len() + 1;
            cycles.push(SadeSatiCycle {
                cycle_index: idx,
                start: local_timestamp(cur_start_jd + tz_hours / 24.0, false)
                    .unwrap_or_else(|_| cur_segs[0].start.clone()),
                end: local_timestamp(cur_end_jd + tz_hours / 24.0, false)
                    .unwrap_or_else(|_| cur_segs.last().unwrap().end.clone()),
                duration_years: (cur_end_jd - cur_start_jd) / 365.2425,
                segments: std::mem::take(&mut cur_segs),
            });
            cur_start_jd = seg_jds[i].0;
        }
        cur_end_jd = seg_jds[i].1;
        cur_segs.push(segments[i].clone());
    }

    if !cur_segs.is_empty() {
        let idx = cycles.len() + 1;
        cycles.push(SadeSatiCycle {
            cycle_index: idx,
            start: local_timestamp(cur_start_jd + tz_hours / 24.0, false)
                .unwrap_or_else(|_| cur_segs[0].start.clone()),
            end: local_timestamp(cur_end_jd + tz_hours / 24.0, false)
                .unwrap_or_else(|_| cur_segs.last().unwrap().end.clone()),
            duration_years: (cur_end_jd - cur_start_jd) / 365.2425,
            segments: cur_segs,
        });
    }
    cycles
}

fn build_sade_sati_report(
    ctx: &TransitContext,
    natal_moon_lon: f64,
    natal_moon_sign: usize,
    start_utc: f64,
    end_utc: f64,
    tz_hours: f64,
    saturn_ingresses: &[SignIngressEvent],
) -> Result<SadeSatiReport> {
    // 1. 星座版 Sade Sati
    let sat_init_lon = ctx.planet_state(start_utc, 6)?[0];
    let mut cur_sign = ((sat_init_lon / 30.0).floor() as usize) % 12;
    let mut cur_t = start_utc;
    let mut seen_phase_in_cycle = [false; 4];
    let mut last_active_end = f64::NEG_INFINITY;

    let mut sign_segs = Vec::new();
    let mut sign_jds = Vec::new();

    let mut points: Vec<(f64, usize)> = Vec::with_capacity(saturn_ingresses.len() + 1);
    for ev in saturn_ingresses {
        let to_idx = SIGN_ABBR
            .iter()
            .position(|&s| s == ev.to_sign)
            .unwrap_or(0);
        points.push((ev.jd_utc, to_idx));
    }
    points.push((end_utc, cur_sign));

    for (next_t, next_sign) in points {
        if let Some(phase) = sade_sati_phase_from_sign(cur_sign, natal_moon_sign) {
            if cur_t - last_active_end > 365.25 * 5.0 {
                seen_phase_in_cycle = [false; 4];
            }
            let reentry = seen_phase_in_cycle[phase as usize];
            seen_phase_in_cycle[phase as usize] = true;
            last_active_end = next_t;
            sign_segs.push(SadeSatiSegment {
                phase,
                phase_name: phase_label(phase).to_string(),
                sign: Some(SIGN_ABBR[cur_sign].to_string()),
                start: local_timestamp(cur_t + tz_hours / 24.0, false)?,
                end: local_timestamp(next_t + tz_hours / 24.0, false)?,
                duration_days: next_t - cur_t,
                is_retrograde_reentry: reentry,
            });
            sign_jds.push((cur_t, next_t));
        }
        cur_t = next_t;
        cur_sign = next_sign;
    }
    let sign_cycles = group_sade_sati_cycles(&sign_segs, tz_hours, &sign_jds);

    // 2. 精确 ±45° 弧度版 Sade Sati
    let crossings = scan_saturn_moon_offset_crossings(ctx, natal_moon_lon, start_utc, end_utc)?;
    let mut deg_segs = Vec::new();
    let mut deg_jds = Vec::new();
    let mut cur_deg_t = start_utc;
    let mut cur_deg_ph = sade_sati_phase_from_degree(sat_init_lon, natal_moon_lon);
    let mut seen_deg_phase = [false; 4];
    let mut last_deg_end = f64::NEG_INFINITY;

    for (cross_t, _old_ph, new_ph) in crossings.into_iter().chain(std::iter::once((end_utc, None, None))) {
        if let Some(phase) = cur_deg_ph {
            if cur_deg_t - last_deg_end > 365.25 * 5.0 {
                seen_deg_phase = [false; 4];
            }
            let reentry = seen_deg_phase[phase as usize];
            seen_deg_phase[phase as usize] = true;
            last_deg_end = cross_t;
            deg_segs.push(SadeSatiSegment {
                phase,
                phase_name: phase_label(phase).to_string(),
                sign: None,
                start: local_timestamp(cur_deg_t + tz_hours / 24.0, false)?,
                end: local_timestamp(cross_t + tz_hours / 24.0, false)?,
                duration_days: cross_t - cur_deg_t,
                is_retrograde_reentry: reentry,
            });
            deg_jds.push((cur_deg_t, cross_t));
        }
        cur_deg_t = cross_t;
        cur_deg_ph = new_ph;
    }
    let deg_cycles = group_sade_sati_cycles(&deg_segs, tz_hours, &deg_jds);

    let sade_sati_signs = [
        SIGN_ABBR[(natal_moon_sign + 11) % 12].to_string(),
        SIGN_ABBR[natal_moon_sign].to_string(),
        SIGN_ABBR[(natal_moon_sign + 1) % 12].to_string(),
    ];

    Ok(SadeSatiReport {
        natal_moon_sign: SIGN_ABBR[natal_moon_sign].to_string(),
        natal_moon_longitude: natal_moon_lon,
        sade_sati_signs,
        window_start: local_timestamp(start_utc + tz_hours / 24.0, false)?,
        window_end: local_timestamp(end_utc + tz_hours / 24.0, false)?,
        sign_based_segments: sign_segs,
        sign_based_cycles: sign_cycles,
        degree_based_segments: deg_segs,
        degree_based_cycles: deg_cycles,
    })
}

fn build_double_transit_report(
    ctx: &TransitContext,
    natal_lagna_sign: usize,
    start_utc: f64,
    end_utc: f64,
    tz_hours: f64,
    target_houses: &[usize],
    jupiter_ingresses: &[SignIngressEvent],
    saturn_ingresses: &[SignIngressEvent],
) -> Result<DoubleTransitReport> {
    let mut jup_sign = ((ctx.planet_state(start_utc, 4)?[0] / 30.0).floor() as usize) % 12;
    let mut sat_sign = ((ctx.planet_state(start_utc, 6)?[0] / 30.0).floor() as usize) % 12;

    // 合并木星与土星的全部换座时刻
    #[derive(Clone, Copy)]
    enum EvKind {
        Jupiter(usize),
        Saturn(usize),
    }
    let mut timeline: Vec<(f64, EvKind)> =
        Vec::with_capacity(jupiter_ingresses.len() + saturn_ingresses.len());
    for ev in jupiter_ingresses {
        let to_idx = SIGN_ABBR.iter().position(|&s| s == ev.to_sign).unwrap_or(0);
        timeline.push((ev.jd_utc, EvKind::Jupiter(to_idx)));
    }
    for ev in saturn_ingresses {
        let to_idx = SIGN_ABBR.iter().position(|&s| s == ev.to_sign).unwrap_or(0);
        timeline.push((ev.jd_utc, EvKind::Saturn(to_idx)));
    }
    timeline.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut windows = Vec::new();
    let mut by_house: BTreeMap<usize, Vec<DoubleTransitWindow>> = target_houses
        .iter()
        .copied()
        .map(|h| (h, Vec::new()))
        .collect();

    let mut cur_t = start_utc;
    let mut idx = 0usize;
    loop {
        let next_t = if idx < timeline.len() {
            timeline[idx].0
        } else {
            end_utc
        };
        if next_t > cur_t + 1e-9 {
            let start_str = local_timestamp(cur_t + tz_hours / 24.0, false)?;
            let end_str = local_timestamp(next_t + tz_hours / 24.0, false)?;
            let dur = next_t - cur_t;
            for &house in target_houses {
                let target_sign = (natal_lagna_sign + house - 1) % 12;
                if let (Some(j_rel), Some(s_rel)) = (
                    jupiter_activation_relation(jup_sign, target_sign),
                    saturn_activation_relation(sat_sign, target_sign),
                ) {
                    let w = DoubleTransitWindow {
                        house,
                        sign: SIGN_ABBR[target_sign].to_string(),
                        start: start_str.clone(),
                        end: end_str.clone(),
                        duration_days: dur,
                        jupiter_sign: SIGN_ABBR[jup_sign].to_string(),
                        jupiter_relation: j_rel.to_string(),
                        saturn_sign: SIGN_ABBR[sat_sign].to_string(),
                        saturn_relation: s_rel.to_string(),
                    };
                    windows.push(w.clone());
                    by_house.get_mut(&house).unwrap().push(w);
                }
            }
        }
        if idx >= timeline.len() {
            break;
        }
        let step_t = timeline[idx].0;
        while idx < timeline.len() && (timeline[idx].0 - step_t).abs() < 1e-9 {
            match timeline[idx].1 {
                EvKind::Jupiter(s) => jup_sign = s,
                EvKind::Saturn(s) => sat_sign = s,
            }
            idx += 1;
        }
        cur_t = step_t;
    }

    Ok(DoubleTransitReport {
        natal_lagna_sign: SIGN_ABBR[natal_lagna_sign].to_string(),
        window_start: local_timestamp(start_utc + tz_hours / 24.0, false)?,
        window_end: local_timestamp(end_utc + tz_hours / 24.0, false)?,
        target_houses: target_houses.to_vec(),
        windows,
        by_house,
    })
}

fn build_snapshot(
    ctx: &TransitContext,
    transit_jd_utc: f64,
    tz_hours: f64,
    natal_lagna_sign: usize,
    natal_moon_lon: f64,
    natal_moon_sign: usize,
) -> Result<TransitSnapshot> {
    let ayan = ctx.ayanamsa_at(transit_jd_utc)?;
    let mut planets = BTreeMap::new();
    let mut jup_sign = 0usize;
    let mut sat_sign = 0usize;
    let mut sat_lon = 0.0_f64;

    for (idx, &name) in PLANETS.iter().enumerate() {
        let st = ctx.planet_state(transit_jd_utc, idx)?;
        let lon = st[0];
        let sign = ((lon / 30.0).floor() as usize) % 12;
        let seg = (((lon * 3.0) / 10.0).floor() as usize) % 108;
        let nak = NAKSHATRA_ABBR[seg / 4];
        let pada = (seg % 4) + 1;
        let is_retro = idx >= 2 && st[3] < 0.0;
        if idx == 4 {
            jup_sign = sign;
        }
        if idx == 6 {
            sat_sign = sign;
            sat_lon = lon;
        }
        planets.insert(
            name.to_string(),
            TransitPlanetEntry {
                longitude: lon,
                speed_deg_per_day: st[3],
                latitude_deg: st[1],
                is_retrograde: is_retro,
                rasi: SIGN_ABBR[sign].to_string(),
                rasi_index: sign,
                nakshatra: nak.to_string(),
                pada,
                house_from_lagna: ((sign + 12 - natal_lagna_sign) % 12) + 1,
                house_from_moon: ((sign + 12 - natal_moon_sign) % 12) + 1,
            },
        );
    }

    let mut double_transit_houses = Vec::new();
    for house in 1..=12 {
        let sign = (natal_lagna_sign + house - 1) % 12;
        if jupiter_activation_relation(jup_sign, sign).is_some()
            && saturn_activation_relation(sat_sign, sign).is_some()
        {
            double_transit_houses.push(house);
        }
    }

    Ok(TransitSnapshot {
        timestamp: local_timestamp(transit_jd_utc + tz_hours / 24.0, false)?,
        timezone_hours: tz_hours,
        ayanamsa_degrees: ayan,
        natal_lagna_sign: SIGN_ABBR[natal_lagna_sign].to_string(),
        natal_moon_sign: SIGN_ABBR[natal_moon_sign].to_string(),
        natal_moon_longitude: natal_moon_lon,
        planets,
        sade_sati_phase_sign: sade_sati_phase_from_sign(sat_sign, natal_moon_sign),
        sade_sati_phase_degree: sade_sati_phase_from_degree(sat_lon, natal_moon_lon),
        double_transit_houses,
    })
}

/// 使用外部或默认 INI 路径执行完整过运查询（快照 + 换座 + Sade Sati + 双过运）。
pub fn compute_transit_report(
    query: &TransitQuery,
    config_path: Option<&Path>,
) -> Result<TransitReport> {
    let cfg = load_config(config_path)?;
    compute_transit_report_with_config(query, &cfg)
}

/// 使用内存 INI 文本执行完整过运查询（移动端零外部文件入口）。
pub fn compute_transit_report_with_ini_str(
    query: &TransitQuery,
    ini_text: Option<&str>,
) -> Result<TransitReport> {
    let cfg = match ini_text {
        Some(text) => parse_config_str(text)?,
        None => parse_config_str(DEFAULT_JHORA_INI)?,
    };
    compute_transit_report_with_config(query, &cfg)
}

/// 使用已解析配置执行线程安全过运查询。
pub fn compute_transit_report_with_config(
    query: &TransitQuery,
    cfg: &ConfigResult,
) -> Result<TransitReport> {
    let validated_birth = validate_birth_data(&query.birth)?;
    let tz_spec = query
        .transit_timezone
        .clone()
        .unwrap_or_else(|| query.birth.timezone.clone());

    let start_date_str = query
        .start_date
        .clone()
        .or_else(|| query.transit_date.clone())
        .unwrap_or_else(|| query.birth.date.clone());
    let start_date = parse_date_ymd(&start_date_str)?;
    let end_date = match &query.end_date {
        Some(s) => parse_date_ymd(s)?,
        None => start_date + Duration::days(365),
    };
    if end_date < start_date {
        return Err(CoreError::Validation(
            "过运结束日期不能早于起始日期".to_string(),
        ));
    }

    let snap_date = query
        .transit_date
        .clone()
        .unwrap_or_else(|| start_date.format("%Y-%m-%d").to_string());
    let snap_time = query
        .transit_time
        .clone()
        .unwrap_or_else(|| "00:00:00".to_string());
    let snap_birth_proxy = BirthData {
        date: snap_date,
        time: snap_time,
        timezone: tz_spec.clone(),
        lat: validated_birth.lat,
        lon: validated_birth.lon,
        altitude: validated_birth.altitude,
        ayanamsa: validated_birth.ayanamsa,
        true_nodes: validated_birth.true_nodes.clone(),
        include_extended_metrics: None,
        ephemeris_path: validated_birth.ephemeris_path.clone(),
        strict_ephemeris: Some(FlexBool::Bool(validated_birth.strict_ephemeris)),
        jhora_compatibility: Some(validated_birth.jhora_compatibility.clone()),
        jhora_profile: Some(validated_birth.jhora_profile.clone()),
    };
    let validated_snap = validate_birth_data(&snap_birth_proxy)?;
    let tz_hours = validated_snap.timezone_hours;
    let snap_frac = (validated_snap.second as f64) + (validated_snap.microsecond as f64) / 1_000_000.0;
    let snap_utc = ephemeris::julday(
        validated_snap.year,
        validated_snap.month as i32,
        validated_snap.day as i32,
        (validated_snap.hour as f64)
            + (validated_snap.minute as f64) / 60.0
            + snap_frac / 3600.0
            - tz_hours,
        ffi::SE_GREG_CAL,
    );

    let start_utc = ephemeris::julday(
        start_date.year(),
        start_date.month() as i32,
        start_date.day() as i32,
        -tz_hours,
        ffi::SE_GREG_CAL,
    );
    let end_utc = ephemeris::julday(
        end_date.year(),
        end_date.month() as i32,
        end_date.day() as i32,
        24.0 - tz_hours,
        ffi::SE_GREG_CAL,
    );

    let include_sade_sati = query
        .include_sade_sati
        .as_ref()
        .map(FlexBool::parse_lenient)
        .unwrap_or(true);
    let include_double_transit = query
        .include_double_transit
        .as_ref()
        .map(FlexBool::parse_lenient)
        .unwrap_or(true);
    let include_ingresses = query
        .include_ingresses
        .as_ref()
        .map(FlexBool::parse_lenient)
        .unwrap_or(true);

    let target_houses: Vec<usize> = match &query.target_houses {
        Some(list) if !list.is_empty() => {
            for &h in list {
                if !(1..=12).contains(&h) {
                    return Err(CoreError::Validation(format!(
                        "目标宫位必须在 1..=12 之间，实际为 {h}"
                    )));
                }
            }
            list.clone()
        }
        _ => (1..=12).collect(),
    };

    let ingress_planet_ids: Vec<usize> = if include_ingresses {
        match &query.ingress_planets {
            Some(names) if !names.is_empty() => names
                .iter()
                .map(|n| planet_index_by_name(n))
                .collect::<Result<Vec<_>>>()?,
            _ => vec![4, 6, 7, 8], // 默认扫描慢行星：木、土、罗、计
        }
    } else {
        Vec::new()
    };

    let _guard = lock_engine();
    let (ctx, _ephe_guard, _birth_utc, natal_lagna_sign, natal_moon_lon, natal_moon_sign) =
        build_transit_context_and_natal_refs(&validated_birth, cfg)?;

    #[cfg(feature = "backend-open")]
    {
        let min_utc = snap_utc.min(start_utc);
        let max_utc = snap_utc.max(end_utc);
        check_transit_coverage(min_utc, max_utc)?;
    }

    let snapshot = build_snapshot(
        &ctx,
        snap_utc,
        tz_hours,
        natal_lagna_sign,
        natal_moon_lon,
        natal_moon_sign,
    )?;

    // 复用土星与木星的换座扫描结果，避免重复计算
    let need_saturn =
        include_sade_sati || include_double_transit || ingress_planet_ids.contains(&6);
    let need_jupiter = include_double_transit || ingress_planet_ids.contains(&4);

    let saturn_ingresses = if need_saturn {
        scan_planet_ingresses(&ctx, 6, start_utc, end_utc, tz_hours)?
    } else {
        Vec::new()
    };
    let jupiter_ingresses = if need_jupiter {
        scan_planet_ingresses(&ctx, 4, start_utc, end_utc, tz_hours)?
    } else {
        Vec::new()
    };

    let ingresses = if include_ingresses {
        let mut all = Vec::new();
        for &pid in &ingress_planet_ids {
            if pid == 4 {
                all.extend(jupiter_ingresses.iter().cloned());
            } else if pid == 6 {
                all.extend(saturn_ingresses.iter().cloned());
            } else {
                all.extend(scan_planet_ingresses(&ctx, pid, start_utc, end_utc, tz_hours)?);
            }
        }
        all.sort_by(|a, b| a.jd_utc.total_cmp(&b.jd_utc));
        Some(all)
    } else {
        None
    };

    let sade_sati = if include_sade_sati {
        Some(build_sade_sati_report(
            &ctx,
            natal_moon_lon,
            natal_moon_sign,
            start_utc,
            end_utc,
            tz_hours,
            &saturn_ingresses,
        )?)
    } else {
        None
    };

    let double_transit = if include_double_transit {
        Some(build_double_transit_report(
            &ctx,
            natal_lagna_sign,
            start_utc,
            end_utc,
            tz_hours,
            &target_houses,
            &jupiter_ingresses,
            &saturn_ingresses,
        )?)
    } else {
        None
    };

    Ok(TransitReport {
        snapshot,
        ingresses,
        sade_sati,
        double_transit,
    })
}
