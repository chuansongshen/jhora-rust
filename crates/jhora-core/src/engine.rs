//! JHora 8.0 排盘编排主引擎（完整对齐 `jhora_replication/engine.py`）。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use chrono::{Datelike, Duration, NaiveDate};
use ephemeris::ffi;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use vedic_primitives::ashtakavarga;
use vedic_primitives::calendar::{gregorian_to_jd, house_planet_list, julian_day_number, CivilDate, Place};
use vedic_primitives::constants::{
    DAY_RULERS, DUAL_SIGNS, FIXED_SIGNS, HOUSE_OWNERS, KETU_ID, NIGHT_RULERS,
    SAPTHAVARGAJA_FACTORS,
};
use vedic_primitives::drik;

use crate::analysis::{
    compute_bhava_houses, compute_combustion, compute_dignities, compute_graha_drishti,
    compute_karakamsha, compute_planet_motions, compute_vargottama, planetary_war_tables,
    CombustionConfig, PlanetaryWarConfig,
};
use crate::aux_markers::{arudha_signs, compute_aux_markers, merge_markers_into_longitudes};
use crate::bala::{
    compute_bhava_bala, compute_jhora_shadbala, compute_pindas, display_cheshta, hora_lord,
    ishta_kashta_phala, ShadbalaPlanetEntry,
};
use crate::config::{load_config, parse_config_str, ConfigResult, ConfigValue, HouseTypeWanted};
use crate::dasa_ext::{
    compute_extended_dasas, dasha_year_settings, jhora_year_definition, local_timestamp,
    lunar_periods, vimsottari_periods, NAKSHATRA_ABBR,
};
use crate::datetime::{validate_birth_data, BirthData, FlexBool, ValidatedBirth};
use crate::ephemeris_compat::{
    align_jhora8_lunar_positions, configure_ephemeris, jhora8_pushya,
};
use crate::error::{CoreError, Result};
use crate::panchanga::compute_birth_panchanga;
use crate::planet_states::{chara_karakas, d1_positions, planet_states, PLANETS};
use crate::postprocess::apply_postprocess;
use crate::varga::{compute_vargas, compute_vimsopaka, nadyamsa, varnada_sign, SIGN_ABBR};

/// 全局排盘互斥锁：确保多线程并发调用 `generate_chart` 时不会互相覆盖进程级星历/岁差/ΔT 状态。
static ENGINE_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn lock_engine() -> MutexGuard<'static, ()> {
    ENGINE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 单个天体在 `body_details` 中的分类明细。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyDetail {
    pub longitude: f64,
    pub nakshatra: String,
    pub pada: usize,
    pub rasi: String,
    pub navamsa: String,
}

/// 日出日落、Janma Ghatis 与小时主星。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SolarEvents {
    pub sunrise: String,
    pub sunset: String,
    pub janma_ghatis: f64,
    pub hora_lord: String,
}

fn solar_altitude_at(place: &Place, flags: i32, jd_utc: f64) -> Result<f64> {
    let geopos = [place.longitude, place.latitude, place.elevation];
    let f = flags | ffi::SEFLG_EQUATORIAL | ffi::SEFLG_TOPOCTR | ffi::SEFLG_TRUEPOS;
    let (eq, _) = ephemeris::calc_ut(jd_utc, ffi::SE_SUN, f)?;
    let az = ephemeris::azalt(jd_utc, ffi::SE_EQU2HOR, geopos, 0.0, 0.0, [eq[0], eq[1], eq[2]]);
    let value = az[1];
    if !value.is_finite() {
        return Err(CoreError::Calculation(
            "Swiss Ephemeris 返回无效太阳高度".to_string(),
        ));
    }
    Ok(value)
}

/// 复现 Swiss 2.02 `swecl.c` 的 2 小时步进 + 20 次二分日出/日落搜索，返回 `(prev_rise, sunset, next_rise)` UTC JD。
pub fn jhora8_solar_period<F>(birth_jd: f64, mut altitude: F) -> Option<(f64, f64, f64)>
where
    F: FnMut(f64) -> Option<f64>,
{
    let mut find_cross = |start: f64, direction: f64| -> Option<f64> {
        let mut left = start;
        let mut height = direction * altitude(left)?;
        for _ in 0..13 {
            let mut right = left + 1.0 / 12.0;
            let next_height = direction * altitude(right)?;
            if height < 0.0 && next_height >= 0.0 {
                let mut mid = 0.0;
                for _ in 0..20 {
                    mid = (left + right) / 2.0;
                    if direction * altitude(mid)? < 0.0 {
                        left = mid;
                    } else {
                        right = mid;
                    }
                }
                return Some(mid);
            }
            left = right;
            height = next_height;
        }
        None
    };

    let following = find_cross(birth_jd, 1.0)?;
    let previous = find_cross(following - 1.5, 1.0)?;
    if !(previous <= birth_jd && birth_jd < following) {
        return None;
    }
    let sunset = find_cross(previous, -1.0)?;
    if !(previous < sunset && sunset < following) {
        return None;
    }
    Some((previous, sunset, following))
}

/// 逐日真太阳中心过真实地平线求根回退（返回当地日内秒数）。
fn jhora_true_solar_event_seconds(
    target_date: NaiveDate,
    place: &Place,
    sunset: bool,
) -> Result<f64> {
    let jd_at_utc_midnight = gregorian_to_jd(CivilDate {
        year: target_date.year(),
        month: target_date.month() as i32,
        day: target_date.day() as i32,
    });
    let geopos = [place.longitude, place.latitude, place.elevation];
    let local_midnight_utc_jd = jd_at_utc_midnight - place.timezone / 24.0;
    let mut ephe_flags =
        drik::planet_flags() & (ffi::SEFLG_JPLEPH | ffi::SEFLG_SWIEPH | ffi::SEFLG_MOSEPH);
    if ephe_flags == 0 {
        ephe_flags = ffi::SEFLG_SWIEPH;
    }

    let rsmi = (if sunset {
        ffi::SE_CALC_SET
    } else {
        ffi::SE_CALC_RISE
    }) | ffi::SE_BIT_DISC_CENTER
        | ffi::SE_BIT_NO_REFRACTION;
    let (ret, tret) = ephemeris::rise_trans(
        local_midnight_utc_jd,
        ffi::SE_SUN,
        None,
        ephe_flags,
        rsmi,
        geopos,
        0.0,
        0.0,
    )?;
    if ret < 0 {
        return Err(CoreError::Calculation(
            "指定日期和地点没有可用的日出或日落".to_string(),
        ));
    }
    let approximate_jd = tret[0];
    ephemeris::set_topo(geopos[0], geopos[1], geopos[2]);

    let true_alt = |jd_utc: f64| -> Result<f64> {
        let v = solar_altitude_at(place, ephe_flags, jd_utc)?;
        Ok(if sunset { -v } else { v })
    };

    let mut half_window = 300.0_f64;
    let mut lower_jd = approximate_jd - half_window / 86400.0;
    let mut upper_jd = approximate_jd + half_window / 86400.0;
    let mut lower_alt = true_alt(lower_jd)?;
    let mut upper_alt = true_alt(upper_jd)?;
    let mut bracketed = false;
    for _ in 0..5 {
        if lower_alt <= 0.0 && upper_alt > 0.0 {
            bracketed = true;
            break;
        }
        half_window *= 2.0;
        lower_jd = approximate_jd - half_window / 86400.0;
        upper_jd = approximate_jd + half_window / 86400.0;
        lower_alt = true_alt(lower_jd)?;
        upper_alt = true_alt(upper_jd)?;
    }
    if !bracketed {
        return Err(CoreError::Calculation(
            "无法括住真太阳地平线交点".to_string(),
        ));
    }

    for _ in 0..28 {
        let mid = (lower_jd + upper_jd) / 2.0;
        if true_alt(mid)? < 0.0 {
            lower_jd = mid;
        } else {
            upper_jd = mid;
        }
    }
    let event_jd = (lower_jd + upper_jd) / 2.0;
    Ok((event_jd - local_midnight_utc_jd) * 86400.0)
}

fn traditional_option(
    cfg: &ConfigResult,
    force_traditional: bool,
    key: &str,
    recommended: i64,
) -> Result<bool> {
    if force_traditional {
        return Ok(true);
    }
    let Some(val) = cfg.get_opt(key) else {
        return Ok(false);
    };
    let Some(i) = val.as_i64() else {
        return Err(CoreError::Calculation(format!(
            "不支持的 {key}={}",
            val.display_raw()
        )));
    };
    if i != 0 && i != recommended {
        return Err(CoreError::Calculation(format!("不支持的 {key}={i}")));
    }
    Ok(i == 0)
}

fn parse_true_nodes(validated: &ValidatedBirth, cfg: &ConfigResult) -> Result<bool> {
    if let Some(ref explicit) = validated.true_nodes {
        return explicit.parse_strict("TrueNodes");
    }
    match cfg.get_opt("TrueNodes") {
        None => Ok(false),
        Some(ConfigValue::Int(0)) | Some(ConfigValue::Bool(false)) => Ok(false),
        Some(ConfigValue::Int(1)) | Some(ConfigValue::Bool(true)) => Ok(true),
        Some(ConfigValue::String(s)) => {
            FlexBool::String(s.clone()).parse_strict("TrueNodes")
        }
        Some(other) => Err(CoreError::Calculation(format!(
            "不支持的 TrueNodes={}",
            other.display_raw()
        ))),
    }
}

fn build_core_chart(validated: &ValidatedBirth, cfg: &ConfigResult) -> Result<Map<String, Value>> {
    let force_traditional = validated.jhora_profile == "traditional";
    let place = Place::new(
        "birth_place",
        validated.lat,
        validated.lon,
        validated.timezone_hours,
        validated.altitude,
    );

    let frac_sec = (validated.second as f64) + (validated.microsecond as f64) / 1_000_000.0;
    let jd = julian_day_number(
        CivilDate {
            year: validated.year,
            month: validated.month as i32,
            day: validated.day as i32,
        },
        validated.hour as f64,
        validated.minute as f64,
        frac_sec,
    );
    let jd_utc = ephemeris::julday(
        validated.year,
        validated.month as i32,
        validated.day as i32,
        (validated.hour as f64)
            + (validated.minute as f64) / 60.0
            + frac_sec / 3600.0
            - place.timezone,
        ffi::SE_GREG_CAL,
    );

    let year_id = if force_traditional {
        3
    } else {
        jhora_year_definition(cfg)?
    };
    let sidereal_solar = year_id == 3;

    let sunrise_lagnas = traditional_option(cfg, force_traditional, "ContinuousSpecialLagnas", 1)?;
    let sign_arudhas = traditional_option(cfg, force_traditional, "LongitudeBasedBhavaArudhas", 1)?;
    let eight_karakas = traditional_option(cfg, force_traditional, "CharaKarakaDefinition", 3)?;
    let traditional = sidereal_solar && sunrise_lagnas && sign_arudhas && eight_karakas;

    let true_nodes = parse_true_nodes(validated, cfg)?;
    drik::set_planet_list(true_nodes);

    let (ephemeris_metadata, _ephe_guard) = configure_ephemeris(
        jd_utc,
        true_nodes,
        validated.ephemeris_path.as_deref(),
        validated.strict_ephemeris,
        &validated.jhora_compatibility,
    )?;

    let jhora8 = ephemeris_metadata.compatibility == "JHORA_8";
    if sidereal_solar && (!jhora8 || cfg.get_numeric_i64("UserSelectedAyanamsa") != Some(21)) {
        return Err(CoreError::Calculation(
            "恒星太阳年模式需要 JHora 8 和 True Pushya".to_string(),
        ));
    }

    let mut auto_pushya = false;
    let ayanamsa_at_birth = if let Some(manual) = validated.ayanamsa {
        manual
    } else {
        let sel_val = cfg.get_opt("UserSelectedAyanamsa");
        let selection = match sel_val {
            None => 17i64,
            Some(v) => match v.as_i64() {
                Some(i) if i == 17 || i == 21 => i,
                _ => {
                    return Err(CoreError::Calculation(format!(
                        "不支持的 UserSelectedAyanamsa={}",
                        v.display_raw()
                    )));
                }
            },
        };
        let sidm = if selection == 17 {
            ffi::SE_SIDM_TRUE_CITRA
        } else {
            ffi::SE_SIDM_TRUE_PUSHYA
        };
        ephemeris::set_sid_mode(sidm, 0.0, 0.0)?;
        let base_ayan = if jhora8 && selection == 21 {
            jhora8_pushya(jd_utc, &ephemeris_metadata.path)?
        } else {
            ephemeris::get_ayanamsa_ex_ut(
                jd_utc,
                ffi::SEFLG_SWIEPH | ffi::SEFLG_TRUEPOS | ffi::SEFLG_NONUT,
            )?
            .1
        };
        let delta = cfg.get_f64_option("DeltaFromUserSelectedAyanamsa", 0.0)?;
        auto_pushya = jhora8 && selection == 21 && delta == 0.0;
        base_ayan + delta
    };
    if !ayanamsa_at_birth.is_finite() {
        return Err(CoreError::Validation("岁差必须是有限数值".to_string()));
    }

    let epoch = if jhora8 {
        jd_utc + ephemeris::deltat_ex(jd_utc, ffi::SEFLG_SWIEPH)?
    } else {
        jd_utc
    };
    drik::set_ayanamsa_mode("SIDM_USER", Some(ayanamsa_at_birth), Some(epoch))?;

    let sidereal_angles = |utc_jd: f64| -> Result<(f64, f64)> {
        let ayana = if jhora8 {
            ephemeris::get_ayanamsa_ex(utc_jd, ffi::SEFLG_SWIEPH | ffi::SEFLG_NONUT)?.1
        } else {
            ayanamsa_at_birth
        };
        let (_, angles) = ephemeris::houses_ex(
            utc_jd,
            place.latitude,
            place.longitude,
            b'P',
            ffi::SEFLG_SWIEPH,
        )?;
        Ok((
            (angles[0] - ayana).rem_euclid(360.0),
            (angles[1] - ayana).rem_euclid(360.0),
        ))
    };

    let (mut full_ascendant, full_midheaven) = sidereal_angles(jd_utc)?;
    if auto_pushya {
        full_ascendant = (full_ascendant - 0.000001 / 3600.0).rem_euclid(360.0);
    }

    let house_type_id = cfg.house_type_id();
    let house_cusps_in_middle = cfg.house_cusps_in_middle();
    let house_type_name = HouseTypeWanted::from_i32(house_type_id)
        .map(|h| h.name().to_string())
        .unwrap_or_else(|| format!("UNKNOWN_{house_type_id}"));
    let house_references: Vec<Option<f64>> = if house_type_id == 1 {
        (0..12)
            .map(|i| Some((full_ascendant + (i as f64) * 30.0).rem_euclid(360.0)))
            .collect()
    } else {
        vec![None; 12]
    };

    let asc_sign = ((full_ascendant / 30.0).floor() as usize) % 12;
    let asc_longitude = full_ascendant.rem_euclid(30.0);
    let mut planet_longitudes: BTreeMap<String, f64> = BTreeMap::new();
    let mut planet_states_6d: BTreeMap<String, [f64; 6]> = BTreeMap::new();
    planet_longitudes.insert("Lagna".to_string(), (asc_sign as f64) * 30.0 + asc_longitude);

    for (swe_id, pid) in drik::planet_list() {
        if pid != KETU_ID && pid < PLANETS.len() {
            let st = drik::sidereal_state(jd_utc, swe_id)?;
            planet_longitudes.insert(PLANETS[pid].to_string(), st[0]);
            planet_states_6d.insert(PLANETS[pid].to_string(), st);
        }
    }
    if let Some(&rahu) = planet_longitudes.get("Rahu") {
        let ketu_lon = (rahu + 180.0).rem_euclid(360.0);
        planet_longitudes.insert("Ketu".to_string(), ketu_lon);
        if let Some(&rahu_st) = planet_states_6d.get("Rahu") {
            planet_states_6d.insert(
                "Ketu".to_string(),
                [ketu_lon, -rahu_st[1], rahu_st[2], rahu_st[3], -rahu_st[4], rahu_st[5]],
            );
        }
    }

    if jhora8 && ephemeris_metadata.moon_backend == "SWIEPH" {
        align_jhora8_lunar_positions(jd_utc, ayanamsa_at_birth, &mut planet_longitudes, true_nodes)?;
        for name in ["Moon", "Rahu", "Ketu"] {
            if let (Some(&lon), Some(st)) = (planet_longitudes.get(name), planet_states_6d.get_mut(name)) {
                st[0] = lon;
            }
        }
    }

    // 昼夜区间与日出日落
    let mut period: Option<(f64, f64, f64)> = None;
    if jhora8 {
        let ephe_flags =
            drik::planet_flags() & (ffi::SEFLG_JPLEPH | ffi::SEFLG_SWIEPH | ffi::SEFLG_MOSEPH);
        let flags = if ephe_flags != 0 {
            ephe_flags
        } else {
            ffi::SEFLG_SWIEPH
        };
        ephemeris::set_topo(place.longitude, place.latitude, place.elevation);
        period = jhora8_solar_period(jd_utc, |t| solar_altitude_at(&place, flags, t).ok());
    }

    let birth_date = NaiveDate::from_ymd_opt(validated.year, validated.month, validated.day)
        .ok_or_else(|| CoreError::Validation("无效的出生日期".to_string()))?;

    let (sunrise_date, elapsed_seconds, start_utc, end_utc, is_day, following_opt) =
        if let Some((sunrise, sunset, following)) = period {
            let (sy, sm, sd, _) = ephemeris::revjul(sunrise + place.timezone / 24.0, ffi::SE_GREG_CAL);
            let sdate = NaiveDate::from_ymd_opt(sy, sm as u32, sd as u32)
                .ok_or_else(|| CoreError::Calculation("日出日期换算失败".to_string()))?;
            let elapsed = (jd_utc - sunrise) * 86400.0;
            if jd_utc <= sunset {
                (sdate, elapsed, sunrise, sunset, true, Some((sunrise, following)))
            } else {
                (sdate, elapsed, sunset, following, false, Some((sunrise, following)))
            }
        } else {
            let local_seconds = (validated.hour as f64) * 3600.0
                + (validated.minute as f64) * 60.0
                + frac_sec;
            let mut sdate = birth_date;
            let sr = jhora_true_solar_event_seconds(birth_date, &place, false)?;
            let (elapsed, start_s, end_s, day_flag) = if local_seconds < sr {
                sdate = birth_date - Duration::days(1);
                let prev_sr = jhora_true_solar_event_seconds(sdate, &place, false)?;
                let prev_ss = jhora_true_solar_event_seconds(sdate, &place, true)?;
                (local_seconds + 86400.0 - prev_sr, prev_ss, sr + 86400.0, false)
            } else {
                let ss = jhora_true_solar_event_seconds(birth_date, &place, true)?;
                if local_seconds <= ss {
                    (local_seconds - sr, sr, ss, true)
                } else {
                    let next_sr =
                        jhora_true_solar_event_seconds(birth_date + Duration::days(1), &place, false)?;
                    (local_seconds - sr, ss, next_sr + 86400.0, false)
                }
            };
            let midnight = ephemeris::julday(
                sdate.year(),
                sdate.month() as i32,
                sdate.day() as i32,
                0.0,
                ffi::SE_GREG_CAL,
            );
            let s_utc = midnight + (start_s / 3600.0 - place.timezone) / 24.0;
            let e_utc = midnight + (end_s / 3600.0 - place.timezone) / 24.0;
            (sdate, elapsed, s_utc, e_utc, day_flag, None)
        };

    let weekday_jd = julian_day_number(
        CivilDate {
            year: sunrise_date.year(),
            month: sunrise_date.month() as i32,
            day: sunrise_date.day() as i32,
        },
        12.0,
        0.0,
        0.0,
    );
    let day_number = drik::vaara(weekday_jd, &place);
    let sunset_utc = if is_day { end_utc } else { start_utc };
    let hora_seconds = if let Some((sr, fol)) = following_opt {
        elapsed_seconds / (fol - sr)
    } else {
        elapsed_seconds
    };

    let rulers = if is_day {
        &DAY_RULERS[day_number % 7]
    } else {
        &NIGHT_RULERS[day_number % 7]
    };

    let upagraha_longitude = |planet_index: i32, use_middle: bool| -> Result<f64> {
        let part = rulers
            .iter()
            .position(|&x| x == planet_index)
            .ok_or_else(|| CoreError::Calculation(format!("Upagraha 段表缺少 {planet_index}")))?;
        let frac = (part as f64) + if use_middle { 0.5 } else { 0.0 };
        let utc_jd = start_utc + frac * (end_utc - start_utc) / 8.0;
        Ok(sidereal_angles(utc_jd)?.0)
    };

    let sun_lon = planet_longitudes["Sun"];
    let moon_lon = planet_longitudes["Moon"];
    let rahu_lon = planet_longitudes["Rahu"];

    let lagna_sun = if sunrise_lagnas {
        let sunrise_utc = jd_utc - elapsed_seconds / 86400.0;
        drik::sidereal_longitude(sunrise_utc, ffi::SE_SUN)?
    } else {
        sun_lon
    };

    let special_asc = |rate: f64| -> f64 { (lagna_sun + (elapsed_seconds / 60.0) * rate).rem_euclid(360.0) };

    let pranapada = {
        let janma_ghatis = elapsed_seconds / 1440.0;
        let sun_sign = ((sun_lon / 30.0).floor() as usize) % 12;
        let offset = if FIXED_SIGNS.contains(&sun_sign) {
            240.0
        } else if DUAL_SIGNS.contains(&sun_sign) {
            120.0
        } else {
            0.0
        };
        (sun_lon + janma_ghatis * 120.0 + offset).rem_euclid(360.0)
    };

    planet_longitudes.insert("Maandi".into(), upagraha_longitude(6, true)?);
    planet_longitudes.insert("Gulika".into(), upagraha_longitude(6, false)?);
    planet_longitudes.insert("Kaala".into(), upagraha_longitude(0, true)?);
    planet_longitudes.insert("Mrityu".into(), upagraha_longitude(2, true)?);
    planet_longitudes.insert("Artha Prahara".into(), upagraha_longitude(3, true)?);
    planet_longitudes.insert("Yama Ghantaka".into(), upagraha_longitude(4, true)?);

    let dhooma = (sun_lon + 133.0 + 20.0 / 60.0).rem_euclid(360.0);
    let vyatipata = (360.0 - dhooma).rem_euclid(360.0);
    planet_longitudes.insert("Dhooma".into(), dhooma);
    planet_longitudes.insert("Vyatipata".into(), vyatipata);
    planet_longitudes.insert("Parivesha".into(), (vyatipata + 180.0).rem_euclid(360.0));
    planet_longitudes.insert("Indra Chapa".into(), (dhooma + 180.0).rem_euclid(360.0));
    planet_longitudes.insert("Upaketu".into(), (sun_lon - 30.0).rem_euclid(360.0));

    planet_longitudes.insert("Bhava Lagna".into(), special_asc(0.25));
    planet_longitudes.insert("Hora Lagna".into(), special_asc(0.5));
    planet_longitudes.insert("Ghati Lagna".into(), special_asc(1.25));
    planet_longitudes.insert("Vighati Lagna".into(), special_asc(5.0));
    planet_longitudes.insert("Pranapada Lagna".into(), pranapada);
    planet_longitudes.insert(
        "Sree Lagna".into(),
        (full_ascendant + 27.0 * moon_lon).rem_euclid(360.0),
    );

    const INDU_WEIGHTS: [usize; 7] = [30, 16, 6, 8, 10, 12, 1];
    let moon_sign = ((moon_lon / 30.0).floor() as usize) % 12;
    let steps = INDU_WEIGHTS[HOUSE_OWNERS[(asc_sign + 8) % 12]]
        + INDU_WEIGHTS[HOUSE_OWNERS[(moon_sign + 8) % 12]];
    planet_longitudes.insert(
        "Indu Lagna".into(),
        (moon_lon + ((steps - 1) as f64) * 30.0).rem_euclid(360.0),
    );

    let raw_arc = (moon_lon - rahu_lon).rem_euclid(360.0);
    let arc = if raw_arc == 0.0 { 360.0 } else { raw_arc };
    planet_longitudes.insert("Bhrigu Bindu".into(), (rahu_lon + arc / 2.0).rem_euclid(360.0));

    let hora_sign = ((planet_longitudes["Hora Lagna"] / 30.0).floor() as usize) % 12;
    for offset in 0..12 {
        let sign = varnada_sign(asc_sign, hora_sign, offset);
        let name = if offset == 0 {
            "Varnada Lagna".to_string()
        } else {
            format!("V{}", offset + 1)
        };
        planet_longitudes.insert(name, (sign as f64) * 30.0 + asc_longitude);
    }

    let lagna_lon = planet_longitudes["Lagna"];
    let gulika_lon = planet_longitudes["Gulika"];
    let mars_lon = planet_longitudes["Mars"];
    let jup_lon = planet_longitudes["Jupiter"];
    let ven_lon = planet_longitudes["Venus"];

    planet_longitudes.insert("Kunda".into(), (lagna_lon * 81.0).rem_euclid(360.0));
    let prana_sp = (lagna_lon * 5.0 + gulika_lon).rem_euclid(360.0);
    let deha_sp = (moon_lon * 8.0 + gulika_lon).rem_euclid(360.0);
    let yoga_sp = (moon_lon + sun_lon).rem_euclid(360.0);
    let tri_sp = (moon_lon + lagna_lon + gulika_lon).rem_euclid(360.0);
    let chatus_sp = (tri_sp + sun_lon).rem_euclid(360.0);
    let mrityu_sp = (gulika_lon * 7.0 + sun_lon).rem_euclid(360.0);

    planet_longitudes.insert("Prana Sphuta".into(), prana_sp);
    planet_longitudes.insert("Deha Sphuta".into(), deha_sp);
    planet_longitudes.insert("Tithi Sphuta".into(), (moon_lon - sun_lon).rem_euclid(360.0));
    planet_longitudes.insert("Yoga Sphuta".into(), yoga_sp);
    planet_longitudes.insert("Avayoga Sphuta".into(), (yoga_sp + 280.0).rem_euclid(360.0));
    planet_longitudes.insert("Rahu Tithi Sphuta".into(), (rahu_lon - sun_lon).rem_euclid(360.0));
    planet_longitudes.insert("Kshetra Sphuta".into(), (moon_lon + jup_lon + mars_lon).rem_euclid(360.0));
    planet_longitudes.insert("Beeja Sphuta".into(), (sun_lon + jup_lon + ven_lon).rem_euclid(360.0));
    planet_longitudes.insert("TriSphuta".into(), tri_sp);
    planet_longitudes.insert("ChatusSphuta".into(), chatus_sp);
    planet_longitudes.insert("PanchaSphuta".into(), (chatus_sp + rahu_lon).rem_euclid(360.0));
    planet_longitudes.insert("Yogi Sphuta".into(), (yoga_sp + 93.0 + 20.0 / 60.0).rem_euclid(360.0));
    planet_longitudes.insert("Mrityu Sphuta".into(), mrityu_sp);
    planet_longitudes.insert(
        "Sookshma TriSphuta".into(),
        (prana_sp + deha_sp + mrityu_sp).rem_euclid(360.0),
    );

    let recommended = year_id == 7 && !(sunrise_lagnas || sign_arudhas || eight_karakas);
    let nadi = nadyamsa(&planet_longitudes, recommended);

    let mut vargas = compute_vargas(&planet_longitudes, cfg, force_traditional)?;
    if traditional {
        let factors: Vec<String> = vargas["Lagna"].keys().cloned().collect();
        for factor in factors {
            let lagna_vlon = vargas["Lagna"][&factor].longitude;
            let hora_vlon = vargas["Hora Lagna"][&factor].longitude;
            let a = ((lagna_vlon / 30.0).floor() as usize) % 12;
            let h = ((hora_vlon / 30.0).floor() as usize) % 12;
            let rem = lagna_vlon.rem_euclid(30.0);
            for offset in 0..12 {
                let name = if offset == 0 {
                    "Varnada Lagna".to_string()
                } else {
                    format!("V{}", offset + 1)
                };
                let sign = varnada_sign(a, h, offset);
                if let Some(entry) = vargas.get_mut(&name).and_then(|m| m.get_mut(&factor)) {
                    entry.rasi = SIGN_ABBR[sign].to_string();
                    entry.longitude = (sign as f64) * 30.0 + rem;
                }
            }
        }
    }

    let rasi_positions = d1_positions(&planet_longitudes);
    let ashtaka_chart = house_planet_list(&rasi_positions);
    let ashtaka = ashtakavarga::compute_ashtakavarga(&ashtaka_chart);
    let mut bhinna_map: BTreeMap<String, Vec<i32>> = BTreeMap::new();
    for (idx, &name) in PLANETS[..7].iter().enumerate() {
        bhinna_map.insert(name.to_string(), ashtaka.bhinna[idx].to_vec());
    }
    bhinna_map.insert("Lagna".to_string(), ashtaka.bhinna[7].to_vec());
    let pinda = compute_pindas(&bhinna_map, &planet_longitudes);
    let ashtakavarga_result = json!({
        "bhinna": bhinna_map,
        "samudhaya": ashtaka.samudhaya.to_vec(),
        "pinda": pinda,
    });

    let panchanga_result = compute_birth_panchanga(sun_lon, moon_lon)?;

    #[cfg(not(feature = "backend-open"))]
    let mut ephe_guard = _ephe_guard;
    #[cfg(not(feature = "backend-open"))]
    if sidereal_solar {
        let combined = crate::ephemeris_compat::joined_star_and_ephe_path(&ephemeris_metadata.path);
        ephemeris::set_ephe_path(&combined)?;
        ephe_guard.set_restore_ephe_path(ephemeris_metadata.path.clone());
    }

    let year_settings = dasha_year_settings(cfg, jd, &place, jhora8, force_traditional)?;
    let vimsottari = vimsottari_periods(
        moon_lon,
        Some(year_id),
        jd,
        place.timezone,
        &year_settings,
        validated.include_extended_metrics,
    )
    .map_err(|e| CoreError::Calculation(format!("vimsottari: {e}")))?;
    let (ashtottari_rows, _) = lunar_periods(
        moon_lon,
        "ashtottari",
        None,
        jd,
        place.timezone,
        &year_settings,
    )
    .map_err(|e| CoreError::Calculation(format!("ashtottari: {e}")))?;

    let use_parasara_aspects = cfg.get_bool_option("AspectEvalAsPerParasara", true);
    let year_def_val = cfg
        .strings
        .get("YearDefinition")
        .or_else(|| cfg.numeric.get("YearDefinition"))
        .map(|v| serde_json::to_value(v).unwrap_or(json!(year_id)))
        .unwrap_or_else(|| json!(year_id));
    let year_len_val = cfg
        .strings
        .get("YearLength")
        .map(|v| serde_json::to_value(v).unwrap_or(Value::Null))
        .unwrap_or(Value::Null);

    let calculation_config = json!({
        "jhora_profile": validated.jhora_profile,
        "jhora_year_definition": year_id,
        "special_lagna_sun": if sunrise_lagnas { "sunrise" } else { "birth" },
        "arudha_mode": if sign_arudhas { "sign" } else { "longitude" },
        "chara_karaka_mode": if eight_karakas { "eight" } else { "mixed" },
        "effective_year_definition": year_settings.year_type as i32,
        "ayanamsa_degrees": ayanamsa_at_birth,
        "node_mode": if true_nodes { "true" } else { "mean" },
        "house_type_id": house_type_id,
        "house_type": house_type_name,
        "house_cusps_in_middle": house_cusps_in_middle,
        "aspect_eval_as_per_parasara": use_parasara_aspects,
        "year_definition": year_def_val,
        "year_length": year_len_val,
    });

    let mut varga_methods = BTreeMap::new();
    for factor in SAPTHAVARGAJA_FACTORS {
        if factor != 1 {
            let key = format!("D{factor}");
            varga_methods.insert(factor, vargas["Lagna"][&key].method);
        }
    }
    let shadbala_raw = compute_jhora_shadbala(
        jd,
        &place,
        &rasi_positions,
        &varga_methods,
        use_parasara_aspects,
        if traditional { period } else { None },
    )?;
    let displayed_motion = display_cheshta(&planet_longitudes, &shadbala_raw[3]);
    let phalas = ishta_kashta_phala(&planet_longitudes, &shadbala_raw[3]);
    let mut shadbala_result: BTreeMap<usize, ShadbalaPlanetEntry> = BTreeMap::new();
    for p in 0..7 {
        let (ishta, kashta) = phalas[p];
        shadbala_result.insert(
            p,
            ShadbalaPlanetEntry {
                sthana: shadbala_raw[0][p],
                kaala: shadbala_raw[1][p],
                dig: shadbala_raw[2][p],
                chesta: shadbala_raw[3][p],
                cheshta_bala: displayed_motion[p],
                naisargika: shadbala_raw[4][p],
                drik: shadbala_raw[5][p],
                rupas: shadbala_raw[6][p],
                virupas: shadbala_raw[6][p],
                in_rupas: shadbala_raw[7][p],
                strength: shadbala_raw[8][p],
                strength_percent: shadbala_raw[8][p] * 100.0,
                ishta_phala: ishta,
                kashta_phala: kashta,
            },
        );
    }

    let vimsopaka_result = compute_vimsopaka(
        &planet_longitudes,
        &vargas,
        cfg.get_bool_option("CompoundRelationshipsFromRasi", false),
    );

    const EXTRA_DASA_NAMES: [&str; 11] = [
        "D6", "D7", "D10", "D12", "D16", "D20", "D24", "D27", "D60", "D66", "D78",
    ];
    let mut extra_dasa_result: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for name in EXTRA_DASA_NAMES {
        extra_dasa_result.insert(name.to_string(), Vec::new());
    }

    let mut bhava_bala_val = json!({});
    let mut extended_dasa_val = json!({});
    let mut aux_marker_result: BTreeMap<String, f64> = BTreeMap::new();
    let mut arudha_signs_str: BTreeMap<String, String> = BTreeMap::new();

    if validated.include_extended_metrics {
        let bb = compute_bhava_bala(
            &shadbala_result,
            full_ascendant,
            &rasi_positions,
            use_parasara_aspects,
        )
        .map_err(|e| CoreError::Calculation(format!("bhava_bala: {e}")))?;
        bhava_bala_val = serde_json::to_value(bb)
            .map_err(|e| CoreError::Calculation(format!("bhava_bala: {e}")))?;

        let dob = CivilDate {
            year: validated.year,
            month: validated.month as i32,
            day: validated.day as i32,
        };
        let tob = (
            validated.hour as f64,
            validated.minute as f64,
            validated.second as f64,
        );
        let ext = compute_extended_dasas(
            jd,
            &place,
            dob,
            tob,
            &planet_longitudes,
            cfg,
            &year_settings,
        )
        .map_err(|e| CoreError::Calculation(format!("extended_dasa: {e}")))?;
        extended_dasa_val = serde_json::to_value(ext)
            .map_err(|e| CoreError::Calculation(format!("extended_dasa: {e}")))?;

        let nodes_in_arudhas = cfg.get_bool_option("NodesInArudhas", true);
        let houses_from_nodes_reversed = cfg.get_bool_option("HousesFromNodesReversed", true);
        aux_marker_result =
            compute_aux_markers(&planet_longitudes, nodes_in_arudhas, houses_from_nodes_reversed);
        if sign_arudhas {
            let signs =
                arudha_signs(&planet_longitudes, nodes_in_arudhas, houses_from_nodes_reversed);
            for (marker, sign) in signs {
                arudha_signs_str.insert(marker.clone(), SIGN_ABBR[sign % 12].to_string());
                aux_marker_result.remove(&marker);
            }
        }
        merge_markers_into_longitudes(&mut planet_longitudes, &aux_marker_result);
    }

    let mut body_details: BTreeMap<String, BodyDetail> = BTreeMap::new();
    for (body, &lon) in &planet_longitudes {
        let segment = (((lon * 3.0) / 10.0).floor() as usize) % 108;
        let nak_idx = segment / 4;
        let pada_idx = segment % 4;
        let navamsa = vargas
            .get(body)
            .and_then(|m| m.get("D9"))
            .map(|e| e.rasi.clone())
            .unwrap_or_else(|| SIGN_ABBR[segment % 12].to_string());
        body_details.insert(
            body.clone(),
            BodyDetail {
                longitude: lon,
                nakshatra: NAKSHATRA_ABBR[nak_idx].to_string(),
                pada: pada_idx + 1,
                rasi: SIGN_ABBR[((lon / 30.0).floor() as usize) % 12].to_string(),
                navamsa,
            },
        );
    }

    let solar_events = SolarEvents {
        sunrise: local_timestamp(jd - elapsed_seconds / 86400.0, false)?,
        sunset: local_timestamp(sunset_utc + place.timezone / 24.0, false)?,
        janma_ghatis: elapsed_seconds / 1440.0,
        hora_lord: PLANETS[hora_lord(day_number, hora_seconds)].to_string(),
    };

    let chara = chara_karakas(&planet_longitudes, eight_karakas, Some(&shadbala_raw[6]));
    let states = planet_states(
        &planet_longitudes,
        elapsed_seconds,
        cfg.get_bool_option("UseCompundRelationshipInAvasthas", false),
    );

    // 新增本命分析字段（增量输出，不影响既有 JHora 8 验收字段）
    let bhava_houses = compute_bhava_houses(full_ascendant, &planet_longitudes, house_cusps_in_middle);
    let planet_motions = compute_planet_motions(&planet_states_6d);
    let graha_drishti = compute_graha_drishti(&planet_longitudes);
    let combustion_cfg = CombustionConfig {
        jhora_special_rule_venus_mercury: cfg
            .get_bool_option("CombustionSpecialRuleVenusMercury", true),
        ..CombustionConfig::default()
    };
    let combustion = compute_combustion(&planet_longitudes, &planet_motions, &combustion_cfg);
    let (planetary_war, planetary_war_jhora) = planetary_war_tables(
        &planet_longitudes,
        &planet_motions,
        &shadbala_result,
        &PlanetaryWarConfig::default(),
    );
    let dignity_result = compute_dignities(&planet_longitudes, &vargas);
    let vargottama = compute_vargottama(&planet_longitudes, &vargas);
    let karakamsha = compute_karakamsha(&chara, &planet_longitudes, &vargas);

    let mut pj = Map::new();
    pj.insert("planet_longitudes".into(), json!(planet_longitudes));
    pj.insert("body_details".into(), json!(body_details));
    pj.insert("chara_karakas".into(), json!(chara));
    pj.insert("nadyamsa".into(), json!(nadi));
    pj.insert("vimsottari_maha".into(), json!(vimsottari.maha));
    pj.insert("solar_events".into(), json!(solar_events));
    pj.insert("planet_states".into(), json!(states));
    pj.insert("bhava_houses".into(), json!(bhava_houses));
    pj.insert("planet_motions".into(), json!(planet_motions));
    pj.insert("graha_drishti".into(), json!(graha_drishti));
    pj.insert("combustion".into(), json!(combustion));
    pj.insert("planetary_war".into(), json!(planetary_war));
    pj.insert("planetary_war_jhora".into(), json!(planetary_war_jhora));
    pj.insert("dignity".into(), json!(dignity_result));
    pj.insert("vargottama".into(), json!(vargottama));
    if let Some(km) = karakamsha {
        pj.insert("karakamsha".into(), json!(km));
    }
    if validated.include_extended_metrics {
        pj.insert("vimsottari_pd".into(), json!(vimsottari.pd));
    }
    pj.insert("vargas".into(), json!(vargas));
    pj.insert("vimsottari".into(), json!(vimsottari.antara));
    pj.insert("ashtottari".into(), json!(ashtottari_rows));
    pj.insert("ashtakavarga".into(), ashtakavarga_result);
    pj.insert("panchanga".into(), json!(panchanga_result));
    pj.insert("shadbala".into(), json!(shadbala_result));
    pj.insert("vimsopaka".into(), json!(vimsopaka_result));
    pj.insert("extra_dasa".into(), json!(extra_dasa_result));
    pj.insert("bhava_bala".into(), bhava_bala_val);
    pj.insert("extended_dasa".into(), extended_dasa_val);
    pj.insert("aux_markers".into(), json!(aux_marker_result));
    if sign_arudhas {
        pj.insert("arudha_signs".into(), json!(arudha_signs_str));
    }
    pj.insert("ephemeris".into(), json!(ephemeris_metadata));
    pj.insert("calculation_config".into(), calculation_config);
    pj.insert("lagna".into(), json!(asc_longitude));
    pj.insert("lagna_sign".into(), json!(asc_sign));
    pj.insert("mc".into(), json!(full_midheaven));
    pj.insert("cusps".into(), json!(house_references));
    pj.insert("source".into(), json!("jhora"));
    Ok(pj)
}

fn assemble_final_chart(pj_result: Map<String, Value>, cfg: &ConfigResult) -> Value {
    let mut ve_result = Map::new();
    for key in [
        "planet_longitudes",
        "body_details",
        "vimsottari",
        "vimsottari_pd",
        "ashtottari",
        "ashtakavarga",
        "chara_karakas",
        "nadyamsa",
        "solar_events",
        "vimsottari_maha",
        "planet_states",
        "bhava_houses",
        "planet_motions",
        "graha_drishti",
        "combustion",
        "planetary_war",
        "planetary_war_jhora",
        "dignity",
        "vargottama",
        "karakamsha",
        "shadbala",
        "vimsopaka",
        "extra_dasa",
        "bhava_bala",
        "extended_dasa",
        "aux_markers",
        "arudha_signs",
        "ephemeris",
        "panchanga",
        "calculation_config",
    ] {
        if let Some(val) = pj_result.get(key) {
            ve_result.insert(key.to_string(), val.clone());
        }
    }

    // 保留早期调用方使用的两个简写字段
    if let Some(pl) = ve_result.get("planet_longitudes").and_then(Value::as_object) {
        let mrityu = pl.get("Mrityu Sphuta").cloned();
        let sookshma = pl.get("Sookshma TriSphuta").cloned();
        if let Some(v) = mrityu {
            ve_result.insert("mrityu_sphuta".to_string(), v);
        }
        if let Some(v) = sookshma {
            ve_result.insert("sookshma_trisphuta".to_string(), v);
        }
    }

    let mut merged = Map::new();
    merged.insert("vedic".to_string(), Value::Object(ve_result));
    for key in ["vargas", "shadbala", "vimsopaka", "extra_dasa", "lagna", "lagna_sign", "mc", "cusps"] {
        if let Some(val) = pj_result.get(key) {
            merged.insert(key.to_string(), val.clone());
        }
    }
    merged.insert("pyjhora".to_string(), Value::Object(pj_result));

    let pp_result = apply_postprocess(&merged, cfg);
    let mut final_chart = merged;
    for (k, v) in &pp_result {
        if k != "chart" {
            final_chart.insert(k.clone(), v.clone());
        }
    }
    if let Some(chart_obj) = pp_result.get("chart").and_then(Value::as_object) {
        for (k, v) in chart_obj {
            final_chart.insert(k.clone(), v.clone());
        }
    }
    let applied = final_chart
        .get("applied_flags")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    final_chart.insert("__applied_flags".to_string(), applied.clone());
    final_chart.insert("_applied_flags".to_string(), applied);

    Value::Object(final_chart)
}

/// 使用指定或默认 INI 文件排盘，返回与 Python `generate_chart` 字段完全对齐的 JSON 值。
pub fn generate_chart(birth_data: &BirthData, config_path: Option<&Path>) -> Result<Value> {
    let validated = validate_birth_data(birth_data)?;
    let cfg = load_config(config_path)?;
    generate_chart_with_config(&validated, &cfg)
}

/// 使用内存 INI 文本排盘（供移动端零外部 INI 文件场景直接调用）。
pub fn generate_chart_with_ini_str(birth_data: &BirthData, ini_text: Option<&str>) -> Result<Value> {
    let validated = validate_birth_data(birth_data)?;
    let cfg = match ini_text {
        Some(text) => parse_config_str(text)?,
        None => parse_config_str(crate::config::DEFAULT_JHORA_INI)?,
    };
    generate_chart_with_config(&validated, &cfg)
}

/// 使用已校验的出生资料和已解析配置执行线程安全排盘。
pub fn generate_chart_with_config(
    validated: &ValidatedBirth,
    cfg: &ConfigResult,
) -> Result<Value> {
    let _guard = lock_engine();
    let pj = build_core_chart(validated, cfg)?;
    Ok(assemble_final_chart(pj, cfg))
}
