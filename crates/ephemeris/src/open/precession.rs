//! 纯 Rust 长期岁差（Vondrák, Capitaine & Wallace 2011/2012，含 ICRS 框架偏置）、
//! IAU 2000B 章动（77 项）、黄赤交角、恒星时（GMST06 / GAST06）与球面坐标旋转。
//!
//! 参考文献与数据来源（全部公开学术文献与 BSD-3-Clause ERFA / IAU SOFA）：
//! - Vondrák, J., Capitaine, N. & Wallace, P. (2011), A&A 534, A22; Corrigendum (2012), A&A 541, C1
//! - Capitaine, N., Wallace, P.T. & Chapront, J. (2005), A&A 432, 355
//! - Copyright (C) 2013-2023, NumFOCUS Foundation (ERFA, BSD-3-Clause), derived with permission from IAU SOFA.

use std::f64::consts::{PI, TAU};

use crate::open::nutation::{eect00_rad, fad03, faf03, fal03, falp03, faom03};

pub const ARCSEC_TO_RAD: f64 = PI / (180.0 * 3600.0);
pub const RAD_TO_DEG: f64 = 180.0 / PI;
pub const DEG_TO_RAD: f64 = PI / 180.0;

pub type Mat3 = [[f64; 3]; 3];

pub fn mat3_mul(a: Mat3, b: Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}

pub fn mat3_vec(m: Mat3, v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

pub fn mat3_transpose(m: Mat3) -> Mat3 {
    [
        [m[0][0], m[1][0], m[2][0]],
        [m[0][1], m[1][1], m[2][1]],
        [m[0][2], m[1][2], m[2][2]],
    ]
}

/// 绕 X 轴右手旋转（坐标轴旋转矩阵，与 IAU SOFA `eraRx` 一致）。
pub fn rot_x(angle: f64) -> Mat3 {
    let (s, c) = angle.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c]]
}

/// 绕 Z 轴右手旋转（坐标轴旋转矩阵，与 IAU SOFA `eraRz` 一致）。
pub fn rot_z(angle: f64) -> Mat3 {
    let (s, c) = angle.sin_cos();
    [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize3(a: [f64; 3]) -> [f64; 3] {
    let n = dot3(a, a).sqrt();
    if n > 0.0 {
        [a[0] / n, a[1] / n, a[2] / n]
    } else {
        a
    }
}

/// Vondrák et al. (2011, 2012) 长期黄道极单位矢量（相对于 J2000.0 平赤道与春分点，即 `eraLtpecl`）。
fn vondrak_ecliptic_pole(jd_tt: f64) -> [f64; 3] {
    const EPS0: f64 = 84_381.406 * ARCSEC_TO_RAD;
    const PQPOL: [[f64; 4]; 2] = [
        [5851.607_687, -0.118_900_0, -0.000_289_13, 0.000_000_101],
        [-1600.886_300, 1.168_981_8, -0.000_000_20, -0.000_000_437],
    ];
    const PQPER: &[[f64; 5]] = &[
        [708.15, -5486.751_211, -684.661_560, 667.666_730, -5523.863_691],
        [2309.00, -17.127_623, 2446.283_880, -2354.886_252, -549.747_450],
        [1620.00, -617.517_403, 399.671_049, -428.152_441, -310.998_056],
        [492.20, 413.442_940, -356.652_376, 376.202_861, 421.535_876],
        [1183.00, 78.614_193, -186.387_003, 184.778_874, -36.776_172],
        [622.00, -180.732_815, -316.800_070, 335.321_713, -145.278_396],
        [882.00, -87.676_083, 198.296_701, -185.138_669, -34.744_450],
        [547.00, 46.140_315, 101.135_679, -120.972_830, 22.885_731],
    ];

    let t = (jd_tt - 2_451_545.0) / 36_525.0;
    let mut p = 0.0_f64;
    let mut q = 0.0_f64;
    let w2pi = TAU * t;
    for row in PQPER {
        let (s, c) = (w2pi / row[0]).sin_cos();
        p += c * row[1] + s * row[3];
        q += c * row[2] + s * row[4];
    }
    let mut wt = 1.0_f64;
    for i in 0..4 {
        p += PQPOL[0][i] * wt;
        q += PQPOL[1][i] * wt;
        wt *= t;
    }
    p *= ARCSEC_TO_RAD;
    q *= ARCSEC_TO_RAD;

    let w = (1.0 - p * p - q * q).max(0.0).sqrt();
    let (se, ce) = EPS0.sin_cos();
    [p, -q * ce - w * se, -q * se + w * ce]
}

/// Vondrák et al. (2011, 2012) 长期赤道极单位矢量（相对于 J2000.0 平赤道与春分点，即 `eraLtpequ`）。
fn vondrak_equator_pole(jd_tt: f64) -> [f64; 3] {
    const XYPOL: [[f64; 4]; 2] = [
        [5453.282_155, 0.425_284_1, -0.000_371_73, -0.000_000_152],
        [-73_750.930_350, -0.767_545_2, -0.000_187_25, 0.000_000_231],
    ];
    const XYPER: &[[f64; 5]] = &[
        [256.75, -819.940_624, 75_004.344_875, 81_491.287_984, 1558.515_853],
        [708.15, -8444.676_815, 624.033_993, 787.163_481, 7774.939_698],
        [274.20, 2600.009_459, 1251.136_893, 1251.296_102, -2219.534_038],
        [241.45, 2755.175_630, -1102.212_834, -1257.950_837, -2523.969_396],
        [2309.00, -167.659_835, -2660.664_980, -2966.799_730, 247.850_422],
        [492.20, 871.855_056, 699.291_817, 639.744_522, -846.485_643],
        [396.10, 44.769_698, 153.167_220, 131.600_209, -1393.124_055],
        [288.90, -512.313_065, -950.865_637, -445.040_117, 368.526_116],
        [231.10, -819.415_595, 499.754_645, 584.522_874, 749.045_012],
        [1610.00, -538.071_099, -145.188_210, -89.756_563, 444.704_518],
        [620.00, -189.793_622, 558.116_553, 524.429_630, 235.934_465],
        [157.87, -402.922_932, -23.923_029, -13.549_067, 374.049_623],
        [220.30, 179.516_345, -165.405_086, -210.157_124, -171.330_180],
        [1200.00, -9.814_756, 9.344_131, -44.919_798, -22.899_655],
    ];

    let t = (jd_tt - 2_451_545.0) / 36_525.0;
    let mut x = 0.0_f64;
    let mut y = 0.0_f64;
    let w2pi = TAU * t;
    for row in XYPER {
        let (s, c) = (w2pi / row[0]).sin_cos();
        x += c * row[1] + s * row[3];
        y += c * row[2] + s * row[4];
    }
    let mut wt = 1.0_f64;
    for i in 0..4 {
        x += XYPOL[0][i] * wt;
        y += XYPOL[1][i] * wt;
        wt *= t;
    }
    x *= ARCSEC_TO_RAD;
    y *= ARCSEC_TO_RAD;
    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
    [x, y, z]
}

/// 对 J2000 岁差矩阵右乘 ICRS -> J2000 平赤道框架偏置（IERS Conventions 2010 Eq. 5.21/5.33，`eraLtpb`）。
fn apply_icrs_frame_bias(rp: Mat3) -> Mat3 {
    const DX: f64 = -0.016_617 * ARCSEC_TO_RAD;
    const DE: f64 = -0.006_819_2 * ARCSEC_TO_RAD;
    const DR: f64 = -0.014_6 * ARCSEC_TO_RAD;

    let mut rpb = [[0.0; 3]; 3];
    for i in 0..3 {
        rpb[i][0] = rp[i][0] - rp[i][1] * DR + rp[i][2] * DX;
        rpb[i][1] = rp[i][0] * DR + rp[i][1] + rp[i][2] * DE;
        rpb[i][2] = -rp[i][0] * DX - rp[i][1] * DE + rp[i][2];
    }
    rpb
}

/// IAU 2000B 77 项日月章动。
const IAU2000B_LUNI_SOLAR: &[(i8, i8, i8, i8, i8, i32, i32, i32, i32, i32, i32)] = &[
    // (l, l', F, D, Om, sp0, sp1, cp0, ce0, ce1, se0)  unit = 0.1 microarcsec (1e-7 arcsec)
    (0, 0, 0, 0, 1, -172064161, -174666, 33386, 92052331, 9086, 15377),
    (0, 0, 2, -2, 2, -13170906, -1675, -13696, 5730336, -3015, -4587),
    (0, 0, 2, 0, 2, -2276413, -234, 2796, 978459, -485, 1374),
    (0, 0, 0, 0, 2, 2074554, 207, -698, -897492, 470, -291),
    (0, 1, 0, 0, 0, 1475877, -3633, 11817, 73871, -184, -1924),
    (0, 1, 2, -2, 2, -516821, 1226, -524, 224386, -677, -174),
    (1, 0, 0, 0, 0, 711159, 73, -872, -6750, 0, 358),
    (0, 0, 2, 0, 1, -387298, -367, 380, 200728, 18, 318),
    (1, 0, 2, 0, 2, -301461, -36, 816, 129025, -63, 367),
    (0, -1, 2, -2, 2, 215829, -494, 111, -95929, 299, 132),
    (0, 0, 2, -2, 1, 128227, 137, 181, -68982, -9, 39),
    (-1, 0, 2, 0, 2, 123457, 11, 19, -53311, 32, -4),
    (-1, 0, 0, 2, 0, 156994, 10, -168, -1235, 0, 82),
    (1, 0, 0, 0, 1, 63110, 63, 27, -33228, 0, -9),
    (-1, 0, 0, 0, 1, -57976, -63, -189, 31429, 0, -75),
    (-1, 0, 2, 2, 2, -59641, -11, 149, 25543, -11, 66),
    (1, 0, 2, 0, 1, -51613, -42, 129, 26366, 0, 78),
    (-2, 0, 2, 0, 1, 45893, 50, 31, -24236, -10, 20),
    (0, 0, 0, 2, 0, 63384, 11, -150, -1220, 0, 29),
    (0, 0, 2, 2, 2, -38571, -1, 158, 16452, -11, 68),
    (0, -2, 2, -2, 2, 32481, 0, 0, -13870, 0, 0),
    (-2, 0, 0, 2, 0, -47722, 0, -18, 477, 0, -25),
    (2, 0, 2, 0, 2, -31046, -1, 131, 13238, -11, 59),
    (1, 0, 2, -2, 2, 28593, 0, -1, -12338, 10, -3),
    (-1, 0, 2, 0, 1, 20441, 21, 10, -10758, 0, -3),
    (2, 0, 0, 0, 0, 29243, 0, -74, -609, 0, 13),
    (0, 0, 2, 0, 0, 25887, 0, -66, -550, 0, 11),
    (0, 1, 0, 0, 1, -14053, -25, 79, 8551, -2, -45),
    (-1, 0, 0, 2, 1, 15164, 10, 11, -8001, 0, -1),
    (0, 2, 2, -2, 2, -15794, 72, -16, 6850, -42, -5),
    (0, 0, -2, 2, 0, 21783, 0, 13, -167, 0, 13),
    (1, 0, 0, -2, 1, -12873, -10, -37, 6953, 0, -14),
    (0, -1, 0, 0, 1, -12654, 11, 63, 6415, 0, 26),
    (-1, 0, 2, 2, 1, -10204, 0, 25, 5222, 0, 15),
    (0, 2, 0, 0, 0, 16707, -85, -10, 168, -1, 10),
    (1, 0, 2, 2, 2, -7691, 0, 44, 3268, 0, 19),
    (-2, 0, 2, 0, 0, -11024, 0, -14, 104, 0, 2),
    (0, 1, 2, 0, 2, 7566, -21, -11, -3250, 0, -5),
    (0, 0, 2, 2, 1, -6637, -11, 25, 3353, 0, 14),
    (0, -1, 2, 0, 2, -7141, 21, 8, 3070, 0, 4),
    (0, 0, 0, 2, 1, -6302, -11, 2, 3272, 0, 4),
    (1, 0, 2, -2, 1, 5800, 10, 2, -3045, 0, -1),
    (2, 0, 2, -2, 2, 6443, 0, -7, -2768, 0, -4),
    (-2, 0, 0, 2, 1, -5774, -11, -15, 3041, 0, -5),
    (2, 0, 2, 0, 1, -5350, 0, 21, 2695, 0, 12),
    (0, -1, 2, -2, 1, -4752, -11, -3, 2719, 0, -3),
    (0, 0, 0, -2, 1, -4940, -11, -21, 2720, 0, -9),
    (-1, -1, 0, 2, 0, 7350, 0, -8, -51, 0, 4),
    (2, 0, 0, -2, 1, 4065, 0, 6, -2206, 0, 1),
    (1, 0, 0, 2, 0, 6579, 0, -24, -199, 0, 2),
    (0, 1, 2, -2, 1, 3579, 0, 5, -1900, 0, 1),
    (1, -1, 0, 0, 0, 4725, 0, -6, -41, 0, 3),
    (-2, 0, 2, 0, 2, -3075, 0, -2, 1313, 0, -1),
    (3, 0, 2, 0, 2, -2904, 0, 15, 1233, 0, 7),
    (0, -1, 0, 2, 0, 4348, 0, -10, -81, 0, 2),
    (1, -1, 2, 0, 2, -2878, 0, 8, 1232, 0, 4),
    (0, 0, 0, 1, 0, -4230, 0, 5, -20, 0, -2),
    (-1, -1, 2, 2, 2, -2819, 0, 7, 1207, 0, 3),
    (-1, 0, 2, 0, 0, -4056, 0, 5, 40, 0, -2),
    (0, -1, 2, 2, 2, -2647, 0, 11, 1129, 0, 5),
    (-2, 0, 0, 0, 1, -2294, 0, -10, 1266, 0, -4),
    (1, 1, 2, 0, 2, 2481, 0, -7, -1062, 0, -3),
    (2, 0, 0, 0, 1, 2179, 0, -2, -1129, 0, -2),
    (-1, 1, 0, 1, 0, 3276, 0, 1, -9, 0, 0),
    (1, 1, 0, 0, 0, -3389, 0, 5, 35, 0, -2),
    (1, 0, 2, 0, 0, 3339, 0, -13, -107, 0, 1),
    (-1, 0, 2, -2, 1, -1987, 0, -6, 1073, 0, -2),
    (1, 0, 0, 0, 2, -1981, 0, 0, 854, 0, 0),
    (-1, 0, 0, 1, 0, 4026, 0, -353, -553, 0, -139),
    (0, 0, 2, 1, 2, 1660, 0, -5, -710, 0, -2),
    (-1, 0, 2, 4, 2, -1521, 0, 9, 647, 0, 4),
    (-1, 1, 0, 1, 1, 1314, 0, 0, -700, 0, 0),
    (0, -2, 2, -2, 1, -1283, 0, 0, 672, 0, 0),
    (1, 0, 2, 2, 1, -1331, 0, 8, 663, 0, 4),
    (-2, 0, 2, 2, 2, 1383, 0, -2, -594, 0, -2),
    (-1, 0, 0, 0, 2, 1405, 0, 4, -610, 0, 2),
    (1, 1, 2, -2, 2, 1290, 0, 0, -556, 0, 0),
];

/// 平黄赤交角 ε_A（弧度）。兼容模式采用 Vondrák 2011，其他模式采用 IAU 2006。
pub fn mean_obliquity_rad(jd_tt: f64) -> f64 {
    let t = (jd_tt - 2_451_545.0) / 36_525.0;
    if super::engine::jhora8_active() {
        // Vondrák et al. (2011), A&A 534, A22, 式 (10) 与表 3。
        // 黄赤交角应独立求值，不能用两个长期极矢量的夹角代替。
        const PERIODIC: [(f64, f64, f64); 10] = [
            (409.90, 753.872780, -1704.720302),
            (396.15, -247.805823, -862.308358),
            (537.22, 379.471484, 447.832178),
            (402.90, -53.880558, -889.571909),
            (417.15, -90.109153, 190.402846),
            (288.92, -353.600190, -56.564991),
            (4043.0, -63.115353, -296.222622),
            (306.00, -28.248187, -75.859952),
            (277.00, 17.703387, 67.473503),
            (203.00, 38.911307, 3.014055),
        ];
        let mut eps = 84028.206305 + t * (0.3624445 - t * (0.00004039 + t * 0.000000110));
        for (period, c, s) in PERIODIC {
            let (sin, cos) = (TAU * t / period).sin_cos();
            eps += c * cos + s * sin;
        }
        return eps * ARCSEC_TO_RAD;
    }
    let eps_arcsec = 84_381.406
        + t * (-46.836_769
            + t * (-0.000_183_1
                + t * (0.002_003_40 + t * (-0.000_000_576 - t * 0.000_000_043_4))));
    eps_arcsec * ARCSEC_TO_RAD
}

/// IAU 2000B 77 项章动。仅在兼容模式以外应用 P03 缩放。
pub fn nutation_iau2000b(jd_tt: f64) -> (f64, f64) {
    let t = (jd_tt - 2_451_545.0) / 36_525.0;
    let el = fal03(t);
    let elp = falp03(t);
    let f = faf03(t);
    let d = fad03(t);
    let om = faom03(t);

    let mut dpsi = 0.0_f64;
    let mut deps = 0.0_f64;
    for &(nl, nlp, nf, nd, nom, sp0, sp1, cp0, ce0, ce1, se0) in IAU2000B_LUNI_SOLAR.iter().rev() {
        let arg = ((nl as f64) * el
            + (nlp as f64) * elp
            + (nf as f64) * f
            + (nd as f64) * d
            + (nom as f64) * om)
            .rem_euclid(TAU);
        let (s, c) = arg.sin_cos();
        dpsi += ((sp0 as f64) + (sp1 as f64) * t) * s + (cp0 as f64) * c;
        deps += ((ce0 as f64) + (ce1 as f64) * t) * c + (se0 as f64) * s;
    }

    let scale = 1e-7 * ARCSEC_TO_RAD;
    let dpsi_rad = dpsi * scale;
    let deps_rad = deps * scale;
    // 兼容模式使用 2000B 本身，额外的 P03 缩放会改变宫头和 Kunda 的末位。
    if super::engine::jhora8_active() {
        return (dpsi_rad, deps_rad);
    }
    let fj2 = -2.7774e-6 * t;
    (dpsi_rad * (1.0 + 0.4697e-6 + fj2), deps_rad * (1.0 + fj2))
}

/// ICRS -> 当日平黄道，按当前模式的平黄赤交角旋转 Vondrák 2011 平赤道。
///
/// 采用 `rot_x(eps_A) * icrs_to_mean_equator(jd_tt)` 可消除长期谐波黄道极 `eraLtpecl` 在 1900 年附近约 `0.0006″`
/// 的黄赤交角残差，使黄纬精度从 `0.0005″` 提升至 `0.00002″`，同时消除对月球真交点（放大因子 `cot 5.14° ≈ 11.1`）的 `0.006″` 误差。
pub fn icrs_to_mean_ecliptic(jd_tt: f64) -> Mat3 {
    mat3_mul(rot_x(mean_obliquity_rad(jd_tt)), icrs_to_mean_equator(jd_tt))
}

/// ICRS -> 当日真黄道（True Ecliptic of Date，含章动 Δψ）。
pub fn icrs_to_true_ecliptic(jd_tt: f64) -> Mat3 {
    let (dpsi, _deps) = nutation_iau2000b(jd_tt);
    mat3_mul(rot_z(-dpsi), icrs_to_mean_ecliptic(jd_tt))
}

/// ICRS -> 当日平赤道（Mean Equator & Equinox of Date，Vondrák 2011）。
pub fn icrs_to_mean_equator(jd_tt: f64) -> Mat3 {
    if super::engine::jhora8_active() {
        // Fukushima–Williams 在 J2000 的框架偏置。这里使用同一长期模型的
        // J2000 黄赤交角，避免极矢量的截断误差再通过月球轨道法线放大。
        static BIAS: std::sync::OnceLock<Mat3> = std::sync::OnceLock::new();
        let bias = *BIAS.get_or_init(|| {
            let a = mat3_mul(
                rot_x(84381.412819 * ARCSEC_TO_RAD),
                rot_z(-0.052928 * ARCSEC_TO_RAD),
            );
            let b = mat3_mul(
                rot_x(-mean_obliquity_rad(2451545.0)),
                rot_z(0.041775 * ARCSEC_TO_RAD),
            );
            mat3_mul(b, a)
        });
        if jd_tt == 2451545.0 {
            return bias;
        }
        return mat3_mul(j2000_to_mean_equator(jd_tt), bias);
    }
    apply_icrs_frame_bias(j2000_to_mean_equator(jd_tt))
}

fn j2000_to_mean_equator(jd_tt: f64) -> Mat3 {
    let peqr = vondrak_equator_pole(jd_tt);
    let pecl = vondrak_ecliptic_pole(jd_tt);
    let eqx = normalize3(cross3(peqr, pecl));
    let y_eq = cross3(peqr, eqx);
    [eqx, y_eq, peqr]
}

/// ICRS -> 当日真赤道（True Equator & Equinox of Date，含章动 Δψ, Δε）。
pub fn icrs_to_true_equator(jd_tt: f64) -> Mat3 {
    let (dpsi, deps) = nutation_iau2000b(jd_tt);
    let epsa = mean_obliquity_rad(jd_tt);
    mat3_mul(
        rot_x(-(epsa + deps)),
        mat3_mul(rot_z(-dpsi), icrs_to_mean_ecliptic(jd_tt)),
    )
}

/// ICRS -> J2000 平黄道，使用当前模式的框架偏置和 J2000 黄赤交角。
pub fn icrs_to_j2000_ecliptic() -> Mat3 {
    icrs_to_mean_ecliptic(2_451_545.0)
}

/// IAU 2006 格林尼治平恒星时 GMST（弧度）。
pub fn gmst06_rad(jd_ut1: f64, jd_tt: f64) -> f64 {
    let t = (jd_tt - 2_451_545.0) / 36_525.0;
    let du = jd_ut1 - 2_451_545.0;
    let era = if super::engine::jhora8_active() {
        // 先按度数归一再转弧度，保持参考程序在大儒略日差下的舍入顺序。
        (360.0 * du.mul_add(1.002_737_811_911_354_6, 0.779_057_273_264)).rem_euclid(360.0)
            * DEG_TO_RAD
    } else {
        (TAU * (0.779_057_273_264_0 + 1.002_737_811_911_354_6 * du)).rem_euclid(TAU)
    };
    let poly = 0.014_506
        + t * (4_612.156_534
            + t * (1.391_581_7 + t * (-0.000_000_44 + t * (-0.000_029_956 - t * 0.000_000_036_8))));
    (era + poly * ARCSEC_TO_RAD).rem_euclid(TAU)
}

// 参考库在 1850–2050 之外以地球平黄经和长期岁差计算恒星时。
// Simon et al. (1994), A&A 282, 663，J2000 固定黄道，时间单位为千年。
// 两端零点由锁定版 sidtime0 在 ΔT=0、无章动下独立标定（角秒）。
fn long_term_sidereal(jd_ut: f64, jd_tt: f64, offset: f64) -> f64 {
    let t = (jd_tt - 2451545.0) / 365250.0;
    let earth = 100.46645683 * 3600.0 + t * (1295977422.83429 - t * (2.04411 + 0.00523 * t));
    let (sin, cos) = ((earth - 20.4898) * ARCSEC_TO_RAD).sin_cos();
    let equator = mat3_vec(rot_x(-mean_obliquity_rad(2451545.0)), [cos, sin, 0.0]);
    let date = mat3_vec(j2000_to_mean_equator(jd_tt), equator);
    let ecliptic = mat3_vec(rot_x(mean_obliquity_rad(jd_tt)), date);
    (ecliptic[1].atan2(ecliptic[0]) + TAU * (jd_ut.fract() - 0.5) + offset * ARCSEC_TO_RAD)
        .rem_euclid(TAU)
}

/// 格林尼治无章动恒星时，供 `houses_ex(SEFLG_NONUT)` 和视恒星时共用。
pub fn gmst06_with_eect_rad(jd_ut1: f64, jd_tt: f64) -> f64 {
    if super::engine::jhora8_active() {
        if jd_ut1 <= 2396758.5 {
            return long_term_sidereal(jd_ut1, jd_tt, -1.36504958);
        }
        if jd_ut1 >= 2469807.5 {
            return long_term_sidereal(jd_ut1, jd_tt, -4.99195601);
        }
    }
    (gmst06_rad(jd_ut1, jd_tt) + eect00_rad(jd_tt)).rem_euclid(TAU)
}

/// 格林尼治视恒星时 GAST（弧度），按当前模式的恒星时加上章动修正。
pub fn gast06_rad(jd_ut1: f64, jd_tt: f64) -> f64 {
    let (dpsi, deps) = nutation_iau2000b(jd_tt);
    let eps_true = mean_obliquity_rad(jd_tt) + deps;
    let equation = dpsi * eps_true.cos();
    if super::engine::jhora8_active() {
        (gmst06_with_eect_rad(jd_ut1, jd_tt) + equation).rem_euclid(TAU)
    } else {
        (gmst06_rad(jd_ut1, jd_tt) + (equation + eect00_rad(jd_tt))).rem_euclid(TAU)
    }
}

/// 球面极坐标（度）绕 X 轴旋转 `eps_deg` 度（与 `swe_cotrans` 完全等价）。
pub fn cotrans_deg(xpo: [f64; 3], eps_deg: f64) -> [f64; 3] {
    let lon = xpo[0] * DEG_TO_RAD;
    let lat = xpo[1] * DEG_TO_RAD;
    let r = xpo[2];
    let eps = eps_deg * DEG_TO_RAD;
    let clat = lat.cos();
    let x = clat * lon.cos();
    let y = clat * lon.sin();
    let z = lat.sin();

    let (se, ce) = eps.sin_cos();
    let y2 = y * ce + z * se;
    let z2 = -y * se + z * ce;
    let lon2 = y2.atan2(x).rem_euclid(TAU) * RAD_TO_DEG;
    let lat2 = z2.clamp(-1.0, 1.0).asin() * RAD_TO_DEG;
    [lon2, lat2, r]
}

/// 笛卡尔位置/速度转球面极坐标 `(lon_deg, lat_deg, dist, v_lon_deg_day, v_lat_deg_day, v_dist)`。
pub fn cartesian_to_spherical(pos: [f64; 3], vel: [f64; 3]) -> [f64; 6] {
    let (x, y, z) = (pos[0], pos[1], pos[2]);
    let (vx, vy, vz) = (vel[0], vel[1], vel[2]);
    let r2 = x * x + y * y + z * z;
    let r = r2.sqrt();
    if r == 0.0 {
        return [0.0; 6];
    }
    let xy2 = x * x + y * y;
    let xy = xy2.sqrt();
    let lon = y.atan2(x).rem_euclid(TAU) * RAD_TO_DEG;
    let lat = (z / r).clamp(-1.0, 1.0).asin() * RAD_TO_DEG;
    let v_r = (x * vx + y * vy + z * vz) / r;
    let v_lon = if xy2 > 1e-30 {
        ((x * vy - y * vx) / xy2) * RAD_TO_DEG
    } else {
        0.0
    };
    let v_lat = if xy > 1e-15 {
        ((vz * r - z * v_r) / (r2 * (xy / r))) * RAD_TO_DEG
    } else {
        0.0
    };
    [lon, lat, r, v_lon, v_lat, v_r]
}
