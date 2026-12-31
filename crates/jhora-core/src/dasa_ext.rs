//! 大运系统（含 Vimsottari 三级运期和两种 D1 Chara）与太阳回归交运时钟。

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use ephemeris::ffi;
use serde::{Deserialize, Serialize};
use vedic_primitives::calendar::{
    count_rasis, house_planet_list, jd_to_gregorian, julian_day_number, BodyPosition, CivilDate,
    Place,
};
use vedic_primitives::constants::{
    AQUARIUS, ARIES, DEBILITATED_NEECHAM, DUAL_SIGNS, DhasaYearDuration, DrigType,
    EVEN_FOOTED_SIGNS, EXALTED_UCCHAM, FIXED_SIGNS, HOUSE_OWNERS, HOUSE_STRENGTHS_OF_PLANETS,
    JUPITER_ID, KALACHAKRA_DHASA_DURATION, KALACHAKRA_NAVAMSA, KETU_ID, MERCURY_ID, MOON_ID,
    MOOLA_TRIKONA_OF_PLANETS, MOVABLE_SIGNS, NARAYANA_KETU_EXCEPTION_PROGRESSION,
    NARAYANA_NORMAL_PROGRESSION, NARAYANA_SATURN_EXCEPTION_PROGRESSION, ODD_SIGNS, PISCES,
    RAHU_ID, SATURN_ID, SCORPIO, SUN_ID, TAURUS, VIMSOTTARI_YEARS, VIRGO,
};
use vedic_primitives::dasha as vp_dasha;
use vedic_primitives::drik;
use vedic_primitives::house;

use crate::config::ConfigResult;
use crate::ephemeris_compat::jhora8_delta_t_override;
use crate::error::{CoreError, Result};
use crate::planet_states::{d1_positions, dignity, is_home};
use crate::varga::SIGN_ABBR;

pub const NAKSHATRA_ABBR: [&str; 27] = [
    "Aswi", "Bhar", "Krit", "Rohi", "Mrig", "Ardr", "Puna", "Push", "Asre", "Magh", "PPha", "UPha",
    "Hast", "Chit", "Swat", "Visa", "Anu", "Jye", "Mool", "PSha", "USha", "Srav", "Dhan", "Sata",
    "PBha", "UBha", "Reva",
];

pub const PLANET_ABBR: [&str; 9] = [
    "Sun", "Moon", "Mars", "Merc", "Jup", "Ven", "Sat", "Rah", "Ket",
];

/// 单条大运主期/子期记录。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DashaRow {
    pub maha: String,
    pub antara: String,
    pub start: String,
    pub duration_years: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maha_pada: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub antara_pada: Option<String>,
}

/// Vimsottari 主期秒级起止时刻记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VimsottariMahaRow {
    pub maha: String,
    pub start: String,
    pub end: String,
}

/// Vimsottari 第三级运期（Pratyantardasha / PD）记录。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VimsottariPdRow {
    pub maha: String,
    pub antara: String,
    pub pratyantara: String,
    pub start: String,
    pub end: String,
    pub start_timestamp: String,
    pub end_timestamp: String,
    pub duration_years: f64,
    pub duration_days: f64,
}

/// Chara Dasha 计算流派。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CharaDashaMode {
    /// Parasara / JHora 默认派（按配置 `CharaDasaExaltationException` 决定是否应用旺+1/落-1调整）。
    Parasara,
    /// K.N. Rao 派（保留双守护星比较，不做旺/落 ±1 调整）。
    KnRao,
}

/// 太阳回归或定长年换算策略。
#[derive(Debug, Clone, Copy)]
pub enum YearAdvanceMode {
    Solar {
        sidereal: bool,
        jhora8: bool,
        true_pushya: bool,
        true_tropical: bool,
    },
    FixedDays(f64),
}

/// 大运年制设定。
#[derive(Debug, Clone, Copy)]
pub struct DashaYearSettings {
    pub year_id: i32,
    pub year_type: DhasaYearDuration,
    pub year_days: f64,
    pub advance: YearAdvanceMode,
}

fn format_start(y: i32, m: i32, d: i32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

fn sign_index(name: &str) -> Option<usize> {
    SIGN_ABBR.iter().position(|&s| s == name)
}

/// 将当地 JD 格式化为精确到整秒的 ISO-8601 时间戳（支持 `period_boundary` 首整秒进位）。
pub fn local_timestamp(jd: f64, period_boundary: bool) -> Result<String> {
    let (year, month, day, hour) = ephemeris::revjul(jd, ffi::SE_GREG_CAL);
    let mut seconds = (hour * 3600.0).round_ties_even() as i64;
    if period_boundary
        && ephemeris::julday(year, month, day, (seconds as f64) / 3600.0, ffi::SE_GREG_CAL) < jd
    {
        seconds += 1;
    }
    let base = NaiveDate::from_ymd_opt(year, month as u32, day as u32)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .ok_or_else(|| CoreError::Calculation(format!("无效日期: {year}-{month}-{day}")))?;
    let instant = base + Duration::seconds(seconds);
    Ok(instant.format("%Y-%m-%dT%H:%M:%S").to_string())
}

/// 按太阳回归尺度把小数年换算为本地 JD（Newton-Raphson 收敛至 1e-9°）。
pub fn advance_solar_years(
    origin_jd: f64,
    years: f64,
    timezone: f64,
    sidereal: bool,
    jhora8: bool,
    true_pushya: bool,
    true_tropical: bool,
) -> Result<f64> {
    let mut flags = ffi::SEFLG_SWIEPH | ffi::SEFLG_SPEED;
    if true_pushya {
        flags |= ffi::SEFLG_TRUEPOS | ffi::SEFLG_NONUT;
    } else if true_tropical {
        flags |= ffi::SEFLG_TRUEPOS;
    } else if sidereal {
        flags |= ffi::SEFLG_SIDEREAL;
    }

    let solar_state = |local_jd: f64| -> Result<(f64, f64)> {
        let utc = local_jd - timezone / 24.0;
        let delta = if jhora8 {
            jhora8_delta_t_override(utc)
        } else {
            None
        };
        let automatic = (delta.is_none() && jhora8).then_some(ffi::SE_DELTAT_AUTOMATIC);
        ephemeris::with_delta_t(automatic, || {
            let (values, _) = if let Some(d) = delta {
                ephemeris::calc(utc + d / 86400.0, ffi::SE_SUN, flags)?
            } else {
                ephemeris::calc_ut(utc, ffi::SE_SUN, flags)?
            };
            let mut longitude = values[0];
            if true_pushya {
                let (star, _, _) = if let Some(d) = delta {
                    ephemeris::fixstar("JHora8Asellus", utc + d / 86400.0, flags)?
                } else {
                    ephemeris::fixstar_ut("JHora8Asellus", utc, flags)?
                };
                longitude -= star[0] - 106.0;
            }
            let speed = values[3];
            if !longitude.is_finite() || !speed.is_finite() || speed == 0.0 {
                return Err(CoreError::Calculation(
                    "Swiss Ephemeris 返回无效的太阳状态".to_string(),
                ));
            }
            Ok((longitude, speed))
        })
    };

    let (origin_lon, _) = solar_state(origin_jd)?;
    let target_lon = (origin_lon + 360.0 * years).rem_euclid(360.0);
    let mean_year = if sidereal { 365.25636 } else { 365.24219 };
    let mut candidate = origin_jd + years * mean_year;
    for _ in 0..10 {
        let (lon, speed) = solar_state(candidate)?;
        let error = (lon - target_lon + 180.0).rem_euclid(360.0) - 180.0;
        candidate -= error / speed;
        if error.abs() <= 1e-9 {
            return Ok(candidate);
        }
    }
    Err(CoreError::Calculation(
        "JHora 太阳年边界在 10 次迭代后仍未收敛".to_string(),
    ))
}

impl DashaYearSettings {
    #[cfg(feature = "backend-open")]
    fn check_solar_span(&self, origin_jd: f64, timezone: f64, first: f64, last: f64) -> Result<()> {
        let YearAdvanceMode::Solar { sidereal, .. } = self.advance else {
            return Ok(());
        };
        let (start, end) = ephemeris::open::solar_coverage_jd()?;
        let mean_year = if sidereal { 365.25636 } else { 365.24219 };
        let utc = origin_jd - timezone / 24.0;
        let from = utc + first.min(0.0) * mean_year;
        let to = utc + last.max(0.0) * mean_year;
        if from < start || to > end {
            let date = |jd| {
                let (y, m, d, _) = jd_to_gregorian(jd);
                format_start(y, m, d)
            };
            return Err(CoreError::EphemerisConfig(format!(
                "太阳回归求解所需区间 {} 至 {} 超出 BSP 覆盖范围 {} 至 {}",
                date(from),
                date(to),
                date(start),
                date(end)
            )));
        }
        Ok(())
    }

    pub fn advance_years(&self, origin_jd: f64, years: f64, timezone: f64) -> Result<f64> {
        match self.advance {
            YearAdvanceMode::Solar {
                sidereal,
                jhora8,
                true_pushya,
                true_tropical,
            } => advance_solar_years(
                origin_jd,
                years,
                timezone,
                sidereal,
                jhora8,
                true_pushya,
                true_tropical,
            ),
            YearAdvanceMode::FixedDays(days) => Ok(origin_jd + years * days),
        }
    }
}

/// 从配置中提取 JHora `YearDefinition` 编号（末段整数）。
pub fn jhora_year_definition(cfg: &ConfigResult) -> Result<i32> {
    let raw = cfg
        .strings
        .get("YearDefinition")
        .or_else(|| cfg.numeric.get("YearDefinition"));
    match raw {
        None => Ok(7),
        Some(v) => {
            let s = v.display_raw();
            let last = s.split_whitespace().last().unwrap_or("");
            last.parse::<i32>().map_err(|_| {
                CoreError::Validation(format!("不支持的 JHora YearDefinition: {s:?}"))
            })
        }
    }
}

/// 解析大运年制与换算器。
pub fn dasha_year_settings(
    cfg: &ConfigResult,
    jd: f64,
    place: &Place,
    jhora8: bool,
    traditional: bool,
) -> Result<DashaYearSettings> {
    let year_id = if traditional {
        3
    } else {
        jhora_year_definition(cfg)?
    };
    let year_type = match year_id {
        3 => DhasaYearDuration::MeanSiderealYear,
        7 => DhasaYearDuration::MeanTropicalYear,
        other => DhasaYearDuration::from_i32(other).ok_or_else(|| {
            CoreError::Validation(format!("不支持的 JHora YearDefinition: {other}"))
        })?,
    };
    let year_days = drik::dhasa_year_duration(jd, place, year_type);
    let advance = if year_id == 3 {
        YearAdvanceMode::Solar {
            sidereal: true,
            jhora8,
            true_pushya: true,
            true_tropical: false,
        }
    } else if matches!(
        year_type,
        DhasaYearDuration::MeanTropicalYear | DhasaYearDuration::TrueTropicalYear
    ) {
        YearAdvanceMode::Solar {
            sidereal: false,
            jhora8,
            true_pushya: false,
            true_tropical: jhora8 && year_id == 7,
        }
    } else if matches!(
        year_type,
        DhasaYearDuration::MeanSiderealYear | DhasaYearDuration::TrueSiderealYear
    ) {
        YearAdvanceMode::Solar {
            sidereal: true,
            jhora8,
            true_pushya: false,
            true_tropical: false,
        }
    } else {
        YearAdvanceMode::FixedDays(year_days)
    };

    Ok(DashaYearSettings {
        year_id,
        year_type,
        year_days,
        advance,
    })
}

fn weighted_periods(
    order: &[usize],
    years: &[f64],
    subperiods: &[Vec<usize>],
    weights: Option<&[f64]>,
    names: &[&str],
    mut offset: f64,
    first_fraction: f64,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
) -> Result<Vec<DashaRow>> {
    let mut periods = Vec::new();
    for (i, &parent) in order.iter().enumerate() {
        let duration = years[parent] * if i == 0 { first_fraction } else { 1.0 };
        let children = &subperiods[i];
        let parts: Vec<f64> = children
            .iter()
            .map(|&p| weights.map(|w| w[p]).unwrap_or(1.0))
            .collect();
        let total: f64 = parts.iter().sum();
        let mut elapsed = 0.0_f64;
        for (&child, &part) in children.iter().zip(&parts) {
            let start = offset + duration * elapsed / total;
            periods.push((parent, child, start, duration * part / total));
            elapsed += part;
        }
        offset += duration;
    }
    #[cfg(feature = "backend-open")]
    if let (Some(first), Some(last)) = (periods.first(), periods.last()) {
        settings.check_solar_span(origin_jd, timezone, first.2, last.2)?;
    }
    let mut rows = Vec::with_capacity(periods.len());
    for (parent, child, start, duration_years) in periods {
        let start_jd = settings.advance_years(origin_jd, start, timezone)?;
        let (y, m, d, _) = jd_to_gregorian(start_jd);
        rows.push(DashaRow {
            maha: names[parent].to_string(),
            antara: names[child].to_string(),
            start: format_start(y, m, d),
            duration_years,
            maha_pada: None,
            antara_pada: None,
        });
    }
    Ok(rows)
}

/// 月宿大运统一计算（vimsottari / ashtottari / yogini / vimsottari_tribhagi）。
pub fn lunar_periods(
    moon: f64,
    system: &str,
    jhora_year_definition: Option<i32>,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
) -> Result<(Vec<DashaRow>, Vec<VimsottariMahaRow>)> {
    if system == "vimsottari" {
        let periods = vimsottari_periods(
            moon,
            jhora_year_definition,
            origin_jd,
            timezone,
            settings,
            false,
        )?;
        return Ok((periods.antara, periods.maha));
    }
    let moon_norm = moon.rem_euclid(360.0);
    let mansion = moon_norm * 27.0 / 360.0;
    let (cycle, weights, first, fraction, repeats, divisor): (Vec<usize>, Vec<f64>, usize, f64, usize, f64) =
        match system {
            "ashtottari" => {
                let cycle = vec![7, 5, 0, 1, 2, 3, 6, 4];
                let weights = vec![6.0, 15.0, 8.0, 17.0, 19.0, 21.0, 10.0, 12.0];
                let starts: [f64; 10] = [
                    -2.0, 2.0, 5.0, 9.0, 12.0, 16.0, 19.0, 22.0, 25.0, 29.0,
                ]
                .map(|i| i * 360.0 / 27.0);
                // bisect_right - 1
                let interval = starts.partition_point(|&s| s <= moon_norm) - 1;
                let start = starts[interval];
                let end = starts[interval + 1];
                let first = interval % cycle.len();
                let fraction = (moon_norm - start) / (end - start);
                (cycle, weights, first, fraction, 1, 1.0)
            }
            "yogini" => {
                let cycle = vec![1, 0, 4, 2, 3, 6, 5, 7];
                let weights = vec![2.0, 1.0, 4.0, 5.0, 3.0, 7.0, 6.0, 8.0];
                let first = ((mansion.floor() as usize) + 3) % cycle.len();
                (cycle, weights, first, mansion.rem_euclid(1.0), 3, 1.0)
            }
            "vimsottari_tribhagi" => {
                let cycle = VIMSOTTARI_YEARS.map(|(planet, _)| planet).to_vec();
                let mut weights = vec![0.0; cycle.len()];
                for (planet, years) in VIMSOTTARI_YEARS {
                    weights[planet] = f64::from(years);
                }
                let first = (mansion.floor() as usize) % cycle.len();
                (cycle, weights, first, mansion.rem_euclid(1.0), 3, 3.0)
            }
            _ => return Err(CoreError::Validation(format!("未知月宿大运 {system}"))),
        };

    let mut base_order = Vec::with_capacity(cycle.len());
    base_order.extend_from_slice(&cycle[first..]);
    base_order.extend_from_slice(&cycle[..first]);
    let mut order = Vec::with_capacity(cycle.len() * repeats);
    for _ in 0..repeats {
        order.extend_from_slice(&base_order);
    }

    let mut doubled = Vec::with_capacity(order.len() * 2);
    doubled.extend_from_slice(&order);
    doubled.extend_from_slice(&order);
    let children: Vec<Vec<usize>> = (0..order.len())
        .map(|i| doubled[i..i + cycle.len()].to_vec())
        .collect();

    let years: Vec<f64> = weights.iter().map(|&w| w / divisor).collect();
    let offset = -fraction * years[order[0]];
    let rows = weighted_periods(
        &order,
        &years,
        &children,
        Some(&weights),
        &PLANET_ABBR,
        offset,
        1.0,
        origin_jd,
        timezone,
        settings,
    )?;

    Ok((rows, Vec::new()))
}

pub(crate) struct VimsottariPeriods {
    pub maha: Vec<VimsottariMahaRow>,
    pub antara: Vec<DashaRow>,
    pub pd: Vec<VimsottariPdRow>,
}

/// 主运、子运和三级运共用同一条当地时间轴。用 1/120² 年作整数单位，
/// 避免逐段累加小数年后，在午夜或半秒边界将同一时刻舍入到不同日期。
pub(crate) fn vimsottari_periods(
    moon: f64,
    jhora_year_definition: Option<i32>,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
    include_pd: bool,
) -> Result<VimsottariPeriods> {
    const CYCLE: u32 = 120;
    const UNITS_PER_YEAR: u32 = CYCLE * CYCLE;
    let mansion = moon.rem_euclid(360.0) * 27.0 / 360.0;
    let mut order = VIMSOTTARI_YEARS;
    order.rotate_left(mansion.floor() as usize % VIMSOTTARI_YEARS.len());
    let offset = -mansion.fract() * f64::from(order[0].1);
    #[cfg(feature = "backend-open")]
    settings.check_solar_span(origin_jd, timezone, offset, offset + f64::from(CYCLE))?;

    let boundary = |units: u32| -> Result<(f64, String)> {
        let years = offset + f64::from(units) / f64::from(UNITS_PER_YEAR);
        let mut jd = settings.advance_years(origin_jd, years, timezone)?;
        if jhora_year_definition == Some(3) && years != 0.0 {
            let seconds = if years < 0.0 { 0.14 } else { 0.68 };
            jd += seconds / 86400.0;
        }
        let round_up = !matches!(jhora_year_definition, Some(3) | Some(7));
        Ok((jd, local_timestamp(jd, round_up)?))
    };

    let mut maha = Vec::with_capacity(9);
    let mut antara = Vec::with_capacity(81);
    let mut pd = Vec::with_capacity(if include_pd { 729 } else { 0 });
    let date = |ts: &str| ts.split_once('T').map_or(ts, |(date, _)| date).to_string();
    let mut elapsed = 0;
    let (mut jd, mut timestamp) = boundary(elapsed)?;
    for (i, &(m, m_years)) in order.iter().enumerate() {
        let maha_start = timestamp.clone();
        for j in 0..order.len() {
            let (a, a_years) = order[(i + j) % order.len()];
            let weight = m_years * a_years;
            antara.push(DashaRow {
                maha: PLANET_ABBR[m].to_string(),
                antara: PLANET_ABBR[a].to_string(),
                start: date(&timestamp),
                duration_years: f64::from(weight) / f64::from(CYCLE),
                maha_pada: None,
                antara_pada: None,
            });
            if include_pd {
                for k in 0..order.len() {
                    let (p, p_years) = order[(i + j + k) % order.len()];
                    let units = weight * p_years;
                    elapsed += units;
                    let (next_jd, next_timestamp) = boundary(elapsed)?;
                    pd.push(VimsottariPdRow {
                        maha: PLANET_ABBR[m].to_string(),
                        antara: PLANET_ABBR[a].to_string(),
                        pratyantara: PLANET_ABBR[p].to_string(),
                        start: date(&timestamp),
                        end: date(&next_timestamp),
                        start_timestamp: timestamp,
                        end_timestamp: next_timestamp.clone(),
                        duration_years: f64::from(units) / f64::from(UNITS_PER_YEAR),
                        duration_days: next_jd - jd,
                    });
                    (jd, timestamp) = (next_jd, next_timestamp);
                }
            } else {
                elapsed += weight * CYCLE;
                (jd, timestamp) = boundary(elapsed)?;
            }
        }
        maha.push(VimsottariMahaRow {
            maha: PLANET_ABBR[m].to_string(),
            start: maha_start,
            end: timestamp.clone(),
        });
    }
    Ok(VimsottariPeriods { maha, antara, pd })
}

/// 计算 Vimsottari 第三级运期（Pratyantardasha，共 729 段）。
pub fn vimsottari_pratyantardasa(
    moon: f64,
    jhora_year_definition: Option<i32>,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
) -> Result<Vec<VimsottariPdRow>> {
    let periods = vimsottari_periods(
        moon,
        jhora_year_definition,
        origin_jd,
        timezone,
        settings,
        true,
    )?;
    Ok(periods.pd)
}

/// Chara Dasha 单宫大运年限（支持是否启用旺+1/落-1例外）。
pub fn chara_duration_for_owner(
    sign: usize,
    owner: usize,
    positions: &[BodyPosition],
    exaltation_exception: bool,
) -> f64 {
    if exaltation_exception {
        narayana_duration_for_owner(sign, owner, positions)
    } else {
        years_to_owner(sign, positions[owner + 1].sign) as f64
    }
}

// 天蝎和水瓶的两个共主中，先取在本宫之外、同宫行星更多的一方。
// 同数时，Parasara 按活动、固定、双体的顺序，再比较给出的年数。
// K.N. Rao 则比较宫内度数，包括交点在内都按原始度数比较。
fn chara_owner(sign: usize, mode: CharaDashaMode, positions: &[BodyPosition]) -> usize {
    let primary = HOUSE_OWNERS[sign];
    let node = match sign {
        SCORPIO => KETU_ID,
        AQUARIUS => RAHU_ID,
        _ => return primary,
    };
    let a = positions[primary + 1];
    let b = positions[node + 1];
    if a.sign == b.sign || b.sign == sign {
        return primary;
    }
    if a.sign == sign {
        return node;
    }
    let count = |s| positions[1..=9].iter().filter(|p| p.sign == s).count();
    let rank = count(a.sign).cmp(&count(b.sign)).then_with(|| match mode {
        CharaDashaMode::Parasara => {
            let modality = |s| {
                if MOVABLE_SIGNS.contains(&s) {
                    2
                } else if FIXED_SIGNS.contains(&s) {
                    1
                } else {
                    0
                }
            };
            modality(a.sign).cmp(&modality(b.sign)).then_with(|| {
                let years = |owner| chara_duration_for_owner(sign, owner, positions, false);
                years(primary).total_cmp(&years(node))
            })
        }
        CharaDashaMode::KnRao => a.degree.total_cmp(&b.degree),
    });
    if rank.is_lt() {
        node
    } else {
        primary
    }
}

/// JHora 8 的 D1 Chara 从上升星座起运。Parasara 两轮共 24 主期，
/// K.N. Rao 一轮 12 主期。每主期保留 12 个子期，包括原表中的零年主期。
pub fn chara_periods(
    positions: &[BodyPosition],
    mode: CharaDashaMode,
    exaltation_exception: bool,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
) -> Result<Vec<DashaRow>> {
    if positions.len() < 10 || positions[..10].iter().any(|p| p.sign >= 12) {
        return Err(CoreError::Validation(
            "Chara Dasha 需要上升点及九曜的有效星座".into(),
        ));
    }
    let step = |sign: usize| {
        if EVEN_FOOTED_SIGNS.contains(&((sign + 8) % 12)) {
            11
        } else {
            1
        }
    };
    let asc = positions[0].sign;
    let order: [usize; 12] = std::array::from_fn(|i| (asc + step(asc) * i) % 12);
    let apply_ex = mode == CharaDashaMode::Parasara && exaltation_exception;
    let years: [f64; 12] = std::array::from_fn(|sign| {
        let owner = chara_owner(sign, mode, positions);
        chara_duration_for_owner(sign, owner, positions, apply_ex)
    });
    let children: Vec<Vec<usize>> = order
        .iter()
        .map(|&parent| match mode {
            CharaDashaMode::Parasara => drig_antara_order(parent, positions),
            CharaDashaMode::KnRao => (1..=12).map(|i| (parent + step(parent) * i) % 12).collect(),
        })
        .collect();
    let round = |durations: &[f64], offset| {
        weighted_periods(
            &order, durations, &children, None, &SIGN_ABBR, offset, 1.0, origin_jd, timezone,
            settings,
        )
    };
    let mut rows = round(&years, 0.0)?;
    if mode == CharaDashaMode::Parasara {
        let remaining = years.map(|y| 12.0 - y);
        rows.extend(round(&remaining, years.iter().sum())?);
    }
    Ok(rows)
}

fn years_to_owner(sign: usize, owner_house: usize) -> usize {
    if owner_house == sign {
        12
    } else if EVEN_FOOTED_SIGNS.contains(&sign) {
        count_rasis(owner_house, sign) - 1
    } else {
        count_rasis(sign, owner_house) - 1
    }
}

fn narayana_duration_for_owner(sign: usize, owner: usize, positions: &[BodyPosition]) -> f64 {
    let owner_house = positions[owner + 1].sign;
    let owner_in_sign = sign == owner_house;
    let mut duration = years_to_owner(sign, owner_house) as isize;

    if owner <= SATURN_ID {
        let dig = HOUSE_STRENGTHS_OF_PLANETS[owner][owner_house];
        let mercury_exalted = owner == MERCURY_ID && owner_house == VIRGO;
        if !owner_in_sign && (dig == EXALTED_UCCHAM || mercury_exalted) {
            duration += 1;
        } else if dig == DEBILITATED_NEECHAM {
            duration -= 1;
        }
    } else if owner == RAHU_ID {
        if owner_house == TAURUS {
            duration += 1;
        } else if owner_house == SCORPIO {
            duration -= 1;
        }
    } else if owner == KETU_ID {
        if owner_house == SCORPIO {
            duration += 1;
        } else if owner_house == TAURUS {
            duration -= 1;
        }
    }
    duration as f64
}

fn cmp_owner_rank(
    sign: usize,
    planet: usize,
    positions: &[BodyPosition],
    houses: &[String; 12],
) -> (usize, usize, bool, usize, i64, i32, i64) {
    let place = positions[planet + 1].sign;
    let occupants: Vec<usize> = (0..9).filter(|&p| positions[p + 1].sign == place).collect();
    let aspects = house::aspected_planets_of_raasi(houses, place);
    let relevant = [MERCURY_ID, JUPITER_ID, HOUSE_OWNERS[place]];
    let support = relevant
        .iter()
        .filter(|&&p| occupants.contains(&p) || aspects.contains(&p))
        .count();
    let modality = if DUAL_SIGNS.contains(&place) {
        2
    } else if FIXED_SIGNS.contains(&place) {
        1
    } else {
        0
    };
    let years = narayana_duration_for_owner(sign, planet, positions) as i64;
    let deg_bits = positions[planet + 1].degree.to_bits() as i64;
    (
        occupants.len(),
        support,
        dignity(planet, place) == 1,
        modality,
        years,
        HOUSE_STRENGTHS_OF_PLANETS[planet][place],
        deg_bits,
    )
}

/// 天蝎/水瓶大运共主选择。
pub fn jhora_dasha_owner(sign: usize, positions: &[BodyPosition]) -> usize {
    let primary = HOUSE_OWNERS[sign % 12];
    let node = match sign % 12 {
        SCORPIO => KETU_ID,
        AQUARIUS => RAHU_ID,
        _ => return primary,
    };

    let p_sign = positions[primary + 1].sign;
    let n_sign = positions[node + 1].sign;
    if p_sign != n_sign {
        if p_sign == sign {
            return node;
        }
        if n_sign == sign {
            return primary;
        }
    } else if sign == AQUARIUS {
        return if dignity(node, n_sign) == 1 {
            node
        } else {
            primary
        };
    }

    let houses = house_planet_list(positions);
    let r_prim = cmp_owner_rank(sign, primary, positions, &houses);
    let r_node = cmp_owner_rank(sign, node, positions, &houses);
    // Python max((primary, node)): 严格大于时才选 node，平局保留 primary。
    // degree 字段需按浮点大小比较而非位序（所有 degree >= 0.0，IEEE754 正数位序单调一致）
    if r_node > r_prim {
        node
    } else {
        primary
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SignStrengthKey {
    occ_len: usize,
    moola_no_deb: bool,
    moola_has_ex: bool,
    support: usize,
    has_ex: bool,
    no_deb: bool,
    opp_parity: bool,
    degree: f64,
}

impl SignStrengthKey {
    fn cmp_key(&self, other: &Self) -> std::cmp::Ordering {
        self.occ_len
            .cmp(&other.occ_len)
            .then_with(|| self.moola_no_deb.cmp(&other.moola_no_deb))
            .then_with(|| self.moola_has_ex.cmp(&other.moola_has_ex))
            .then_with(|| self.support.cmp(&other.support))
            .then_with(|| self.has_ex.cmp(&other.has_ex))
            .then_with(|| self.no_deb.cmp(&other.no_deb))
            .then_with(|| self.opp_parity.cmp(&other.opp_parity))
            .then_with(|| self.degree.total_cmp(&other.degree))
    }
}

fn dasha_sign_strength(
    sign: usize,
    owner: usize,
    positions: &[BodyPosition],
    houses: &[String; 12],
    moola: bool,
) -> SignStrengthKey {
    let occupants: Vec<usize> = (0..9).filter(|&p| positions[p + 1].sign == sign).collect();
    let mut lords = vec![HOUSE_OWNERS[sign]];
    if sign == SCORPIO {
        lords.push(KETU_ID);
    } else if sign == AQUARIUS {
        lords.push(RAHU_ID);
    }
    let mut supported = occupants.clone();
    supported.extend(house::aspected_planets_of_raasi(houses, sign));
    let mut support = 0usize;
    if supported.contains(&MERCURY_ID) {
        support += 1;
    }
    if supported.contains(&JUPITER_ID) {
        support += 1;
    }
    if lords.iter().any(|l| supported.contains(l)) {
        support += 1;
    }
    let dignities: Vec<i32> = occupants.iter().map(|&p| dignity(p, sign)).collect();
    let has_ex = dignities.contains(&1);
    let no_deb = !dignities.contains(&-1);
    let owner_pos = positions[owner + 1];
    let mut degree = owner_pos.degree;
    if owner == RAHU_ID || owner == KETU_ID {
        degree = 30.0 - degree;
    }
    SignStrengthKey {
        occ_len: occupants.len(),
        moola_no_deb: if moola { no_deb } else { false },
        moola_has_ex: if moola { has_ex } else { false },
        support,
        has_ex,
        no_deb,
        opp_parity: (owner_pos.sign % 2) != (sign % 2),
        degree,
    }
}

fn jhora_stronger_opposite_sign(parent: usize, positions: &[BodyPosition]) -> usize {
    let opposite = (parent + 6) % 12;
    let houses = house_planet_list(positions);
    let o_left = jhora_dasha_owner(parent, positions);
    let o_right = jhora_dasha_owner(opposite, positions);
    let left = dasha_sign_strength(parent, o_left, positions, &houses, false);
    let right = dasha_sign_strength(opposite, o_right, positions, &houses, false);
    match left.cmp_key(&right) {
        std::cmp::Ordering::Greater => parent,
        std::cmp::Ordering::Less => opposite,
        std::cmp::Ordering::Equal => house::stronger_rasi_from_positions(positions, parent, opposite),
    }
}

fn kalachakra_periods(
    moon: f64,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
) -> Result<Vec<DashaRow>> {
    let position = moon.rem_euclid(360.0) * 108.0 / 360.0;
    let years: Vec<f64> = KALACHAKRA_DHASA_DURATION.iter().map(|&y| y as f64).collect();
    let sign = |index: usize| -> usize { KALACHAKRA_NAVAMSA[index / 4][index % 4] };
    let label = |index: usize| -> String { format!("{}{}", NAKSHATRA_ABBR[index / 4], index % 4 + 1) };

    let base_idx = position.floor() as usize;
    let parents: Vec<usize> = (0..9).map(|i| (base_idx + i) % 108).collect();
    let mut children_idx: Vec<Vec<usize>> = Vec::with_capacity(9);
    for &parent in &parents {
        let start = (parent % 12) * 9;
        if parent % 24 < 12 {
            children_idx.push((0..9).map(|i| start + i).collect());
        } else {
            children_idx.push(
                (0..9)
                    .map(|i| (71_isize - (start as isize) - (i as isize)).rem_euclid(108) as usize)
                    .collect(),
            );
        }
    }
    let order: Vec<usize> = parents.iter().map(|&idx| sign(idx)).collect();
    let child_signs: Vec<Vec<usize>> = children_idx
        .iter()
        .map(|grp| grp.iter().map(|&idx| sign(idx)).collect())
        .collect();

    let offset = -(position.rem_euclid(1.0)) * years[order[0]];
    let mut rows = weighted_periods(
        &order,
        &years,
        &child_signs,
        Some(&years),
        &SIGN_ABBR,
        offset,
        1.0,
        origin_jd,
        timezone,
        settings,
    )?;

    for (i, row) in rows.iter_mut().enumerate() {
        let group = i / 9;
        let idx = i % 9;
        row.maha_pada = Some(label(parents[group]));
        row.antara_pada = Some(label(children_idx[group][idx]));
    }
    Ok(rows)
}

fn moola_years(planet: usize, sign: usize, no_correction: bool) -> f64 {
    let base = VIMSOTTARI_YEARS
        .iter()
        .find(|&&(p, _)| p == planet)
        .map(|&(_, y)| y as isize)
        .unwrap_or(0);
    let root = match planet {
        RAHU_ID => AQUARIUS,
        KETU_ID => SCORPIO,
        _ => MOOLA_TRIKONA_OF_PLANETS[planet],
    };
    if sign == root {
        return (if no_correction { base } else { (base - 12).abs() }) as f64;
    }
    let distance = ((root as isize - sign as isize).rem_euclid(12)) as isize;
    let val = (base - distance - dignity(planet, sign) as isize).abs();
    (if val == 0 { base } else { val }) as f64
}

fn moola_periods(
    signs: &[usize; 9],
    degrees: &[f64; 9],
    ascendant: usize,
    positions: &[BodyPosition],
    owners: &[usize; 12],
    houses: &[String; 12],
    cfg: &ConfigResult,
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
) -> Result<Vec<DashaRow>> {
    let mut candidates = Vec::new();
    for (key, sign) in [
        ("LagnaUsedInMoolaDasa", ascendant),
        ("SunUsedInMoolaDasa", signs[SUN_ID]),
        ("MoonUsedInMoolaDasa", signs[MOON_ID]),
    ] {
        if cfg.get_bool_option(key, true) {
            candidates.push(sign);
        }
    }
    if candidates.is_empty() {
        return Err(CoreError::Validation(
            "Moola Dasa 至少需要启用一个起点".to_string(),
        ));
    }

    let seed_key = |s: usize| {
        let count = signs.iter().filter(|&&ps| ps == s).count();
        let is_asc = s == ascendant;
        let str_key = dasha_sign_strength(s, owners[s], positions, houses, true);
        (count, is_asc, str_key)
    };
    let mut seed = candidates[0];
    let mut best = seed_key(seed);
    for &cand in &candidates[1..] {
        let k = seed_key(cand);
        let ord = k
            .0
            .cmp(&best.0)
            .then_with(|| k.1.cmp(&best.1))
            .then_with(|| k.2.cmp_key(&best.2));
        if ord == std::cmp::Ordering::Greater {
            seed = cand;
            best = k;
        }
    }

    let direction: isize = if ODD_SIGNS.contains(&seed) { 1 } else { -1 };
    let rank_planet = |planet: usize| {
        let sign = signs[planet];
        let group = (direction * (sign as isize - seed as isize)).rem_euclid(3);
        let own = is_home(planet, sign) || MOOLA_TRIKONA_OF_PLANETS[planet] == sign;
        let str_key = dasha_sign_strength(sign, owners[sign], positions, houses, true);
        (-group, str_key, dignity(planet, sign), own, degrees[planet])
    };

    let mut order: Vec<usize> = (0..9).collect();
    order.sort_by(|&a, &b| {
        let ra = rank_planet(a);
        let rb = rank_planet(b);
        rb.0.cmp(&ra.0)
            .then_with(|| rb.1.cmp_key(&ra.1))
            .then_with(|| rb.2.cmp(&ra.2))
            .then_with(|| rb.3.cmp(&ra.3))
            .then_with(|| rb.4.total_cmp(&ra.4))
    });

    let no_corr = cfg.get_bool_option("MoolaDasaNoCorrectionInMoolaTrikona", false);
    let years: Vec<f64> = (0..9).map(|p| moola_years(p, signs[p], no_corr)).collect();
    let children: Vec<Vec<usize>> = (0..9)
        .map(|i| {
            let mut c = Vec::with_capacity(9);
            c.extend_from_slice(&order[i..]);
            c.extend_from_slice(&order[..i]);
            c
        })
        .collect();

    weighted_periods(
        &order,
        &years,
        &children,
        Some(&years),
        &PLANET_ABBR,
        0.0,
        1.0,
        origin_jd,
        timezone,
        settings,
    )
}

fn format_vp_rows(
    rows: &[vp_dasha::DashaPeriodRow],
    origin_jd: f64,
    timezone: f64,
    settings: &DashaYearSettings,
    max_rows: Option<usize>,
) -> Result<Vec<DashaRow>> {
    let rows = &rows[..max_rows.unwrap_or(rows.len()).min(rows.len())];
    let offset = |item: &vp_dasha::DashaPeriodRow| {
        let raw_start_jd = julian_day_number(
            CivilDate {
                year: item.start.0,
                month: item.start.1,
                day: item.start.2,
            },
            item.start.3,
            0.0,
            0.0,
        );
        (raw_start_jd - origin_jd) / settings.year_days
    };
    #[cfg(feature = "backend-open")]
    if let Some(last) = rows.last() {
        settings.check_solar_span(origin_jd, timezone, 0.0, offset(last))?;
    }
    let mut formatted = Vec::new();
    for item in rows {
        let display_jd = settings.advance_years(origin_jd, offset(item), timezone)?;
        let (y, m, d, _) = jd_to_gregorian(display_jd);
        formatted.push(DashaRow {
            maha: SIGN_ABBR[item.maha % 12].to_string(),
            antara: SIGN_ABBR[item.antara % 12].to_string(),
            start: format_start(y, m, d),
            duration_years: item.duration_years,
            maha_pada: None,
            antara_pada: None,
        });
    }
    Ok(formatted)
}

// Drig 和 Parasara Chara 的子运从本宫与对宫中较强的一方开始。
// 活动宫逐宫，固定宫隔五宫，双体宫分三组、组内隔三宫。
fn drig_antara_order(parent: usize, positions: &[BodyPosition]) -> Vec<usize> {
    let seed = jhora_stronger_opposite_sign(parent, positions);
    let step = if ODD_SIGNS.contains(&parent) { 1 } else { 11 };
    (0..12)
        .map(|i| {
            let offset = if MOVABLE_SIGNS.contains(&parent) {
                i
            } else if FIXED_SIGNS.contains(&parent) {
                5 * i
            } else {
                4 * (i / 4) + 3 * (i % 4)
            };
            (seed + step * offset) % 12
        })
        .collect()
}

fn align_drigdasa(rows: &mut [DashaRow], positions: &[BodyPosition]) {
    let mut i = 0;
    while i < rows.len() {
        let parent_name = rows[i].maha.clone();
        let mut end = i + 1;
        while end < rows.len() && rows[end].maha == parent_name {
            end += 1;
        }
        if let Some(parent) = sign_index(&parent_name) {
            let order = drig_antara_order(parent, positions);
            let group = &mut rows[i..end];
            for (row, &sgn) in group.iter_mut().zip(&order) {
                row.antara = SIGN_ABBR[sgn].to_string();
            }
        }
        i = end;
    }
}

fn align_shoola(rows: &mut [DashaRow], positions: &[BodyPosition]) {
    let seed = jhora_stronger_opposite_sign(positions[0].sign, positions);
    let mut i = 0;
    let mut group_idx = 0usize;
    while i < rows.len() {
        let parent_name = rows[i].maha.clone();
        let mut end = i + 1;
        while end < rows.len() && rows[end].maha == parent_name {
            end += 1;
        }
        let parent = (seed + group_idx) % 12;
        let stronger = jhora_stronger_opposite_sign(parent, positions);
        for (idx, row) in rows[i..end].iter_mut().enumerate() {
            row.maha = SIGN_ABBR[parent].to_string();
            row.antara = SIGN_ABBR[(stronger + idx) % 12].to_string();
        }
        group_idx += 1;
        i = end;
    }
}

fn rebuild_niryana_shoola(
    rows: &mut [DashaRow],
    origin_jd: f64,
    timezone: f64,
    positions: &[BodyPosition],
    settings: &DashaYearSettings,
) -> Result<()> {
    let asc = positions[0].sign;
    let second = (asc + 1) % 12;
    let dasha_seed = jhora_stronger_opposite_sign(second, positions);
    let mut dasha_dir: isize = if ODD_SIGNS.contains(&dasha_seed) { 1 } else { -1 };
    if positions[KETU_ID + 1].sign == dasha_seed {
        dasha_dir = -dasha_dir;
    } else if positions[SATURN_ID + 1].sign == dasha_seed {
        dasha_dir = 1;
    }

    let major: [usize; 12] =
        std::array::from_fn(|i| (dasha_seed as isize + dasha_dir * (i as isize)).rem_euclid(12) as usize);

    let mut groups_bounds: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let name = rows[i].maha.clone();
        let mut end = i + 1;
        while end < rows.len() && rows[end].maha == name {
            end += 1;
        }
        groups_bounds.push((i, end));
        i = end;
    }

    let mut offset_years = 0.0_f64;
    for ((start_idx, end_idx), &parent) in groups_bounds.into_iter().zip(&major) {
        let stronger = jhora_stronger_opposite_sign(parent, positions);
        let owner = jhora_dasha_owner(stronger, positions);
        let seed = positions[owner + 1].sign;
        let mut dir: isize = if ODD_SIGNS.contains(&seed) { 1 } else { -1 };
        if positions[KETU_ID + 1].sign == stronger {
            dir = -dir;
        } else if positions[SATURN_ID + 1].sign == stronger {
            dir = 1;
        }
        let duration = if FIXED_SIGNS.contains(&parent) {
            8.0
        } else if DUAL_SIGNS.contains(&parent) {
            9.0
        } else {
            7.0
        };
        let child_duration = duration / 12.0;
        for (idx, row) in rows[start_idx..end_idx].iter_mut().enumerate() {
            let start_jd = settings.advance_years(
                origin_jd,
                offset_years + (idx as f64) * child_duration,
                timezone,
            )?;
            let (y, m, d, _) = jd_to_gregorian(start_jd);
            row.maha = SIGN_ABBR[parent].to_string();
            row.antara = SIGN_ABBR[(seed as isize + dir * (idx as isize)).rem_euclid(12) as usize]
                .to_string();
            row.start = format_start(y, m, d);
            row.duration_years = child_duration;
        }
        offset_years += duration;
    }
    Ok(())
}

fn maha_sequence(rows: &[DashaRow]) -> Vec<String> {
    let mut seq = Vec::new();
    for row in rows {
        if seq.last().map(String::as_str) != Some(row.maha.as_str()) {
            seq.push(row.maha.clone());
        }
    }
    seq
}

/// 计算扩展大运及对应 `*_maha_sequence`，返回可直接序列化的 JSON 映射。
pub fn compute_extended_dasas(
    jd: f64,
    place: &Place,
    dob: CivilDate,
    tob: (f64, f64, f64),
    longitudes: &BTreeMap<String, f64>,
    cfg: &ConfigResult,
    settings: &DashaYearSettings,
) -> Result<BTreeMap<String, serde_json::Value>> {
    let positions = d1_positions(longitudes);
    let asc = positions[0].sign;
    let signs: [usize; 9] = std::array::from_fn(|p| positions[p + 1].sign);
    let degrees: [f64; 9] = std::array::from_fn(|p| {
        if p <= SATURN_ID {
            positions[p + 1].degree
        } else {
            30.0 - positions[p + 1].degree
        }
    });
    let saturn = signs[SATURN_ID];
    let ketu = signs[KETU_ID];
    let owners: [usize; 12] = std::array::from_fn(|s| jhora_dasha_owner(s, &positions));
    let stronger: [usize; 12] =
        std::array::from_fn(|s| jhora_stronger_opposite_sign(s, &positions));
    let years: Vec<f64> = (0..12)
        .map(|s| narayana_duration_for_owner(s, owners[s], &positions))
        .collect();

    let direction = |start: usize, reference: usize| -> isize {
        let step: isize = if ODD_SIGNS.contains(&start) { 1 } else { -1 };
        if reference == ketu {
            -step
        } else if reference == saturn {
            1
        } else {
            step
        }
    };

    let build_children = |order: &[usize], from_owner: bool| -> Vec<Vec<usize>> {
        order
            .iter()
            .map(|&parent| {
                let reference = stronger[parent];
                let start = if from_owner {
                    signs[owners[reference]]
                } else {
                    reference
                };
                let step = direction(start, reference);
                (0..12)
                    .map(|i| (start as isize + step * i).rem_euclid(12) as usize)
                    .collect()
            })
            .collect()
    };

    let houses = house_planet_list(&positions);

    // 1. Lagna Kendradi Rasi Dasa
    let seed = stronger[asc];
    let step = direction(seed, seed);
    let kendras = house::kendras();
    let mut kendradi = Vec::with_capacity(12);
    for grp in &kendras[..3] {
        for &offset in grp {
            kendradi.push((seed as isize + step * ((offset as isize) - 1)).rem_euclid(12) as usize);
        }
    }

    // 2. Narayana Dasa
    let narayana_prog = if seed == saturn {
        NARAYANA_SATURN_EXCEPTION_PROGRESSION[seed]
    } else if seed == ketu {
        NARAYANA_KETU_EXCEPTION_PROGRESSION[seed]
    } else {
        NARAYANA_NORMAL_PROGRESSION[seed]
    };

    // 3. Sudasa
    let sree_lon = longitudes.get("Sree Lagna").copied().unwrap_or(0.0).rem_euclid(360.0);
    let sree_sign = ((sree_lon / 30.0).floor() as usize) % 12;
    let sree_deg = sree_lon.rem_euclid(30.0);
    let sudasa_step = direction(sree_sign, sree_sign);
    let mut sudasa = Vec::with_capacity(12);
    let mut previous: Option<usize> = None;
    for group in 0..3 {
        let mut cands: Vec<usize> = ((sree_sign + group) % 3..12).step_by(3).collect();
        if previous == Some(PISCES) && signs.iter().filter(|&&s| s == ARIES).count() >= 2 {
            cands.remove(0);
        }
        let mut best_cand = cands[0];
        let mut best_key = dasha_sign_strength(best_cand, owners[best_cand], &positions, &houses, false);
        for &cand in &cands[1..] {
            let k = dasha_sign_strength(cand, owners[cand], &positions, &houses, false);
            if k.cmp_key(&best_key) == std::cmp::Ordering::Greater {
                best_cand = cand;
                best_key = k;
            }
        }
        previous = Some(best_cand);
        for i in 0..4 {
            sudasa.push((best_cand as isize + sudasa_step * 3 * i).rem_euclid(12) as usize);
        }
    }

    let tz = place.timezone;
    let table_error = |name: &'static str| {
        move |error: CoreError| CoreError::Calculation(format!("{name}: {error}"))
    };
    let mut tables: BTreeMap<String, Vec<DashaRow>> = BTreeMap::new();

    tables.insert(
        "lagna_kendradi".to_string(),
        weighted_periods(
            &kendradi,
            &years,
            &build_children(&kendradi, true),
            None,
            &SIGN_ABBR,
            0.0,
            1.0,
            jd,
            tz,
            settings,
        )
        .map_err(table_error("lagna_kendradi"))?,
    );
    tables.insert(
        "narayana".to_string(),
        weighted_periods(
            &narayana_prog,
            &years,
            &build_children(&narayana_prog, true),
            None,
            &SIGN_ABBR,
            0.0,
            1.0,
            jd,
            tz,
            settings,
        )
        .map_err(table_error("narayana"))?,
    );
    tables.insert(
        "sudasa".to_string(),
        weighted_periods(
            &sudasa,
            &years,
            &build_children(&sudasa, false),
            None,
            &SIGN_ABBR,
            0.0,
            1.0 - sree_deg / 30.0,
            jd,
            tz,
            settings,
        )
        .map_err(table_error("sudasa"))?,
    );

    let moola_rows = moola_periods(
        &signs, &degrees, asc, &positions, &owners, &houses, cfg, jd, tz, settings,
    )
    .map_err(table_error("moola"))?;
    tables.insert("moola".to_string(), moola_rows);

    let moon_lon = (positions[MOON_ID + 1].sign as f64) * 30.0 + positions[MOON_ID + 1].degree;
    tables.insert(
        "kalachakra".to_string(),
        kalachakra_periods(moon_lon, jd, tz, settings).map_err(table_error("kalachakra"))?,
    );
    tables.insert(
        "yogini".to_string(),
        lunar_periods(moon_lon, "yogini", None, jd, tz, settings)
            .map_err(table_error("yogini"))?
            .0,
    );
    tables.insert(
        "vimsottari_tribhagi".to_string(),
        lunar_periods(moon_lon, "vimsottari_tribhagi", None, jd, tz, settings)
            .map_err(table_error("vimsottari_tribhagi"))?
            .0,
    );

    // Drig Dasa
    let raw = vp_dasha::drig_dhasa_antardhasa(jd, place, DrigType::PvrPaper, settings.year_type)
        .map_err(|e| CoreError::Calculation(format!("drigdasa: {e}")))?;
    let mut drig_rows =
        format_vp_rows(&raw, jd, tz, settings, Some(144)).map_err(table_error("drigdasa"))?;
    align_drigdasa(&mut drig_rows, &positions);
    tables.insert("drigdasa".to_string(), drig_rows);

    // Shoola Dasa
    let raw =
        vp_dasha::shoola_dhasa_bhukthi(dob, tob.0, tob.1, tob.2, place, 1, settings.year_type)
            .map_err(|e| CoreError::Calculation(format!("shoola: {e}")))?;
    let mut shoola_rows =
        format_vp_rows(&raw, jd, tz, settings, None).map_err(table_error("shoola"))?;
    align_shoola(&mut shoola_rows, &positions);
    tables.insert("shoola".to_string(), shoola_rows);

    // Niryana Shoola Dasa
    let raw = vp_dasha::niryaana_shoola_dhasa_bhukthi(
        dob,
        tob.0,
        tob.1,
        tob.2,
        place,
        settings.year_type,
    )
    .map_err(|e| CoreError::Calculation(format!("niryana_shoola: {e}")))?;
    let mut niryana_rows =
        format_vp_rows(&raw, jd, tz, settings, Some(144)).map_err(table_error("niryana_shoola"))?;
    rebuild_niryana_shoola(&mut niryana_rows, jd, tz, &positions, settings)
        .map_err(table_error("niryana_shoola"))?;
    tables.insert("niryana_shoola".to_string(), niryana_rows);

    // Chara Dasha（Parasara / JHora 默认配置 + K.N. Rao 变体）
    let chara_ex = cfg.get_bool_option("CharaDasaExaltationException", true);
    tables.insert(
        "chara".to_string(),
        chara_periods(
            &positions,
            CharaDashaMode::Parasara,
            chara_ex,
            jd,
            tz,
            settings,
        )
        .map_err(table_error("chara"))?,
    );
    tables.insert(
        "chara_kn_rao".to_string(),
        chara_periods(&positions, CharaDashaMode::KnRao, false, jd, tz, settings)
            .map_err(table_error("chara_kn_rao"))?,
    );

    let mut out = BTreeMap::new();
    for (key, rows) in tables {
        if rows.is_empty() {
            return Err(CoreError::Calculation(format!("{key} 未返回任何大运记录")));
        }
        let seq = maha_sequence(&rows);
        out.insert(
            key.clone(),
            serde_json::to_value(&rows).map_err(|e| CoreError::Calculation(e.to_string()))?,
        );
        if !seq.is_empty() {
            out.insert(
                format!("{key}_maha_sequence"),
                serde_json::to_value(&seq)
                    .map_err(|e| CoreError::Calculation(e.to_string()))?,
            );
        }
    }
    Ok(out)
}
