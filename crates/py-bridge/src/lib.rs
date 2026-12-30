//! PyO3 过渡桥接层：把 Rust 侧的星历与三方原语（M0–M3）完整暴露给现有 Python 回归测试套件。

use std::collections::BTreeMap;
use std::path::Path;

use ephemeris::ffi;
use jhora_core::{BirthData, CoreError};
use pyo3::exceptions::{PyFileNotFoundError, PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyAny;
use vedic_primitives::ashtakavarga;
use vedic_primitives::calendar::{self, BodyId, BodyPosition, CivilDate, Place};
use vedic_primitives::charts;
use vedic_primitives::constants::{DhasaYearDuration, DrigType};
use vedic_primitives::dasha;
use vedic_primitives::drik;
use vedic_primitives::house;
use vedic_primitives::strength;

fn to_py_err(err: ephemeris::EphemerisError) -> PyErr {
    PyRuntimeError::new_err(err.to_string())
}

fn core_to_py_err(err: CoreError) -> PyErr {
    match err {
        CoreError::Validation(msg) => PyValueError::new_err(msg),
        CoreError::ConfigNotFound(msg) => {
            PyFileNotFoundError::new_err(format!("Configuration file not found: {msg}"))
        }
        CoreError::ConfigLoad(msg) => PyRuntimeError::new_err(msg),
        CoreError::EphemerisConfig(msg) => PyRuntimeError::new_err(msg),
        CoreError::Calculation(msg) => PyRuntimeError::new_err(msg),
    }
}

fn parse_body_id(obj: &Bound<'_, PyAny>) -> PyResult<BodyId> {
    if let Ok(s) = obj.extract::<String>() {
        if s == "L" {
            return Ok(BodyId::Ascendant);
        }
        if let Ok(id) = s.parse::<usize>() {
            return Ok(BodyId::Planet(id));
        }
    }
    if let Ok(id) = obj.extract::<usize>() {
        return Ok(BodyId::Planet(id));
    }
    Err(PyValueError::new_err("无效的天体标识（期望 'L' 或 0..8）"))
}

fn parse_positions(items: Vec<(Bound<'_, PyAny>, (usize, f64))>) -> PyResult<Vec<BodyPosition>> {
    items
        .into_iter()
        .map(|(body_obj, (sign, degree))| {
            Ok(BodyPosition {
                body: parse_body_id(&body_obj)?,
                sign,
                degree,
            })
        })
        .collect()
}

fn positions_to_py(py: Python<'_>, positions: Vec<BodyPosition>) -> PyResult<Vec<(Py<PyAny>, (usize, f64))>> {
    positions
        .into_iter()
        .map(|p| {
            let key: Py<PyAny> = match p.body {
                BodyId::Ascendant => "L".into_pyobject(py)?.into_any().unbind(),
                BodyId::Planet(id) => id.into_pyobject(py)?.into_any().unbind(),
            };
            Ok((key, (p.sign, p.degree)))
        })
        .collect()
}

fn parse_houses12(houses: Vec<String>) -> PyResult<[String; 12]> {
    if houses.len() != 12 {
        return Err(PyValueError::new_err(format!(
            "期望 12 宫列表，实际长度 {}",
            houses.len()
        )));
    }
    Ok(houses.try_into().unwrap())
}

fn make_place(name: &str, lat: f64, lon: f64, tz: f64, elev: f64) -> Place {
    Place::new(name, lat, lon, tz, elev)
}

// ---------------- M0: Swiss Ephemeris 封装 ----------------

#[cfg(feature = "backend-open")]
use ephemeris::open::with_swiss_model;

#[cfg(not(feature = "backend-open"))]
fn with_swiss_model<T>(f: impl FnOnce() -> T) -> T {
    f()
}

#[pyfunction]
fn swe_version() -> String {
    ephemeris::version()
}

#[pyfunction]
fn swe_set_ephe_path(path: &str) -> PyResult<()> {
    ephemeris::set_ephe_path(path).map_err(to_py_err)
}

#[pyfunction]
fn swe_set_topo(geolon: f64, geolat: f64, geoalt: f64) {
    ephemeris::set_topo(geolon, geolat, geoalt);
}

#[pyfunction]
#[pyo3(signature = (sid_mode, t0 = 0.0, ayan_t0 = 0.0))]
fn swe_set_sid_mode(sid_mode: i32, t0: f64, ayan_t0: f64) -> PyResult<()> {
    ephemeris::set_sid_mode(sid_mode, t0, ayan_t0).map_err(to_py_err)
}

#[pyfunction]
fn swe_set_delta_t_userdef(dt: f64) {
    ephemeris::set_delta_t_userdef(dt);
}

#[pyfunction]
fn swe_close() {
    ephemeris::close();
}

#[pyfunction]
#[pyo3(signature = (tjd, ipl, flags = ffi::SEFLG_SWIEPH))]
fn swe_calc(tjd: f64, ipl: i32, flags: i32) -> PyResult<((f64, f64, f64, f64, f64, f64), i32)> {
    let (xx, ret) = with_swiss_model(|| ephemeris::calc(tjd, ipl, flags)).map_err(to_py_err)?;
    Ok(((xx[0], xx[1], xx[2], xx[3], xx[4], xx[5]), ret))
}

#[pyfunction]
#[pyo3(signature = (tjd_ut, ipl, flags = ffi::SEFLG_SWIEPH))]
fn swe_calc_ut(
    tjd_ut: f64,
    ipl: i32,
    flags: i32,
) -> PyResult<((f64, f64, f64, f64, f64, f64), i32)> {
    let (xx, ret) =
        with_swiss_model(|| ephemeris::calc_ut(tjd_ut, ipl, flags)).map_err(to_py_err)?;
    Ok(((xx[0], xx[1], xx[2], xx[3], xx[4], xx[5]), ret))
}

#[pyfunction]
#[pyo3(signature = (star, tjd, flags = ffi::SEFLG_SWIEPH))]
fn swe_fixstar(
    star: &str,
    tjd: f64,
    flags: i32,
) -> PyResult<((f64, f64, f64, f64, f64, f64), String, i32)> {
    let (xx, name, ret) =
        with_swiss_model(|| ephemeris::fixstar(star, tjd, flags)).map_err(to_py_err)?;
    Ok(((xx[0], xx[1], xx[2], xx[3], xx[4], xx[5]), name, ret))
}

#[pyfunction]
#[pyo3(signature = (star, tjd_ut, flags = ffi::SEFLG_SWIEPH))]
fn swe_fixstar_ut(
    star: &str,
    tjd_ut: f64,
    flags: i32,
) -> PyResult<((f64, f64, f64, f64, f64, f64), String, i32)> {
    let (xx, name, ret) =
        with_swiss_model(|| ephemeris::fixstar_ut(star, tjd_ut, flags)).map_err(to_py_err)?;
    Ok(((xx[0], xx[1], xx[2], xx[3], xx[4], xx[5]), name, ret))
}

#[pyfunction]
fn swe_get_ayanamsa_ex(tjd_et: f64, flags: i32) -> PyResult<(i32, f64)> {
    with_swiss_model(|| ephemeris::get_ayanamsa_ex(tjd_et, flags)).map_err(to_py_err)
}

#[pyfunction]
fn swe_get_ayanamsa_ex_ut(tjd_ut: f64, flags: i32) -> PyResult<(i32, f64)> {
    with_swiss_model(|| ephemeris::get_ayanamsa_ex_ut(tjd_ut, flags)).map_err(to_py_err)
}

#[pyfunction]
fn swe_get_ayanamsa_ut(tjd_ut: f64) -> f64 {
    with_swiss_model(|| ephemeris::get_ayanamsa_ut(tjd_ut))
}

#[pyfunction]
fn swe_get_ayanamsa(tjd_et: f64) -> f64 {
    with_swiss_model(|| ephemeris::get_ayanamsa(tjd_et))
}

#[pyfunction]
fn swe_deltat(tjd: f64) -> f64 {
    ephemeris::deltat(tjd)
}

#[pyfunction]
#[pyo3(signature = (tjd, flags = ffi::SEFLG_SWIEPH))]
fn swe_deltat_ex(tjd: f64, flags: i32) -> PyResult<f64> {
    ephemeris::deltat_ex(tjd, flags).map_err(to_py_err)
}

#[pyfunction]
#[pyo3(signature = (year, month, day, hour = 0.0, calendar = ffi::SE_GREG_CAL))]
fn swe_julday(year: i32, month: i32, day: i32, hour: f64, calendar: i32) -> f64 {
    ephemeris::julday(year, month, day, hour, calendar)
}

#[pyfunction]
#[pyo3(signature = (jd, calendar = ffi::SE_GREG_CAL))]
fn swe_revjul(jd: f64, calendar: i32) -> (i32, i32, i32, f64) {
    ephemeris::revjul(jd, calendar)
}

#[pyfunction]
#[pyo3(signature = (tjd_ut, lat, lon, hsys = b'P', flags = 0))]
fn swe_houses_ex(
    tjd_ut: f64,
    lat: f64,
    lon: f64,
    hsys: u8,
    flags: i32,
) -> PyResult<(Vec<f64>, Vec<f64>)> {
    let (cusps, angles) = with_swiss_model(|| ephemeris::houses_ex(tjd_ut, lat, lon, hsys, flags))
        .map_err(to_py_err)?;
    Ok((cusps.to_vec(), angles.to_vec()))
}

#[pyfunction]
fn swe_cotrans(xpo: (f64, f64, f64), eps: f64) -> (f64, f64, f64) {
    let out = ephemeris::cotrans([xpo.0, xpo.1, xpo.2], eps);
    (out[0], out[1], out[2])
}

#[pyfunction]
fn swe_azalt(
    tjd_ut: f64,
    calc_flag: i32,
    geopos: (f64, f64, f64),
    atpress: f64,
    attemp: f64,
    xin: (f64, f64, f64),
) -> (f64, f64, f64) {
    let out = with_swiss_model(|| {
        ephemeris::azalt(
            tjd_ut,
            calc_flag,
            [geopos.0, geopos.1, geopos.2],
            atpress,
            attemp,
            [xin.0, xin.1, xin.2],
        )
    });
    (out[0], out[1], out[2])
}

#[pyfunction]
#[pyo3(signature = (tjd_ut, ipl, rsmi, geopos = (0.0, 0.0, 0.0), atpress = 0.0, attemp = 0.0, flags = ffi::SEFLG_SWIEPH, starname = None))]
fn swe_rise_trans(
    tjd_ut: f64,
    ipl: i32,
    rsmi: i32,
    geopos: (f64, f64, f64),
    atpress: f64,
    attemp: f64,
    flags: i32,
    starname: Option<&str>,
) -> PyResult<(i32, Vec<f64>)> {
    let (ret, tret) = with_swiss_model(|| {
        ephemeris::rise_trans(
            tjd_ut,
            ipl,
            starname,
            flags,
            rsmi,
            [geopos.0, geopos.1, geopos.2],
            atpress,
            attemp,
        )
    })
    .map_err(to_py_err)?;
    Ok((ret, tret.to_vec()))
}

#[pyfunction]
fn swe_day_of_week(jd: f64) -> i32 {
    ephemeris::day_of_week(jd)
}

#[pyfunction]
fn swe_sidtime(tjd_ut: f64) -> f64 {
    with_swiss_model(|| ephemeris::sidtime(tjd_ut))
}

#[pyfunction]
#[pyo3(signature = (x2cross, jd_ut, flags = ffi::SEFLG_SWIEPH))]
fn swe_solcross_ut(x2cross: f64, jd_ut: f64, flags: i32) -> PyResult<f64> {
    with_swiss_model(|| ephemeris::solcross_ut(x2cross, jd_ut, flags)).map_err(to_py_err)
}

// ---------------- M1: calendar / drik / charts / house ----------------

#[pyfunction]
fn vp_julian_day_number(year: i32, month: i32, day: i32, hour: f64, minute: f64, second: f64) -> f64 {
    calendar::julian_day_number(CivilDate { year, month, day }, hour, minute, second)
}

#[pyfunction]
fn vp_gregorian_to_jd(year: i32, month: i32, day: i32) -> f64 {
    calendar::gregorian_to_jd(CivilDate { year, month, day })
}

#[pyfunction]
fn vp_jd_to_gregorian(jd: f64) -> (i32, i32, i32, f64) {
    calendar::jd_to_gregorian(jd)
}

#[pyfunction]
fn vp_count_rasis(from_sign: usize, to_sign: usize) -> usize {
    calendar::count_rasis(from_sign, to_sign)
}

#[pyfunction]
fn vp_house_planet_list(items: Vec<(Bound<'_, PyAny>, (usize, f64))>) -> PyResult<Vec<String>> {
    let pos = parse_positions(items)?;
    Ok(calendar::house_planet_list(&pos).to_vec())
}

#[pyfunction]
fn vp_drik_set_planet_list(true_nodes: bool) {
    drik::set_planet_list(true_nodes);
}

#[pyfunction]
fn vp_drik_planet_list() -> Vec<(i32, usize)> {
    drik::planet_list().to_vec()
}

#[pyfunction]
fn vp_drik_planet_flags() -> i32 {
    drik::planet_flags()
}

#[pyfunction]
#[pyo3(signature = (mode, ayanamsa_value = None, jd = None))]
fn vp_drik_set_ayanamsa_mode(
    mode: &str,
    ayanamsa_value: Option<f64>,
    jd: Option<f64>,
) -> PyResult<()> {
    drik::set_ayanamsa_mode(mode, ayanamsa_value, jd).map_err(to_py_err)
}

#[pyfunction]
fn vp_drik_sidereal_longitude(jd_utc: f64, swe_planet: i32) -> PyResult<f64> {
    drik::sidereal_longitude(jd_utc, swe_planet).map_err(to_py_err)
}

#[pyfunction]
fn vp_drik_sunrise(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<(f64, String, f64)> {
    let place = make_place("p", lat, lon, tz, elev);
    drik::sunrise(jd_local, &place).map_err(to_py_err)
}

#[pyfunction]
fn vp_drik_vaara(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> usize {
    let place = make_place("p", lat, lon, tz, elev);
    drik::vaara(jd_local, &place)
}

#[pyfunction]
fn vp_drik_sree_lagna(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<(usize, f64)> {
    let place = make_place("p", lat, lon, tz, elev);
    drik::sree_lagna(jd_local, &place).map_err(to_py_err)
}

#[pyfunction]
fn vp_drik_dhasa_year_duration(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64, duration_type: i32) -> PyResult<f64> {
    let dt = DhasaYearDuration::from_i32(duration_type)
        .ok_or_else(|| PyValueError::new_err(format!("未知的大运年长编号: {duration_type}")))?;
    let place = make_place("p", lat, lon, tz, elev);
    Ok(drik::dhasa_year_duration(jd_local, &place, dt))
}

#[pyfunction]
fn vp_charts_rasi_chart(
    py: Python<'_>,
    jd_local: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
) -> PyResult<Vec<(Py<PyAny>, (usize, f64))>> {
    let place = make_place("p", lat, lon, tz, elev);
    let pos = drik::rasi_chart(jd_local, &place).map_err(to_py_err)?;
    positions_to_py(py, pos)
}

#[pyfunction]
#[pyo3(signature = (jd_local, lat, lon, tz, elev, factor = 1, method = 1))]
fn vp_charts_divisional_chart(
    py: Python<'_>,
    jd_local: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
    factor: usize,
    method: usize,
) -> PyResult<Vec<(Py<PyAny>, (usize, f64))>> {
    let place = make_place("p", lat, lon, tz, elev);
    let pos = drik::divisional_chart(jd_local, &place, factor, method)
        .map_err(|e| PyRuntimeError::new_err(e.to_string()))?;
    positions_to_py(py, pos)
}

#[pyfunction]
#[pyo3(signature = (coords, factor = 1, method = 1))]
fn vp_charts_divisional_positions(
    coords: Vec<(usize, f64)>,
    factor: usize,
    method: usize,
) -> PyResult<Vec<(usize, f64)>> {
    coords
        .into_iter()
        .map(|(sign, deg)| {
            charts::divisional_sign_and_degree(sign, deg, factor, method)
                .map_err(|e| PyValueError::new_err(e.to_string()))
        })
        .collect()
}

#[pyfunction]
fn vp_house_kendras() -> Vec<Vec<usize>> {
    house::kendras().iter().map(|r| r.to_vec()).collect()
}

#[pyfunction]
fn vp_house_aspected_planets(houses: Vec<String>, raasi: usize) -> PyResult<Vec<usize>> {
    let h = parse_houses12(houses)?;
    Ok(house::aspected_planets_of_raasi(&h, raasi))
}

#[pyfunction]
fn vp_house_compound_relationships(houses: Vec<String>) -> PyResult<Vec<Vec<i32>>> {
    let h = parse_houses12(houses)?;
    Ok(house::compound_relationships(&h)
        .iter()
        .map(|r| r.to_vec())
        .collect())
}

#[pyfunction]
#[pyo3(signature = (items, sign, check_during_dhasa = false))]
fn vp_house_owner(
    items: Vec<(Bound<'_, PyAny>, (usize, f64))>,
    sign: usize,
    check_during_dhasa: bool,
) -> PyResult<usize> {
    let pos = parse_positions(items)?;
    Ok(house::house_owner_from_positions(&pos, sign, check_during_dhasa))
}

#[pyfunction]
fn vp_house_stronger_rasi(
    items: Vec<(Bound<'_, PyAny>, (usize, f64))>,
    rasi1: usize,
    rasi2: usize,
) -> PyResult<usize> {
    let pos = parse_positions(items)?;
    Ok(house::stronger_rasi_from_positions(&pos, rasi1, rasi2))
}

#[pyfunction]
fn vp_house_sthira_karakas(items: Vec<(Bound<'_, PyAny>, (usize, f64))>) -> PyResult<Vec<usize>> {
    let pos = parse_positions(items)?;
    Ok(house::sthira_karakas(&pos).to_vec())
}

// ---------------- M2: ashtakavarga / strength ----------------

#[pyfunction]
fn vp_ashtakavarga(houses: Vec<String>) -> PyResult<(Vec<Vec<i32>>, Vec<i32>, Vec<Vec<Vec<i32>>>)> {
    let h = parse_houses12(houses)?;
    let res = ashtakavarga::compute_ashtakavarga(&h);
    let bhinna = res.bhinna.iter().map(|r| r.to_vec()).collect();
    let sav = res.samudhaya.to_vec();
    let prastara = res
        .prastara
        .iter()
        .map(|m| m.iter().map(|r| r.to_vec()).collect())
        .collect();
    Ok((bhinna, sav, prastara))
}

#[pyfunction]
fn vp_strength_days_from_epoch(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> f64 {
    let place = make_place("p", lat, lon, tz, elev);
    strength::days_from_epoch(jd_local, &place)
}

#[pyfunction]
fn vp_strength_sapthavargaja_single(
    items: Vec<(Bound<'_, PyAny>, (usize, f64))>,
    factor: usize,
    compound_rel: Vec<Vec<i32>>,
) -> PyResult<Vec<f64>> {
    if compound_rel.len() < 9 || compound_rel.iter().take(9).any(|r| r.len() < 9) {
        return Err(PyValueError::new_err("compound_rel 必须为 9x9 矩阵"));
    }
    let mut mat = [[0i32; 9]; 9];
    for i in 0..9 {
        for j in 0..9 {
            mat[i][j] = compound_rel[i][j];
        }
    }
    let pos = parse_positions(items)?;
    let mut out = strength::sapthavargaja_bala_single(&pos, factor, &mat).to_vec();
    out.push(0.0); // 保持与 8 元素兼容返回长度一致
    Ok(out)
}

#[pyfunction]
fn vp_strength_ojayugama(
    rasi: Vec<(Bound<'_, PyAny>, (usize, f64))>,
    navamsa: Vec<(Bound<'_, PyAny>, (usize, f64))>,
) -> PyResult<Vec<f64>> {
    let r = parse_positions(rasi)?;
    let n = parse_positions(navamsa)?;
    Ok(strength::ojayugama_bala(&r, &n).to_vec())
}

#[pyfunction]
fn vp_strength_kendra(rasi: Vec<(Bound<'_, PyAny>, (usize, f64))>) -> PyResult<Vec<f64>> {
    let r = parse_positions(rasi)?;
    Ok(strength::kendra_bala(&r).to_vec())
}

#[pyfunction]
fn vp_strength_tribhaga(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::tribhaga_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_vaaradhipathi(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::vaaradhipathi(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_bhava_drik_curve(angle: f64, planet: usize) -> f64 {
    strength::bhava_drik_bala_curve(angle, planet)
}

#[pyfunction]
fn vp_strength_bhava_dig(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::bhava_dig_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_bhava_drishti(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::bhava_drishti_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_shad_bala(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<Vec<f64>>> {
    let place = make_place("p", lat, lon, tz, elev);
    let mat = strength::shad_bala(jd_local, &place).map_err(to_py_err)?;
    Ok(mat.iter().map(|r| r.to_vec()).collect())
}

#[pyfunction]
fn vp_strength_nathonnath(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> Vec<f64> {
    let place = make_place("p", lat, lon, tz, elev);
    strength::nathonnath_bala(jd_local, &place).to_vec()
}

#[pyfunction]
fn vp_strength_paksha(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::paksha_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_hora(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::hora_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_ayana(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::ayana_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
fn vp_strength_yuddha(jd_local: f64, lat: f64, lon: f64, tz: f64, elev: f64) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::yuddha_bala(jd_local, &place).map_err(to_py_err)?.to_vec())
}

#[pyfunction]
#[pyo3(signature = (jd_local, lat, lon, tz, elev, use_epoch_table = true))]
fn vp_strength_cheshta_base(
    jd_local: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
    use_epoch_table: bool,
) -> PyResult<Vec<f64>> {
    let place = make_place("p", lat, lon, tz, elev);
    Ok(strength::cheshta_bala_base(jd_local, &place, use_epoch_table)
        .map_err(to_py_err)?
        .to_vec())
}

// ---------------- M3: 4 套基础大运 ----------------

type DashaPyRow = ((usize, usize), (i32, i32, i32, f64), f64);

fn rows_to_py(rows: Vec<dasha::DashaPeriodRow>) -> Vec<DashaPyRow> {
    rows.into_iter()
        .map(|r| ((r.maha, r.antara), r.start, r.duration_years))
        .collect()
}

#[pyfunction]
fn vp_dasha_ashtottari(
    jd_local: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
    duration_type: i32,
) -> PyResult<Vec<DashaPyRow>> {
    let dt = DhasaYearDuration::from_i32(duration_type)
        .ok_or_else(|| PyValueError::new_err(format!("未知的大运年长编号: {duration_type}")))?;
    let place = make_place("p", lat, lon, tz, elev);
    let rows = dasha::ashtottari_dhasa_bhukthi(jd_local, &place, dt).map_err(to_py_err)?;
    Ok(rows_to_py(rows))
}

#[pyfunction]
fn vp_dasha_drig(
    jd_local: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
    method: i32,
    duration_type: i32,
) -> PyResult<Vec<DashaPyRow>> {
    let dt = DhasaYearDuration::from_i32(duration_type)
        .ok_or_else(|| PyValueError::new_err(format!("未知的大运年长编号: {duration_type}")))?;
    let dm = if method == 2 {
        DrigType::PvrBook
    } else {
        DrigType::PvrPaper
    };
    let place = make_place("p", lat, lon, tz, elev);
    let rows = dasha::drig_dhasa_antardhasa(jd_local, &place, dm, dt).map_err(to_py_err)?;
    Ok(rows_to_py(rows))
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn vp_dasha_shoola(
    year: i32,
    month: i32,
    day: i32,
    hour: f64,
    minute: f64,
    second: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
    house_index: usize,
    duration_type: i32,
) -> PyResult<Vec<DashaPyRow>> {
    let dt = DhasaYearDuration::from_i32(duration_type)
        .ok_or_else(|| PyValueError::new_err(format!("未知的大运年长编号: {duration_type}")))?;
    let place = make_place("p", lat, lon, tz, elev);
    let rows = dasha::shoola_dhasa_bhukthi(
        CivilDate { year, month, day },
        hour,
        minute,
        second,
        &place,
        house_index,
        dt,
    )
    .map_err(to_py_err)?;
    Ok(rows_to_py(rows))
}

#[pyfunction]
#[allow(clippy::too_many_arguments)]
fn vp_dasha_niryaana(
    year: i32,
    month: i32,
    day: i32,
    hour: f64,
    minute: f64,
    second: f64,
    lat: f64,
    lon: f64,
    tz: f64,
    elev: f64,
    duration_type: i32,
) -> PyResult<Vec<DashaPyRow>> {
    let dt = DhasaYearDuration::from_i32(duration_type)
        .ok_or_else(|| PyValueError::new_err(format!("未知的大运年长编号: {duration_type}")))?;
    let place = make_place("p", lat, lon, tz, elev);
    let rows = dasha::niryaana_shoola_dhasa_bhukthi(
        CivilDate { year, month, day },
        hour,
        minute,
        second,
        &place,
        dt,
    )
    .map_err(to_py_err)?;
    Ok(rows_to_py(rows))
}

// ---------------- M4: jhora-core 完整排盘入口 ----------------

#[pyfunction]
fn core_version() -> String {
    jhora_core::core_version().to_string()
}

#[pyfunction]
#[pyo3(signature = (birth_json, config_path = None))]
fn core_generate_chart_json(birth_json: &str, config_path: Option<&str>) -> PyResult<String> {
    let birth: BirthData = serde_json::from_str(birth_json)
        .map_err(|e| PyValueError::new_err(format!("Invalid birth_data: {e}")))?;
    let chart = jhora_core::generate_chart(&birth, config_path.map(Path::new))
        .map_err(core_to_py_err)?;
    serde_json::to_string(&chart).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (birth_json, ini_text = None))]
fn core_generate_chart_with_ini_json(birth_json: &str, ini_text: Option<&str>) -> PyResult<String> {
    let birth: BirthData = serde_json::from_str(birth_json)
        .map_err(|e| PyValueError::new_err(format!("Invalid birth_data: {e}")))?;
    let chart = jhora_core::generate_chart_with_ini_str(&birth, ini_text).map_err(core_to_py_err)?;
    serde_json::to_string(&chart).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (ini_path = None))]
fn core_load_config_json(ini_path: Option<&str>) -> PyResult<String> {
    let cfg = jhora_core::load_config(ini_path.map(Path::new)).map_err(core_to_py_err)?;
    serde_json::to_string(&cfg).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
fn core_parse_config_str_json(ini_text: &str) -> PyResult<String> {
    let cfg = jhora_core::parse_config_str(ini_text).map_err(core_to_py_err)?;
    serde_json::to_string(&cfg).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (longitudes_json, recommended = false))]
fn core_nadyamsa_json(longitudes_json: &str, recommended: bool) -> PyResult<String> {
    let longs: BTreeMap<String, f64> = serde_json::from_str(longitudes_json)
        .map_err(|e| PyValueError::new_err(format!("Invalid longitudes: {e}")))?;
    let res = jhora_core::varga::nadyamsa(&longs, recommended);
    serde_json::to_string(&res).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
#[pyo3(signature = (longitudes_json, eight_planets = false, shadbala = None))]
fn core_chara_karakas_json(
    longitudes_json: &str,
    eight_planets: bool,
    shadbala: Option<Vec<f64>>,
) -> PyResult<String> {
    let longs: BTreeMap<String, f64> = serde_json::from_str(longitudes_json)
        .map_err(|e| PyValueError::new_err(format!("Invalid longitudes: {e}")))?;
    let res = jhora_core::planet_states::chara_karakas(&longs, eight_planets, shadbala.as_deref());
    serde_json::to_string(&res).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
fn core_planet_states_json(
    longitudes_json: &str,
    elapsed_seconds: f64,
    use_compound: bool,
) -> PyResult<String> {
    let longs: BTreeMap<String, f64> = serde_json::from_str(longitudes_json)
        .map_err(|e| PyValueError::new_err(format!("Invalid longitudes: {e}")))?;
    let res = jhora_core::planet_states::planet_states(&longs, elapsed_seconds, use_compound);
    serde_json::to_string(&res).map_err(|e| PyRuntimeError::new_err(e.to_string()))
}

#[pyfunction]
fn core_jhora8_delta_t_seconds(jd_utc: f64) -> f64 {
    jhora_core::ephemeris_compat::jhora8_delta_t_seconds(jd_utc)
}

#[pyfunction]
fn core_jhora8_delta_t_override(jd_utc: f64) -> Option<f64> {
    jhora_core::ephemeris_compat::jhora8_delta_t_override(jd_utc)
}

#[pymodule]
fn jhora_py_bridge(m: &Bound<'_, PyModule>) -> PyResult<()> {
    // M0: Swiss Ephemeris
    m.add_function(wrap_pyfunction!(swe_version, m)?)?;
    m.add_function(wrap_pyfunction!(swe_set_ephe_path, m)?)?;
    m.add_function(wrap_pyfunction!(swe_set_topo, m)?)?;
    m.add_function(wrap_pyfunction!(swe_set_sid_mode, m)?)?;
    m.add_function(wrap_pyfunction!(swe_set_delta_t_userdef, m)?)?;
    m.add_function(wrap_pyfunction!(swe_close, m)?)?;
    m.add_function(wrap_pyfunction!(swe_calc, m)?)?;
    m.add_function(wrap_pyfunction!(swe_calc_ut, m)?)?;
    m.add_function(wrap_pyfunction!(swe_fixstar, m)?)?;
    m.add_function(wrap_pyfunction!(swe_fixstar_ut, m)?)?;
    m.add_function(wrap_pyfunction!(swe_get_ayanamsa_ex, m)?)?;
    m.add_function(wrap_pyfunction!(swe_get_ayanamsa_ex_ut, m)?)?;
    m.add_function(wrap_pyfunction!(swe_get_ayanamsa_ut, m)?)?;
    m.add_function(wrap_pyfunction!(swe_get_ayanamsa, m)?)?;
    m.add_function(wrap_pyfunction!(swe_deltat, m)?)?;
    m.add_function(wrap_pyfunction!(swe_deltat_ex, m)?)?;
    m.add_function(wrap_pyfunction!(swe_julday, m)?)?;
    m.add_function(wrap_pyfunction!(swe_revjul, m)?)?;
    m.add_function(wrap_pyfunction!(swe_houses_ex, m)?)?;
    m.add_function(wrap_pyfunction!(swe_cotrans, m)?)?;
    m.add_function(wrap_pyfunction!(swe_azalt, m)?)?;
    m.add_function(wrap_pyfunction!(swe_rise_trans, m)?)?;
    m.add_function(wrap_pyfunction!(swe_day_of_week, m)?)?;
    m.add_function(wrap_pyfunction!(swe_sidtime, m)?)?;
    m.add_function(wrap_pyfunction!(swe_solcross_ut, m)?)?;

    // M1
    m.add_function(wrap_pyfunction!(vp_julian_day_number, m)?)?;
    m.add_function(wrap_pyfunction!(vp_gregorian_to_jd, m)?)?;
    m.add_function(wrap_pyfunction!(vp_jd_to_gregorian, m)?)?;
    m.add_function(wrap_pyfunction!(vp_count_rasis, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_planet_list, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_set_planet_list, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_planet_list, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_planet_flags, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_set_ayanamsa_mode, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_sidereal_longitude, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_sunrise, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_vaara, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_sree_lagna, m)?)?;
    m.add_function(wrap_pyfunction!(vp_drik_dhasa_year_duration, m)?)?;
    m.add_function(wrap_pyfunction!(vp_charts_rasi_chart, m)?)?;
    m.add_function(wrap_pyfunction!(vp_charts_divisional_chart, m)?)?;
    m.add_function(wrap_pyfunction!(vp_charts_divisional_positions, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_kendras, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_aspected_planets, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_compound_relationships, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_owner, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_stronger_rasi, m)?)?;
    m.add_function(wrap_pyfunction!(vp_house_sthira_karakas, m)?)?;

    // M2
    m.add_function(wrap_pyfunction!(vp_ashtakavarga, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_days_from_epoch, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_sapthavargaja_single, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_ojayugama, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_kendra, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_tribhaga, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_vaaradhipathi, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_bhava_drik_curve, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_bhava_dig, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_bhava_drishti, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_shad_bala, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_nathonnath, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_paksha, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_hora, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_ayana, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_yuddha, m)?)?;
    m.add_function(wrap_pyfunction!(vp_strength_cheshta_base, m)?)?;

    // M3
    m.add_function(wrap_pyfunction!(vp_dasha_ashtottari, m)?)?;
    m.add_function(wrap_pyfunction!(vp_dasha_drig, m)?)?;
    m.add_function(wrap_pyfunction!(vp_dasha_shoola, m)?)?;
    m.add_function(wrap_pyfunction!(vp_dasha_niryaana, m)?)?;

    // M4: jhora-core
    m.add_function(wrap_pyfunction!(core_version, m)?)?;
    m.add_function(wrap_pyfunction!(core_generate_chart_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_generate_chart_with_ini_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_load_config_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_parse_config_str_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_nadyamsa_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_chara_karakas_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_planet_states_json, m)?)?;
    m.add_function(wrap_pyfunction!(core_jhora8_delta_t_seconds, m)?)?;
    m.add_function(wrap_pyfunction!(core_jhora8_delta_t_override, m)?)?;

    // Swiss Ephemeris constants
    m.add("JUL_CAL", ffi::SE_JUL_CAL)?;
    m.add("GREG_CAL", ffi::SE_GREG_CAL)?;
    m.add("SUN", ffi::SE_SUN)?;
    m.add("MOON", ffi::SE_MOON)?;
    m.add("MERCURY", ffi::SE_MERCURY)?;
    m.add("VENUS", ffi::SE_VENUS)?;
    m.add("MARS", ffi::SE_MARS)?;
    m.add("JUPITER", ffi::SE_JUPITER)?;
    m.add("SATURN", ffi::SE_SATURN)?;
    m.add("URANUS", ffi::SE_URANUS)?;
    m.add("NEPTUNE", ffi::SE_NEPTUNE)?;
    m.add("PLUTO", ffi::SE_PLUTO)?;
    m.add("MEAN_NODE", ffi::SE_MEAN_NODE)?;
    m.add("TRUE_NODE", ffi::SE_TRUE_NODE)?;

    m.add("FLG_JPLEPH", ffi::SEFLG_JPLEPH)?;
    m.add("FLG_SWIEPH", ffi::SEFLG_SWIEPH)?;
    m.add("FLG_MOSEPH", ffi::SEFLG_MOSEPH)?;
    m.add("FLG_HELCTR", ffi::SEFLG_HELCTR)?;
    m.add("FLG_TRUEPOS", ffi::SEFLG_TRUEPOS)?;
    m.add("FLG_J2000", ffi::SEFLG_J2000)?;
    m.add("FLG_NONUT", ffi::SEFLG_NONUT)?;
    m.add("FLG_SPEED", ffi::SEFLG_SPEED)?;
    m.add("FLG_NOABERR", ffi::SEFLG_NOABERR)?;
    m.add("FLG_NOGDEFL", ffi::SEFLG_NOGDEFL)?;
    m.add("FLG_ASTROMETRIC", ffi::SEFLG_ASTROMETRIC)?;
    m.add("FLG_EQUATORIAL", ffi::SEFLG_EQUATORIAL)?;
    m.add("FLG_XYZ", ffi::SEFLG_XYZ)?;
    m.add("FLG_RADIANS", ffi::SEFLG_RADIANS)?;
    m.add("FLG_BARYCTR", ffi::SEFLG_BARYCTR)?;
    m.add("FLG_TOPOCTR", ffi::SEFLG_TOPOCTR)?;
    m.add("FLG_TROPICAL", ffi::SEFLG_TROPICAL)?;
    m.add("FLG_SIDEREAL", ffi::SEFLG_SIDEREAL)?;
    m.add("FLG_ICRS", ffi::SEFLG_ICRS)?;
    m.add("FLG_DEFAULTEPH", ffi::SEFLG_DEFAULTEPH)?;

    m.add("SIDM_FAGAN_BRADLEY", ffi::SE_SIDM_FAGAN_BRADLEY)?;
    m.add("SIDM_LAHIRI", ffi::SE_SIDM_LAHIRI)?;
    m.add("SIDM_DELUCE", ffi::SE_SIDM_DELUCE)?;
    m.add("SIDM_RAMAN", ffi::SE_SIDM_RAMAN)?;
    m.add("SIDM_USHASHASHI", ffi::SE_SIDM_USHASHASHI)?;
    m.add("SIDM_KRISHNAMURTI", ffi::SE_SIDM_KRISHNAMURTI)?;
    m.add("SIDM_DJWHAL_KHUL", ffi::SE_SIDM_DJWHAL_KHUL)?;
    m.add("SIDM_YUKTESHWAR", ffi::SE_SIDM_YUKTESHWAR)?;
    m.add("SIDM_JN_BHASIN", ffi::SE_SIDM_JN_BHASIN)?;
    m.add("SIDM_BABYL_KUGLER1", ffi::SE_SIDM_BABYL_KUGLER1)?;
    m.add("SIDM_BABYL_KUGLER2", ffi::SE_SIDM_BABYL_KUGLER2)?;
    m.add("SIDM_BABYL_KUGLER3", ffi::SE_SIDM_BABYL_KUGLER3)?;
    m.add("SIDM_BABYL_HUBER", ffi::SE_SIDM_BABYL_HUBER)?;
    m.add("SIDM_BABYL_ETPSC", ffi::SE_SIDM_BABYL_ETPSC)?;
    m.add("SIDM_ALDEBARAN_15TAU", ffi::SE_SIDM_ALDEBARAN_15TAU)?;
    m.add("SIDM_HIPPARCHOS", ffi::SE_SIDM_HIPPARCHOS)?;
    m.add("SIDM_SASSANIAN", ffi::SE_SIDM_SASSANIAN)?;
    m.add("SIDM_GALCENT_0SAG", ffi::SE_SIDM_GALCENT_0SAG)?;
    m.add("SIDM_J2000", ffi::SE_SIDM_J2000)?;
    m.add("SIDM_J1900", ffi::SE_SIDM_J1900)?;
    m.add("SIDM_B1950", ffi::SE_SIDM_B1950)?;
    m.add("SIDM_SURYASIDDHANTA", ffi::SE_SIDM_SURYASIDDHANTA)?;
    m.add("SIDM_SURYASIDDHANTA_MSUN", ffi::SE_SIDM_SURYASIDDHANTA_MSUN)?;
    m.add("SIDM_ARYABHATA", ffi::SE_SIDM_ARYABHATA)?;
    m.add("SIDM_ARYABHATA_MSUN", ffi::SE_SIDM_ARYABHATA_MSUN)?;
    m.add("SIDM_SS_REVATI", ffi::SE_SIDM_SS_REVATI)?;
    m.add("SIDM_SS_CITRA", ffi::SE_SIDM_SS_CITRA)?;
    m.add("SIDM_TRUE_CITRA", ffi::SE_SIDM_TRUE_CITRA)?;
    m.add("SIDM_TRUE_REVATI", ffi::SE_SIDM_TRUE_REVATI)?;
    m.add("SIDM_TRUE_PUSHYA", ffi::SE_SIDM_TRUE_PUSHYA)?;
    m.add("SIDM_GALCENT_RGILBRAND", ffi::SE_SIDM_GALCENT_RGILBRAND)?;
    m.add("SIDM_GALEQU_IAU1958", ffi::SE_SIDM_GALEQU_IAU1958)?;
    m.add("SIDM_GALEQU_TRUE", ffi::SE_SIDM_GALEQU_TRUE)?;
    m.add("SIDM_GALEQU_MULA", ffi::SE_SIDM_GALEQU_MULA)?;
    m.add("SIDM_GALALIGN_MARDYKS", ffi::SE_SIDM_GALALIGN_MARDYKS)?;
    m.add("SIDM_TRUE_MULA", ffi::SE_SIDM_TRUE_MULA)?;
    m.add("SIDM_GALCENT_MULA_WILHELM", ffi::SE_SIDM_GALCENT_MULA_WILHELM)?;
    m.add("SIDM_ARYABHATA_522", ffi::SE_SIDM_ARYABHATA_522)?;
    m.add("SIDM_BABYL_BRITTON", ffi::SE_SIDM_BABYL_BRITTON)?;
    m.add("SIDM_TRUE_SHEORAN", ffi::SE_SIDM_TRUE_SHEORAN)?;
    m.add("SIDM_GALCENT_COCHRANE", ffi::SE_SIDM_GALCENT_COCHRANE)?;
    m.add("SIDM_GALEQU_FIORENZA", ffi::SE_SIDM_GALEQU_FIORENZA)?;
    m.add("SIDM_VALENS_MOON", ffi::SE_SIDM_VALENS_MOON)?;
    m.add("SIDM_LAHIRI_1940", ffi::SE_SIDM_LAHIRI_1940)?;
    m.add("SIDM_LAHIRI_VP285", ffi::SE_SIDM_LAHIRI_VP285)?;
    m.add("SIDM_KRISHNAMURTI_VP291", ffi::SE_SIDM_KRISHNAMURTI_VP291)?;
    m.add("SIDM_LAHIRI_ICRC", ffi::SE_SIDM_LAHIRI_ICRC)?;
    m.add("SIDM_USER", ffi::SE_SIDM_USER)?;
    m.add("SIDBIT_USER_UT", ffi::SE_SIDBIT_USER_UT)?;

    m.add("CALC_RISE", ffi::SE_CALC_RISE)?;
    m.add("CALC_SET", ffi::SE_CALC_SET)?;
    m.add("CALC_MTRANSIT", ffi::SE_CALC_MTRANSIT)?;
    m.add("CALC_ITRANSIT", ffi::SE_CALC_ITRANSIT)?;
    m.add("BIT_GEOCTR_NO_ECL_LAT", ffi::SE_BIT_GEOCTR_NO_ECL_LAT)?;
    m.add("BIT_DISC_CENTER", ffi::SE_BIT_DISC_CENTER)?;
    m.add("BIT_DISC_BOTTOM", ffi::SE_BIT_DISC_BOTTOM)?;
    m.add("BIT_NO_REFRACTION", ffi::SE_BIT_NO_REFRACTION)?;
    m.add("BIT_CIVIL_TWILIGHT", ffi::SE_BIT_CIVIL_TWILIGHT)?;
    m.add("BIT_NAUTIC_TWILIGHT", ffi::SE_BIT_NAUTIC_TWILIGHT)?;
    m.add("BIT_ASTRO_TWILIGHT", ffi::SE_BIT_ASTRO_TWILIGHT)?;
    m.add("BIT_FIXED_DISC_SIZE", ffi::SE_BIT_FIXED_DISC_SIZE)?;
    m.add("BIT_HINDU_RISING", ffi::SE_BIT_HINDU_RISING)?;
    m.add("ECL2HOR", ffi::SE_ECL2HOR)?;
    m.add("EQU2HOR", ffi::SE_EQU2HOR)?;
    m.add("DELTAT_AUTOMATIC", ffi::SE_DELTAT_AUTOMATIC)?;

    Ok(())
}
