//! 线程安全的跨平台天文星历引擎。
//!
//! 默认启用 `backend-open`（纯 Rust 实现 + NASA 公有领域 DE431 `.bsp`，零 C 代码、零 AGPLv3/商业授权）。
//! 开发验收期可额外启用 `--features backend-swe` 编译可选的 Swiss Ephemeris 2.10.03 参考后端，
//! 用于逐项黄金对拍测试。

use std::cell::Cell;
use std::path::Path;

use thiserror::Error;

pub mod constants;
pub use constants as ffi;

#[cfg(feature = "backend-open")]
pub mod open;

#[cfg(feature = "backend-swe")]
pub mod swe_backend;

#[cfg(not(any(feature = "backend-open", feature = "backend-swe")))]
compile_error!("必须至少启用 `backend-open` 或 `backend-swe` 之一");

/// 星历调用错误。
#[derive(Debug, Error)]
pub enum EphemerisError {
    #[error("参数包含非法 NUL 字节: {0}")]
    InvalidString(#[from] std::ffi::NulError),
    #[error("星历计算返回错误 ({code}): {message}")]
    SweError { code: i32, message: String },
    #[error("星历目录缺少必需的 DE431 文件: {0}")]
    MissingRequiredFiles(String),
    #[error("星历已回退到低精度 Moshier 后端")]
    MoshierFallback,
    #[error("无效的宫制标识: {0}")]
    InvalidHouseSystem(String),
    #[error("不支持的岁差模式: {0}")]
    InvalidSiderealMode(String),
}

pub type Result<T> = std::result::Result<T, EphemerisError>;

#[cfg(feature = "backend-open")]
use open as active;

#[cfg(all(not(feature = "backend-open"), feature = "backend-swe"))]
use swe_backend as active;

/// 返回当前星历后端版本字符串。
pub fn version() -> String {
    active::version()
}

/// 设置星历数据检索路径（支持操作系统的路径分隔符拼接多个目录）。
pub fn set_ephe_path(path: &str) -> Result<()> {
    active::set_ephe_path(path)
}

/// 显式指定 NASA JPL DE431 `.bsp` 文件路径（仅 `backend-open` 生效，便于移动端直接传入内置资源路径）。
#[cfg(feature = "backend-open")]
pub fn set_bsp_path(path: &Path) -> Result<()> {
    open::set_bsp_path(path)
}

/// 返回当前 `backend-open` 可发现或已指定的 `.bsp` 文件路径。
#[cfg(feature = "backend-open")]
pub fn active_bsp_path() -> Option<std::path::PathBuf> {
    open::active_bsp_path()
}

/// 检查指定目录是否包含正式精度必需的 DE431 数据文件。
pub fn validate_required_de431_files(dir: &Path) -> Result<()> {
    active::validate_required_de431_files(dir)
}

/// 设置观测站地理坐标（经度、纬度、海拔米）。
pub fn set_topo(geolon: f64, geolat: f64, geoalt: f64) {
    active::set_topo(geolon, geolat, geoalt);
}

/// 设置恒星黄道（岁差）模式。
pub fn set_sid_mode(sid_mode: i32, t0: f64, ayan_t0: f64) -> Result<()> {
    active::set_sid_mode(sid_mode, t0, ayan_t0)
}

/// 覆盖或恢复 Delta-T（单位为天；传入 `ffi::SE_DELTAT_AUTOMATIC` 恢复自动模式）。
pub fn set_delta_t_userdef(dt_days: f64) {
    if SCOPED_DELTA_T.get().is_some() {
        SCOPED_DELTA_T.set(Some(dt_days));
    } else {
        active::set_delta_t_userdef(dt_days);
    }
}

/// 关闭打开的星历句柄并释放内部缓存。
pub fn close() {
    active::close();
}

/// 计算指定历书时（TT/ET）天体位置，返回 `(xx[6], retflag)`。
pub fn calc(tjd_et: f64, ipl: i32, iflag: i32) -> Result<([f64; 6], i32)> {
    active::calc(tjd_et, ipl, iflag)
}

/// 计算指定世界时（UT）天体位置，返回 `(xx[6], retflag)`。
pub fn calc_ut(tjd_ut: f64, ipl: i32, iflag: i32) -> Result<([f64; 6], i32)> {
    active::calc_ut(tjd_ut, ipl, iflag)
}

/// 计算指定历书时（ET）恒星位置，返回 `(xx[6], resolved_star_name, retflag)`。
pub fn fixstar(star: &str, tjd_et: f64, iflag: i32) -> Result<([f64; 6], String, i32)> {
    active::fixstar(star, tjd_et, iflag)
}

/// 计算指定世界时（UT）恒星位置，返回 `(xx[6], resolved_star_name, retflag)`。
pub fn fixstar_ut(star: &str, tjd_ut: f64, iflag: i32) -> Result<([f64; 6], String, i32)> {
    active::fixstar_ut(star, tjd_ut, iflag)
}

/// 返回指定历书时（ET/TT）下的 `(retflag, ayanamsa_degrees)`。
pub fn get_ayanamsa_ex(tjd_et: f64, iflag: i32) -> Result<(i32, f64)> {
    active::get_ayanamsa_ex(tjd_et, iflag)
}

/// 返回 `(retflag, ayanamsa_degrees)`。
pub fn get_ayanamsa_ex_ut(tjd_ut: f64, iflag: i32) -> Result<(i32, f64)> {
    active::get_ayanamsa_ex_ut(tjd_ut, iflag)
}

pub fn get_ayanamsa_ut(tjd_ut: f64) -> f64 {
    active::get_ayanamsa_ut(tjd_ut)
}

pub fn get_ayanamsa(tjd_et: f64) -> f64 {
    active::get_ayanamsa(tjd_et)
}

pub fn deltat(tjd: f64) -> f64 {
    active::deltat(tjd)
}

pub fn deltat_ex(tjd: f64, iflag: i32) -> Result<f64> {
    active::deltat_ex(tjd, iflag)
}

pub fn julday(year: i32, month: i32, day: i32, hour: f64, gregflag: i32) -> f64 {
    active::julday(year, month, day, hour, gregflag)
}

pub fn revjul(jd: f64, gregflag: i32) -> (i32, i32, i32, f64) {
    active::revjul(jd, gregflag)
}

/// 计算 12 宫宫头和 8 个主要交角（ASC/MC 等），返回 `(cusps[12], ascmc[8])`。
pub fn houses_ex(
    tjd_ut: f64,
    geolat: f64,
    geolon: f64,
    hsys: u8,
    iflag: i32,
) -> Result<([f64; 12], [f64; 8])> {
    active::houses_ex(tjd_ut, geolat, geolon, hsys, iflag)
}

pub fn cotrans(xpo: [f64; 3], eps: f64) -> [f64; 3] {
    active::cotrans(xpo, eps)
}

pub fn azalt(
    tjd_ut: f64,
    calc_flag: i32,
    geopos: [f64; 3],
    atpress: f64,
    attemp: f64,
    xin: [f64; 3],
) -> [f64; 3] {
    active::azalt(tjd_ut, calc_flag, geopos, atpress, attemp, xin)
}

/// 计算天体升落与中天时刻，返回 `(retflag, tret[10])`。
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
    active::rise_trans(
        tjd_ut, ipl, starname, epheflag, rsmi, geopos, atpress, attemp,
    )
}

pub fn day_of_week(jd: f64) -> i32 {
    active::day_of_week(jd)
}

pub fn sidtime(tjd_ut: f64) -> f64 {
    active::sidtime(tjd_ut)
}

pub fn solcross_ut(x2cross: f64, jd_ut: f64, flag: i32) -> Result<f64> {
    active::solcross_ut(x2cross, jd_ut, flag)
}

thread_local! {
    static SCOPED_DELTA_T: Cell<Option<f64>> = const { Cell::new(None) };
}

/// 仅覆盖当前线程，退出或展开栈时恢复外层设置。单位为天。
#[must_use]
pub struct DeltaTGuard {
    previous: Option<f64>,
    _thread_bound: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl DeltaTGuard {
    pub fn new(days: f64) -> Self {
        Self {
            previous: SCOPED_DELTA_T.replace(Some(days)),
            _thread_bound: std::marker::PhantomData,
        }
    }
}

impl Drop for DeltaTGuard {
    fn drop(&mut self) {
        SCOPED_DELTA_T.set(self.previous);
    }
}

pub fn with_delta_t<F, T>(dt_days: Option<f64>, f: F) -> T
where
    F: FnOnce() -> T,
{
    let _guard = dt_days.map(DeltaTGuard::new);
    f()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::thread;

    fn setup_ephemeris() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        #[cfg(feature = "backend-open")]
        set_bsp_path(&root.join("data/de431_1800_2200.bsp")).expect("缺少 BSP，未验收");
        #[cfg(not(feature = "backend-open"))]
        {
            let path = root.join("ephe");
            validate_required_de431_files(&path).expect("缺少 Swiss 星历，未验收");
            set_ephe_path(path.to_str().unwrap()).unwrap();
        }
    }

    #[test]
    fn scoped_delta_t_is_nested_and_thread_local() {
        let jd = 2451545.0;
        let initial = deltat(jd);
        let barrier = std::sync::Barrier::new(2);
        thread::scope(|scope| {
            for seconds in [100.0, 200.0] {
                let barrier = &barrier;
                scope.spawn(move || {
                    let dt = seconds / 86400.0;
                    with_delta_t(Some(dt), || {
                        barrier.wait();
                        assert_eq!(deltat(jd), dt);
                        with_delta_t(Some(2.0 * dt), || assert_eq!(deltat(jd), 2.0 * dt));
                        let interrupted = std::panic::catch_unwind(|| {
                            with_delta_t(Some(3.0 * dt), || panic!("中断内层计算"))
                        });
                        assert!(interrupted.is_err());
                        assert_eq!(deltat_ex(jd, ffi::SEFLG_SWIEPH).unwrap(), dt);
                    });
                    assert_eq!(deltat(jd), initial);
                });
            }
        });
    }

    #[test]
    fn version_reports_active_backend() {
        let v = version();
        #[cfg(feature = "backend-open")]
        assert!(v.starts_with("open-de431-"), "unexpected version: {v}");
        #[cfg(all(not(feature = "backend-open"), feature = "backend-swe"))]
        assert_eq!(v, "2.10.03");
    }

    #[test]
    fn de431_sun_moon_and_houses_match_expected_precision() {
        setup_ephemeris();
        let jd = julday(1990, 1, 1, 4.0, ffi::SE_GREG_CAL);
        let (sun, flags) = calc_ut(jd, ffi::SE_SUN, ffi::SEFLG_SWIEPH).unwrap();
        assert_ne!(flags & ffi::SEFLG_SWIEPH, 0);
        assert_eq!(flags & ffi::SEFLG_MOSEPH, 0);
        // 与锁定 DE431 太阳真黄经误差 < 0.01″
        assert!(
            (sun[0] - 280.4744321563917).abs() * 3600.0 < 0.01,
            "sun lon diff = {:.6}\"",
            (sun[0] - 280.4744321563917).abs() * 3600.0
        );

        let (cusps, angles) = houses_ex(jd, 39.9, 116.4, b'P', ffi::SEFLG_SWIEPH).unwrap();
        assert!(
            (cusps[0] - 11.823856520568032).abs() * 3600.0 < 0.05,
            "asc diff = {:.6}\"",
            (cusps[0] - 11.823856520568032).abs() * 3600.0
        );
        assert!(
            (angles[0] - 11.823856520568032).abs() * 3600.0 < 0.05,
            "angles[0] diff = {:.6}\"",
            (angles[0] - 11.823856520568032).abs() * 3600.0
        );
    }

    #[cfg(feature = "backend-open")]
    #[test]
    fn jhora8_scope_restores_raw_and_nested_calculations() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/de431_1800_2200.bsp");
        let flags = ffi::SEFLG_SWIEPH | ffi::SEFLG_NONUT | ffi::SEFLG_TRUEPOS;
        let read = || {
            let (moon, _) = calc(2_460_754.649_494_854, ffi::SE_MOON, flags).unwrap();
            let (node, _) = calc(2_389_495.312_05, ffi::SE_TRUE_NODE, flags).unwrap();
            (moon[0], node[0], sidtime(2_396_758.5))
        };
        with_delta_t(Some(62.0 / 86400.0), || {
            let (_, _raw) = open::use_bsp_for_chart(&path).unwrap();
            let raw = read();
            {
                let (_, _chart) = open::use_bsp_for_chart_with_mode(&path, true).unwrap();
                let projected = read();
                // 独立读取锁定 .se1 的参考值，覆盖分段起点舍入和恒星时模型切换。
                assert!((projected.0 - 243.62985088757702).abs() * 3600.0 < 0.00001);
                assert!((projected.1 - 169.4517224185304).abs() * 3600.0 < 0.0001);
                assert!((projected.2 - 6.686033942930913).abs() * 54000.0 < 0.000005);
                assert_ne!(projected, raw);
                {
                    let (_, _nested) = open::use_bsp_for_chart(&path).unwrap();
                    assert_eq!(read(), raw);
                }
                assert_eq!(read(), projected);
            }
            assert_eq!(read(), raw);
        });
    }

    #[cfg(feature = "backend-open")]
    #[test]
    fn unsupported_house_and_sidereal_modes_are_errors() {
        for system in [b'K', b'R', b'C', b'?'] {
            assert!(matches!(
                houses_ex(2451545.0, 39.9, 116.4, system, 0),
                Err(EphemerisError::InvalidHouseSystem(_))
            ));
        }
        assert!(houses_ex(2451545.0, 70.0, 0.0, b'P', 0).is_err());
        assert!(set_sid_mode(ffi::SE_SIDM_SURYASIDDHANTA, 0.0, 0.0).is_err());
        assert!(set_sid_mode(ffi::SE_SIDM_LAHIRI | ffi::SE_SIDBIT_SSY_PLANE, 0.0, 0.0).is_err());
    }

    #[test]
    fn concurrent_calls_are_serialized_safely() {
        setup_ephemeris();
        let handles: Vec<_> = (0..8)
            .map(|i| {
                thread::spawn(move || {
                    setup_ephemeris();
                    let jd = julday(1990 + i, 6, 15, 12.0, ffi::SE_GREG_CAL);
                    for _ in 0..20 {
                        let (xx, _) = calc_ut(jd, ffi::SE_MOON, ffi::SEFLG_SWIEPH).unwrap();
                        assert!(xx[0].is_finite());
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }
}
