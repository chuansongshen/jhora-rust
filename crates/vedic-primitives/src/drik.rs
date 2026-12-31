//! 基础天文与印度历法封装层（洁净室 Rust 实现）。
//!
//! 覆盖 `drik` 层常用能力：恒星黄经、岁差模式切换、日出时刻、星期（Vaara）、
//! 大运年长（Dhasa Year Duration）、Sree Lagna 与基础星盘采样。

use std::sync::Mutex;

use ephemeris::ffi;

use crate::calendar::{
    format_hms, gregorian_to_jd, jd_to_gregorian, BodyId, BodyPosition, CivilDate, Place,
};
use crate::charts::{divisional_positions_from_rasi, ChartError};
use crate::constants::DhasaYearDuration;

/// 默认九曜 Swiss Ephemeris 映射（True Node）。
pub const TRUE_NODE_PLANETS: [(i32, usize); 9] = [
    (ffi::SE_SUN, 0),
    (ffi::SE_MOON, 1),
    (ffi::SE_MARS, 2),
    (ffi::SE_MERCURY, 3),
    (ffi::SE_JUPITER, 4),
    (ffi::SE_VENUS, 5),
    (ffi::SE_SATURN, 6),
    (ffi::SE_TRUE_NODE, 7),
    (-10, 8), // Ketu = Rahu + 180°
];

/// 平均交点映射（Mean Node）。
pub const MEAN_NODE_PLANETS: [(i32, usize); 9] = [
    (ffi::SE_SUN, 0),
    (ffi::SE_MOON, 1),
    (ffi::SE_MARS, 2),
    (ffi::SE_MERCURY, 3),
    (ffi::SE_JUPITER, 4),
    (ffi::SE_VENUS, 5),
    (ffi::SE_SATURN, 6),
    (ffi::SE_MEAN_NODE, 7),
    (-10, 8),
];

pub const DEFAULT_PLANET_FLAGS: i32 =
    ffi::SEFLG_SWIEPH | ffi::SEFLG_SIDEREAL | ffi::SEFLG_TRUEPOS;

#[derive(Debug, Clone)]
struct DrikState {
    true_nodes: bool,
    planet_flags: i32,
}

static DRIK_STATE: Mutex<DrikState> = Mutex::new(DrikState {
    true_nodes: true,
    planet_flags: DEFAULT_PLANET_FLAGS,
});

fn lock_state() -> std::sync::MutexGuard<'static, DrikState> {
    DRIK_STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn set_planet_list(true_nodes: bool) {
    let mut state = lock_state();
    state.true_nodes = true_nodes;
}

pub fn is_true_nodes() -> bool {
    lock_state().true_nodes
}

pub fn planet_flags() -> i32 {
    lock_state().planet_flags
}

pub fn set_planet_flags(flags: i32) {
    lock_state().planet_flags = flags;
}

pub fn planet_list() -> [(i32, usize); 9] {
    if is_true_nodes() {
        TRUE_NODE_PLANETS
    } else {
        MEAN_NODE_PLANETS
    }
}

/// 设置岁差模式，支持预定义名称或 `"SIDM_USER"`（带历元与自定义岁差值）。
pub fn set_ayanamsa_mode(
    mode: &str,
    ayanamsa_value: Option<f64>,
    jd: Option<f64>,
) -> ephemeris::Result<()> {
    let upper = mode.trim().to_ascii_uppercase();
    if upper == "SIDM_USER" || upper == "USER" {
        let t0 = jd.unwrap_or(2451545.0);
        let val = ayanamsa_value.unwrap_or(0.0);
        return ephemeris::set_sid_mode(ffi::SE_SIDM_USER, t0, val);
    }
    let sidm = match upper.as_str() {
        "LAHIRI" | "SIDM_LAHIRI" => ffi::SE_SIDM_LAHIRI,
        "TRUE_CITRA" | "SIDM_TRUE_CITRA" => ffi::SE_SIDM_TRUE_CITRA,
        "TRUE_PUSHYA" | "SIDM_TRUE_PUSHYA" => ffi::SE_SIDM_TRUE_PUSHYA,
        "TRUE_REVATI" | "SIDM_TRUE_REVATI" => ffi::SE_SIDM_TRUE_REVATI,
        "TRUE_MULA" | "SIDM_TRUE_MULA" => ffi::SE_SIDM_TRUE_MULA,
        "RAMAN" | "SIDM_RAMAN" => ffi::SE_SIDM_RAMAN,
        "KRISHNAMURTI" | "SIDM_KRISHNAMURTI" => ffi::SE_SIDM_KRISHNAMURTI,
        "FAGAN_BRADLEY" | "SIDM_FAGAN_BRADLEY" => ffi::SE_SIDM_FAGAN_BRADLEY,
        "YUKTESHWAR" | "SIDM_YUKTESHWAR" => ffi::SE_SIDM_YUKTESHWAR,
        "SURYASIDDHANTA" | "SIDM_SURYASIDDHANTA" => ffi::SE_SIDM_SURYASIDDHANTA,
        _ => return Err(ephemeris::EphemerisError::InvalidSiderealMode(upper)),
    };
    ephemeris::set_sid_mode(sidm, 0.0, 0.0)
}

/// 计算指定 UTC 儒略日下某 Swiss Ephemeris 天体的恒星黄经（0..360°）。
pub fn sidereal_longitude(jd_utc: f64, swe_planet: i32) -> ephemeris::Result<f64> {
    let flags = planet_flags();
    if swe_planet == -10 {
        let node_id = if is_true_nodes() {
            ffi::SE_TRUE_NODE
        } else {
            ffi::SE_MEAN_NODE
        };
        let (xx, _) = ephemeris::calc_ut(jd_utc, node_id, flags)?;
        return Ok((xx[0] + 180.0).rem_euclid(360.0));
    }
    let (xx, _) = ephemeris::calc_ut(jd_utc, swe_planet, flags)?;
    Ok(xx[0].rem_euclid(360.0))
}

/// 计算指定 UTC 儒略日下某 Swiss Ephemeris 天体的完整恒星状态：
/// `[longitude_deg, latitude_deg, distance_au, speed_lon_deg_per_day, speed_lat_deg_per_day, speed_dist_au_per_day]`。
pub fn sidereal_state(jd_utc: f64, swe_planet: i32) -> ephemeris::Result<[f64; 6]> {
    let flags = planet_flags() | ffi::SEFLG_SPEED;
    if swe_planet == -10 {
        let node_id = if is_true_nodes() {
            ffi::SE_TRUE_NODE
        } else {
            ffi::SE_MEAN_NODE
        };
        let (mut xx, _) = ephemeris::calc_ut(jd_utc, node_id, flags)?;
        xx[0] = (xx[0] + 180.0).rem_euclid(360.0);
        xx[1] = -xx[1];
        xx[4] = -xx[4];
        return Ok(xx);
    }
    let (mut xx, _) = ephemeris::calc_ut(jd_utc, swe_planet, flags)?;
    xx[0] = xx[0].rem_euclid(360.0);
    Ok(xx)
}

/// 计算给定当地 JD 对应公历日的印度式日出（太阳中心、无折射、地心无黄纬）。
///
/// 返回 `(local_hours, "HH:MM:SS", local_sunrise_jd_rounded_to_sec)`。
pub fn sunrise(jd_local: f64, place: &Place) -> ephemeris::Result<(f64, String, f64)> {
    let (year, month, day, _hour) = jd_to_gregorian(jd_local);
    let jd_midnight_local = gregorian_to_jd(CivilDate { year, month, day });
    let jd_midnight_utc = jd_midnight_local - place.timezone / 24.0;
    let ephe_flags =
        planet_flags() & (ffi::SEFLG_JPLEPH | ffi::SEFLG_SWIEPH | ffi::SEFLG_MOSEPH);
    let flags = if ephe_flags != 0 {
        ephe_flags
    } else {
        ffi::SEFLG_SWIEPH
    };
    let rsmi = ffi::SE_CALC_RISE | ffi::SE_BIT_HINDU_RISING;
    let geopos = [place.longitude, place.latitude, place.elevation];
    let (_, tret) = ephemeris::rise_trans(
        jd_midnight_utc,
        ffi::SE_SUN,
        None,
        flags,
        rsmi,
        geopos,
        0.0,
        0.0,
    )?;
    let rise_local_jd = tret[0] + place.timezone / 24.0;
    let local_hours = (rise_local_jd - jd_midnight_local) * 24.0;
    let hms = format_hms(local_hours);
    let total_sec = (local_hours.rem_euclid(24.0) * 3600.0).round();
    let rounded_local_jd = jd_midnight_local + total_sec / 86400.0;
    Ok((local_hours, hms, rounded_local_jd))
}

/// 计算给定当地 JD 对应公历日的日落（太阳中心、无折射、地心无黄纬）。
pub fn sunset(jd_local: f64, place: &Place) -> ephemeris::Result<(f64, String, f64)> {
    let (year, month, day, _hour) = jd_to_gregorian(jd_local);
    let jd_midnight_local = gregorian_to_jd(CivilDate { year, month, day });
    let jd_midnight_utc = jd_midnight_local - place.timezone / 24.0;
    let ephe_flags =
        planet_flags() & (ffi::SEFLG_JPLEPH | ffi::SEFLG_SWIEPH | ffi::SEFLG_MOSEPH);
    let flags = if ephe_flags != 0 {
        ephe_flags
    } else {
        ffi::SEFLG_SWIEPH
    };
    let rsmi = ffi::SE_CALC_SET | ffi::SE_BIT_HINDU_RISING;
    let geopos = [place.longitude, place.latitude, place.elevation];
    let (_, tret) = ephemeris::rise_trans(
        jd_midnight_utc,
        ffi::SE_SUN,
        None,
        flags,
        rsmi,
        geopos,
        0.0,
        0.0,
    )?;
    let set_local_jd = tret[0] + place.timezone / 24.0;
    let local_hours = (set_local_jd - jd_midnight_local) * 24.0;
    let hms = format_hms(local_hours);
    let total_sec = (local_hours.rem_euclid(24.0) * 3600.0).round();
    let rounded_local_jd = jd_midnight_local + total_sec / 86400.0;
    Ok((local_hours, hms, rounded_local_jd))
}

/// 印度星期（Vaara）：星期日=0, 星期一=1, ..., 星期六=6。
pub fn vaara(jd_local: f64, _place: &Place) -> usize {
    // swe_day_of_week 返回 Monday=0 .. Sunday=6，转为 Sunday=0 .. Saturday=6。
    let dow = ephemeris::day_of_week(jd_local);
    ((dow + 1).rem_euclid(7)) as usize
}

/// 按当地 JD 与地点计算当前岁差下的恒星上升点黄经（0..360°）。
pub fn ascendant_longitude(jd_local: f64, place: &Place) -> ephemeris::Result<f64> {
    let jd_utc = jd_local - place.timezone / 24.0;
    let ephe_flags =
        planet_flags() & (ffi::SEFLG_JPLEPH | ffi::SEFLG_SWIEPH | ffi::SEFLG_MOSEPH);
    let flags = if ephe_flags != 0 {
        ephe_flags
    } else {
        ffi::SEFLG_SWIEPH
    };
    let (_, angles) = ephemeris::houses_ex(
        jd_utc,
        place.latitude,
        place.longitude,
        b'P',
        flags | ffi::SEFLG_SIDEREAL,
    )?;
    Ok(angles[0].rem_euclid(360.0))
}

/// 计算本命盘（D1）上升点 + 九曜位置列表（长度 10）。
pub fn rasi_chart(jd_local: f64, place: &Place) -> ephemeris::Result<Vec<BodyPosition>> {
    let jd_utc = jd_local - place.timezone / 24.0;
    let asc = ascendant_longitude(jd_local, place)?;
    let mut result = Vec::with_capacity(10);
    result.push(BodyPosition::from_longitude(BodyId::Ascendant, asc));

    let list = planet_list();
    let mut rahu_lon: f64 = 0.0;
    for &(swe_id, pid) in &list {
        let lon = if pid == 8 {
            (rahu_lon + 180.0).rem_euclid(360.0)
        } else {
            let v = sidereal_longitude(jd_utc, swe_id)?;
            if pid == 7 {
                rahu_lon = v;
            }
            v
        };
        result.push(BodyPosition::from_longitude(BodyId::Planet(pid), lon));
    }
    Ok(result)
}

/// 计算指定分盘的上升点 + 九曜位置。
pub fn divisional_chart(
    jd_local: f64,
    place: &Place,
    factor: usize,
    method: usize,
) -> Result<Vec<BodyPosition>, Box<dyn std::error::Error + Send + Sync>> {
    let rasi = rasi_chart(jd_local, place)?;
    if factor == 1 {
        return Ok(rasi);
    }
    let divided = divisional_positions_from_rasi(&rasi, factor, method)
        .map_err(|e: ChartError| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
    Ok(divided)
}

/// 计算 Sree Lagna，返回 `(sign, in_sign_degree)`。
pub fn sree_lagna(jd_local: f64, place: &Place) -> ephemeris::Result<(usize, f64)> {
    let jd_utc = jd_local - place.timezone / 24.0;
    let asc = ascendant_longitude(jd_local, place)?;
    let moon = sidereal_longitude(jd_utc, ffi::SE_MOON)?;
    let sl = (asc + 27.0 * moon).rem_euclid(360.0);
    let sign = ((sl / 30.0).floor() as usize) % 12;
    Ok((sign, sl - (sign as f64) * 30.0))
}

/// 大运年长（天），支持全部 8 种 `DhasaYearDuration` 定义。
pub fn dhasa_year_duration(
    jd_local: f64,
    place: &Place,
    duration_type: DhasaYearDuration,
) -> f64 {
    match duration_type {
        DhasaYearDuration::MeanSiderealYear => 365.256364,
        DhasaYearDuration::MeanTropicalYear => 365.24219,
        DhasaYearDuration::MeanLunarYear => 354.36707,
        DhasaYearDuration::GregorianYear => 365.2425,
        DhasaYearDuration::SavanaYear => {
            // 360 个日出日（Savana），近似以出生日及其后 360 天日出差值度量。
            if let (Ok((_, _, sr0)), Ok((_, _, sr1))) =
                (sunrise(jd_local, place), sunrise(jd_local + 360.0, place))
            {
                sr1 - sr0
            } else {
                360.0
            }
        }
        DhasaYearDuration::TrueSiderealYear => {
            let jd_utc = jd_local - place.timezone / 24.0;
            let flags = planet_flags();
            if let Ok((xx, _)) = ephemeris::calc_ut(jd_utc, ffi::SE_SUN, flags) {
                if let Ok(next_jd) = ephemeris::solcross_ut(xx[0], jd_utc + 360.0, flags) {
                    return next_jd - jd_utc;
                }
            }
            365.256364
        }
        DhasaYearDuration::TrueTropicalYear => {
            let jd_utc = jd_local - place.timezone / 24.0;
            let flags = ffi::SEFLG_SWIEPH | ffi::SEFLG_TRUEPOS;
            if let Ok((xx, _)) = ephemeris::calc_ut(jd_utc, ffi::SE_SUN, flags) {
                if let Ok(next_jd) = ephemeris::solcross_ut(xx[0], jd_utc + 360.0, flags) {
                    return next_jd - jd_utc;
                }
            }
            365.24219
        }
        DhasaYearDuration::TrueLunarYear => 354.36707,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vaara_and_mean_year_durations() {
        let place = Place::new("Beijing", 39.9042, 116.4074, 8.0, 50.0);
        // 1990-01-01 为星期一 => vaara == 1
        let jd = gregorian_to_jd(CivilDate {
            year: 1990,
            month: 1,
            day: 1,
        }) + 0.5;
        assert_eq!(vaara(jd, &place), 1);
        assert!((dhasa_year_duration(jd, &place, DhasaYearDuration::MeanTropicalYear) - 365.24219).abs() < 1e-12);
        assert!((dhasa_year_duration(jd, &place, DhasaYearDuration::MeanSiderealYear) - 365.256364).abs() < 1e-12);
    }

    #[test]
    fn sunrise_matches_hindu_rising() {
        crate::setup_ephemeris();
        let place = Place::new("Beijing", 39.9042, 116.4074, 8.0, 50.0);
        let jd = gregorian_to_jd(CivilDate {
            year: 1990,
            month: 1,
            day: 1,
        }) + 0.5;
        let (h, hms, sr_jd) = sunrise(jd, &place).unwrap();
        assert_eq!(hms, "07:41:00");
        assert!((h - 7.683377).abs() < 0.001);
        assert!((sr_jd - 2447892.820138889).abs() < 1e-6);
    }
}
