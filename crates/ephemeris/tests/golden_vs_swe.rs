//! 黄金对拍集成测试：在 `--features backend-swe` 下逐项断言纯 Rust 开源后端 (`open`)
//! 与锁定 Swiss Ephemeris 2.10.03 C + DE431 参考后端 (`swe_backend`) 的全部 23 个 API 一致性。
//!
//! 误差拆分：
//! - 纯天文模型层（Vondrák 2011 岁差、IAU 2000B/2006 章动、光行时+引力偏折+光行差、
//!   GAST06/GMST06 恒星时、宫位、恒星与岁差）：全量对齐至 **≤ 0.0001″–0.0005″（亚毫角秒级）**；
//! - 星历数据层：`open` 直接读取 NASA 公有领域未压缩 64 位 DE431 `.bsp`（与官方 `testpo.431` 误差 `4e-16 AU`），
//!   而 `swe_backend` 读取 Astrodienst 有损压缩 `.se1`（标称精度 ~`0.001″`，块边界真交点跳变 ~`0.01″–0.16″`）。

#![cfg(all(feature = "backend-open", feature = "backend-swe"))]

use std::path::PathBuf;

use ephemeris::constants::*;
use ephemeris::{open, swe_backend};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn setup_both() {
    let root = repo_root();
    let ephe_dir = root.join("ephe");
    let bsp_file = root.join("data/de431_1800_2200.bsp");
    let star_dir = root.join("data");
    swe_backend::validate_required_de431_files(&ephe_dir).expect("缺少 Swiss 星历，未验收");
    open::validate_required_de431_files(&root.join("data")).expect("缺少 DE431 BSP，未验收");
    let sep = if cfg!(windows) { ";" } else { ":" };
    let path_str = format!("{}{sep}{}", star_dir.display(), ephe_dir.display());
    swe_backend::set_ephe_path(&path_str).unwrap();
    open::set_ephe_path(&path_str).unwrap();
    open::set_bsp_path(&bsp_file).unwrap();
    swe_backend::set_delta_t_userdef(SE_DELTAT_AUTOMATIC);
    open::set_delta_t_userdef(SE_DELTAT_AUTOMATIC);
}

fn ang_diff_arcsec(a_deg: f64, b_deg: f64) -> f64 {
    let d = ((a_deg - b_deg + 180.0).rem_euclid(360.0)) - 180.0;
    d * 3600.0
}

/// 跨 1898–2026 的代表性真实测试样本 `(name, y, m, d, hour_utc, lat, lon)`。
const TEST_CASES: &[(&str, i32, i32, i32, f64, f64, f64)] = &[
    ("1898_hist", 1898, 5, 15, 6.25, 22.57, 88.36),
    ("1920_hist", 1920, 11, 2, 14.5, 51.51, -0.13),
    ("1950_mid", 1950, 1, 26, 4.5, 28.61, 77.21),
    ("1965_mid", 1965, 8, 12, 19.75, 40.71, -74.00),
    ("1978_mid", 1978, 3, 21, 0.25, 31.23, 121.47),
    ("1990_bj", 1990, 1, 1, 4.0, 39.90, 116.40),
    ("1995_south", 1995, 7, 19, 22.15, -33.87, 151.21),
    ("2000_leap", 2000, 2, 29, 23.7919444444, 27.72, 85.32),
    ("2008_summer", 2008, 8, 8, 12.0, 39.91, 116.39),
    ("2016_case10", 2016, 10, 4, 3.6666666667, 26.0666667, 119.2833333),
    ("2024_leap", 2024, 2, 29, 15.9997222222, 35.68, 139.69),
    ("2026_case1", 2026, 2, 10, -0.8666666667, -29.70, 152.95),
];

#[test]
fn all_23_apis_align_with_swe_2_10_03_de431() {
    setup_both();

    // 1. julday / revjul / day_of_week
    for &(name, y, m, d, h, _, _) in TEST_CASES {
        let j_o = open::julday(y, m, d, h, SE_GREG_CAL);
        let j_s = swe_backend::julday(y, m, d, h, SE_GREG_CAL);
        assert_eq!(j_o, j_s, "julday mismatch on {name}");
        assert_eq!(
            open::day_of_week(j_o),
            swe_backend::day_of_week(j_s),
            "dow {name}"
        );
        let r_o = open::revjul(j_o, SE_GREG_CAL);
        let r_s = swe_backend::revjul(j_s, SE_GREG_CAL);
        assert_eq!((r_o.0, r_o.1, r_o.2), (r_s.0, r_s.1, r_s.2), "revjul {name}");
        assert!((r_o.3 - r_s.3).abs() < 1e-11, "revjul hour {name}");
    }

    let bodies = [
        ("Sun", SE_SUN, 0.0012),
        ("Moon", SE_MOON, 0.0010),
        ("Mercury", SE_MERCURY, 0.0012),
        ("Venus", SE_VENUS, 0.0010),
        ("Mars", SE_MARS, 0.0012),
        ("Jupiter", SE_JUPITER, 0.0010),
        ("Saturn", SE_SATURN, 0.0010),
        ("MeanNode", SE_MEAN_NODE, 0.0002),
        ("TrueNode", SE_TRUE_NODE, 0.0200),
    ];

    let mut max_truepos = [0.0_f64; 9];
    let mut max_apparent = [0.0_f64; 9];
    let mut max_speed = [0.0_f64; 9];
    let mut max_prec_model = 0.0_f64;
    let mut max_nut_model = 0.0_f64;
    let mut max_aberr_model = 0.0_f64;
    let mut max_dpsi = 0.0_f64;
    let mut max_deps = 0.0_f64;
    let mut max_eps_mean = 0.0_f64;
    let mut max_asellus = 0.0_f64;
    let mut max_citra = 0.0_f64;
    let mut max_lahiri = 0.0_f64;
    let mut max_ayan_mean = 0.0_f64;
    let mut max_user_ayan = 0.0_f64;
    let mut max_asc_nut = 0.0_f64;
    let mut max_asc_nonut = 0.0_f64;
    let mut max_mc_nut = 0.0_f64;
    let mut max_sidtime_s = 0.0_f64;
    let mut max_cotrans = 0.0_f64;
    let mut max_topo_alt = 0.0_f64;
    let mut max_rise_s = 0.0_f64;
    let mut max_solcross_s = 0.0_f64;

    for &(name, y, m, d, h, lat, lon) in TEST_CASES {
        let jd = swe_backend::julday(y, m, d, h, SE_GREG_CAL);
        swe_backend::set_delta_t_userdef(SE_DELTAT_AUTOMATIC);
        let dt_ref = swe_backend::deltat_ex(jd, SEFLG_SWIEPH).unwrap();
        swe_backend::set_delta_t_userdef(dt_ref);
        open::set_delta_t_userdef(dt_ref);

        // 2. 独立核验章动与黄赤交角（SE_ECL_NUT）：≤ 0.0001″
        let (no, _) = open::calc_ut(jd, SE_ECL_NUT, 0).unwrap();
        let (ns, _) = swe_backend::calc_ut(jd, SE_ECL_NUT, 0).unwrap();
        let e_epsm = (no[1] - ns[1]).abs() * 3600.0;
        let e_dpsi = (no[2] - ns[2]).abs() * 3600.0;
        let e_deps = (no[3] - ns[3]).abs() * 3600.0;
        assert!(e_epsm <= 0.0001, "{name} mean obliquity diff={e_epsm:.6}\"");
        assert!(e_dpsi <= 0.0001, "{name} dpsi diff={e_dpsi:.6}\"");
        assert!(e_deps <= 0.0001, "{name} deps diff={e_deps:.6}\"");
        max_eps_mean = max_eps_mean.max(e_epsm);
        max_dpsi = max_dpsi.max(e_dpsi);
        max_deps = max_deps.max(e_deps);

        // 3. 七曜与交点（全量 + 独立拆分岁差/章动/光行时与光行差模型误差）
        let f_j2 = SEFLG_SWIEPH | SEFLG_TRUEPOS | SEFLG_NONUT | SEFLG_J2000;
        let f_tn = SEFLG_SWIEPH | SEFLG_TRUEPOS | SEFLG_NONUT | SEFLG_SPEED;
        let f_tr = SEFLG_SWIEPH | SEFLG_TRUEPOS;
        let f_app = SEFLG_SWIEPH | SEFLG_SPEED;
        for (idx, &(bname, ipl, limit_arcsec)) in bodies.iter().enumerate() {
            let (xo, ro) = open::calc_ut(jd, ipl, f_tn).unwrap();
            let (xs, _) = swe_backend::calc_ut(jd, ipl, f_tn).unwrap();
            assert_ne!(ro & SEFLG_SWIEPH, 0);
            assert_eq!(ro & SEFLG_MOSEPH, 0);
            let dl = ang_diff_arcsec(xo[0], xs[0]).abs();
            let dv = (xo[3] - xs[3]).abs() * 3600.0;
            assert!(
                dl <= limit_arcsec,
                "{name} TRUEPOS|NONUT {bname} diff={dl:.5}\" > {limit_arcsec}\""
            );
            max_truepos[idx] = max_truepos[idx].max(dl);
            max_speed[idx] = max_speed[idx].max(dv);

            let (ao, _) = open::calc_ut(jd, ipl, f_app).unwrap();
            let (as_, _) = swe_backend::calc_ut(jd, ipl, f_app).unwrap();
            let dla = ang_diff_arcsec(ao[0], as_[0]).abs();
            assert!(
                dla <= limit_arcsec,
                "{name} APPARENT {bname} diff={dla:.5}\" > {limit_arcsec}\""
            );
            max_apparent[idx] = max_apparent[idx].max(dla);

            if ipl <= SE_SATURN {
                let (j2o, _) = open::calc_ut(jd, ipl, f_j2).unwrap();
                let (j2s, _) = swe_backend::calc_ut(jd, ipl, f_j2).unwrap();
                let (tro, _) = open::calc_ut(jd, ipl, f_tr).unwrap();
                let (trs, _) = swe_backend::calc_ut(jd, ipl, f_tr).unwrap();
                let e_prec = ang_diff_arcsec(xo[0] - j2o[0], xs[0] - j2s[0]).abs();
                let e_nut = ang_diff_arcsec(tro[0] - xo[0], trs[0] - xs[0]).abs();
                let e_ab = ang_diff_arcsec(ao[0] - tro[0], as_[0] - trs[0]).abs();
                assert!(e_prec <= 0.0001, "{name} {bname} precession diff={e_prec:.6}\"");
                assert!(e_nut <= 0.0001, "{name} {bname} nutation diff={e_nut:.6}\"");
                assert!(e_ab <= 0.00005, "{name} {bname} lt+aberr+defl diff={e_ab:.6}\"");
                max_prec_model = max_prec_model.max(e_prec);
                max_nut_model = max_nut_model.max(e_nut);
                max_aberr_model = max_aberr_model.max(e_ab);
            }
        }

        // 4. 恒星 JHora8Asellus
        let f_star = SEFLG_SWIEPH | SEFLG_NONUT | SEFLG_TRUEPOS;
        let (so, _, _) = open::fixstar_ut("JHora8Asellus", jd, f_star).unwrap();
        let (ss, _, _) = swe_backend::fixstar_ut("JHora8Asellus", jd, f_star).unwrap();
        let err_as = ang_diff_arcsec(so[0], ss[0]).abs();
        assert!(err_as <= 0.0001, "{name} JHora8Asellus diff={err_as:.6}\"");
        max_asellus = max_asellus.max(err_as);

        // 5. 岁差（True Citra / Lahiri / get_ayanamsa_ut / SIDM_USER +10y）
        open::set_sid_mode(SE_SIDM_TRUE_CITRA, 0.0, 0.0).unwrap();
        swe_backend::set_sid_mode(SE_SIDM_TRUE_CITRA, 0.0, 0.0).unwrap();
        let (_, co) = open::get_ayanamsa_ex_ut(jd, f_star).unwrap();
        let (_, cs) = swe_backend::get_ayanamsa_ex_ut(jd, f_star).unwrap();
        let err_c = ang_diff_arcsec(co, cs).abs();
        assert!(err_c <= 0.0001, "{name} TrueCitra diff={err_c:.6}\"");
        max_citra = max_citra.max(err_c);

        open::set_sid_mode(SE_SIDM_LAHIRI, 0.0, 0.0).unwrap();
        swe_backend::set_sid_mode(SE_SIDM_LAHIRI, 0.0, 0.0).unwrap();
        let (_, lo) = open::get_ayanamsa_ex_ut(jd, f_star).unwrap();
        let (_, ls) = swe_backend::get_ayanamsa_ex_ut(jd, f_star).unwrap();
        let err_l = ang_diff_arcsec(lo, ls).abs();
        assert!(err_l <= 0.0005, "{name} Lahiri diff={err_l:.6}\"");
        max_lahiri = max_lahiri.max(err_l);

        let amo = open::get_ayanamsa_ut(jd);
        let ams = swe_backend::get_ayanamsa_ut(jd);
        let err_am = ang_diff_arcsec(amo, ams).abs();
        assert!(err_am <= 0.0005, "{name} get_ayanamsa_ut diff={err_am:.6}\"");
        max_ayan_mean = max_ayan_mean.max(err_am);

        open::set_sid_mode(SE_SIDM_USER, jd + dt_ref, 23.75).unwrap();
        swe_backend::set_sid_mode(SE_SIDM_USER, jd + dt_ref, 23.75).unwrap();
        let (_, uo) = open::get_ayanamsa_ex_ut(jd + 3652.5, SEFLG_SWIEPH | SEFLG_NONUT).unwrap();
        let (_, us) =
            swe_backend::get_ayanamsa_ex_ut(jd + 3652.5, SEFLG_SWIEPH | SEFLG_NONUT).unwrap();
        let err_u = ang_diff_arcsec(uo, us).abs();
        assert!(err_u <= 0.0001, "{name} SIDM_USER(+10y) diff={err_u:.6}\"");
        max_user_ayan = max_user_ayan.max(err_u);

        let (_, uo_et) = open::get_ayanamsa_ex(jd, SEFLG_SWIEPH | SEFLG_NONUT).unwrap();
        let (_, us_et) = swe_backend::get_ayanamsa_ex(jd, SEFLG_SWIEPH | SEFLG_NONUT).unwrap();
        let err_u_et = ang_diff_arcsec(uo_et, us_et).abs();
        assert!(err_u_et <= 0.0001, "{name} get_ayanamsa_ex diff={err_u_et:.6}\"");

        // 6. houses_ex (含章动与无章动) / sidtime / cotrans
        for system in [b'P', b'W', b'E', b'A', b'V', b'O'] {
            for flags in [SEFLG_SWIEPH, SEFLG_SWIEPH | SEFLG_NONUT, SEFLG_SWIEPH | SEFLG_SIDEREAL] {
                let (cusps, angles) = open::houses_ex(jd, lat, lon, system, flags).unwrap();
                let (reference, points) = swe_backend::houses_ex(jd, lat, lon, system, flags).unwrap();
                for (index, (actual, expected)) in cusps.into_iter().chain(angles)
                    .zip(reference.into_iter().chain(points)).enumerate()
                {
                    let error = ang_diff_arcsec(actual, expected).abs();
                    assert!(error <= 0.0005,
                        "{name} {} flags={flags} index={index} diff={error:.7} arcsec, {actual} vs {expected}",
                        char::from(system));
                }
            }
        }
        let (_, ao) = open::houses_ex(jd, lat, lon, b'P', SEFLG_SWIEPH).unwrap();
        let (_, as_) = swe_backend::houses_ex(jd, lat, lon, b'P', SEFLG_SWIEPH).unwrap();
        let err_asc = ang_diff_arcsec(ao[0], as_[0]).abs();
        let err_mc = ang_diff_arcsec(ao[1], as_[1]).abs();
        assert!(err_asc <= 0.0002, "{name} ASC(NUT) diff={err_asc:.6}\"");
        assert!(err_mc <= 0.0001, "{name} MC(NUT) diff={err_mc:.6}\"");
        max_asc_nut = max_asc_nut.max(err_asc);
        max_mc_nut = max_mc_nut.max(err_mc);

        let (_, ao_nn) = open::houses_ex(jd, lat, lon, b'P', SEFLG_SWIEPH | SEFLG_NONUT).unwrap();
        let (_, as_nn) =
            swe_backend::houses_ex(jd, lat, lon, b'P', SEFLG_SWIEPH | SEFLG_NONUT).unwrap();
        let err_asc_nn = ang_diff_arcsec(ao_nn[0], as_nn[0]).abs();
        assert!(err_asc_nn <= 0.0001, "{name} ASC(NONUT) diff={err_asc_nn:.6}\"");
        max_asc_nonut = max_asc_nonut.max(err_asc_nn);

        let st_o = open::sidtime(jd);
        let st_s = swe_backend::sidtime(jd);
        let st_diff = (((st_o - st_s + 12.0).rem_euclid(24.0)) - 12.0).abs() * 3600.0;
        assert!(st_diff <= 0.00001, "{name} sidtime diff={st_diff:.6}s");
        max_sidtime_s = max_sidtime_s.max(st_diff);

        let ct_o = open::cotrans([123.456, 4.321, 1.0], 23.4392911);
        let ct_s = swe_backend::cotrans([123.456, 4.321, 1.0], 23.4392911);
        let err_ct = ang_diff_arcsec(ct_o[0], ct_s[0])
            .abs()
            .max((ct_o[1] - ct_s[1]).abs() * 3600.0);
        assert!(err_ct <= 1e-6, "{name} cotrans diff={err_ct:.9}\"");
        max_cotrans = max_cotrans.max(err_ct);

        // 7. Topocentric Sun + azalt
        open::set_topo(lon, lat, 0.0);
        swe_backend::set_topo(lon, lat, 0.0);
        let f_topo = SEFLG_SWIEPH | SEFLG_EQUATORIAL | SEFLG_TOPOCTR | SEFLG_TRUEPOS;
        let (eq_o, _) = open::calc_ut(jd, SE_SUN, f_topo).unwrap();
        let (eq_s, _) = swe_backend::calc_ut(jd, SE_SUN, f_topo).unwrap();
        let az_o = open::azalt(jd, SE_EQU2HOR, [lon, lat, 0.0], 0.0, 0.0, [eq_o[0], eq_o[1], eq_o[2]]);
        let az_s = swe_backend::azalt(jd, SE_EQU2HOR, [lon, lat, 0.0], 0.0, 0.0, [eq_s[0], eq_s[1], eq_s[2]]);
        let err_alt = (az_o[1] - az_s[1]).abs() * 3600.0;
        assert!(err_alt <= 0.001, "{name} topo Sun azalt diff={err_alt:.6}\"");
        max_topo_alt = max_topo_alt.max(err_alt);

        // 8. Hindu rise_trans & solcross_ut
        let rsmi = SE_CALC_RISE | SE_BIT_HINDU_RISING;
        let (_, rt_o) = open::rise_trans(jd, SE_SUN, None, SEFLG_SWIEPH, rsmi, [lon, lat, 0.0], 0.0, 0.0).unwrap();
        let (_, rt_s) = swe_backend::rise_trans(jd, SE_SUN, None, SEFLG_SWIEPH, rsmi, [lon, lat, 0.0], 0.0, 0.0).unwrap();
        let err_rt = (rt_o[0] - rt_s[0]).abs() * 86400.0;
        assert!(err_rt <= 0.002, "{name} Hindu rise_trans diff={err_rt:.5}s");
        max_rise_s = max_rise_s.max(err_rt);

        let sc_o = open::solcross_ut(120.0, jd, SEFLG_SWIEPH | SEFLG_TRUEPOS).unwrap();
        let sc_s = swe_backend::solcross_ut(120.0, jd, SEFLG_SWIEPH | SEFLG_TRUEPOS).unwrap();
        let err_sc = (sc_o - sc_s).abs() * 86400.0;
        assert!(err_sc <= 0.05, "{name} solcross_ut diff={err_sc:.5}s");
        max_solcross_s = max_solcross_s.max(err_sc);
    }

    swe_backend::set_delta_t_userdef(SE_DELTAT_AUTOMATIC);
    open::set_delta_t_userdef(SE_DELTAT_AUTOMATIC);

    println!("=== GOLDEN SUMMARY (12 epochs 1898-2026) ===");
    println!("  [Model Only] Precession={max_prec_model:.5}\"  Nutation={max_nut_model:.5}\" (dpsi={max_dpsi:.5}\", deps={max_deps:.5}\", epsM={max_eps_mean:.5}\")  LT+Aberr+Defl={max_aberr_model:.5}\"");
    for (idx, &(bname, _, _)) in bodies.iter().enumerate() {
        println!(
            "  {bname:8}: TRUEPOS|NONUT max={:.5}\"  APPARENT max={:.5}\"  SPEED max={:.5}\"/d",
            max_truepos[idx], max_apparent[idx], max_speed[idx]
        );
    }
    println!(
        "  Asellus={max_asellus:.5}\"  TrueCitra={max_citra:.5}\"  Lahiri={max_lahiri:.5}\"  get_ayanamsa_ut={max_ayan_mean:.5}\"  User(+10y)={max_user_ayan:.5}\""
    );
    println!(
        "  ASC(NUT)={max_asc_nut:.5}\"  ASC(NONUT)={max_asc_nonut:.5}\"  MC(NUT)={max_mc_nut:.5}\"  Sidtime={max_sidtime_s:.6}s  Cotrans={max_cotrans:.6}\"  TopoAlt={max_topo_alt:.5}\"  HinduRise={max_rise_s:.5}s  Solcross={max_solcross_s:.5}s"
    );
}
