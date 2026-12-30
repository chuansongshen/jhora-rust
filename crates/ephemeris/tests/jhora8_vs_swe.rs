//! 在固定排盘样本以外，用相同 ΔT 比较原版兼容模式与锁定的 DE431。
#![cfg(all(feature = "backend-open", feature = "backend-swe"))]

use ephemeris::{constants::*, open, swe_backend as swe, with_delta_t};
use std::path::Path;

fn arcsec(a: f64, b: f64) -> f64 {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() * 3600.0
}

#[test]
fn jhora8_positions_and_sidereal_time() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ephe = root.join("ephe");
    swe::validate_required_de431_files(&ephe).unwrap();
    swe::set_ephe_path(ephe.to_str().unwrap()).unwrap();
    let bsp = root.join("data/de431_1800_2200.bsp");
    let (release, _guard) = open::use_bsp_for_chart_with_mode(&bsp, true).unwrap();
    assert_eq!(release, "DE431");

    // 在两个恒星时模型的交界处各检查前一秒、当秒和后一秒。
    let boundaries = [2396758.5, 2469807.5]
        .into_iter()
        .flat_map(|jd| [jd - 1.0 / 86400.0, jd, jd + 1.0 / 86400.0]);
    let epochs = (0..384).map(|i| 2383200.12345 + i as f64 * 349.7327);
    let flags = SEFLG_SWIEPH | SEFLG_TRUEPOS | SEFLG_NONUT;
    let mut maxima = [0.0_f64; 8];
    let mut max_sidereal = 0.0_f64;
    with_delta_t(Some(62.0 / 86400.0), || {
        for jd in epochs.chain(boundaries) {
            for (maximum, body) in maxima.iter_mut().zip([
                SE_SUN,
                SE_MOON,
                SE_MERCURY,
                SE_VENUS,
                SE_MARS,
                SE_JUPITER,
                SE_SATURN,
                SE_TRUE_NODE,
            ]) {
                let (expected, used) = swe::calc(jd, body, flags).unwrap();
                assert_ne!(used & SEFLG_SWIEPH, 0);
                let (actual, _) = open::calc(jd, body, flags).unwrap();
                let diff = arcsec(actual[0], expected[0]);
                assert!(diff.is_finite(), "JD {jd}, body {body}");
                *maximum = maximum.max(diff);
            }
            let diff = arcsec(open::sidtime(jd) * 15.0, swe::sidtime(jd) * 15.0);
            assert!(diff.is_finite(), "JD {jd}");
            max_sidereal = max_sidereal.max(diff);
        }
    });
    println!("max arcsec: {maxima:?}, sidereal {max_sidereal}");
    assert!(maxima.iter().all(|v| *v <= 0.0001), "{maxima:?}");
    assert!(max_sidereal <= 0.000005, "{max_sidereal}");
}
