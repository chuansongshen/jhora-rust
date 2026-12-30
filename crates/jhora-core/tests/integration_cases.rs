//! `jhora-core` 端到端集成测试（脱离 Python 运行时，纯 Rust 直接核验真实 JHora 样盘与并发安全）。

use std::path::PathBuf;
use std::thread;

use jhora_core::{
    generate_chart, generate_chart_with_ini_str, BirthData, FlexBool, TimezoneSpec,
    DEFAULT_JHORA_INI,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn make_birth(date: &str, time: &str, tz: TimezoneSpec, lat: f64, lon: f64) -> BirthData {
    BirthData {
        date: date.into(),
        time: time.into(),
        timezone: tz,
        lat,
        lon,
        altitude: 0.0,
        ayanamsa: None,
        true_nodes: None,
        include_extended_metrics: Some(FlexBool::Bool(true)),
        ephemeris_path: None,
        strict_ephemeris: Some(FlexBool::Bool(true)),
        jhora_compatibility: Some("JHORA_8".into()),
        jhora_profile: Some("ini".into()),
    }
}

fn ang_diff_arcsec(a: f64, b: f64) -> f64 {
    let d = ((a - b + 180.0).rem_euclid(360.0)) - 180.0;
    d.abs() * 3600.0
}

#[test]
fn moon_rasi_nakshatra_pada_d9_cross_together_in_one_second() {
    let cfg_path = repo_root().join("config/jhora.ini");
    let cases = [
        ("02:03:03", "Sc", "Jye", 4, "Pi"),
        ("02:03:04", "Sg", "Mool", 1, "Ar"),
    ];
    for (time, rasi, nak, pada, d9) in cases {
        let mut birth = make_birth(
            "2025-03-22",
            time,
            TimezoneSpec::OffsetHours(8.0),
            39.9,
            116.0 + 23.0 / 60.0,
        );
        birth.jhora_profile = Some("traditional".into());
        let chart = generate_chart(&birth, Some(&cfg_path)).unwrap();
        let moon = &chart["vedic"]["body_details"]["Moon"];
        assert_eq!(moon["rasi"], rasi);
        assert_eq!(moon["nakshatra"], nak);
        assert_eq!(moon["pada"], pada);
        assert_eq!(moon["navamsa"], d9);
        assert_eq!(chart["vargas"]["Moon"]["D9"]["rasi"], d9);
        assert_eq!(
            chart["vedic"]["calculation_config"]["jhora_year_definition"],
            3
        );
    }
}

#[test]
fn case1_recommended_profile_matches_jhora_reference_and_structure() {
    // case1.txt: 2026-02-10 09:08:00 UTC+10, 152E57, 29S42
    let cfg_path = repo_root().join("config/jhora.ini");
    let birth = make_birth(
        "2026-02-10",
        "09:08:00",
        TimezoneSpec::OffsetHours(10.0),
        -(29.0 + 42.0 / 60.0),
        152.0 + 57.0 / 60.0,
    );
    let chart = generate_chart(&birth, Some(&cfg_path)).unwrap();

    // 标志完整保留（含 Use1DegInD30ForDivLong 大小写）
    let flags: Vec<&str> = chart["__applied_flags"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    for expected in [
        "DivLongFromEndToo",
        "Use1DegInD30ForDivLong",
        "MandiInSaturnPortion",
        "GulikaInSaturnPortion",
        "TrueTajaka",
    ] {
        assert!(flags.contains(&expected), "missing flag {expected} in {flags:?}");
    }

    // 12 套大运完整行数核验（1,606 行）
    assert_eq!(chart["vedic"]["vimsottari"].as_array().unwrap().len(), 81);
    assert_eq!(chart["vedic"]["vimsottari_maha"].as_array().unwrap().len(), 9);
    assert_eq!(chart["vedic"]["ashtottari"].as_array().unwrap().len(), 64);
    let ext = &chart["vedic"]["extended_dasa"];
    for (key, expected_len) in [
        ("lagna_kendradi", 144),
        ("drigdasa", 144),
        ("shoola", 144),
        ("niryana_shoola", 144),
        ("vimsottari_tribhagi", 243),
        ("yogini", 192),
        ("moola", 81),
        ("kalachakra", 81),
        ("narayana", 144),
        ("sudasa", 144),
    ] {
        assert_eq!(
            ext[key].as_array().unwrap().len(),
            expected_len,
            "dasha {key} row count mismatch"
        );
        assert!(ext[format!("{key}_maha_sequence")].as_array().unwrap().len() >= 8);
    }

    // D150 非等分专表 56 个对象、Ashtakavarga SAV 总和 337、Bhava Bala 12 宫
    assert!(chart["vedic"]["nadyamsa"].as_object().unwrap().len() >= 56);
    let sav_sum: i64 = chart["vedic"]["ashtakavarga"]["samudhaya"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .sum();
    assert_eq!(sav_sum, 337);
    assert_eq!(
        chart["vedic"]["bhava_bala"]["houses"].as_array().unwrap().len(),
        12
    );

    // Rahu 与 Ketu 精确对冲 180°
    let pl = &chart["vedic"]["planet_longitudes"];
    let rahu = pl["Rahu"].as_f64().unwrap();
    let ketu = pl["Ketu"].as_f64().unwrap();
    assert!(ang_diff_arcsec((rahu + 180.0).rem_euclid(360.0), ketu) < 1e-6);

    // Kunda = (Lagna * 81) mod 360
    let lagna = pl["Lagna"].as_f64().unwrap();
    let kunda = pl["Kunda"].as_f64().unwrap();
    assert!(ang_diff_arcsec((lagna * 81.0).rem_euclid(360.0), kunda) < 1e-6);

    // 离线内嵌默认 INI 结果与磁盘 config/jhora.ini 完全一致
    let embedded = generate_chart_with_ini_str(&birth, None).unwrap();
    assert_eq!(
        chart["vedic"]["planet_longitudes"],
        embedded["vedic"]["planet_longitudes"]
    );
}

#[test]
fn arudha_node_flags_affect_arudha_output_and_iana_matches_offset() {
    let birth_iana = make_birth(
        "2020-07-01",
        "12:00:00",
        TimezoneSpec::Iana("America/New_York".into()),
        40.71,
        -74.0,
    );
    let birth_off = make_birth(
        "2020-07-01",
        "12:00:00",
        TimezoneSpec::OffsetHours(-4.0),
        40.71,
        -74.0,
    );
    let c_iana = generate_chart_with_ini_str(&birth_iana, None).unwrap();
    let c_off = generate_chart_with_ini_str(&birth_off, None).unwrap();
    assert_eq!(
        c_iana["vedic"]["planet_longitudes"],
        c_off["vedic"]["planet_longitudes"]
    );

    for (key, marker, enabled, disabled) in [
        ("NodesInArudhas", "A6", 188.27354, 250.08261),
        ("HousesFromNodesReversed", "A3", 278.27354, 104.37119),
    ] {
        let ini = DEFAULT_JHORA_INI.replace(&format!("{key}=1"), &format!("{key}=0"));
        let changed = generate_chart_with_ini_str(&birth_off, Some(&ini)).unwrap();
        for (chart, expected) in [(&c_off, enabled), (&changed, disabled)] {
            let actual = chart["vedic"]["aux_markers"][marker].as_f64().unwrap();
            assert!(
                ang_diff_arcsec(actual, expected) < 0.05,
                "{key} {marker}: {actual}"
            );
        }
    }
}

#[test]
fn mixed_pik_uses_the_stronger_sun_in_pisces() {
    let mut birth = make_birth(
        "2025-03-25",
        "12:00:00",
        TimezoneSpec::OffsetHours(8.0),
        39.9,
        116.4,
    );
    birth.include_extended_metrics = None;
    let chart = generate_chart_with_ini_str(&birth, None).unwrap();
    assert_eq!(chart["vedic"]["chara_karakas"]["PiK"], "Sun");
}

#[test]
fn non_parasara_drik_totals_and_house_order_match_python() {
    let birth = make_birth(
        "2025-03-22",
        "02:03:03",
        TimezoneSpec::OffsetHours(8.0),
        39.9,
        116.0 + 23.0 / 60.0,
    );
    let ini = DEFAULT_JHORA_INI.replace("AspectEvalAsPerParasara=1", "AspectEvalAsPerParasara=0");
    let chart = generate_chart_with_ini_str(&birth, Some(&ini)).unwrap();
    let drik = [-14.73, 3.69, -27.91, -14.03, -37.19, -14.46, -15.74];
    let totals = [
        369.443762, 363.928164, 468.238033, 375.766436, 311.016997, 556.299003, 293.234632,
    ];
    for p in 0..7 {
        let row = &chart["shadbala"][p.to_string()];
        assert_eq!(row["drik"], drik[p], "planet {p}");
        let total = row["virupas"].as_f64().unwrap();
        assert!((total - totals[p]).abs() < 0.001, "planet {p}: {total}");
    }
    let mut houses: Vec<_> = chart["vedic"]["bhava_bala"]["houses"]
        .as_array()
        .unwrap()
        .iter()
        .collect();
    let score = |h: &serde_json::Value| h["bhava_bala"].as_f64().unwrap();
    houses.sort_by(|a, b| score(a).total_cmp(&score(b)));
    let order: Vec<_> = houses
        .iter()
        .map(|h| h["house"].as_u64().unwrap())
        .collect();
    assert_eq!(order, [2, 3, 4, 1, 7, 8, 9, 10, 5, 12, 6, 11]);
}

#[cfg(feature = "backend-open")]
#[test]
fn bsp_metadata_and_scope_follow_the_open_file_even_after_failure() {
    use std::io::{Seek, SeekFrom, Write};

    let dir = repo_root().join("data").canonicalize().unwrap();
    let full = dir.join("de431_1800_2200.bsp");
    let mut birth = make_birth(
        "2025-03-22",
        "02:03:03",
        TimezoneSpec::OffsetHours(8.0),
        39.9,
        116.0 + 23.0 / 60.0,
    );
    birth.include_extended_metrics = None;
    let before = generate_chart_with_ini_str(&birth, None).unwrap();
    let metadata = &before["vedic"]["ephemeris"];
    assert_eq!(metadata["path"], full.to_str().unwrap());
    assert_eq!(
        metadata["required_files"],
        serde_json::json!(["de431_1800_2200.bsp"])
    );
    assert_eq!(metadata["data_release"], "DE431");

    let temp = std::env::temp_dir().join(format!("jhora-de431-{}.bsp", std::process::id()));
    let mut file = std::fs::File::create_new(&temp).unwrap();
    std::io::copy(&mut std::fs::File::open(&full).unwrap(), &mut file).unwrap();
    for (label, expected) in [("DE-0421LE-0421", "DE421"), ("UNKNOWN", "UNKNOWN")] {
        for index in 0..8 {
            file.seek(SeekFrom::Start(2048 + index * 40)).unwrap();
            file.write_all(label.as_bytes()).unwrap();
        }
        birth.ephemeris_path = Some(temp.to_string_lossy().into_owned());
        let error = generate_chart_with_ini_str(&birth, None).unwrap_err();
        assert!(error.to_string().contains(expected), "{error}");
        birth.ephemeris_path = None;
        let restored = generate_chart_with_ini_str(&birth, None).unwrap();
        assert_eq!(restored["vedic"]["ephemeris"], *metadata);

        birth.ephemeris_path = Some(temp.to_string_lossy().into_owned());
        birth.strict_ephemeris = Some(FlexBool::Bool(false));
        let custom = generate_chart_with_ini_str(&birth, None).unwrap();
        assert_eq!(custom["vedic"]["ephemeris"]["data_release"], expected);
        birth.strict_ephemeris = Some(FlexBool::Bool(true));
    }
    drop(file);
    birth.ephemeris_path = Some(dir.to_string_lossy().into_owned());
    let from_dir = generate_chart_with_ini_str(&birth, None).unwrap();
    assert_eq!(from_dir["vedic"]["ephemeris"]["path"], metadata["path"]);
    birth.ephemeris_path = None;
    let after = generate_chart_with_ini_str(&birth, None).unwrap();
    assert_eq!(after["vedic"]["ephemeris"], *metadata);
    std::fs::remove_file(temp).unwrap();
}

#[cfg(feature = "backend-open")]
#[test]
fn incomplete_bsp_coverage_is_reported_for_basic_and_extended_dasas() {
    let mut birth = make_birth(
        "2084-03-07",
        "02:03:03",
        TimezoneSpec::OffsetHours(8.0),
        39.9,
        116.0 + 23.0 / 60.0,
    );
    let error = generate_chart_with_ini_str(&birth, None)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("extended_dasa") && error.contains("覆盖范围"),
        "{error}"
    );
    birth.include_extended_metrics = Some(FlexBool::Bool(false));
    generate_chart_with_ini_str(&birth, None).unwrap();
    birth.date = "1800-07-22".into();
    let error = generate_chart_with_ini_str(&birth, None)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("所需区间") && error.contains("覆盖范围"),
        "{error}"
    );
}

#[test]
fn concurrent_generate_chart_calls_do_not_leak_state() {
    let b_modern = {
        let mut b = make_birth("2000-02-29", "12:00:00", TimezoneSpec::OffsetHours(8.0), 39.9, 116.4);
        b.jhora_compatibility = Some("MODERN".into());
        b.include_extended_metrics = Some(FlexBool::Bool(false));
        b
    };
    let b_trad = {
        let mut b = make_birth("2000-02-29", "12:00:00", TimezoneSpec::OffsetHours(8.0), 39.9, 116.4);
        b.jhora_profile = Some("traditional".into());
        b.include_extended_metrics = Some(FlexBool::Bool(false));
        b
    };
    let b_mean = {
        let mut b = make_birth("2000-02-29", "12:00:00", TimezoneSpec::OffsetHours(8.0), 39.9, 116.4);
        b.true_nodes = Some(FlexBool::Bool(false));
        b.include_extended_metrics = Some(FlexBool::Bool(false));
        b
    };

    let ref_modern = generate_chart_with_ini_str(&b_modern, None).unwrap();
    let ref_trad = generate_chart_with_ini_str(&b_trad, None).unwrap();
    let ref_mean = generate_chart_with_ini_str(&b_mean, None).unwrap();

    let handles: Vec<_> = (0..6)
        .map(|idx| {
            let (birth, expected) = match idx % 3 {
                0 => (b_modern.clone(), ref_modern["vedic"]["planet_longitudes"].clone()),
                1 => (b_trad.clone(), ref_trad["vedic"]["planet_longitudes"].clone()),
                _ => (b_mean.clone(), ref_mean["vedic"]["planet_longitudes"].clone()),
            };
            thread::spawn(move || {
                for _ in 0..3 {
                    let got = generate_chart_with_ini_str(&birth, None).unwrap();
                    assert_eq!(got["vedic"]["planet_longitudes"], expected);
                }
            })
        })
        .collect();

    for h in handles {
        h.join().unwrap();
    }
}
