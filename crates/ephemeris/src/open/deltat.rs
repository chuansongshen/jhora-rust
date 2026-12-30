//! 纯 Rust ΔT（TT - UT1）实现（基于 USNO / IERS 公开历史年表与 Stephenson-Morrison-Hohenkerk 外推）。
//!
//! 支持用户通过 `set_delta_t_userdef` 覆盖进程级 ΔT，传入 `SE_DELTAT_AUTOMATIC` 恢复自动计算。

use crate::constants::SE_DELTAT_AUTOMATIC;

const J2000_JD: f64 = 2_451_545.0;
const TABLE_START_YEAR: i32 = 1800;

/// 1800–2026 年初（Jan 1.0 UT）公开历史 ΔT（秒，来源：Morrison & Stephenson 2004 / USNO / IERS Bulletin A）。
/// 注：1955 年前数值以潮汐加速度 ndot = -26″/cy² 为基准，对 DE431（ndot = -25.80″/cy²）应用标准二次项修正。
const DELTA_T_ANNUAL_SEC: &[f64] = &[
    // 1800..1809
    13.70, 13.40, 13.10, 12.90, 12.70, 12.60, 12.50, 12.50, 12.50, 12.50,
    // 1810..1819
    12.50, 12.50, 12.50, 12.50, 12.50, 12.50, 12.50, 12.40, 12.30, 12.20,
    // 1820..1829
    12.00, 11.70, 11.40, 11.10, 10.60, 10.20, 9.60, 9.10, 8.60, 8.00,
    // 1830..1839
    7.50, 7.00, 6.60, 6.30, 6.00, 5.80, 5.70, 5.60, 5.60, 5.60,
    // 1840..1849
    5.70, 5.80, 5.90, 6.10, 6.20, 6.30, 6.50, 6.60, 6.80, 6.90,
    // 1850..1859
    7.10, 7.20, 7.30, 7.40, 7.50, 7.60, 7.70, 7.70, 7.80, 7.80,
    // 1860..1869
    7.88, 7.82, 7.54, 6.97, 6.40, 6.02, 5.41, 4.10, 2.92, 1.82,
    // 1870..1879
    1.61, 0.10, -1.02, -1.28, -2.69, -3.24, -3.64, -4.54, -4.71, -5.11,
    // 1880..1889
    -5.40, -5.42, -5.20, -5.46, -5.46, -5.79, -5.63, -5.64, -5.80, -5.66,
    // 1890..1899
    -5.87, -6.01, -6.19, -6.64, -6.44, -6.47, -6.09, -5.76, -4.66, -3.74,
    // 1900..1909
    -2.72, -1.54, -0.02, 1.24, 2.64, 3.86, 5.37, 6.14, 7.75, 9.13,
    // 1910..1919
    10.46, 11.53, 13.36, 14.65, 16.01, 17.20, 18.24, 19.06, 20.25, 20.95,
    // 1920..1929
    21.16, 22.25, 22.41, 23.03, 23.49, 23.62, 23.86, 24.49, 24.34, 24.08,
    // 1930..1939
    24.02, 24.00, 23.87, 23.95, 23.86, 23.93, 23.73, 23.92, 23.96, 24.02,
    // 1940..1949
    24.33, 24.83, 25.30, 25.70, 26.24, 26.77, 27.28, 27.78, 28.25, 28.71,
    // 1950..1959
    29.15, 29.57, 29.97, 30.36, 30.72, 31.07, 31.35, 31.68, 32.18, 32.68,
    // 1960..1969
    33.15, 33.59, 34.00, 34.47, 35.03, 35.73, 36.54, 37.43, 38.29, 39.20,
    // 1970..1979
    40.18, 41.17, 42.23, 43.37, 44.49, 45.48, 46.46, 47.52, 48.53, 49.59,
    // 1980..1989
    50.54, 51.38, 52.17, 52.96, 53.79, 54.34, 54.87, 55.32, 55.82, 56.30,
    // 1990..1999
    56.86, 57.57, 58.31, 59.12, 59.98, 60.78, 61.63, 62.30, 62.97, 63.47,
    // 2000..2009
    63.83, 64.09, 64.30, 64.47, 64.57, 64.69, 64.85, 65.15, 65.46, 65.78,
    // 2010..2019 (IERS Bulletin A / USNO 实测值)
    66.07, 66.32, 66.60, 66.91, 67.28, 67.64, 68.10, 68.59, 68.97, 69.22,
    // 2020..2026 (IERS Bulletin A 实测/近期值)
    69.36, 69.36, 69.29, 69.21, 69.17, 69.12, 69.12,
];

const TABLE_END_YEAR: i32 = TABLE_START_YEAR + (DELTA_T_ANNUAL_SEC.len() as i32) - 1;

/// 判断用户传入的 `dt_days` 是否为恢复自动模式的哨兵值。
pub fn is_automatic_sentinel(dt_days: f64) -> bool {
    !dt_days.is_finite() || (dt_days - SE_DELTAT_AUTOMATIC).abs() <= 1e-14
}

/// 计算指定儒略日（UT）对应的自动 ΔT（单位：秒，按 DE431 潮汐加速度 -25.80″/cy² 校准）。
pub fn auto_deltat_seconds(tjd_ut: f64) -> f64 {
    let year = 2000.0 + (tjd_ut - J2000_JD) / 365.2425;
    let y0 = TABLE_START_YEAR as f64;
    let y1 = TABLE_END_YEAR as f64;

    if year >= y0 && year <= y1 {
        let idx_f = year.floor();
        let i = (idx_f as i32 - TABLE_START_YEAR) as usize;
        let t = year - idx_f;
        let vals = DELTA_T_ANNUAL_SEC;
        let mut res = vals[i];
        if t > 0.0 && i + 1 < vals.len() {
            res += t * (vals[i + 1] - vals[i]);
            if i >= 1 && i + 2 < vals.len() {
                let d0 = if i >= 2 { vals[i - 1] - vals[i - 2] } else { 0.0 };
                let d1 = vals[i] - vals[i - 1];
                let d2 = vals[i + 1] - vals[i];
                let d3 = vals[i + 2] - vals[i + 1];
                let d4 = if i + 3 < vals.len() {
                    vals[i + 3] - vals[i + 2]
                } else {
                    0.0
                };
                let s0 = d1 - d0;
                let s1 = d2 - d1;
                let s2 = d3 - d2;
                let s3 = d4 - d3;
                let cubic = s2 - s1;
                let prod = t * (t - 1.0);
                res += prod * (s1 + s2) / 4.0;
                res += prod * (t - 0.5) * cubic / 6.0;
                if i >= 2 && i + 3 < vals.len() {
                    let fourth = s0 - s1 - s2 + s3;
                    res += prod * (t + 1.0) * (t - 2.0) * fourth / 48.0;
                }
            }
        }
        // DE431 潮汐加速度修正（-25.80 vs -26.00）
        if year < 1955.0 {
            let dy = year - 1955.0;
            res -= 0.000091 * 0.20 * dy * dy;
        }
        return res;
    }

    // 1800 年以前或 2026 年以后：Stephenson, Morrison & Hohenkerk (2016) 平滑抛物线
    let u = (year - 1820.0) / 100.0;
    let mut val = -20.0 + 32.0 * u * u;
    if year > y1 {
        let u_end = (y1 - 1820.0) / 100.0;
        let end_parabola = -20.0 + 32.0 * u_end * u_end;
        let last_val = *DELTA_T_ANNUAL_SEC.last().unwrap();
        if year < y1 + 100.0 {
            val += (last_val - end_parabola) * (1.0 - (year - y1) / 100.0);
        }
    } else {
        // year < 1800: DE431 潮汐加速度修正
        let dy = year - 1955.0;
        val -= 0.000091 * 0.20 * dy * dy;
    }
    val
}

/// 返回 ΔT（单位：天），优先应用用户覆盖值。
pub fn deltat_days(tjd_ut: f64, user_override: Option<f64>) -> f64 {
    if let Some(dt) = user_override {
        return dt;
    }
    auto_deltat_seconds(tjd_ut) / 86_400.0
}
