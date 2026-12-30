//! 纯 Rust 恒星星表解析（`sefstars.txt`）与 ICRS 自行/视差/光行差空间运动传播。
//!
//! 严格按 IAU 标准从 J2000 ICRS 历元传播至目标 TT 历元，支持按 `ephe_paths` 顺序读取
//! 项目自定义星表（如 `jhora_replication/data/sefstars.txt` 中的 `JHora8Asellus`），
//! 并内置印度占星常用基准恒星（Spica / Delta Cancri / Zeta Piscium / Lambda Scorpii 等）。

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;

use crate::constants::*;
use crate::open::precession::{
    cartesian_to_spherical, icrs_to_j2000_ecliptic, icrs_to_mean_ecliptic, icrs_to_mean_equator,
    icrs_to_true_ecliptic, icrs_to_true_equator, mat3_vec, ARCSEC_TO_RAD, DEG_TO_RAD, RAD_TO_DEG,
};
use crate::open::spk::{SpkKernel, AU_KM, C_AU_PER_DAY, J2000_JD, NAIF_SUN, SECONDS_PER_DAY};
use crate::{EphemerisError, Result};

const JULIAN_YEAR_DAYS: f64 = 365.25;
const TWO_GM_SUN_OVER_C2_AU: f64 = 1.974_125_743_36e-8;

#[derive(Debug, Clone)]
pub struct StarRecord {
    pub name: String,
    pub nom_name: String,
    pub ra_rad: f64,
    pub dec_rad: f64,
    /// `μ_α cos(δ)`（mas / 儒略年）
    pub pm_ra_mas: f64,
    /// `μ_δ`（mas / 儒略年）
    pub pm_dec_mas: f64,
    /// 视向速度（km/s）
    pub rad_vel_kms: f64,
    /// 周年视差（mas）
    pub parallax_mas: f64,
    pub magnitude: f64,
}

fn hms_to_rad(h: f64, m: f64, s: f64) -> f64 {
    ((h + m / 60.0 + s / 3600.0) * 15.0) * DEG_TO_RAD
}

fn dms_to_rad(sign: f64, d: f64, m: f64, s: f64) -> f64 {
    sign * (d.abs() + m / 60.0 + s / 3600.0) * DEG_TO_RAD
}

/// 内置 Hipparcos-2（van Leeuwen 2007 / SIMBAD）公有恒星目录（ICRS J2000.0），覆盖印度占星岁差常用基准恒星。
fn builtin_stars() -> Vec<StarRecord> {
    vec![
        // Spica (α Vir, HIP 65474, van Leeuwen 2007 / SIMBAD ICRS J2000) — True Citra 基准星
        StarRecord {
            name: "Spica".to_string(),
            nom_name: "alVir".to_string(),
            ra_rad: hms_to_rad(13.0, 25.0, 11.57937),
            dec_rad: dms_to_rad(-1.0, 11.0, 9.0, 40.7501),
            pm_ra_mas: -42.35,
            pm_dec_mas: -30.67,
            rad_vel_kms: 1.0,
            parallax_mas: 13.06,
            magnitude: 0.97,
        },
        // Asellus Australis (δ Cnc, HIP 42911, Hipparcos ICRS J2000) — True Pushya 基准星
        StarRecord {
            name: "Asellus Australis".to_string(),
            nom_name: "deCnc".to_string(),
            ra_rad: hms_to_rad(8.0, 44.0, 41.0996),
            dec_rad: dms_to_rad(1.0, 18.0, 9.0, 15.511),
            pm_ra_mas: -17.10,
            pm_dec_mas: -228.46,
            rad_vel_kms: 17.14,
            parallax_mas: 23.97,
            magnitude: 3.94,
        },
        // JHora 8 专用别名（与 jhora_replication/data/sefstars.txt 完全一致，供离线移动端免外部星表使用）
        StarRecord {
            name: "JHora8Asellus".to_string(),
            nom_name: "deCnc".to_string(),
            ra_rad: hms_to_rad(8.0, 44.0, 41.0996),
            dec_rad: dms_to_rad(1.0, 18.0, 9.0, 15.511),
            pm_ra_mas: -17.10,
            pm_dec_mas: -228.46,
            rad_vel_kms: 17.14,
            parallax_mas: 23.97,
            magnitude: 3.94,
        },
        // Revati (ζ Psc, HIP 5737) — True Revati 基准星
        StarRecord {
            name: "Revati".to_string(),
            nom_name: "zePsc".to_string(),
            ra_rad: hms_to_rad(1.0, 13.0, 43.8040),
            dec_rad: dms_to_rad(1.0, 7.0, 34.0, 31.268),
            pm_ra_mas: 143.09,
            pm_dec_mas: -55.70,
            rad_vel_kms: 12.1,
            parallax_mas: 22.06,
            magnitude: 5.24,
        },
        // Shaula (λ Sco, HIP 85927) — True Mula 基准星
        StarRecord {
            name: "Shaula".to_string(),
            nom_name: "laSco".to_string(),
            ra_rad: hms_to_rad(17.0, 33.0, 36.5204),
            dec_rad: dms_to_rad(-1.0, 37.0, 6.0, 13.765),
            pm_ra_mas: -8.53,
            pm_dec_mas: -30.80,
            rad_vel_kms: -3.0,
            parallax_mas: 5.71,
            magnitude: 1.62,
        },
        // Aldebaran (α Tau, HIP 21421)
        StarRecord {
            name: "Aldebaran".to_string(),
            nom_name: "alTau".to_string(),
            ra_rad: hms_to_rad(4.0, 35.0, 55.2390),
            dec_rad: dms_to_rad(1.0, 16.0, 30.0, 33.489),
            pm_ra_mas: 62.78,
            pm_dec_mas: -189.36,
            rad_vel_kms: 54.26,
            parallax_mas: 48.94,
            magnitude: 0.87,
        },
        // Regulus (α Leo, HIP 49669)
        StarRecord {
            name: "Regulus".to_string(),
            nom_name: "alLeo".to_string(),
            ra_rad: hms_to_rad(10.0, 8.0, 22.3110),
            dec_rad: dms_to_rad(1.0, 11.0, 58.0, 1.952),
            pm_ra_mas: -248.73,
            pm_dec_mas: 5.59,
            rad_vel_kms: 5.9,
            parallax_mas: 41.13,
            magnitude: 1.36,
        },
    ]
}

fn parse_sefstars_line(line: &str) -> Option<StarRecord> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let cols: Vec<&str> = trimmed.split(',').map(|s| s.trim()).collect();
    if cols.len() < 14 {
        return None;
    }
    let name = cols[0].to_string();
    let nom_name = cols[1].to_string();
    let ra_h: f64 = cols[3].parse().ok()?;
    let ra_m: f64 = cols[4].parse().ok()?;
    let ra_s: f64 = cols[5].parse().ok()?;
    let dec_sign = if cols[6].starts_with('-') { -1.0 } else { 1.0 };
    let dec_d: f64 = cols[6].parse().ok()?;
    let dec_m: f64 = cols[7].parse().ok()?;
    let dec_s: f64 = cols[8].parse().ok()?;
    let pm_ra_mas: f64 = cols[9].parse().ok()?;
    let pm_dec_mas: f64 = cols[10].parse().ok()?;
    let rad_vel_kms: f64 = cols[11].parse().ok()?;
    let parallax_mas: f64 = cols[12].parse().ok()?;
    let magnitude: f64 = cols[13].parse().unwrap_or(0.0);

    Some(StarRecord {
        name,
        nom_name,
        ra_rad: hms_to_rad(ra_h, ra_m, ra_s),
        dec_rad: dms_to_rad(dec_sign, dec_d, dec_m, dec_s),
        pm_ra_mas,
        pm_dec_mas,
        rad_vel_kms,
        parallax_mas,
        magnitude,
    })
}

fn matches_star(rec: &StarRecord, query: &str) -> bool {
    let q = query.trim();
    if let Some(nom) = q.strip_prefix(',') {
        return rec.nom_name.eq_ignore_ascii_case(nom.trim());
    }
    // 也兼容传入 "Name,nom" 的形式
    if let Some((first, _)) = q.split_once(',') {
        if rec.name.eq_ignore_ascii_case(first.trim()) {
            return true;
        }
    }
    rec.name.eq_ignore_ascii_case(q) || rec.nom_name.eq_ignore_ascii_case(q)
}

/// 优先从内置目录查找基准恒星（用于内置恒星型岁差模式，避免被自定义别名文件覆盖）。
pub fn lookup_builtin_star(query: &str) -> Option<StarRecord> {
    builtin_stars()
        .into_iter()
        .find(|rec| matches_star(rec, query))
}

/// 按目录优先顺序查找 `sefstars.txt` 中的恒星记录，未找到时回退内置星表。
pub fn lookup_star(query: &str, ephe_paths: &[PathBuf]) -> Result<StarRecord> {
    for dir in ephe_paths {
        let candidate = dir.join("sefstars.txt");
        if candidate.is_file() {
            if let Ok(file) = File::open(&candidate) {
                let reader = BufReader::new(file);
                for line in reader.lines().map_while(|l| l.ok()) {
                    if let Some(rec) = parse_sefstars_line(&line) {
                        if matches_star(&rec, query) {
                            return Ok(rec);
                        }
                    }
                }
            }
        }
    }

    for rec in builtin_stars() {
        if matches_star(&rec, query) {
            return Ok(rec);
        }
    }

    Err(EphemerisError::SweError {
        code: -1,
        message: format!("未在星表中找到恒星: {query}"),
    })
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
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

/// 在指定 TT 历元计算恒星 ICRS 单位方向向量（含自行、视向速度透视加速，以及可选的周年视差/引力偏折/光行差）。
fn star_icrs_unit_direction(
    star: &StarRecord,
    jd_tt: f64,
    iflag: i32,
    spk: Option<&mut SpkKernel>,
) -> Result<[f64; 3]> {
    let dt_yr = (jd_tt - J2000_JD) / JULIAN_YEAR_DAYS;
    let (sa, ca) = star.ra_rad.sin_cos();
    let (sd, cd) = star.dec_rad.sin_cos();

    // J2000 单位位置矢量与切平面基矢量
    let p0 = [cd * ca, cd * sa, sd];
    let e_ra = [-sa, ca, 0.0];
    let e_dec = [-sd * ca, -sd * sa, cd];

    let mas_to_rad = 1e-3 * ARCSEC_TO_RAD;
    let pm_ra = star.pm_ra_mas * mas_to_rad;
    let pm_dec = star.pm_dec_mas * mas_to_rad;
    let px_rad = star.parallax_mas * mas_to_rad;

    // 视向速度透视项：rv(AU/yr) * px(rad)
    let rv_au_per_yr = star.rad_vel_kms * (JULIAN_YEAR_DAYS * SECONDS_PER_DAY) / AU_KM;
    let radial_rate = rv_au_per_yr * px_rad;

    let mut p = [
        p0[0] + (pm_ra * e_ra[0] + pm_dec * e_dec[0] + radial_rate * p0[0]) * dt_yr,
        p0[1] + (pm_ra * e_ra[1] + pm_dec * e_dec[1] + radial_rate * p0[1]) * dt_yr,
        p0[2] + (pm_ra * e_ra[2] + pm_dec * e_dec[2] + radial_rate * p0[2]) * dt_yr,
    ];

    let is_truepos = (iflag & SEFLG_TRUEPOS) != 0;
    let is_bary = (iflag & SEFLG_BARYCTR) != 0;
    let is_helio = (iflag & SEFLG_HELCTR) != 0;

    // 周年视差、太阳引力偏折、周年光行差
    if let Some(kernel) = spk {
        let jd_tdb = jd_tt;
        if !is_bary && !is_helio {
            let earth = kernel.earth_barycentric(jd_tdb)?;
            // 周年视差（星体到地球几何位移，px_rad = 1/d_AU）
            if px_rad > 0.0 {
                p[0] -= px_rad * earth.pos[0];
                p[1] -= px_rad * earth.pos[1];
                p[2] -= px_rad * earth.pos[2];
            }
            p = normalize(p);

            if !is_truepos {
                // 太阳引力偏折
                if (iflag & SEFLG_NOGDEFL) == 0 {
                    let sun = kernel.body_barycentric(NAIF_SUN, jd_tdb)?;
                    let e_vec = [
                        earth.pos[0] - sun.pos[0],
                        earth.pos[1] - sun.pos[1],
                        earth.pos[2] - sun.pos[2],
                    ];
                    let e_dist = norm(e_vec);
                    if e_dist > 1e-6 {
                        let e_hat = [e_vec[0] / e_dist, e_vec[1] / e_dist, e_vec[2] / e_dist];
                        let p_dot_e = dot(p, e_hat);
                        let denom = 1.0 + p_dot_e;
                        if denom > 1e-5 {
                            let fac = TWO_GM_SUN_OVER_C2_AU / (e_dist * denom);
                            p = normalize([
                                p[0] + fac * (e_hat[0] - p_dot_e * p[0]),
                                p[1] + fac * (e_hat[1] - p_dot_e * p[1]),
                                p[2] + fac * (e_hat[2] - p_dot_e * p[2]),
                            ]);
                        }
                    }
                }
                // 相对论周年光行差
                if (iflag & SEFLG_NOABERR) == 0 {
                    let beta = [
                        earth.vel[0] / C_AU_PER_DAY,
                        earth.vel[1] / C_AU_PER_DAY,
                        earth.vel[2] / C_AU_PER_DAY,
                    ];
                    let b2 = dot(beta, beta);
                    let gamma_inv = (1.0 - b2).sqrt();
                    let p_dot_b = dot(p, beta);
                    let denom = 1.0 + p_dot_b;
                    let k = p_dot_b / (1.0 + gamma_inv);
                    p = normalize([
                        (gamma_inv * p[0] + (1.0 + k) * beta[0]) / denom,
                        (gamma_inv * p[1] + (1.0 + k) * beta[1]) / denom,
                        (gamma_inv * p[2] + (1.0 + k) * beta[2]) / denom,
                    ]);
                }
            }
            return Ok(p);
        }
    }

    Ok(normalize(p))
}

/// 将恒星位置变换至目标坐标系（赤道/黄道、J2000/平历元/真历元），返回 `[lon/ra, lat/dec, 1.0, ...]`。
pub fn compute_star(
    star: &StarRecord,
    jd_tt: f64,
    iflag: i32,
    mut spk: Option<&mut SpkKernel>,
) -> Result<[f64; 6]> {
    let eval_pos = |t_tt: f64, k: Option<&mut SpkKernel>| -> Result<[f64; 3]> {
        let u_icrs = star_icrs_unit_direction(star, t_tt, iflag, k)?;
        let mat = if (iflag & SEFLG_ICRS) != 0 {
            if (iflag & SEFLG_EQUATORIAL) != 0 {
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            } else {
                icrs_to_j2000_ecliptic()
            }
        } else if (iflag & SEFLG_J2000) != 0 {
            if (iflag & SEFLG_EQUATORIAL) != 0 {
                icrs_to_mean_equator(J2000_JD)
            } else {
                icrs_to_j2000_ecliptic()
            }
        } else if (iflag & SEFLG_NONUT) != 0 {
            if (iflag & SEFLG_EQUATORIAL) != 0 {
                icrs_to_mean_equator(t_tt)
            } else {
                icrs_to_mean_ecliptic(t_tt)
            }
        } else if (iflag & SEFLG_EQUATORIAL) != 0 {
            icrs_to_true_equator(t_tt)
        } else {
            icrs_to_true_ecliptic(t_tt)
        };
        Ok(mat3_vec(mat, u_icrs))
    };

    let pos = eval_pos(jd_tt, spk.as_deref_mut())?;
    let vel = if (iflag & SEFLG_SPEED) != 0 {
        let h = 0.01_f64; // 0.01 天中心差分
        let p_plus = eval_pos(jd_tt + h, spk.as_deref_mut())?;
        let p_minus = eval_pos(jd_tt - h, spk.as_deref_mut())?;
        [
            (p_plus[0] - p_minus[0]) / (2.0 * h),
            (p_plus[1] - p_minus[1]) / (2.0 * h),
            (p_plus[2] - p_minus[2]) / (2.0 * h),
        ]
    } else {
        [0.0; 3]
    };

    if (iflag & SEFLG_XYZ) != 0 {
        return Ok([pos[0], pos[1], pos[2], vel[0], vel[1], vel[2]]);
    }

    let mut sph = cartesian_to_spherical(pos, vel);
    if (iflag & SEFLG_SPEED) == 0 {
        sph[3] = 0.0;
        sph[4] = 0.0;
        sph[5] = 0.0;
    }
    if (iflag & SEFLG_RADIANS) != 0 {
        sph[0] *= DEG_TO_RAD;
        sph[1] *= DEG_TO_RAD;
        sph[3] *= DEG_TO_RAD;
        sph[4] *= DEG_TO_RAD;
    }
    // 兼容：无距离时设为 1.0
    sph[2] = 1.0;
    let _ = RAD_TO_DEG;
    Ok(sph)
}
