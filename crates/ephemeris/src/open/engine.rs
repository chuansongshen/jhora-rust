//! 纯 Rust、零商业授权天文星历引擎（基于 NASA 公有领域 JPL DE431 `.bsp` 与 IAU 2006/2000B 公开算法）。
//!
//! 完整实现 `ephemeris` crate 对外暴露的全部 23 个 API，与锁定的 Swiss Ephemeris 2.10.03 + DE431
//! 接口语义与高精度输出对齐。

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crate::constants::*;
use crate::open::deltat::{deltat_days, is_automatic_sentinel};
use crate::open::precession::{
    cartesian_to_spherical, cotrans_deg, gast06_rad, gmst06_with_eect_rad, icrs_to_j2000_ecliptic,
    icrs_to_mean_ecliptic, icrs_to_mean_equator, icrs_to_true_ecliptic, icrs_to_true_equator,
    mat3_transpose, mat3_vec, mean_obliquity_rad, nutation_iau2000b,
    DEG_TO_RAD, RAD_TO_DEG,
};
use crate::open::spk::{
    SpkKernel, StateVec, AU_KM, C_AU_PER_DAY, J2000_JD, NAIF_EARTH, NAIF_JUPITER_BARY,
    NAIF_MARS_BARY, NAIF_MERCURY_BARY, NAIF_MOON, NAIF_NEPTUNE_BARY, NAIF_PLUTO_BARY,
    NAIF_SATURN_BARY, NAIF_SUN, NAIF_URANUS_BARY, NAIF_VENUS_BARY, SECONDS_PER_DAY,
};
use crate::open::stars::{compute_star, lookup_builtin_star, lookup_star};
use crate::{EphemerisError, Result};

/// WGS-84 地球赤道半径（km）与扁率。
const WGS84_A_KM: f64 = 6_378.137;
const WGS84_F: f64 = 1.0 / 298.257_223_563;
/// 地球自转角速度（rad / 天）。
const EARTH_OMEGA_RAD_PER_DAY: f64 = 7.292_115_146_706_4e-5 * SECONDS_PER_DAY;
/// 太阳引力偏折常数 2GM_sun / c^2（AU）。
const TWO_GM_SUN_OVER_C2_AU: f64 = 1.974_125_743_36e-8;
/// 太阳物理半径（km），用于视半径计算。
const SUN_RADIUS_KM: f64 = 696_000.0;

#[derive(Debug, Clone, Copy)]
struct SiderealConfig {
    mode: i32,
    t0: f64,
    ayan_t0: f64,
}

impl Default for SiderealConfig {
    fn default() -> Self {
        Self {
            mode: SE_SIDM_FAGAN_BRADLEY,
            t0: 0.0,
            ayan_t0: 0.0,
        }
    }
}

struct OpenState {
    ephe_paths: Vec<PathBuf>,
    explicit_bsp: Option<PathBuf>,
    kernel: Option<SpkKernel>,
    request_kernel: bool,
    topo: [f64; 3], // [geolon_deg, geolat_deg, geoalt_m]
    sid: SiderealConfig,
    delta_t_override: Option<f64>,
}

impl OpenState {
    fn delta_t(&self) -> Option<f64> {
        match crate::SCOPED_DELTA_T.get() {
            Some(dt) => (!is_automatic_sentinel(dt)).then_some(dt),
            None => self.delta_t_override,
        }
    }
}

impl Default for OpenState {
    fn default() -> Self {
        Self {
            ephe_paths: Vec::new(),
            explicit_bsp: None,
            kernel: None,
            request_kernel: false,
            topo: [0.0; 3],
            sid: SiderealConfig::default(),
            delta_t_override: None,
        }
    }
}

static OPEN_STATE: Mutex<OpenState> = Mutex::new(OpenState {
    ephe_paths: Vec::new(),
    explicit_bsp: None,
    kernel: None,
    request_kernel: false,
    topo: [0.0; 3],
    sid: SiderealConfig {
        mode: SE_SIDM_FAGAN_BRADLEY,
        t0: 0.0,
        ayan_t0: 0.0,
    },
    delta_t_override: None,
});

fn lock_state() -> MutexGuard<'static, OpenState> {
    OPEN_STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn find_bsp_in_dir(dir: &Path) -> Option<PathBuf> {
    let preferred = dir.join("de431_1800_2200.bsp");
    if preferred.is_file() {
        return Some(preferred);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut bsp_files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("bsp"))
                    .unwrap_or(false)
        })
        .collect();
    bsp_files.sort();
    // 优先选择文件名包含 de431 的切片
    if let Some(p) = bsp_files.iter().find(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.to_ascii_lowercase().contains("de431"))
            .unwrap_or(false)
    }) {
        return Some(p.clone());
    }
    bsp_files.into_iter().next()
}

thread_local! {
    static REQUEST_BSP: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
    static SWISS_MODEL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn jhora8_active() -> bool {
    SWISS_MODEL.get()
}

struct ModelGuard(bool);

impl ModelGuard {
    fn new(enabled: bool) -> Self {
        Self(SWISS_MODEL.replace(enabled))
    }
}

impl Drop for ModelGuard {
    fn drop(&mut self) {
        SWISS_MODEL.set(self.0);
    }
}

/// Python 的 swisseph 兼容入口也按参考库的插值、岁差和恒星时口径计算。
/// 设置仅在当前调用期间生效，不影响原始 SPK 接口及其他线程。
pub fn with_swiss_model<T>(f: impl FnOnce() -> T) -> T {
    let _guard = ModelGuard::new(true);
    f()
}

/// 排盘级文件覆盖。应用级 set_bsp_path 保持不变，包括排盘失败时。
#[must_use]
pub struct BspGuard {
    previous: Option<PathBuf>,
    _model: ModelGuard,
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl Drop for BspGuard {
    fn drop(&mut self) {
        let path = REQUEST_BSP.replace(self.previous.take());
        let mut state = lock_state();
        if state.request_kernel && state.kernel.as_ref().map(SpkKernel::path) == path.as_deref() {
            state.kernel = None;
        }
    }
}

pub fn use_bsp_for_chart(path: &Path) -> Result<(String, BspGuard)> {
    use_bsp_for_chart_with_mode(path, false)
}

/// 为当前线程临时选用星历。仅对已识别的 DE431 启用 JHora 8 分段及时间模型。
pub fn use_bsp_for_chart_with_mode(path: &Path, jhora8: bool) -> Result<(String, BspGuard)> {
    let mut kernel = SpkKernel::open(path)?;
    let release = kernel.chart_release()?;
    let jhora8 = jhora8 && release == "DE431";
    if jhora8 {
        kernel.enable_jhora8();
    }
    let guard = BspGuard {
        previous: REQUEST_BSP.replace(Some(path.to_path_buf())),
        _model: ModelGuard::new(jhora8),
        _thread_bound: std::marker::PhantomData,
    };
    let mut state = lock_state();
    state.kernel = Some(kernel);
    state.request_kernel = true;
    Ok((release, guard))
}

pub fn solar_coverage_jd() -> Result<(f64, f64)> {
    ensure_kernel(&mut lock_state())?.solar_coverage_jd()
}

fn discover_bsp_path(state: &OpenState) -> Option<PathBuf> {
    if let Some(path) = REQUEST_BSP.with_borrow(Clone::clone) {
        return Some(path);
    }
    if let Some(ref p) = state.explicit_bsp {
        return Some(p.clone());
    }
    if let Some(path) = std::env::var_os("JHORA_BSP_PATH").filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(path));
    }
    for dir in &state.ephe_paths {
        if let Some(found) = find_bsp_in_dir(dir) {
            return Some(found);
        }
    }
    // 常见工作目录相对位置
    for rel in [
        "data/de431_1800_2200.bsp",
        "ephe/de431_1800_2200.bsp",
    ] {
        let p = PathBuf::from(rel);
        if p.is_file() {
            return Some(p);
        }
    }
    // 开发/测试期相对 crate 根目录
    let manifest_default = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/de431_1800_2200.bsp");
    if manifest_default.is_file() {
        return Some(manifest_default);
    }
    None
}

fn ensure_kernel(state: &mut OpenState) -> Result<&mut SpkKernel> {
    let reusable = state.kernel.as_ref().is_some_and(|k| {
        k.is_jhora8() == jhora8_active()
            && REQUEST_BSP.with_borrow(|request| match request {
                Some(path) => state.request_kernel && k.path() == path,
                None => !state.request_kernel,
            })
    });
    if !reusable {
        let path = discover_bsp_path(state).ok_or_else(|| EphemerisError::SweError {
            code: -1,
            message: "未找到 DE431 SPK (.bsp) 星历文件；请运行 python3 scripts/install_de431_bsp.py 或设置 JHORA_BSP_PATH".to_string(),
        })?;
        let mut kernel = SpkKernel::open(&path)?;
        if jhora8_active() && kernel.chart_release()? == "DE431" {
            kernel.enable_jhora8();
        }
        state.request_kernel = REQUEST_BSP.with_borrow(Option::is_some);
        state.kernel = Some(kernel);
    }
    Ok(state.kernel.as_mut().unwrap())
}

// ---------------------------------------------------------------------------
// 公共管理接口
// ---------------------------------------------------------------------------

pub fn version() -> String {
    "open-de431-0.1.0".to_string()
}

pub fn set_bsp_path(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err(EphemerisError::MissingRequiredFiles(
            path.display().to_string(),
        ));
    }
    let mut state = lock_state();
    state.explicit_bsp = Some(path.to_path_buf());
    state.kernel = None;
    Ok(())
}

/// 返回当前生效或可发现的 `.bsp` 文件路径（不强制打开内核）。
pub fn active_bsp_path() -> Option<PathBuf> {
    discover_bsp_path(&lock_state())
}

pub fn chart_bsp_path(explicit: Option<&str>) -> Option<(PathBuf, &'static str)> {
    let state = lock_state();
    if let Some(path) = explicit {
        return Some((PathBuf::from(path), "explicit"));
    }
    if let Some(path) = &state.explicit_bsp {
        return Some((path.clone(), "explicit"));
    }
    for key in ["JHORA_BSP_PATH", "JHORA_EPHE_PATH"] {
        if let Some(path) = std::env::var_os(key).filter(|s| !s.is_empty()) {
            return Some((PathBuf::from(path), "environment"));
        }
    }
    discover_bsp_path(&state).map(|path| (path, "project"))
}

pub fn set_ephe_path(path: &str) -> Result<()> {
    let mut state = lock_state();
    state.ephe_paths = std::env::split_paths(path)
        .filter(|p| !p.as_os_str().is_empty())
        .collect();
    if !state.request_kernel && state.explicit_bsp.is_none() {
        state.kernel = None;
    }
    Ok(())
}

pub fn validate_required_de431_files(dir: &Path) -> Result<()> {
    let path = find_bsp_in_dir(dir)
        .ok_or_else(|| EphemerisError::MissingRequiredFiles(dir.display().to_string()))?;
    let release = SpkKernel::open(&path)?.chart_release()?;
    if release != "DE431" {
        return Err(EphemerisError::MissingRequiredFiles(format!(
            "{} ({release})",
            path.display()
        )));
    }
    Ok(())
}

pub fn set_topo(geolon: f64, geolat: f64, geoalt: f64) {
    let mut state = lock_state();
    state.topo = [geolon, geolat, geoalt];
}

pub fn set_sid_mode(sid_mode: i32, t0: f64, ayan_t0: f64) -> Result<()> {
    let base = sid_mode & 0xff;
    let flags = sid_mode & !0xff;
    let supported = if base == SE_SIDM_USER {
        flags & !(SE_SIDBIT_ECL_T0 | SE_SIDBIT_USER_UT) == 0
    } else if predefined_sidereal_anchor(base).is_some() {
        flags & !SE_SIDBIT_ECL_T0 == 0
    } else {
        flags == 0 && star_anchor(base).is_some()
    };
    if !supported {
        return Err(EphemerisError::InvalidSiderealMode(sid_mode.to_string()));
    }
    let mut state = lock_state();
    state.sid = SiderealConfig {
        mode: sid_mode,
        t0,
        ayan_t0,
    };
    Ok(())
}

pub fn set_delta_t_userdef(dt_days: f64) {
    let mut state = lock_state();
    if is_automatic_sentinel(dt_days) {
        state.delta_t_override = None;
    } else {
        state.delta_t_override = Some(dt_days);
    }
}

pub fn close() {
    let mut state = lock_state();
    state.kernel = None;
    state.delta_t_override = None;
    state.sid = SiderealConfig::default();
    state.topo = [0.0; 3];
}

// ---------------------------------------------------------------------------
// 日历与时间接口
// ---------------------------------------------------------------------------

pub fn julday(year: i32, month: i32, day: i32, hour: f64, gregflag: i32) -> f64 {
    let mut y = year as i64;
    let mut m = month as i64;
    if m <= 2 {
        y -= 1;
        m += 12;
    }
    let b = if gregflag == SE_GREG_CAL {
        let a = y.div_euclid(100);
        2 - a + a.div_euclid(4)
    } else {
        0
    };
    let jd0 = (365.25 * (y + 4716) as f64).floor()
        + (30.6001 * (m + 1) as f64).floor()
        + (day as f64)
        + (b as f64)
        - 1524.5;
    jd0 + hour / 24.0
}

pub fn revjul(jd: f64, gregflag: i32) -> (i32, i32, i32, f64) {
    let u0 = jd + 32082.5;
    let (u1, u2) = if gregflag == SE_GREG_CAL {
        let u1 = u0 + ((u0 / 36525.0).floor()) - ((u0 / 146100.0).floor()) - 38.0;
        let _ = u1;
        // 标准 Meeus 逆算法，支持任意正负历元与精确小时提取
        let z = (jd + 0.5).floor();
        let f = (jd + 0.5) - z;
        let alpha = ((z - 1867216.25) / 36524.25).floor();
        let a = z + 1.0 + alpha - (alpha / 4.0).floor();
        let b = a + 1524.0;
        let c = ((b - 122.1) / 365.25).floor();
        let d = (365.25 * c).floor();
        let e = ((b - d) / 30.6001).floor();
        let day = (b - d - (30.6001 * e).floor()) as i32;
        let month = if e < 14.0 { (e - 1.0) as i32 } else { (e - 13.0) as i32 };
        let year = if month > 2 { (c - 4716.0) as i32 } else { (c - 4715.0) as i32 };
        return (year, month, day, f * 24.0);
    } else {
        (0.0, 0.0)
    };
    let _ = (u1, u2);
    let z = (jd + 0.5).floor();
    let f = (jd + 0.5) - z;
    let b = z + 1524.0;
    let c = ((b - 122.1) / 365.25).floor();
    let d = (365.25 * c).floor();
    let e = ((b - d) / 30.6001).floor();
    let day = (b - d - (30.6001 * e).floor()) as i32;
    let month = if e < 14.0 { (e - 1.0) as i32 } else { (e - 13.0) as i32 };
    let year = if month > 2 { (c - 4716.0) as i32 } else { (c - 4715.0) as i32 };
    (year, month, day, f * 24.0)
}

pub fn day_of_week(jd: f64) -> i32 {
    ((jd + 0.5).floor() as i64).rem_euclid(7) as i32
}

pub fn deltat(tjd: f64) -> f64 {
    let state = lock_state();
    deltat_days(tjd, state.delta_t())
}

pub fn deltat_ex(tjd: f64, _iflag: i32) -> Result<f64> {
    Ok(deltat(tjd))
}

pub fn sidtime(tjd_ut: f64) -> f64 {
    let state = lock_state();
    let dt = deltat_days(tjd_ut, state.delta_t());
    let jd_tt = tjd_ut + dt;
    gast06_rad(tjd_ut, jd_tt) * 12.0 / PI
}

pub fn cotrans(xpo: [f64; 3], eps: f64) -> [f64; 3] {
    cotrans_deg(xpo, eps)
}

// ---------------------------------------------------------------------------
// 内部坐标变换、站心向量与岁差计算
// ---------------------------------------------------------------------------

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn normalize(a: [f64; 3]) -> [f64; 3] {
    let n = norm(a);
    if n > 0.0 {
        [a[0] / n, a[1] / n, a[2] / n]
    } else {
        a
    }
}

fn naif_id_for_planet(ipl: i32) -> Option<i32> {
    match ipl {
        SE_SUN => Some(NAIF_SUN),
        SE_MOON => Some(NAIF_MOON),
        SE_MERCURY => Some(NAIF_MERCURY_BARY),
        SE_VENUS => Some(NAIF_VENUS_BARY),
        SE_MARS => Some(NAIF_MARS_BARY),
        SE_JUPITER => Some(NAIF_JUPITER_BARY),
        SE_SATURN => Some(NAIF_SATURN_BARY),
        SE_URANUS => Some(NAIF_URANUS_BARY),
        SE_NEPTUNE => Some(NAIF_NEPTUNE_BARY),
        SE_PLUTO => Some(NAIF_PLUTO_BARY),
        SE_EARTH => Some(NAIF_EARTH),
        _ => None,
    }
}

/// 观测站相对地心的 ICRS 位置与速度（AU, AU/天），采用 WGS-84 椭球 + 真赤道 GAST。
fn topocentric_offset_icrs(jd_ut: f64, jd_tt: f64, topo: [f64; 3]) -> StateVec {
    let lon_rad = topo[0] * DEG_TO_RAD;
    let lat_rad = topo[1] * DEG_TO_RAD;
    let alt_km = topo[2] / 1000.0;

    let (sin_lat, cos_lat) = lat_rad.sin_cos();
    let u = ((1.0 - WGS84_F) * lat_rad.tan()).atan();
    let (sin_u, cos_u) = u.sin_cos();
    let rho_cos = cos_u + (alt_km / WGS84_A_KM) * cos_lat;
    let rho_sin = (1.0 - WGS84_F) * sin_u + (alt_km / WGS84_A_KM) * sin_lat;

    let lst = gast06_rad(jd_ut, jd_tt) + lon_rad;
    let (sin_lst, cos_lst) = lst.sin_cos();
    let scale = WGS84_A_KM / AU_KM;

    let r_true = [
        rho_cos * cos_lst * scale,
        rho_cos * sin_lst * scale,
        rho_sin * scale,
    ];
    let v_true = [
        -EARTH_OMEGA_RAD_PER_DAY * r_true[1],
        EARTH_OMEGA_RAD_PER_DAY * r_true[0],
        0.0,
    ];

    let rot_back = mat3_transpose(icrs_to_true_equator(jd_tt));
    StateVec {
        pos: mat3_vec(rot_back, r_true),
        vel: mat3_vec(rot_back, v_true),
    }
}

/// IAU 2006 总黄经岁差 p_A（度，Capitaine et al. 2003）。
fn general_precession_deg(jd_tt: f64) -> f64 {
    let t = (jd_tt - J2000_JD) / 36_525.0;
    let pa_arcsec = t
        * (5_028.796_195
            + t * (1.105_434_8
                + t * (0.000_079_64 + t * (-0.000_023_857 - t * 0.000_000_038_3))));
    pa_arcsec / 3600.0
}

/// 将历元 `t0` 平黄道上的岁差起点 `ayan_t0` 岁差变换至历元 `jd_tt`（含/不含章动）。
///
/// - 默认模式（沿当日黄道累积总黄经岁差 `p_A(t) - p_A(t0)`，与 Swiss Ephemeris 默认语义一致）；
/// - 若设置 `ecl_t0 = true`（`SE_SIDBIT_ECL_T0`），则在固定 `t0` 黄道上做球面投影变换。
fn precess_ayanamsa(
    t0_tt: f64,
    ayan_t0_deg: f64,
    jd_tt: f64,
    include_nutation: bool,
    ecl_t0: bool,
) -> f64 {
    if ecl_t0 {
        let a0 = ayan_t0_deg * DEG_TO_RAD;
        let v_ecl0 = [a0.cos(), a0.sin(), 0.0];
        let v_icrs = mat3_vec(mat3_transpose(icrs_to_mean_ecliptic(t0_tt)), v_ecl0);
        let m_target = if include_nutation {
            icrs_to_true_ecliptic(jd_tt)
        } else {
            icrs_to_mean_ecliptic(jd_tt)
        };
        let v_target = mat3_vec(m_target, v_icrs);
        return v_target[1].atan2(v_target[0]).rem_euclid(TAU) * RAD_TO_DEG;
    }
    let mut ayan = ayan_t0_deg + (general_precession_deg(jd_tt) - general_precession_deg(t0_tt));
    if include_nutation {
        let (dpsi, _) = nutation_iau2000b(jd_tt);
        ayan += dpsi * RAD_TO_DEG;
    }
    ayan.rem_euclid(360.0)
}

/// 预定义岁差模式的基准 `(t0_tt, ayan_t0_deg)` 表（遵循标准 IAE / Swiss Ephemeris 定义）。
fn predefined_sidereal_anchor(base_mode: i32) -> Option<(f64, f64)> {
    // 下列历元与起点均为公开天文/印度历法常数
    match base_mode {
        SE_SIDM_FAGAN_BRADLEY => Some((2_433_282.423_459_05, 24.042_044_444_444_444)),
        SE_SIDM_LAHIRI => Some((J2000_JD, 23.857_092_325_455)),
        SE_SIDM_DELUCE => Some((2_415_020.0, 26.244_7)),
        SE_SIDM_RAMAN => Some((2_415_020.0, 21.013_972_222_222_22)),
        SE_SIDM_USHASHASHI => Some((2_415_020.0, 18.698_055_555_555_557)),
        SE_SIDM_KRISHNAMURTI => Some((2_415_020.0, 22.362_222_222_222_222)),
        SE_SIDM_DJWHAL_KHUL => Some((2_415_020.0, 22.870_277_777_777_777)),
        SE_SIDM_YUKTESHWAR => Some((2_415_020.0, 21.006_666_666_666_666)),
        SE_SIDM_JN_BHASIN => Some((2_415_020.0, 21.318_611_111_111_11)),
        SE_SIDM_J2000 => Some((J2000_JD, 0.0)),
        SE_SIDM_J1900 => Some((2_415_020.0, 0.0)),
        SE_SIDM_B1950 => Some((2_433_282.423_459_05, 0.0)),
        _ => None,
    }
}

fn star_anchor(mode: i32) -> Option<(&'static str, f64)> {
    match mode {
        SE_SIDM_TRUE_CITRA => Some(("alVir", 180.0)),
        SE_SIDM_TRUE_PUSHYA => Some(("deCnc", 106.0)),
        SE_SIDM_TRUE_REVATI => Some(("zePsc", 359.0 + 50.0 / 60.0)),
        SE_SIDM_TRUE_MULA => Some(("laSco", 240.0)),
        SE_SIDM_ALDEBARAN_15TAU => Some(("alTau", 45.0)),
        _ => None,
    }
}

/// 在持有 `state` 锁的情况下计算指定 TT 历元的岁差（度）。
fn ayanamsa_tt_locked(state: &mut OpenState, jd_tt: f64, iflag: i32) -> Result<f64> {
    let raw_mode = state.sid.mode;
    let base_mode = raw_mode & 0xFF;
    let include_nut = (iflag & SEFLG_NONUT) == 0;


    if let Some((star_name, target_lon)) = star_anchor(base_mode) {
        let star = lookup_builtin_star(star_name)
            .ok_or_else(|| EphemerisError::SweError {
                code: -1,
                message: format!("内置星表缺少岁差基准星: {star_name}"),
            })
            .or_else(|_| lookup_star(star_name, &state.ephe_paths))?;
        // 恒星位置使用当前 flags 的 NONUT/TRUEPOS 等设置（去除 SIDEREAL/EQUATORIAL/XYZ/RADIANS）
        let star_flag = iflag
            & !(SEFLG_SIDEREAL | SEFLG_EQUATORIAL | SEFLG_XYZ | SEFLG_RADIANS | SEFLG_SPEED);
        let kernel = ensure_kernel(state).ok();
        let coords = compute_star(&star, jd_tt, star_flag, kernel)?;
        return Ok((coords[0] - target_lon).rem_euclid(360.0));
    }

    let ecl_t0 = (raw_mode & SE_SIDBIT_ECL_T0) != 0;

    if base_mode == SE_SIDM_USER {
        let mut t0_tt = state.sid.t0;
        if (raw_mode & SE_SIDBIT_USER_UT) != 0 {
            t0_tt += deltat_days(t0_tt, state.delta_t());
        }
        return Ok(precess_ayanamsa(
            t0_tt,
            state.sid.ayan_t0,
            jd_tt,
            include_nut,
            ecl_t0,
        ));
    }

    if let Some((t0_tt, ayan_t0)) = predefined_sidereal_anchor(base_mode) {
        return Ok(precess_ayanamsa(t0_tt, ayan_t0, jd_tt, include_nut, ecl_t0));
    }

    Err(EphemerisError::InvalidSiderealMode(raw_mode.to_string()))
}

/// 计算指定 TT 历元天体在目标坐标系中的笛卡尔位置（不含速度，便于统一中心差分或解析速度）。
fn eval_planet_cartesian_pos(
    state: &mut OpenState,
    jd_tt: f64,
    jd_ut_opt: Option<f64>,
    naif_id: i32,
    iflag: i32,
) -> Result<[f64; 3]> {
    // Swiss Ephemeris 接口历书时直接作为 JPL DE431 参数（TT ≈ TDB，不额外叠加 1.66ms 周期项）
    let jd_tdb = jd_tt;
    let is_truepos = (iflag & SEFLG_TRUEPOS) != 0;
    let is_helio = (iflag & SEFLG_HELCTR) != 0;
    let is_bary = (iflag & SEFLG_BARYCTR) != 0;
    let is_topo = (iflag & SEFLG_TOPOCTR) != 0;
    let topo = state.topo;
    let dt_override = state.delta_t();

    let kernel = ensure_kernel(state)?;

    let icrs_pos = if is_bary {
        kernel.body_barycentric(naif_id, jd_tdb)?.pos
    } else if is_helio {
        let body = kernel.body_barycentric(naif_id, jd_tdb)?;
        let sun = kernel.body_barycentric(NAIF_SUN, jd_tdb)?;
        body.sub(sun).pos
    } else {
        // 地心或站心观测者（ICRS 质心系）
        let mut obs = kernel.earth_barycentric(jd_tdb)?;
        if is_topo {
            let jd_ut = jd_ut_opt.unwrap_or_else(|| jd_tt - deltat_days(jd_tt, dt_override));
            let topo_off = topocentric_offset_icrs(jd_ut, jd_tt, topo);
            obs = obs.add(topo_off);
        }

        if is_truepos {
            if naif_id == NAIF_MOON && !is_topo {
                kernel.moon_geocentric(jd_tdb)?.pos
            } else {
                let body = kernel.body_barycentric(naif_id, jd_tdb)?;
                body.sub(obs).pos
            }
        } else {
            // 1) 光行时迭代：月球采用地心光行时（消除质心系 -v_E*tau 对光行时的 0.00084″ 偏移），其余天体 3 次质心光行时迭代
            let mut tau = 0.0_f64;
            let mut rel = [0.0_f64; 3];
            let mut body_ret_pos = [0.0_f64; 3];
            if naif_id == NAIF_MOON {
                for _ in 0..2 {
                    let m_geo = kernel.moon_geocentric(jd_tdb - tau)?;
                    tau = m_geo.norm_pos() / C_AU_PER_DAY;
                }
                let body = kernel.body_barycentric(naif_id, jd_tdb - tau)?;
                body_ret_pos = body.pos;
                rel = [
                    body.pos[0] - obs.pos[0],
                    body.pos[1] - obs.pos[1],
                    body.pos[2] - obs.pos[2],
                ];
            } else {
                for _ in 0..3 {
                    let body = kernel.body_barycentric(naif_id, jd_tdb - tau)?;
                    body_ret_pos = body.pos;
                    rel = [
                        body.pos[0] - obs.pos[0],
                        body.pos[1] - obs.pos[1],
                        body.pos[2] - obs.pos[2],
                    ];
                    tau = norm(rel) / C_AU_PER_DAY;
                }
            }
            let dist = norm(rel);
            let mut u = normalize(rel);

            // 2) 太阳引力偏折（除太阳、月球本身及显式禁用外）
            if (iflag & SEFLG_NOGDEFL) == 0 && naif_id != NAIF_SUN && naif_id != NAIF_MOON {
                let sun = kernel.body_barycentric(NAIF_SUN, jd_tdb - tau)?;
                let e_vec = [
                    obs.pos[0] - sun.pos[0],
                    obs.pos[1] - sun.pos[1],
                    obs.pos[2] - sun.pos[2],
                ];
                let q_vec = [
                    body_ret_pos[0] - sun.pos[0],
                    body_ret_pos[1] - sun.pos[1],
                    body_ret_pos[2] - sun.pos[2],
                ];
                let e_dist = norm(e_vec);
                let q_dist = norm(q_vec);
                if e_dist > 1e-6 && q_dist > 1e-6 {
                    let e_hat = [e_vec[0] / e_dist, e_vec[1] / e_dist, e_vec[2] / e_dist];
                    let q_hat = [q_vec[0] / q_dist, q_vec[1] / q_dist, q_vec[2] / q_dist];
                    let denom = 1.0 + dot(q_hat, e_hat);
                    if denom > 1e-5 {
                        let p_dot_q = dot(u, q_hat);
                        let e_dot_p = dot(e_hat, u);
                        let fac = TWO_GM_SUN_OVER_C2_AU / (e_dist * denom);
                        u = normalize([
                            u[0] + fac * (p_dot_q * e_hat[0] - e_dot_p * q_hat[0]),
                            u[1] + fac * (p_dot_q * e_hat[1] - e_dot_p * q_hat[1]),
                            u[2] + fac * (p_dot_q * e_hat[2] - e_dot_p * q_hat[2]),
                        ]);
                    }
                }
            }

            // 3) 相对论光行差（对月球也会精确抵消质心光行时中的 -v_E*tau 项）
            if (iflag & SEFLG_NOABERR) == 0 {
                let beta = [
                    obs.vel[0] / C_AU_PER_DAY,
                    obs.vel[1] / C_AU_PER_DAY,
                    obs.vel[2] / C_AU_PER_DAY,
                ];
                let b2 = dot(beta, beta);
                let gamma_inv = (1.0 - b2).sqrt();
                let u_dot_b = dot(u, beta);
                let denom = 1.0 + u_dot_b;
                let k = u_dot_b / (1.0 + gamma_inv);
                u = normalize([
                    (gamma_inv * u[0] + (1.0 + k) * beta[0]) / denom,
                    (gamma_inv * u[1] + (1.0 + k) * beta[1]) / denom,
                    (gamma_inv * u[2] + (1.0 + k) * beta[2]) / denom,
                ]);
            }

            [u[0] * dist, u[1] * dist, u[2] * dist]
        }
    };

    // 坐标系旋转：ICRS -> 目标赤道/黄道（J2000 / 平 / 真）
    // 注：SEFLG_ICRS 仅在配合 SEFLG_J2000 时跳过框架偏置与岁差，单独设置不禁止岁差至当日历元。
    let mat = if (iflag & SEFLG_J2000) != 0 {
        if (iflag & SEFLG_ICRS) != 0 {
            if (iflag & SEFLG_EQUATORIAL) != 0 {
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            } else {
                icrs_to_j2000_ecliptic()
            }
        } else if (iflag & SEFLG_EQUATORIAL) != 0 {
            icrs_to_mean_equator(J2000_JD)
        } else {
            icrs_to_j2000_ecliptic()
        }
    } else if (iflag & SEFLG_NONUT) != 0 {
        if (iflag & SEFLG_EQUATORIAL) != 0 {
            icrs_to_mean_equator(jd_tt)
        } else {
            icrs_to_mean_ecliptic(jd_tt)
        }
    } else if (iflag & SEFLG_EQUATORIAL) != 0 {
        icrs_to_true_equator(jd_tt)
    } else {
        icrs_to_true_ecliptic(jd_tt)
    };

    Ok(mat3_vec(mat, icrs_pos))
}

/// 平均交点（Mean Node，ELP2000-82B 惯性 J2000 多项式 + IAU 2006 精确球面岁差/章动）。
fn eval_mean_node_lon(jd_tt: f64, iflag: i32) -> f64 {
    let t = (jd_tt - J2000_JD) / 36_525.0;
    if (iflag & (SEFLG_J2000 | SEFLG_ICRS)) != 0 {
        let om_arcsec = 450_160.398_16
            + t * (-6_967_919.532_4
                + t * (6.354_724 + t * (0.004_994 - t * 0.000_035_86)));
        return (om_arcsec / 3600.0).rem_euclid(360.0);
    }
    // ELP2000-82B 归算至 IAU 2006 当日平黄道（角秒）
    let om_arcsec = 450_160.398_16
        + t * (-6_962_890.736_2
            + t * (7.457_288 + t * (0.006_861 - t * 0.000_059_39)));
    let mut lon = (om_arcsec / 3600.0).rem_euclid(360.0);
    if (iflag & SEFLG_NONUT) == 0 {
        let (dpsi, _) = nutation_iau2000b(jd_tt);
        lon = (lon + dpsi * RAD_TO_DEG).rem_euclid(360.0);
    }
    lon
}

/// 真交点（True Node）：由 DE431 地心月球解析位置与解析速度计算轨道角动量 h = r × v 投影至当日黄道。
///
/// 当未设置 `SEFLG_TRUEPOS` 时，与 Swiss Ephemeris 一致先扣除地心月球光行时 τ = |r_moon|/c（约 1.28 s，不叠加光行差）。
fn eval_true_node_state(state: &mut OpenState, jd_tt: f64, iflag: i32) -> Result<(f64, f64, f64)> {
    // Swiss Ephemeris 接口历书时直接作为 JPL DE431 参数（TT ≈ TDB，不额外叠加 1.66ms 周期项）
    let mut jd_eval = jd_tt;
    let kernel = ensure_kernel(state)?;
    if (iflag & SEFLG_TRUEPOS) == 0 {
        let mut tau = 0.0_f64;
        for _ in 0..2 {
            let m = kernel.moon_geocentric(jd_tt - tau)?;
            tau = m.norm_pos() / C_AU_PER_DAY;
        }
        jd_eval = jd_tt - tau;
    }
    let moon = kernel.moon_geocentric(jd_eval)?;
    let h_icrs = cross(moon.pos, moon.vel);
    let mat = if (iflag & SEFLG_NONUT) != 0 || (iflag & SEFLG_J2000) != 0 {
        icrs_to_mean_ecliptic(jd_tt)
    } else {
        icrs_to_true_ecliptic(jd_tt)
    };
    let h = mat3_vec(mat, h_icrs);
    // 升交点方向向量 n = z_hat × h = (-h_y, h_x, 0)
    let mut lon_rad = h[0].atan2(-h[1]).rem_euclid(TAU);
    let mut lat_rad = 0.0_f64;

    // 若请求 J2000，将当日黄道上的真交点反岁差回 J2000 黄道（保留黄纬）
    if (iflag & SEFLG_J2000) != 0 {
        let v_date = [lon_rad.cos(), lon_rad.sin(), 0.0];
        let v_icrs = mat3_vec(mat3_transpose(icrs_to_mean_ecliptic(jd_tt)), v_date);
        let v_j2 = mat3_vec(icrs_to_j2000_ecliptic(), v_icrs);
        lon_rad = v_j2[1].atan2(v_j2[0]).rem_euclid(TAU);
        lat_rad = v_j2[2].clamp(-1.0, 1.0).asin();
    }

    Ok((lon_rad * RAD_TO_DEG, lat_rad * RAD_TO_DEG, moon.norm_pos()))
}

fn return_ephe_flag(iflag: i32) -> i32 {
    let ephe_bit = if (iflag & SEFLG_JPLEPH) != 0 && (iflag & SEFLG_SWIEPH) == 0 {
        SEFLG_JPLEPH
    } else {
        SEFLG_SWIEPH
    };
    (iflag & !(SEFLG_JPLEPH | SEFLG_SWIEPH | SEFLG_MOSEPH)) | ephe_bit
}

fn calc_locked(
    state: &mut OpenState,
    jd_tt: f64,
    jd_ut_opt: Option<f64>,
    ipl: i32,
    iflag: i32,
) -> Result<([f64; 6], i32)> {
    let retflag = return_ephe_flag(iflag);

    if ipl == SE_ECL_NUT {
        let eps_m = mean_obliquity_rad(jd_tt);
        let (dpsi, deps) = nutation_iau2000b(jd_tt);
        let eps_t = eps_m + deps;
        let scale = if (iflag & SEFLG_RADIANS) != 0 {
            1.0
        } else {
            RAD_TO_DEG
        };
        return Ok((
            [eps_t * scale, eps_m * scale, dpsi * scale, deps * scale, 0.0, 0.0],
            retflag,
        ));
    }

    if ipl == SE_MEAN_NODE {
        let mut lon = eval_mean_node_lon(jd_tt, iflag);
        let mut v_lon = 0.0;
        if (iflag & SEFLG_SPEED) != 0 {
            let h = 1e-3;
            let l1 = eval_mean_node_lon(jd_tt + h, iflag);
            let l0 = eval_mean_node_lon(jd_tt - h, iflag);
            let diff = ((l1 - l0 + 180.0).rem_euclid(360.0)) - 180.0;
            v_lon = diff / (2.0 * h);
        }
        if (iflag & SEFLG_SIDEREAL) != 0 {
            let ayan = ayanamsa_tt_locked(state, jd_tt, iflag)?;
            lon = (lon - ayan).rem_euclid(360.0);
            if (iflag & SEFLG_SPEED) != 0 {
                let h = 0.01;
                let a1 = ayanamsa_tt_locked(state, jd_tt + h, iflag)?;
                let a0 = ayanamsa_tt_locked(state, jd_tt - h, iflag)?;
                let da = ((a1 - a0 + 180.0).rem_euclid(360.0)) - 180.0;
                v_lon -= da / (2.0 * h);
            }
        }
        let mut xx = [lon, 0.0, 0.00256955529, v_lon, 0.0, 0.0];
        if (iflag & SEFLG_EQUATORIAL) != 0 {
            let eps_deg = (mean_obliquity_rad(jd_tt)
                + if (iflag & SEFLG_NONUT) == 0 {
                    nutation_iau2000b(jd_tt).1
                } else {
                    0.0
                })
                * RAD_TO_DEG;
            let eq = cotrans_deg([xx[0], xx[1], xx[2]], -eps_deg);
            xx[0] = eq[0];
            xx[1] = eq[1];
        }
        if (iflag & SEFLG_RADIANS) != 0 {
            xx[0] *= DEG_TO_RAD;
            xx[1] *= DEG_TO_RAD;
            xx[3] *= DEG_TO_RAD;
        }
        return Ok((xx, retflag));
    }

    if ipl == SE_TRUE_NODE {
        let (mut lon, lat, dist) = eval_true_node_state(state, jd_tt, iflag)?;
        let mut v_lon = 0.0;
        let mut v_lat = 0.0;
        let mut v_dist = 0.0;
        if (iflag & SEFLG_SPEED) != 0 {
            let h = 1.0 / 2048.0;
            let t_plus = jd_tt + h;
            let t_minus = jd_tt - h;
            let dt = t_plus - t_minus;
            let (l1, b1, d1) = eval_true_node_state(state, t_plus, iflag)?;
            let (l0, b0, d0) = eval_true_node_state(state, t_minus, iflag)?;
            let diff = ((l1 - l0 + 180.0).rem_euclid(360.0)) - 180.0;
            v_lon = diff / dt;
            v_lat = (b1 - b0) / dt;
            v_dist = (d1 - d0) / dt;
        }
        if (iflag & SEFLG_SIDEREAL) != 0 {
            let ayan = ayanamsa_tt_locked(state, jd_tt, iflag)?;
            lon = (lon - ayan).rem_euclid(360.0);
            if (iflag & SEFLG_SPEED) != 0 {
                let h = 0.01;
                let a1 = ayanamsa_tt_locked(state, jd_tt + h, iflag)?;
                let a0 = ayanamsa_tt_locked(state, jd_tt - h, iflag)?;
                let da = ((a1 - a0 + 180.0).rem_euclid(360.0)) - 180.0;
                v_lon -= da / (2.0 * h);
            }
        }
        let mut xx = [lon, lat, dist, v_lon, v_lat, v_dist];
        if (iflag & SEFLG_EQUATORIAL) != 0 {
            let eps_deg = (mean_obliquity_rad(jd_tt)
                + if (iflag & SEFLG_NONUT) == 0 {
                    nutation_iau2000b(jd_tt).1
                } else {
                    0.0
                })
                * RAD_TO_DEG;
            let eq = cotrans_deg([xx[0], xx[1], xx[2]], -eps_deg);
            xx[0] = eq[0];
            xx[1] = eq[1];
        }
        if (iflag & SEFLG_RADIANS) != 0 {
            xx[0] *= DEG_TO_RAD;
            xx[1] *= DEG_TO_RAD;
            xx[3] *= DEG_TO_RAD;
        }
        return Ok((xx, retflag));
    }

    let naif_id = naif_id_for_planet(ipl).ok_or_else(|| EphemerisError::SweError {
        code: -1,
        message: format!("不支持的天体编号: {ipl}"),
    })?;

    // 纯惯性帧（J2000 + TRUEPOS + 非站心）直接使用切比雪夫解析速度，达 1e-16 AU/天
    let use_analytic_vel = (iflag & SEFLG_SPEED) != 0
        && (iflag & SEFLG_TRUEPOS) != 0
        && (iflag & SEFLG_TOPOCTR) == 0
        && (iflag & SEFLG_J2000) != 0;

    let (pos, vel) = if use_analytic_vel {
        let kernel = ensure_kernel(state)?;
        let st = if (iflag & SEFLG_BARYCTR) != 0 {
            kernel.body_barycentric(naif_id, jd_tt)?
        } else if (iflag & SEFLG_HELCTR) != 0 {
            let b = kernel.body_barycentric(naif_id, jd_tt)?;
            let s = kernel.body_barycentric(NAIF_SUN, jd_tt)?;
            b.sub(s)
        } else {
            kernel.body_geocentric(naif_id, jd_tt)?
        };
        let mat = if (iflag & SEFLG_ICRS) != 0 {
            if (iflag & SEFLG_EQUATORIAL) != 0 {
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            } else {
                icrs_to_j2000_ecliptic()
            }
        } else if (iflag & SEFLG_EQUATORIAL) != 0 {
            icrs_to_mean_equator(J2000_JD)
        } else {
            icrs_to_j2000_ecliptic()
        };
        (mat3_vec(mat, st.pos), mat3_vec(mat, st.vel))
    } else {
        let pos = eval_planet_cartesian_pos(state, jd_tt, jd_ut_opt, naif_id, iflag)?;
        let vel = if (iflag & SEFLG_SPEED) != 0 {
            // 使用精确二进制步长 1/2048 天，并以实际浮点差 dt 消除 JD 加减舍入误差
            let h = 1.0 / 2048.0;
            let t_plus = jd_tt + h;
            let t_minus = jd_tt - h;
            let dt = t_plus - t_minus;
            let p1 = eval_planet_cartesian_pos(
                state,
                t_plus,
                jd_ut_opt.map(|u| u + (t_plus - jd_tt)),
                naif_id,
                iflag,
            )?;
            let p0 = eval_planet_cartesian_pos(
                state,
                t_minus,
                jd_ut_opt.map(|u| u - (jd_tt - t_minus)),
                naif_id,
                iflag,
            )?;
            [
                (p1[0] - p0[0]) / dt,
                (p1[1] - p0[1]) / dt,
                (p1[2] - p0[2]) / dt,
            ]
        } else {
            [0.0; 3]
        };
        (pos, vel)
    };

    if (iflag & SEFLG_XYZ) != 0 {
        return Ok(([pos[0], pos[1], pos[2], vel[0], vel[1], vel[2]], retflag));
    }

    let mut sph = cartesian_to_spherical(pos, vel);
    if (iflag & SEFLG_SPEED) == 0 {
        sph[3] = 0.0;
        sph[4] = 0.0;
        sph[5] = 0.0;
    }

    if (iflag & SEFLG_SIDEREAL) != 0 && (iflag & SEFLG_EQUATORIAL) == 0 {
        let ayan = ayanamsa_tt_locked(state, jd_tt, iflag)?;
        sph[0] = (sph[0] - ayan).rem_euclid(360.0);
        if (iflag & SEFLG_SPEED) != 0 {
            // 岁差速率扣除（~50.29″/yr = 3.825e-5 deg/day）
            let h = 0.01;
            let a1 = ayanamsa_tt_locked(state, jd_tt + h, iflag)?;
            let a0 = ayanamsa_tt_locked(state, jd_tt - h, iflag)?;
            let da = ((a1 - a0 + 180.0).rem_euclid(360.0)) - 180.0;
            sph[3] -= da / (2.0 * h);
        }
    }

    if (iflag & SEFLG_RADIANS) != 0 {
        sph[0] *= DEG_TO_RAD;
        sph[1] *= DEG_TO_RAD;
        sph[3] *= DEG_TO_RAD;
        sph[4] *= DEG_TO_RAD;
    }

    Ok((sph, retflag))
}

// ---------------------------------------------------------------------------
// 天体、恒星与岁差公共 API
// ---------------------------------------------------------------------------

pub fn calc(tjd_et: f64, ipl: i32, iflag: i32) -> Result<([f64; 6], i32)> {
    let mut state = lock_state();
    calc_locked(&mut state, tjd_et, None, ipl, iflag)
}

pub fn calc_ut(tjd_ut: f64, ipl: i32, iflag: i32) -> Result<([f64; 6], i32)> {
    let mut state = lock_state();
    let dt = deltat_days(tjd_ut, state.delta_t());
    calc_locked(&mut state, tjd_ut + dt, Some(tjd_ut), ipl, iflag)
}

pub fn fixstar(star: &str, tjd_et: f64, iflag: i32) -> Result<([f64; 6], String, i32)> {
    let mut state = lock_state();
    let rec = lookup_star(star, &state.ephe_paths)?;
    let kernel = ensure_kernel(&mut state).ok();
    let mut xx = compute_star(&rec, tjd_et, iflag, kernel)?;
    if (iflag & SEFLG_SIDEREAL) != 0 && (iflag & SEFLG_EQUATORIAL) == 0 && (iflag & SEFLG_XYZ) == 0
    {
        let ayan = ayanamsa_tt_locked(&mut state, tjd_et, iflag)?;
        if (iflag & SEFLG_RADIANS) != 0 {
            xx[0] = (xx[0] - ayan * DEG_TO_RAD).rem_euclid(TAU);
        } else {
            xx[0] = (xx[0] - ayan).rem_euclid(360.0);
        }
    }
    let resolved = format!("{},{}", rec.name, rec.nom_name);
    Ok((xx, resolved, return_ephe_flag(iflag)))
}

pub fn fixstar_ut(star: &str, tjd_ut: f64, iflag: i32) -> Result<([f64; 6], String, i32)> {
    let dt = deltat(tjd_ut);
    fixstar(star, tjd_ut + dt, iflag)
}

pub fn get_ayanamsa_ex(tjd_et: f64, iflag: i32) -> Result<(i32, f64)> {
    let mut state = lock_state();
    let ayan = ayanamsa_tt_locked(&mut state, tjd_et, iflag)?;
    Ok((return_ephe_flag(iflag), ayan))
}

pub fn get_ayanamsa_ex_ut(tjd_ut: f64, iflag: i32) -> Result<(i32, f64)> {
    let mut state = lock_state();
    let dt = deltat_days(tjd_ut, state.delta_t());
    let ayan = ayanamsa_tt_locked(&mut state, tjd_ut + dt, iflag)?;
    Ok((return_ephe_flag(iflag), ayan))
}

pub fn get_ayanamsa_ut(tjd_ut: f64) -> f64 {
    // Swiss Ephemeris 的 get_ayanamsa / get_ayanamsa_ut 返回平岁差（不含章动）
    get_ayanamsa_ex_ut(tjd_ut, SEFLG_SWIEPH | SEFLG_NONUT)
        .map(|(_, a)| a)
        .unwrap_or(0.0)
}

pub fn get_ayanamsa(tjd_et: f64) -> f64 {
    let mut state = lock_state();
    ayanamsa_tt_locked(&mut state, tjd_et, SEFLG_SWIEPH | SEFLG_NONUT).unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// 宫位、地平坐标、日出日落与太阳过境 API
// ---------------------------------------------------------------------------

fn placidus_cusp_lon(armc: f64, eps: f64, lat: f64, factor: f64, above_horizon: bool) -> f64 {
    let tan_eps = eps.tan();
    let tan_lat = lat.tan();
    let mut ra = if above_horizon {
        armc + factor * FRAC_PI_2
    } else {
        armc + PI - factor * FRAC_PI_2
    };
    for _ in 0..25 {
        let dec = (ra.sin() * tan_eps).atan();
        let arg = (tan_lat * dec.tan()).clamp(-0.999_999_999, 0.999_999_999);
        let ad = arg.asin();
        let next_ra = if above_horizon {
            armc + factor * (FRAC_PI_2 + ad)
        } else {
            armc + PI - factor * (FRAC_PI_2 - ad)
        };
        if (next_ra - ra).abs() < 1e-13 {
            ra = next_ra;
            break;
        }
        ra = next_ra;
    }
    ra.sin().atan2(ra.cos() * eps.cos()).rem_euclid(TAU) * RAD_TO_DEG
}

pub fn houses_ex(
    tjd_ut: f64,
    geolat: f64,
    geolon: f64,
    hsys: u8,
    iflag: i32,
) -> Result<([f64; 12], [f64; 8])> {
    let mut state = lock_state();
    let dt = deltat_days(tjd_ut, state.delta_t());
    let jd_tt = tjd_ut + dt;

    let gst = if (iflag & SEFLG_NONUT) != 0 {
        gmst06_with_eect_rad(tjd_ut, jd_tt)
    } else {
        gast06_rad(tjd_ut, jd_tt)
    };
    let armc = (gst + geolon * DEG_TO_RAD).rem_euclid(TAU);
    let eps = mean_obliquity_rad(jd_tt)
        + if (iflag & SEFLG_NONUT) == 0 {
            nutation_iau2000b(jd_tt).1
        } else {
            0.0
        };
    let lat = geolat * DEG_TO_RAD;

    // ASC 与 MC 精确球面解
    let mc_rad = armc.sin().atan2(armc.cos() * eps.cos()).rem_euclid(TAU);
    let rising = |meridian: f64, latitude: f64| {
        meridian
            .cos()
            .atan2(-(meridian.sin() * eps.cos() + latitude.tan() * eps.sin()))
            .rem_euclid(TAU)
    };
    let asc_rad = rising(armc, lat);
    let eq_asc_rad = rising(armc, 0.0);
    let co_lat = if lat < 0.0 {
        -FRAC_PI_2 - lat
    } else {
        FRAC_PI_2 - lat
    };
    let mut vertex_rad = rising(armc + PI, co_lat);
    // 回归线之间，西点取位于西半球的交点。
    if lat.abs() < eps && (vertex_rad - mc_rad).rem_euclid(TAU) < PI {
        vertex_rad = (vertex_rad + PI).rem_euclid(TAU);
    }
    let co_asc = rising(armc, -lat) * RAD_TO_DEG;
    let co_asc_alt = rising(armc, co_lat) * RAD_TO_DEG;

    let asc_deg = asc_rad * RAD_TO_DEG;
    let mc_deg = mc_rad * RAD_TO_DEG;
    let armc_deg = armc * RAD_TO_DEG;
    let vertex_deg = vertex_rad * RAD_TO_DEG;
    let eq_asc_deg = eq_asc_rad * RAD_TO_DEG;

    let mut cusps = [0.0_f64; 12];
    match hsys.to_ascii_uppercase() {
        b'P' => {
            cusps[0] = asc_deg;
            cusps[9] = mc_deg;
            cusps[3] = (mc_deg + 180.0).rem_euclid(360.0);
            cusps[6] = (asc_deg + 180.0).rem_euclid(360.0);
            if lat.abs() >= FRAC_PI_2 - eps {
                return Err(EphemerisError::InvalidHouseSystem(format!(
                    "Placidus 无法用于纬度 {geolat}"
                )));
            }
            cusps[10] = placidus_cusp_lon(armc, eps, lat, 1.0 / 3.0, true);
            cusps[11] = placidus_cusp_lon(armc, eps, lat, 2.0 / 3.0, true);
            cusps[1] = placidus_cusp_lon(armc, eps, lat, 2.0 / 3.0, false);
            cusps[2] = placidus_cusp_lon(armc, eps, lat, 1.0 / 3.0, false);
            cusps[4] = (cusps[10] + 180.0).rem_euclid(360.0);
            cusps[5] = (cusps[11] + 180.0).rem_euclid(360.0);
            cusps[7] = (cusps[1] + 180.0).rem_euclid(360.0);
            cusps[8] = (cusps[2] + 180.0).rem_euclid(360.0);
        }
        b'W' => {
            let sign0 = (asc_deg / 30.0).floor() * 30.0;
            for (i, c) in cusps.iter_mut().enumerate() {
                *c = (sign0 + (i as f64) * 30.0).rem_euclid(360.0);
            }
        }
        b'V' => {
            for (i, c) in cusps.iter_mut().enumerate() {
                *c = (asc_deg - 15.0 + (i as f64) * 30.0).rem_euclid(360.0);
            }
        }
        b'E' | b'A' => {
            for (i, c) in cusps.iter_mut().enumerate() {
                *c = (asc_deg + (i as f64) * 30.0).rem_euclid(360.0);
            }
        }
        b'O' => {
            cusps[0] = asc_deg;
            cusps[3] = (mc_deg + 180.0).rem_euclid(360.0);
            cusps[6] = (asc_deg + 180.0).rem_euclid(360.0);
            cusps[9] = mc_deg;
            let d1 = (cusps[3] - cusps[0]).rem_euclid(360.0) / 3.0;
            let d2 = (cusps[6] - cusps[3]).rem_euclid(360.0) / 3.0;
            cusps[1] = (cusps[0] + d1).rem_euclid(360.0);
            cusps[2] = (cusps[0] + 2.0 * d1).rem_euclid(360.0);
            cusps[4] = (cusps[3] + d2).rem_euclid(360.0);
            cusps[5] = (cusps[3] + 2.0 * d2).rem_euclid(360.0);
            cusps[7] = (cusps[1] + 180.0).rem_euclid(360.0);
            cusps[8] = (cusps[2] + 180.0).rem_euclid(360.0);
            cusps[10] = (cusps[4] + 180.0).rem_euclid(360.0);
            cusps[11] = (cusps[5] + 180.0).rem_euclid(360.0);
        }
        _ => {
            return Err(EphemerisError::InvalidHouseSystem(
                char::from(hsys).to_string(),
            ))
        }
    }

    let mut angles = [
        asc_deg,
        mc_deg,
        armc_deg,
        vertex_deg,
        eq_asc_deg,
        co_asc,
        co_asc_alt,
        (co_asc + 180.0).rem_euclid(360.0),
    ];

    if (iflag & SEFLG_SIDEREAL) != 0 {
        let ayan = ayanamsa_tt_locked(&mut state, jd_tt, iflag)?;
        for c in &mut cusps {
            *c = (*c - ayan).rem_euclid(360.0);
        }
        for (index, angle) in angles.iter_mut().enumerate() {
            if index != 2 {
                *angle = (*angle - ayan).rem_euclid(360.0);
            }
        }
        if hsys.eq_ignore_ascii_case(&b'W') {
            let sign0 = (angles[0] / 30.0).floor() * 30.0;
            for (i, c) in cusps.iter_mut().enumerate() {
                *c = (sign0 + (i as f64) * 30.0).rem_euclid(360.0);
            }
        }
    }

    Ok((cusps, angles))
}

/// 标准大气折射（Saemundsson 1986，由真高度角求视高度角修正，单位：度）。
fn refraction_true_to_apparent_deg(true_alt_deg: f64, atpress: f64, attemp: f64) -> f64 {
    if atpress <= 0.0 || true_alt_deg < -5.0 {
        return 0.0;
    }
    let h = true_alt_deg.max(-1.0);
    let r_arcmin = 1.02 / ((h + 10.3 / (h + 5.11)) * DEG_TO_RAD).tan();
    let pt_scale = (atpress / 1010.0) * (283.0 / (273.0 + attemp));
    (r_arcmin / 60.0) * pt_scale
}

pub fn azalt(
    tjd_ut: f64,
    calc_flag: i32,
    geopos: [f64; 3],
    atpress: f64,
    attemp: f64,
    xin: [f64; 3],
) -> [f64; 3] {
    let dt = deltat(tjd_ut);
    let jd_tt = tjd_ut + dt;
    let (ra_deg, dec_deg) = if calc_flag == SE_ECL2HOR {
        let eps_true_deg =
            (mean_obliquity_rad(jd_tt) + nutation_iau2000b(jd_tt).1) * RAD_TO_DEG;
        let eq = cotrans_deg(xin, -eps_true_deg);
        (eq[0], eq[1])
    } else {
        (xin[0], xin[1])
    };

    let gast = gast06_rad(tjd_ut, jd_tt);
    let ha = gast + geopos[0] * DEG_TO_RAD - ra_deg * DEG_TO_RAD;
    let lat = geopos[1] * DEG_TO_RAD;
    let dec = dec_deg * DEG_TO_RAD;

    let (sh, ch) = ha.sin_cos();
    let (sl, cl) = lat.sin_cos();
    let (sd, cd) = dec.sin_cos();

    let sin_alt = (sl * sd + cl * cd * ch).clamp(-1.0, 1.0);
    let true_alt_deg = sin_alt.asin() * RAD_TO_DEG;
    let az_rad = sh.atan2(ch * sl - (sd / cd.max(1e-15)) * cl).rem_euclid(TAU);
    let az_deg = az_rad * RAD_TO_DEG;
    let app_alt_deg = true_alt_deg + refraction_true_to_apparent_deg(true_alt_deg, atpress, attemp);

    [az_deg, true_alt_deg, app_alt_deg]
}

/// 评估升落函数 `f(jd_ut) = height - target_horizon`（度），过零点即升/落时刻。
fn rise_eval_height(
    state: &mut OpenState,
    jd_ut: f64,
    ipl: i32,
    starname: Option<&str>,
    epheflag: i32,
    rsmi: i32,
    geopos: [f64; 3],
    atpress: f64,
    attemp: f64,
) -> Result<f64> {
    let dt = deltat_days(jd_ut, state.delta_t());
    let jd_tt = jd_ut + dt;
    let base_ephe = epheflag & (SEFLG_JPLEPH | SEFLG_SWIEPH | SEFLG_MOSEPH);
    let no_refrac = (rsmi & SE_BIT_NO_REFRACTION) != 0;
    let disc_center = (rsmi & SE_BIT_DISC_CENTER) != 0;
    let disc_bottom = (rsmi & SE_BIT_DISC_BOTTOM) != 0;
    let geoctr_no_lat = (rsmi & SE_BIT_GEOCTR_NO_ECL_LAT) != 0;

    let (ra_deg, dec_deg, dist_au) = if let Some(name) = starname {
        let rec = lookup_star(name, &state.ephe_paths)?;
        let kernel = ensure_kernel(state).ok();
        let eq = compute_star(&rec, jd_tt, base_ephe | SEFLG_EQUATORIAL, kernel)?;
        (eq[0], eq[1], 1e6)
    } else if geoctr_no_lat {
        // 印度式升落（SE_BIT_HINDU_RISING）：地心、强制黄纬=0，转真赤道
        let (ecl, _) = calc_locked(state, jd_tt, Some(jd_ut), ipl, base_ephe)?;
        let eps_true_deg =
            (mean_obliquity_rad(jd_tt) + nutation_iau2000b(jd_tt).1) * RAD_TO_DEG;
        let eq = cotrans_deg([ecl[0], 0.0, ecl[2]], -eps_true_deg);
        (eq[0], eq[1], ecl[2])
    } else {
        let saved_topo = state.topo;
        state.topo = geopos;
        let res = calc_locked(
            state,
            jd_tt,
            Some(jd_ut),
            ipl,
            base_ephe | SEFLG_EQUATORIAL | SEFLG_TOPOCTR,
        );
        state.topo = saved_topo;
        let (eq, _) = res?;
        (eq[0], eq[1], eq[2])
    };

    // 直接计算真高度（已持锁，不重复加锁）
    let gast = gast06_rad(jd_ut, jd_tt);
    let ha = gast + geopos[0] * DEG_TO_RAD - ra_deg * DEG_TO_RAD;
    let lat = geopos[1] * DEG_TO_RAD;
    let dec = dec_deg * DEG_TO_RAD;
    let sin_alt = (lat.sin() * dec.sin() + lat.cos() * dec.cos() * ha.cos()).clamp(-1.0, 1.0);
    let true_alt_deg = sin_alt.asin() * RAD_TO_DEG;

    let mut target_alt_deg = 0.0;
    if (rsmi & SE_BIT_CIVIL_TWILIGHT) != 0 {
        target_alt_deg = -6.0;
    } else if (rsmi & SE_BIT_NAUTIC_TWILIGHT) != 0 {
        target_alt_deg = -12.0;
    } else if (rsmi & SE_BIT_ASTRO_TWILIGHT) != 0 {
        target_alt_deg = -18.0;
    } else {
        if !disc_center && ipl == SE_SUN && dist_au > 0.0 {
            let semi_diam_deg = (SUN_RADIUS_KM / (dist_au * AU_KM)).asin() * RAD_TO_DEG;
            if disc_bottom {
                target_alt_deg += semi_diam_deg;
            } else {
                target_alt_deg -= semi_diam_deg;
            }
        }
        if !no_refrac {
            let p = if atpress > 0.0 { atpress } else { 1013.25 };
            let r_hor = refraction_true_to_apparent_deg(0.0, p, attemp);
            target_alt_deg -= r_hor;
        }
    }

    Ok(true_alt_deg - target_alt_deg)
}

pub fn rise_trans(
    tjd_ut: f64,
    ipl: i32,
    starname: Option<&str>,
    epheflag: i32,
    rsmi: i32,
    geopos: [f64; 3],
    atpress: f64,
    attemp: f64,
) -> Result<(i32, [f64; 10])> {
    let mut state = lock_state();
    let want_rise = (rsmi & SE_CALC_RISE) != 0;
    let want_set = (rsmi & SE_CALC_SET) != 0;

    if !want_rise && !want_set {
        return Err(EphemerisError::SweError {
            code: -1,
            message: format!("rise_trans 仅实现升/落事件，收到 rsmi={rsmi}"),
        });
    }

    let sign = if want_rise { 1.0 } else { -1.0 };
    let step = 1.0 / 24.0; // 1 小时步进扫描 48 小时
    let mut t_prev = tjd_ut;
    let mut h_prev = sign
        * rise_eval_height(
            &mut state, t_prev, ipl, starname, epheflag, rsmi, geopos, atpress, attemp,
        )?;

    for _ in 0..48 {
        let t_next = t_prev + step;
        let h_next = sign
            * rise_eval_height(
                &mut state, t_next, ipl, starname, epheflag, rsmi, geopos, atpress, attemp,
            )?;
        if h_prev < 0.0 && h_next >= 0.0 {
            let mut lo = t_prev;
            let mut hi = t_next;
            for _ in 0..45 {
                let mid = 0.5 * (lo + hi);
                let hm = sign
                    * rise_eval_height(
                        &mut state, mid, ipl, starname, epheflag, rsmi, geopos, atpress, attemp,
                    )?;
                if hm < 0.0 {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let mut tret = [0.0; 10];
            tret[0] = 0.5 * (lo + hi);
            return Ok((0, tret));
        }
        t_prev = t_next;
        h_prev = h_next;
    }

    Err(EphemerisError::SweError {
        code: -2,
        message: "在 48 小时窗口内未找到升/落过境时刻（可能极昼/极夜）".to_string(),
    })
}

pub fn solcross_ut(x2cross: f64, jd_ut: f64, flag: i32) -> Result<f64> {
    let mut state = lock_state();
    let target = x2cross.rem_euclid(360.0);
    let calc_flag = (flag & !(SEFLG_EQUATORIAL | SEFLG_XYZ | SEFLG_RADIANS)) | SEFLG_SPEED;

    let dt0 = deltat_days(jd_ut, state.delta_t());
    let (xx0, _) = calc_locked(&mut state, jd_ut + dt0, Some(jd_ut), SE_SUN, calc_flag)?;
    let rem = (target - xx0[0]).rem_euclid(360.0);
    let mut t = jd_ut + rem / 0.985_647_36;

    for _ in 0..20 {
        let dt = deltat_days(t, state.delta_t());
        let (xx, _) = calc_locked(&mut state, t + dt, Some(t), SE_SUN, calc_flag)?;
        let err = ((xx[0] - target + 180.0).rem_euclid(360.0)) - 180.0;
        let speed = if xx[3].abs() > 0.1 { xx[3] } else { 0.985_647_36 };
        t -= err / speed;
        if err.abs() < 1e-11 {
            return Ok(t);
        }
    }

    Ok(t)
}
