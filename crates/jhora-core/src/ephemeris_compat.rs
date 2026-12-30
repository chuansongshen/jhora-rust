//! JHora 8.0 时间兼容（Swiss Ephemeris 2.02 ΔT 年表）、月球/真交点 J2000 倾角校准与星历配置管理。

use std::collections::BTreeMap;
#[cfg(not(feature = "backend-open"))]
use std::io::Read;
#[cfg(not(feature = "backend-open"))]
use std::path::Path;
use std::path::PathBuf;

use ephemeris::ffi;
use serde::{Deserialize, Serialize};
use vedic_primitives::drik;

use crate::error::{CoreError, Result};

const J2000: f64 = 2_451_545.0;
#[cfg(not(feature = "backend-open"))]
const REQUIRED_1800_FILES: [&str; 2] = ["sepl_18.se1", "semo_18.se1"];

/// Swiss Ephemeris 2.02 (2015-08, commit 3fd04da7) 年初 ΔT 表（1800–2019，单位秒）。
const DELTA_T_START: i32 = 1800;
const DELTA_T_SECONDS: &[f64] = &[
    13.70, 13.40, 13.10, 12.90, 12.70, 12.60, 12.50, 12.50, 12.50, 12.50,
    12.50, 12.50, 12.50, 12.50, 12.50, 12.50, 12.50, 12.40, 12.30, 12.20,
    12.00, 11.70, 11.40, 11.10, 10.60, 10.20, 9.60, 9.10, 8.60, 8.00,
    7.50, 7.00, 6.60, 6.30, 6.00, 5.80, 5.70, 5.60, 5.60, 5.60,
    5.70, 5.80, 5.90, 6.10, 6.20, 6.30, 6.50, 6.60, 6.80, 6.90,
    7.10, 7.20, 7.30, 7.40, 7.50, 7.60, 7.70, 7.70, 7.80, 7.80,
    7.88, 7.82, 7.54, 6.97, 6.40, 6.02, 5.41, 4.10, 2.92, 1.82,
    1.61, 0.10, -1.02, -1.28, -2.69, -3.24, -3.64, -4.54, -4.71, -5.11,
    -5.40, -5.42, -5.20, -5.46, -5.46, -5.79, -5.63, -5.64, -5.80, -5.66,
    -5.87, -6.01, -6.19, -6.64, -6.44, -6.47, -6.09, -5.76, -4.66, -3.74,
    -2.72, -1.54, -0.02, 1.24, 2.64, 3.86, 5.37, 6.14, 7.75, 9.13,
    10.46, 11.53, 13.36, 14.65, 16.01, 17.20, 18.24, 19.06, 20.25, 20.95,
    21.16, 22.25, 22.41, 23.03, 23.49, 23.62, 23.86, 24.49, 24.34, 24.08,
    24.02, 24.00, 23.87, 23.95, 23.86, 23.93, 23.73, 23.92, 23.96, 24.02,
    24.33, 24.83, 25.30, 25.70, 26.24, 26.77, 27.28, 27.78, 28.25, 28.71,
    29.15, 29.57, 29.97, 30.36, 30.72, 31.07, 31.35, 31.68, 32.18, 32.68,
    33.15, 33.59, 34.00, 34.47, 35.03, 35.73, 36.54, 37.43, 38.29, 39.20,
    40.18, 41.17, 42.23, 43.37, 44.49, 45.48, 46.46, 47.52, 48.53, 49.59,
    50.54, 51.38, 52.17, 52.96, 53.79, 54.34, 54.87, 55.32, 55.82, 56.30,
    56.86, 57.57, 58.31, 59.12, 59.98, 60.78, 61.63, 62.30, 62.97, 63.47,
    63.83, 64.09, 64.30, 64.47, 64.57, 64.69, 64.85, 65.15, 65.46, 65.78,
    66.07, 66.32, 66.60, 66.907, 67.281, 67.644, 68.01, 68.50, 69.00, 69.50,
];
const DELTA_T_END: i32 = DELTA_T_START + (DELTA_T_SECONDS.len() as i32) - 1;

/// 星历配置元数据（与 Python `chart["vedic"]["ephemeris"]` 完全一致）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EphemerisMetadata {
    pub path: String,
    pub path_source: String,
    pub data_release: String,
    pub swiss_version: String,
    pub moon_backend: String,
    pub node_backend: String,
    pub fallback_used: bool,
    pub compatibility: String,
    pub delta_t_seconds: Option<f64>,
    pub required_files: Vec<String>,
}

/// 排盘结束（含异常路径）时恢复外层 ΔT 与星历路径。
pub struct EphemerisGuard {
    _delta_t: ephemeris::DeltaTGuard,
    #[cfg(feature = "backend-open")]
    _bsp: ephemeris::open::BspGuard,
    restore_ephe_path: Option<String>,
}

impl EphemerisGuard {
    pub fn set_restore_ephe_path(&mut self, path: String) {
        self.restore_ephe_path = Some(path);
    }
}

impl Drop for EphemerisGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.restore_ephe_path {
            let _ = ephemeris::set_ephe_path(p);
        }
    }
}

fn historical_delta_t(year: f64) -> f64 {
    let values = DELTA_T_SECONDS;
    let i = (year as i32 - DELTA_T_START) as usize;
    let t = year.rem_euclid(1.0);
    let mut result = values[i];
    if t != 0.0 {
        result += t * (values[i + 1] - values[i]);
    }
    if i >= 1 && i < values.len() - 2 {
        let mut differences = [0.0_f64; 5];
        for (slot, offset) in (-2_isize..=2).enumerate() {
            let k = (i as isize) + offset;
            differences[slot] = if k >= 0 && (k as usize) < values.len() - 1 {
                let ku = k as usize;
                values[ku + 1] - values[ku]
            } else {
                0.0
            };
        }
        let second = [
            differences[1] - differences[0],
            differences[2] - differences[1],
            differences[3] - differences[2],
            differences[4] - differences[3],
        ];
        let cubic = second[2] - second[1];
        let product = t * (t - 1.0);
        result += product * (second[1] + second[2]) / 4.0;
        result += product * (t - 0.5) * cubic / 6.0;
        if i >= 2 {
            let fourth = second[0] - second[1] - second[2] + second[3];
            result += product * (t + 1.0) * (t - 2.0) * fourth / 48.0;
        }
    }
    if year < 1955.0 {
        // 旧表基于 -26，DE431 的月球潮汐加速度为 -25.80。
        let dy = year - 1955.0;
        result -= 0.000091 * 0.20 * dy * dy;
    }
    result
}

/// 复现 Swiss Ephemeris 2.02 年表及表末连续过渡预测公式（秒）。
pub fn jhora8_delta_t_seconds(jd_utc: f64) -> f64 {
    let year = 2000.0 + (jd_utc - J2000) / 365.2425;
    let start_f = DELTA_T_START as f64;
    let end_f = DELTA_T_END as f64;
    if (start_f..=end_f).contains(&year) {
        return historical_delta_t(year);
    }
    let mut value = -20.0 + 0.0031 * (year - 1820.0).powi(2);
    if year > end_f && year < end_f + 100.0 {
        let end_value = -20.0 + 0.0031 * (end_f - 1820.0).powi(2);
        value += (DELTA_T_SECONDS[DELTA_T_SECONDS.len() - 1] - end_value)
            * (1.0 - (year - end_f) / 100.0);
    }
    value
}

/// 1800 年之前返回 `None` 以沿用运行库的历史模型。
pub fn jhora8_delta_t_override(jd_utc: f64) -> Option<f64> {
    if jd_utc < J2000 + ((DELTA_T_START - 2000) as f64) * 365.2425 {
        return None;
    }
    Some(jhora8_delta_t_seconds(jd_utc))
}

/// 定位包含 `JHora8Asellus` 的星表目录（供 `backend-swe` 使用；`backend-open` 已内置该恒星记录）。
pub fn star_catalog_dir() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("data"),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data"),
    ];
    for c in candidates {
        if c.join("sefstars.txt").is_file() {
            return Some(c.canonicalize().unwrap_or(c));
        }
    }
    None
}

/// 拼接含 `sefstars.txt` 星表目录与原星历目录的检索路径。
pub fn joined_star_and_ephe_path(ephemeris_path: &str) -> String {
    if let Some(cat) = star_catalog_dir() {
        let sep = if cfg!(windows) { ';' } else { ':' };
        format!("{}{sep}{ephemeris_path}", cat.display())
    } else {
        ephemeris_path.to_string()
    }
}

/// 用旧星表中 δ Cancri（`JHora8Asellus`）的自行和视差计算 True Pushya 岁差。
pub fn jhora8_pushya(jd_utc: f64, ephemeris_path: &str) -> Result<f64> {
    let flags = ffi::SEFLG_SWIEPH | ffi::SEFLG_NONUT | ffi::SEFLG_TRUEPOS;
    #[cfg(feature = "backend-open")]
    let _ = ephemeris_path;
    #[cfg(not(feature = "backend-open"))]
    ephemeris::set_ephe_path(&joined_star_and_ephe_path(ephemeris_path))?;
    let res = ephemeris::fixstar_ut("JHora8Asellus", jd_utc, flags);
    #[cfg(not(feature = "backend-open"))]
    ephemeris::set_ephe_path(ephemeris_path)?;
    let (coords, _, _) = res?;
    Ok((coords[0] - 106.0).rem_euclid(360.0))
}

/// 还原 Swiss 2.02 读取月球星历时使用的 J2000 黄赤交角（同步调整 Moon 与 TrueNode）。
pub fn align_jhora8_lunar_positions(
    jd_utc: f64,
    ayanamsa: f64,
    longitudes: &mut BTreeMap<String, f64>,
    true_nodes: bool,
) -> Result<()> {
    let flags = ffi::SEFLG_SWIEPH | ffi::SEFLG_TRUEPOS | ffi::SEFLG_NONUT | ffi::SEFLG_SPEED;
    let (moon, _) = ephemeris::calc_ut(jd_utc, ffi::SE_MOON, flags)?;
    // 2.10 解码时用 0.409092804 rad，2.02 用 84381.406″。
    let tilt = (0.409_092_804_f64).to_degrees() - 84_381.406 / 3600.0;
    let (epoch_moon, _) = ephemeris::calc_ut(jd_utc, ffi::SE_MOON, flags | ffi::SEFLG_J2000)?;
    let rotated = ephemeris::cotrans([epoch_moon[0], epoch_moon[1], epoch_moon[2]], tilt);
    longitudes.insert(
        "Moon".to_string(),
        (moon[0] + rotated[0] - epoch_moon[0] - ayanamsa).rem_euclid(360.0),
    );
    if true_nodes {
        let latitude = moon[1].to_radians();
        let cos_lat = latitude.cos();
        let slope = moon[4] / moon[3] / (cos_lat * cos_lat);
        let inclination = latitude.tan().hypot(slope).atan().to_degrees();
        let precession = moon[0] - epoch_moon[0];
        let rahu = *longitudes.get("Rahu").unwrap_or(&0.0);
        let normal = [
            (rahu + ayanamsa - precession - 90.0).rem_euclid(360.0),
            90.0 - inclination,
            1.0,
        ];
        let node = (ephemeris::cotrans(normal, tilt)[0] + precession + 90.0 - ayanamsa)
            .rem_euclid(360.0);
        longitudes.insert("Rahu".to_string(), node);
        longitudes.insert("Ketu".to_string(), (node + 180.0).rem_euclid(360.0));
    }
    Ok(())
}

#[cfg(not(feature = "backend-open"))]
fn has_required_se1_files(dir: &Path) -> bool {
    REQUIRED_1800_FILES.iter().all(|name| {
        let p = dir.join(name);
        p.is_file() && std::fs::metadata(&p).map(|m| m.len() > 0).unwrap_or(false)
    })
}

#[cfg(not(feature = "backend-open"))]
fn missing_required_se1_files(dir: &Path) -> Vec<&'static str> {
    REQUIRED_1800_FILES
        .iter()
        .copied()
        .filter(|name| {
            let p = dir.join(name);
            !p.is_file() || std::fs::metadata(&p).map(|m| m.len() == 0).unwrap_or(true)
        })
        .collect()
}

#[cfg(not(feature = "backend-open"))]
fn detect_se1_release(dir: &Path) -> String {
    let mut releases = Vec::new();
    for name in REQUIRED_1800_FILES {
        let mut buf = [0u8; 512];
        let Ok(mut file) = std::fs::File::open(dir.join(name)) else {
            return "UNKNOWN".to_string();
        };
        let n = file.read(&mut buf).unwrap_or(0);
        let head = &buf[..n];
        let found = if head.windows(5).any(|w| w == b"DE431") {
            Some("DE431")
        } else if head.windows(5).any(|w| w == b"DE441") {
            Some("DE441")
        } else {
            None
        };
        let Some(rel) = found else {
            return "UNKNOWN".to_string();
        };
        releases.push(rel);
    }
    if releases.iter().all(|&r| r == releases[0]) {
        releases[0].to_string()
    } else {
        "MIXED".to_string()
    }
}

fn backend_name(result_flags: i32) -> &'static str {
    if (result_flags & ffi::SEFLG_MOSEPH) != 0 {
        "MOSEPH"
    } else if (result_flags & ffi::SEFLG_JPLEPH) != 0 {
        "JPLEPH"
    } else if (result_flags & ffi::SEFLG_SWIEPH) != 0 {
        "SWIEPH"
    } else {
        "UNKNOWN"
    }
}

#[cfg(not(feature = "backend-open"))]
fn project_ephe_dir() -> PathBuf {
    let cwd = PathBuf::from("ephe");
    if has_required_se1_files(&cwd) {
        return cwd.canonicalize().unwrap_or(cwd);
    }
    let manifest_ephe = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ephe");
    if has_required_se1_files(&manifest_ephe) {
        return manifest_ephe.canonicalize().unwrap_or(manifest_ephe);
    }
    cwd
}

/// 配置一次排盘使用的星历并返回元数据与 RAII 恢复守卫。
pub fn configure_ephemeris(
    jd_utc: f64,
    true_nodes: bool,
    explicit_path: Option<&str>,
    strict: bool,
    compatibility: &str,
) -> Result<(EphemerisMetadata, EphemerisGuard)> {
    let compatibility_name = compatibility.trim().to_ascii_uppercase();
    if compatibility_name != "MODERN" && compatibility_name != "JHORA_8" {
        return Err(CoreError::EphemerisConfig(format!(
            "不支持的星历兼容模式: {compatibility:?}"
        )));
    }

    #[cfg(feature = "backend-open")]
    let (selected_path, path_source, data_release, required_files, bsp_guard) = {
        let (path, source) = ephemeris::open::chart_bsp_path(explicit_path).ok_or_else(|| {
            CoreError::EphemerisConfig("缺少 BSP，请安装 DE431 或设置 JHORA_BSP_PATH".into())
        })?;
        let path = if path.is_dir() {
            ephemeris::open::find_bsp_in_dir(&path).ok_or_else(|| {
                CoreError::EphemerisConfig(format!("星历目录 {} 缺少 BSP 文件", path.display()))
            })?
        } else {
            path
        };
        let path = path.canonicalize().map_err(|e| {
            CoreError::EphemerisConfig(format!("无法定位 BSP 星历 {}: {e}", path.display()))
        })?;
        let (release, guard) = ephemeris::open::use_bsp_for_chart_with_mode(
            &path,
            compatibility_name == "JHORA_8",
        )
        .map_err(|e| CoreError::EphemerisConfig(e.to_string()))?;
        let name = path.file_name().ok_or_else(|| {
            CoreError::EphemerisConfig(format!("无效的 BSP 文件路径 {}", path.display()))
        })?;
        let files = vec![name.to_string_lossy().into_owned()];
        (path, source.to_string(), release, files, guard)
    };
    #[cfg(not(feature = "backend-open"))]
    let (selected_path, path_source, data_release, required_files) = {
        let (path, source, release) = select_and_validate_path(explicit_path, strict)?;
        ephemeris::set_ephe_path(&path.to_string_lossy())
            .map_err(|e| CoreError::EphemerisConfig(e.to_string()))?;
        let files = REQUIRED_1800_FILES
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        (path, source, release, files)
    };
    if strict && data_release != "DE431" {
        return Err(CoreError::EphemerisConfig(format!(
            "严格模式需要 DE431，{} 实际版本为 {data_release}",
            selected_path.display()
        )));
    }

    let delta_t_seconds = if compatibility_name == "JHORA_8" {
        jhora8_delta_t_override(jd_utc)
    } else {
        None
    };
    let guard = EphemerisGuard {
        _delta_t: ephemeris::DeltaTGuard::new(
            delta_t_seconds.map_or(ffi::SE_DELTAT_AUTOMATIC, |s| s / 86400.0),
        ),
        #[cfg(feature = "backend-open")]
        _bsp: bsp_guard,
        restore_ephe_path: None,
    };

    let flags = drik::planet_flags();
    let (_, moon_flags) = ephemeris::calc_ut(jd_utc, ffi::SE_MOON, flags)
        .map_err(|e| CoreError::EphemerisConfig(format!("无法核验星历实际后端: {e}")))?;
    let node_id = if true_nodes {
        ffi::SE_TRUE_NODE
    } else {
        ffi::SE_MEAN_NODE
    };
    let (_, node_flags) = ephemeris::calc_ut(jd_utc, node_id, flags)
        .map_err(|e| CoreError::EphemerisConfig(format!("无法核验星历实际后端: {e}")))?;

    let moon_backend = backend_name(moon_flags).to_string();
    let node_backend = backend_name(node_flags).to_string();
    let fallback_used = moon_backend == "MOSEPH" || (true_nodes && node_backend == "MOSEPH");
    if fallback_used && strict {
        return Err(CoreError::EphemerisConfig(
            "Swiss Ephemeris 已回退到 Moshier；Moon/True Node 无法满足正式精度".to_string(),
        ));
    }

    let metadata = EphemerisMetadata {
        path: selected_path.to_string_lossy().into_owned(),
        path_source,
        data_release,
        swiss_version: ephemeris::version(),
        moon_backend,
        node_backend,
        fallback_used,
        compatibility: compatibility_name,
        delta_t_seconds,
        required_files,
    };
    Ok((metadata, guard))
}

#[cfg(not(feature = "backend-open"))]
fn select_and_validate_path(
    explicit_path: Option<&str>,
    strict: bool,
) -> Result<(PathBuf, String, String)> {
    let env_ephe = std::env::var("JHORA_EPHE_PATH")
        .ok()
        .filter(|s| !s.is_empty());

    let (managed_candidate, source) = if let Some(exp) = explicit_path {
        (Some(PathBuf::from(exp)), "explicit")
    } else if let Some(env_p) = env_ephe {
        (Some(PathBuf::from(env_p)), "environment")
    } else {
        (None, "")
    };

    if let Some(raw_path) = managed_candidate {
        let resolved = raw_path.canonicalize().unwrap_or(raw_path);
        let missing = missing_required_se1_files(&resolved);
        if !missing.is_empty() {
            return Err(CoreError::EphemerisConfig(format!(
                "星历目录 {} 缺少或包含空文件: {}",
                resolved.display(),
                missing.join(", ")
            )));
        }
        let rel = detect_se1_release(&resolved);
        return Ok((resolved, source.to_string(), rel));
    }

    // 未显式指定路径：优先检查项目本地目录
    let proj_ephe = project_ephe_dir();
    if has_required_se1_files(&proj_ephe) {
        let rel = detect_se1_release(&proj_ephe);
        return Ok((proj_ephe, "project".to_string(), rel));
    }

    if strict {
        return Err(CoreError::EphemerisConfig(
            "正式模式未找到高精度星历数据；请设置 JHORA_EPHE_PATH 或 JHORA_BSP_PATH".to_string(),
        ));
    }
    Ok((proj_ephe, "dependency_fallback".to_string(), "UNKNOWN".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jhora8_delta_t_matches_202_table_and_transition() {
        let cases = [
            (1800, 13.70 - 0.000091 * 0.2 * 155.0_f64.powi(2)),
            (1898, -4.66 - 0.000091 * 0.2 * 57.0_f64.powi(2)),
            (1900, -2.72 - 0.000091 * 0.2 * 55.0_f64.powi(2)),
            (2000, 63.83),
            (2016, 68.01),
            (2019, 69.50),
        ];
        for (year, expected) in cases {
            let jd = J2000 + ((year - 2000) as f64) * 365.2425;
            let val = jhora8_delta_t_override(jd).unwrap();
            assert!((val - expected).abs() < 1e-8, "year={year}: {val} vs {expected}");
            if year == 1800 {
                assert!(jhora8_delta_t_override(jd - 1.0).is_none());
            }
        }
        let v2022 = jhora8_delta_t_seconds(2459618.0875);
        assert!((74.2..=74.4).contains(&v2022));
    }
}
