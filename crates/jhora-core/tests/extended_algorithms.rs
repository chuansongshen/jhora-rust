//! 11 项新增排盘算法能力的端到端验证测试：
//! - 行星逆行：对照 `cases/` 下全部 97 份 JHora 8 原版文本导出逐盘逐星核验（97 盘 × 9 曜 = 873 条）；
//! - 对照 JHora 8 专表核对落宫、照射、燃烧、战争、两种 D1 Chara、Vimsottari PD 和选定换座时刻。
//! - 其余规则用既有星位、分盘和星历反算检验。样本范围见 fixtures/jhora8。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use jhora_core::analysis::{
    angular_separation, classify_d1_dignity, classify_varga_dignity, compute_bhava_houses,
    compute_combustion, compute_planet_motions, compute_planetary_war, signed_angle_diff,
    CombustionConfig, D1DignityTier, PlanetaryWarConfig, PlanetaryWarRule, VargaDignityTier,
};
use jhora_core::bala::ShadbalaPlanetEntry;
use jhora_core::dasa_ext::{
    chara_periods, CharaDashaMode, DashaYearSettings, YearAdvanceMode,
};
use jhora_core::planet_states::PLANETS;
use jhora_core::transit::{
    jupiter_activation_relation, saturn_activation_relation, TransitQuery,
};
use jhora_core::{
    compute_transit_report_with_ini_str, generate_chart, generate_chart_with_ini_str, BirthData,
    FlexBool, TimezoneSpec, DEFAULT_JHORA_INI,
};
use vedic_primitives::calendar::{BodyId, BodyPosition};
use vedic_primitives::constants::{DhasaYearDuration, MARS_ID, MERCURY_ID, SATURN_ID};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn make_birth(date: &str, time: &str, tz: f64, lat: f64, lon: f64) -> BirthData {
    BirthData {
        date: date.into(),
        time: time.into(),
        timezone: TimezoneSpec::OffsetHours(tz),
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

fn collect_main_case_txts(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            collect_main_case_txts(&p, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some("txt") {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !name.contains("-D150")
                && !name.contains("-Shadbala")
                && !name.contains("-Vimsottari")
                && !name.contains("说明")
            {
                out.push(p);
            }
        }
    }
}

fn month_number(name: &str) -> Option<u32> {
    match name {
        "January" => Some(1),
        "February" => Some(2),
        "March" => Some(3),
        "April" => Some(4),
        "May" => Some(5),
        "June" => Some(6),
        "July" => Some(7),
        "August" => Some(8),
        "September" => Some(9),
        "October" => Some(10),
        "November" => Some(11),
        "December" => Some(12),
        _ => None,
    }
}

fn parse_dms_coord(deg_s: &str, dir: &str, min_s: &str, sec_s: &str) -> f64 {
    let d: f64 = deg_s.parse().unwrap();
    let m: f64 = min_s.trim_end_matches('\'').parse().unwrap();
    let s: f64 = sec_s.trim_end_matches(&['"', ','][..]).parse().unwrap();
    let val = d + m / 60.0 + s / 3600.0;
    if dir == "W" || dir == "S" {
        -val
    } else {
        val
    }
}

struct ParsedJhoraCase {
    birth: BirthData,
    ini_path: PathBuf,
    retrograde_marks: BTreeMap<String, bool>,
}

fn parse_jhora_case_txt(path: &Path) -> ParsedJhoraCase {
    let text = std::fs::read_to_string(path).unwrap();
    let mut date_str = String::new();
    let mut time_str = String::new();
    let mut tz_hours = 0.0_f64;
    let mut lon = 0.0_f64;
    let mut lat = 0.0_f64;
    let mut altitude = 0.0_f64;
    let mut retrograde_marks = BTreeMap::new();
    let mut in_body = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if date_str.is_empty() && trimmed.starts_with("Date:") {
            let rest = trimmed.trim_start_matches("Date:").trim();
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let m = month_number(parts[0]).unwrap();
            let d: u32 = parts[1].trim_end_matches(',').parse().unwrap();
            let y: i32 = parts[2].parse().unwrap();
            date_str = format!("{y:04}-{m:02}-{d:02}");
        } else if time_str.is_empty() && trimmed.starts_with("Time:") {
            let rest = trimmed.trim_start_matches("Time:").trim();
            let parts: Vec<&str> = rest.split(':').collect();
            let h: u32 = parts[0].parse().unwrap();
            let m: u32 = parts[1].parse().unwrap();
            let s: u32 = parts[2].split('.').next().unwrap().parse().unwrap();
            time_str = format!("{h:02}:{m:02}:{s:02}");
        } else if trimmed.starts_with("Time Zone:") {
            let rest = trimmed.trim_start_matches("Time Zone:").trim();
            let parts: Vec<&str> = rest.split_whitespace().collect();
            let hms: Vec<&str> = parts[0].split(':').collect();
            let mag = hms[0].parse::<f64>().unwrap()
                + hms[1].parse::<f64>().unwrap() / 60.0
                + hms[2].parse::<f64>().unwrap() / 3600.0;
            tz_hours = if rest.contains("West") { -mag } else { mag };
        } else if trimmed.starts_with("Place:") {
            let rest = trimmed.trim_start_matches("Place:").trim();
            let parts: Vec<&str> = rest.split_whitespace().collect();
            lon = parse_dms_coord(parts[0], parts[1], parts[2], parts[3]);
            lat = parse_dms_coord(parts[4], parts[5], parts[6], parts[7]);
        } else if trimmed.starts_with("Altitude:") {
            let rest = trimmed.trim_start_matches("Altitude:").trim();
            if let Some(first) = rest.split_whitespace().next() {
                altitude = first.parse().unwrap_or(0.0);
            }
        } else if trimmed.starts_with("Body") && trimmed.contains("Longitude") {
            in_body = true;
        } else if in_body {
            if trimmed.is_empty() {
                if !retrograde_marks.is_empty() {
                    in_body = false;
                }
                continue;
            }
            if let Some(first_tok) = trimmed.split_whitespace().next() {
                if PLANETS.contains(&first_tok) && !retrograde_marks.contains_key(first_tok) {
                    // 仅取天体名称列（前 24 字符内），避免误匹配后续列
                    let prefix: String = line.chars().take(24).collect();
                    retrograde_marks.insert(first_tok.to_string(), prefix.contains("(R)"));
                }
            }
        }
    }

    assert_eq!(
        retrograde_marks.len(),
        9,
        "failed to parse 9 planets from {}",
        path.display()
    );

    let local_ini = path.parent().unwrap().join("jhora.ini");
    let ini_path = if local_ini.is_file() {
        local_ini
    } else {
        repo_root().join("config/jhora.ini")
    };

    let mut birth = make_birth(&date_str, &time_str, tz_hours, lat, lon);
    birth.altitude = altitude;
    birth.include_extended_metrics = Some(FlexBool::Bool(false));
    ParsedJhoraCase {
        birth,
        ini_path,
        retrograde_marks,
    }
}

/// 2. 行星逆行：对照 `cases/` 下全部 97 份 JHora 8 原版导出逐盘逐星核验。
#[test]
fn verify_02_retrograde_matches_all_97_local_jhora_cases() {
    let cases_dir = repo_root().join("cases");
    let mut files = Vec::new();
    collect_main_case_txts(&cases_dir, &mut files);
    assert_eq!(files.len(), 97, "expected 97 main JHora case txt files");

    let mut total_checks = 0usize;
    let mut five_planet_retro_true = 0usize;
    let mut five_planet_direct = 0usize;
    let mut mean_node_cases = 0usize;

    for file in &files {
        let parsed = parse_jhora_case_txt(file);
        let chart = generate_chart(&parsed.birth, Some(&parsed.ini_path))
            .unwrap_or_else(|e| panic!("generate_chart failed for {}: {e}", file.display()));
        let motions = &chart["vedic"]["planet_motions"];

        if chart["vedic"]["calculation_config"]["node_mode"] == "mean" {
            mean_node_cases += 1;
            assert!(
                motions["Rahu"]["speed_deg_per_day"].as_f64().unwrap() < 0.0,
                "mean node must be retrograde in {}",
                file.display()
            );
        }

        for &planet in &PLANETS {
            let expected_r = parsed.retrograde_marks[planet];
            let actual_jhora_r = motions[planet]["jhora_retrograde_mark"].as_bool().unwrap();
            let actual_is_retro = motions[planet]["is_retrograde"].as_bool().unwrap();
            let speed = motions[planet]["speed_deg_per_day"].as_f64().unwrap();
            assert!(speed.is_finite());

            assert_eq!(
                actual_jhora_r,
                expected_r,
                "retrograde mismatch in {} for {planet} (speed={speed:.6})",
                file.display()
            );

            if matches!(planet, "Sun" | "Moon") {
                assert!(!actual_is_retro && !expected_r);
                assert!(speed > 0.0);
            } else if matches!(planet, "Mars" | "Mercury" | "Jupiter" | "Venus" | "Saturn") {
                assert_eq!(actual_is_retro, expected_r);
                if expected_r {
                    five_planet_retro_true += 1;
                } else {
                    five_planet_direct += 1;
                }
            }
            total_checks += 1;
        }
    }

    assert_eq!(total_checks, 97 * 9);
    assert_eq!(five_planet_retro_true + five_planet_direct, 97 * 5);
    assert!(five_planet_retro_true > 100, "should exercise many retrograde cases");
    assert!(mean_node_cases >= 5);
}

/// 1. 行星实际落宫：验证等宫宫中点/宫起点模式、0°/360° 跨零点与真实盘面不变量。
#[test]
fn verify_01_bhava_houses_boundaries_and_real_chart() {
    // 跨白羊 0° 边界测试：Lagna = 5° Ar，宫头居中时 1 宫为 [350°, 20°)
    let mut synthetic = BTreeMap::new();
    synthetic.insert("Lagna".into(), 5.0);
    synthetic.insert("Sun".into(), 355.0); // 整宫 12 宫（Pi），等宫居中实际落 1 宫
    synthetic.insert("Moon".into(), 21.0); // 整宫 1 宫（Ar），等宫居中实际落 2 宫
    synthetic.insert("Mars".into(), 349.9); // 实际落 12 宫

    let mid = compute_bhava_houses(5.0, &synthetic, true);
    assert!((mid.boundaries[0].start - 350.0).abs() < 1e-12);
    assert!((mid.boundaries[0].end - 20.0).abs() < 1e-12);
    assert_eq!(mid.planet_houses["Sun"].house, 1);
    assert_eq!(mid.planet_houses["Sun"].rasi_house, 12);
    assert!(mid.planet_houses["Sun"].shifted);
    assert!((mid.planet_houses["Sun"].offset_from_cusp - (-10.0)).abs() < 1e-12);
    assert_eq!(mid.planet_houses["Moon"].house, 2);
    assert_eq!(mid.planet_houses["Moon"].rasi_house, 1);
    assert_eq!(mid.planet_houses["Mars"].house, 12);

    // 真实 case21 核验：所有行星距对应宫中点 <= 15° 且完整落入 house_occupants
    let birth = make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);
    let chart = generate_chart_with_ini_str(&birth, None).unwrap();
    let bh = &chart["vedic"]["bhava_houses"];
    assert_eq!(bh["cusps_in_middle"], true);
    assert_eq!(bh["boundaries"].as_array().unwrap().len(), 12);

    let mut occupant_count = 0usize;
    for h in 1..=12 {
        occupant_count += bh["house_occupants"][h.to_string()].as_array().unwrap().len();
    }
    assert_eq!(occupant_count, 9);
    // 原版 Houses 表，按日、月、火、水、木、金、土、罗、计排列。
    for (p, expected_house) in PLANETS.into_iter().zip([1, 9, 5, 1, 3, 1, 1, 1, 7]) {
        let entry = &bh["planet_houses"][p];
        let house = entry["house"].as_u64().unwrap() as usize;
        let offset = entry["offset_from_cusp"].as_f64().unwrap();
        assert_eq!(house, expected_house, "{p}");
        assert!(offset.abs() <= 15.0 + 1e-9, "{p}: offset={offset}");
    }
}

/// 3. Graha Drishti：验证整宫照射关系、反向索引一致性，并用连续照射矩阵交叉还原 JHora 8 DrigBala。
#[test]
fn verify_03_graha_drishti_and_jhora_drigbala_consistency() {
    let birth = make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);
    let chart = generate_chart_with_ini_str(&birth, None).unwrap();
    let gd = &chart["vedic"]["graha_drishti"];

    // 校验特殊照射条数
    assert_eq!(gd["by_planet"]["Sun"]["aspected_signs"].as_array().unwrap().len(), 1);
    assert_eq!(gd["by_planet"]["Mars"]["aspected_signs"].as_array().unwrap().len(), 3);
    assert_eq!(gd["by_planet"]["Jupiter"]["aspected_signs"].as_array().unwrap().len(), 3);
    assert_eq!(gd["by_planet"]["Saturn"]["aspected_signs"].as_array().unwrap().len(), 3);
    assert_eq!(gd["by_planet"]["Rahu"]["aspected_signs"].as_array().unwrap().len(), 3);

    // 正向 aspected_planets 与反向 planet_aspected_by 严格对称
    let mut forward_pairs = BTreeSet::new();
    for &p in &PLANETS {
        for item in gd["by_planet"][p]["aspected_planets"].as_array().unwrap() {
            forward_pairs.insert((
                item["from"].as_str().unwrap().to_string(),
                item["to"].as_str().unwrap().to_string(),
                item["house_from_planet"].as_u64().unwrap(),
            ));
        }
    }
    let mut reverse_pairs = BTreeSet::new();
    for &p in &PLANETS {
        for item in gd["planet_aspected_by"][p].as_array().unwrap() {
            reverse_pairs.insert((
                item["from"].as_str().unwrap().to_string(),
                item["to"].as_str().unwrap().to_string(),
                item["house_from_planet"].as_u64().unwrap(),
            ));
        }
    }
    assert_eq!(forward_pairs, reverse_pairs);
    assert!(!forward_pairs.is_empty());

    // 交叉验证：连续 Parasara 照射矩阵还原 case21-Shadbala.txt 的七曜 DrigBala
    // case21 中 Sun=6Pi29, Moon=7Sc58（满月后角距 241.5° ∈ [90,270] => 吉星），
    // Mercury 同宫有 Sun/Rahu/Venus => 净分 < 0 => 凶星；Jupiter/Venus 为吉星。
    let benefics = ["Moon", "Jupiter", "Venus"];
    let malefics = ["Sun", "Mars", "Mercury", "Saturn"];
    let matrix = &gd["parasara_virupa_matrix"];
    let jhora_case21_drig = [3.20, -13.65, -7.39, 1.24, -5.53, 2.13, 4.02];

    for (idx, &target) in PLANETS[..7].iter().enumerate() {
        let mut ben_sum = 0.0;
        let mut mal_sum = 0.0;
        for &src in &benefics {
            if src != target {
                ben_sum += matrix[src][target].as_f64().unwrap();
            }
        }
        for &src in &malefics {
            if src != target {
                mal_sum += matrix[src][target].as_f64().unwrap();
            }
        }
        let recomputed_drik = (ben_sum - mal_sum) / 4.0;
        let engine_drik = chart["shadbala"][idx.to_string()]["drik"].as_f64().unwrap();
        assert!(
            (recomputed_drik - engine_drik).abs() < 1e-9,
            "{target}: {recomputed_drik} vs {engine_drik}"
        );
        assert!(
            (recomputed_drik - jhora_case21_drig[idx]).abs() < 0.02,
            "{target}: {recomputed_drik} vs JHora {}",
            jhora_case21_drig[idx]
        );
    }
}

#[test]
fn jhora_d1_aspect_percentages() {
    // D-1 对 D-1，原表一行是受照对象，九列依次为施照星。略去自身。
    let default = "待验收/默认";
    for (path, config, reference) in [
        (
            "待验收/默认/case21.txt",
            default,
            include_str!("fixtures/jhora8/case21-Aspects.txt"),
        ),
        (
            "待验收/盲测/case40.txt",
            default,
            include_str!("fixtures/jhora8/case40-Aspects.txt"),
        ),
        (
            "第三轮/B/case96.txt",
            "第三轮/B",
            include_str!("fixtures/jhora8/case96-Aspects.txt"),
        ),
    ] {
        let case = parse_jhora_case_txt(&repo_root().join("cases").join(path));
        let ini = repo_root().join(format!("cases/{config}/jhora.ini"));
        let chart = generate_chart(&case.birth, Some(&ini)).unwrap();
        let gd = &chart["vedic"]["graha_drishti"];
        let matrix = &gd["parasara_virupa_matrix"];
        assert_eq!(reference.lines().count(), 10);
        for line in reference.lines() {
            let mut fields = line.split_whitespace();
            let target = fields.next().unwrap();
            for source in PLANETS {
                let pct = fields.next().unwrap();
                if source == target {
                    continue;
                }
                let expected = if pct == "-" {
                    0.0
                } else {
                    pct.parse::<f64>().unwrap()
                };
                let actual = matrix[source][target].as_f64().unwrap() * 100.0 / 60.0;
                assert!(
                    (actual - expected).abs() <= 0.005,
                    "{path} {source} -> {target} {actual} vs {pct}"
                );
            }
        }
        for source in PLANETS {
            for item in gd["by_planet"][source]["aspected_planets"]
                .as_array()
                .unwrap()
            {
                assert_eq!(
                    item["parasara_virupas"],
                    matrix[source][item["to"].as_str().unwrap()]
                );
            }
        }
    }
}

/// 4. 燃烧判定：边界阈值（顺/逆行）与真实样本 case21、case96 验证。
#[test]
fn verify_04_combustion_thresholds_and_real_cases() {
    // 精确边界验证：每颗可燃烧行星在 threshold - 0.01° 与 threshold + 0.01°
    let specs: &[(&str, bool, f64)] = &[
        ("Moon", false, 12.0),
        ("Mars", false, 17.0),
        ("Mercury", false, 14.0),
        ("Mercury", true, 12.0),
        ("Jupiter", false, 11.0),
        ("Venus", false, 10.0),
        ("Venus", true, 8.0),
        ("Saturn", false, 15.0),
    ];
    let cfg = CombustionConfig::default();
    for &(planet, retro, th) in specs {
        for (delta, expected) in [(-0.01, true), (0.01, false)] {
            let mut lons = BTreeMap::new();
            let mut states = BTreeMap::new();
            for &p in &PLANETS {
                let lon = if p == "Sun" {
                    100.0
                } else if p == planet {
                    100.0 + th + delta
                } else {
                    250.0
                };
                let speed = if p == planet && retro { -0.5 } else { 0.5 };
                lons.insert(p.to_string(), lon);
                states.insert(p.to_string(), [lon, 0.0, 1.0, speed, 0.0, 0.0]);
            }
            let motions = compute_planet_motions(&states);
            let comb = compute_combustion(&lons, &motions, &cfg);
            assert_eq!(
                comb[planet].is_combust, expected,
                "{planet} retro={retro} dist={}",
                th + delta
            );
        }
    }

    // 真实 case21：Sun=6Pi29, Venus(R)=11Pi31(距 5.03° <= 8° 燃烧且 JHora 也燃烧),
    // 逆行水星日距 8.59°，在经典 12° 以内、原版 6° 以外。豁免开关另用日距 1.65° 的样本核对。
    let b21 = make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);
    let c21 = generate_chart_with_ini_str(&b21, None).unwrap();
    let comb21 = &c21["vedic"]["combustion"];
    assert_eq!(comb21["Venus"]["is_combust"], true);
    assert_eq!(comb21["Venus"]["is_combust_jhora"], true);
    assert_eq!(comb21["Mercury"]["is_combust"], true);
    assert_eq!(comb21["Mercury"]["is_combust_jhora"], false);
    assert_eq!(comb21["Saturn"]["is_combust"], true); // 29Aq57 vs 6Pi29 -> 6.54° <= 15°
    assert_eq!(comb21["Saturn"]["is_combust_jhora"], false);

    // 真实 case96：Sun=6Sg55, Mercury(直)=7Sg36(距 0.69° -> deep_combust)
    let b96 = make_birth(
        "2020-12-20",
        "23:17:29",
        -9.0,
        61.0 + 13.0 / 60.0 + 5.0 / 3600.0,
        -(149.0 + 54.0 / 60.0 + 1.0 / 3600.0),
    );
    let c96 = generate_chart_with_ini_str(&b96, None).unwrap();
    assert_eq!(c96["vedic"]["combustion"]["Mercury"]["is_deep_combust"], true);
    assert_eq!(c96["vedic"]["combustion"]["Mercury"]["severity"], "deep_combust");
    assert_eq!(c96["vedic"]["combustion"]["Mercury"]["is_combust_jhora"], true);
}

#[test]
fn jhora_combustion_six_degree_boundary_and_special_rule() {
    let b_ini = repo_root().join("cases/第三轮/B/jhora.ini");
    let default_ini = repo_root().join("cases/待验收/默认/jhora.ini");
    // 北京，UTC+8。每行最后五列为原版火、水、木、金、土的 Combust 标记。
    for line in include_str!("fixtures/jhora8/Combust.txt").lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        assert_eq!(fields.len(), 8);
        let ini = match fields[0] {
            "B" => &b_ini,
            "D" => &default_ini,
            _ => panic!("unknown config in {line}"),
        };
        let mut birth = make_birth(fields[1], fields[2], 8.0, 39.9, 116.0 + 23.0 / 60.0);
        birth.include_extended_metrics = Some(FlexBool::Bool(false));
        let chart = generate_chart(&birth, Some(ini)).unwrap();
        let table = &chart["vedic"]["combustion"];
        for (p, mark) in PLANETS[MARS_ID..=SATURN_ID].iter().zip(&fields[3..]) {
            assert!(matches!(*mark, "Yes" | "-"));
            assert_eq!(table[*p]["is_combust_jhora"], *mark == "Yes", "{p} {line}");
        }
    }
}

// JHora 8 的 Wins 和 Loses 两列独立。case40 中土星两列都为 Yes。
fn check_war_table(chart: &serde_json::Value, wins: &[&str], losses: &[&str]) {
    let table = &chart["vedic"]["planetary_war_jhora"];
    assert_eq!(table.as_object().unwrap().len(), PLANETS.len());
    for planet in PLANETS {
        assert_eq!(
            table[planet]["wins"],
            wins.contains(&planet),
            "{planet} wins"
        );
        assert_eq!(
            table[planet]["loses"],
            losses.contains(&planet),
            "{planet} loses"
        );
    }
}

/// 5. 行星战争：原版九曜汇总、五星明细、跨 0° 边界及 Shadbala 六力破平。
#[test]
fn verify_05_planetary_war_real_cases_and_tiebreak() {
    // 真实案例 1：case96（2020-12-20 木土大合，Jupiter 7Cp23'27" vs Saturn 7Cp26'13"，差 0.046°）
    let b96 = make_birth(
        "2020-12-20",
        "23:17:29",
        -9.0,
        61.0 + 13.0 / 60.0 + 5.0 / 3600.0,
        -(149.0 + 54.0 / 60.0 + 1.0 / 3600.0),
    );
    let b_ini = repo_root().join("cases/第三轮/B/jhora.ini");
    let c96 = generate_chart(&b96, Some(&b_ini)).unwrap();
    check_war_table(&c96, &["Mercury", "Saturn"], &["Sun", "Jupiter"]);
    let wars96 = c96["vedic"]["planetary_war"].as_array().unwrap();
    assert_eq!(wars96.len(), 1);
    assert_eq!(wars96[0]["planet_a"], "Jupiter");
    assert_eq!(wars96[0]["planet_b"], "Saturn");
    assert!((wars96[0]["separation_deg"].as_f64().unwrap() - 0.0461).abs() < 0.002);
    assert_eq!(wars96[0]["winner"], "Saturn");
    assert_eq!(wars96[0]["loser"], "Jupiter");
    assert_eq!(wars96[0]["winner_by_longitude"], "Saturn");
    assert_eq!(wars96[0]["decided_by"], "longitude");

    // 木星越过土星后，黄纬仍偏南，原版的胜者已变为木星。
    let later = make_birth("2020-12-22", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);
    let chart = generate_chart(&later, Some(&b_ini)).unwrap();
    check_war_table(&chart, &["Jupiter"], &["Saturn"]);
    let pair = &chart["vedic"]["planetary_war"][0];
    assert_eq!(pair["winner_by_latitude"], "Saturn");
    assert_eq!(pair["winner"], "Jupiter");

    let default_ini = repo_root().join("cases/待验收/默认/jhora.ini");
    let sample = |path: &str, ini: &Path| {
        let case = parse_jhora_case_txt(&repo_root().join(path));
        generate_chart(&case.birth, Some(ini)).unwrap()
    };
    let c40 = sample("cases/待验收/盲测/case40.txt", &default_ini);
    check_war_table(&c40, &["Mercury", "Saturn"], &["Sun", "Saturn"]);
    let c86 = sample("cases/第三轮/B/case86.txt", &b_ini);
    check_war_table(&c86, &["Saturn"], &["Mars"]);
    for (chart, a, b) in [(&c40, "Mercury", "Saturn"), (&c86, "Mars", "Saturn")] {
        let wars = chart["vedic"]["planetary_war"].as_array().unwrap();
        assert_eq!(wars.len(), 1);
        assert_eq!(wars[0]["planet_a"], a);
        assert_eq!(wars[0]["planet_b"], b);
    }
    let c21 = sample("cases/待验收/默认/case21.txt", &default_ini);
    check_war_table(&c21, &[], &[]);
    let c88 = sample("cases/第三轮/B/case88.txt", &b_ini);
    check_war_table(&c88, &["Rahu"], &["Sun"]);
    let eclipse = make_birth("2025-03-29", "18:58:00", 8.0, 39.9, 116.0 + 23.0 / 60.0);
    let chart = generate_chart(&eclipse, Some(&b_ini)).unwrap();
    check_war_table(&chart, &["Sun"], &["Moon"]);

    // 跨白羊 0° 边界（359.8° vs 0.2°，角距 0.4° <= 1.0°）+ 六力破平 + 非五星不参战
    let mut lons = BTreeMap::new();
    let mut states = BTreeMap::new();
    lons.insert("Sun".into(), 359.85); // 日月和交点不列入五星明细
    lons.insert("Moon".into(), 359.86);
    lons.insert("Mars".into(), 359.80);
    lons.insert("Mercury".into(), 0.20); // 与火星跨 0° 差 0.4°
    lons.insert("Jupiter".into(), 120.00);
    lons.insert("Venus".into(), 200.00);
    lons.insert("Saturn".into(), 120.00001); // 与木星差 1e-5° < 1e-4° 触发六力破平
    lons.insert("Rahu".into(), 120.00);
    lons.insert("Ketu".into(), 300.00);
    for &p in &PLANETS {
        let lat = if p == "Mercury" { 1.2 } else { 0.1 };
        states.insert(p.to_string(), [lons[p], lat, 1.0, 0.5, 0.0, 0.0]);
    }
    let motions = compute_planet_motions(&states);
    let mk_sb = |rupas: f64| ShadbalaPlanetEntry {
        sthana: 0.0,
        kaala: 0.0,
        dig: 0.0,
        chesta: 0.0,
        cheshta_bala: 0.0,
        naisargika: 0.0,
        drik: 0.0,
        rupas: rupas * 60.0,
        virupas: rupas * 60.0,
        in_rupas: rupas,
        strength: 1.0,
        strength_percent: 100.0,
        ishta_phala: 0.0,
        kashta_phala: 0.0,
    };
    let mut sb = BTreeMap::new();
    sb.insert(MARS_ID, mk_sb(6.0));
    sb.insert(MERCURY_ID, mk_sb(7.0));
    sb.insert(4, mk_sb(6.1)); // Jupiter
    sb.insert(SATURN_ID, mk_sb(7.4)); // Saturn 六力更高

    let wars = compute_planetary_war(&lons, &motions, &sb, &PlanetaryWarConfig::default());
    assert_eq!(wars.len(), 2);
    // 跨零点，水星在黄经增加方向领先 0.4°。
    assert_eq!(wars[0].planet_a, "Mars");
    assert_eq!(wars[0].planet_b, "Mercury");
    assert!((wars[0].separation_deg - 0.4).abs() < 1e-9);
    assert_eq!(wars[0].winner, "Mercury");
    assert_eq!(wars[0].winner_by_latitude, "Mercury");
    // 木土平局由六力破平，土星胜
    assert_eq!(wars[1].planet_a, "Jupiter");
    assert_eq!(wars[1].planet_b, "Saturn");
    assert_eq!(wars[1].winner, "Saturn");
    assert_eq!(wars[1].decided_by, "shadbala_tiebreak");

    let lower = PlanetaryWarConfig {
        primary_rule: PlanetaryWarRule::LowerLongitude,
        ..PlanetaryWarConfig::default()
    };
    let wars_lower = compute_planetary_war(&lons, &motions, &sb, &lower);
    assert_eq!(wars_lower[0].winner, "Mars");
    assert_eq!(wars_lower[0].winner_by_longitude, "Mars");

    let lat_cfg = PlanetaryWarConfig {
        primary_rule: PlanetaryWarRule::NorthernLatitude,
        ..PlanetaryWarConfig::default()
    };
    let wars_lat = compute_planetary_war(&lons, &motions, &sb, &lat_cfg);
    assert_eq!(wars_lat[0].winner, "Mercury");
    assert_eq!(wars_lat[0].decided_by, "latitude");
}

/// 6. 尊贵度：验证 D1 九档全部可达、分盘六档覆盖 23 套分盘，并核对真实案例 case96。
#[test]
fn verify_06_dignity_nine_d1_tiers_and_six_varga_tiers() {
    // 构造场景验证全部 9 档 D1 尊贵度均精确可达
    let mut seen_d1 = BTreeSet::new();
    let d1_signs_friend_setup = [0usize, 1, 2, 3, 4, 5, 6, 7, 8];
    // 太阳（主 Leo=4，旺 Ar=0，落 Li=6；友=月/火/木，中=水，敌=金/土）
    // 临时友距太阳为第 2,3,4,10,11,12 宫；临时敌为第 1,5,6,7,8,9 宫
    let samples = [
        (0, 10.0, d1_signs_friend_setup, D1DignityTier::Exalted), // Sun Ar 10°
        (0, 130.0, d1_signs_friend_setup, D1DignityTier::Moolatrikona), // Sun Le 10°
        (0, 145.0, d1_signs_friend_setup, D1DignityTier::OwnSign), // Sun Le 25°
        (0, 190.0, d1_signs_friend_setup, D1DignityTier::Debilitated), // Sun Li 10°
        // Sun in Cn(3), Moon in Ta(1) -> dist=(1+12-3)%12=10(临时友+1) + 自然友(3) = 4 大友
        (0, 95.0, [3, 1, 0, 0, 0, 0, 0, 0, 0], D1DignityTier::GreatFriend),
        // Sun in Ge(2), Mercury in Ta(1) -> dist=11(临时友+1) + 自然中(2) = 3 友
        (0, 65.0, [2, 0, 0, 1, 0, 0, 0, 0, 0], D1DignityTier::Friend),
        // Sun in Cn(3), Moon in Cn(3) -> dist=0(临时敌-1) + 自然友(3) = 2 中
        (0, 95.0, [3, 3, 0, 0, 0, 0, 0, 0, 0], D1DignityTier::Neutral),
        // Sun in Ge(2), Mercury in Ge(2) -> dist=0(临时敌-1) + 自然中(2) = 1 敌
        (0, 65.0, [2, 0, 0, 2, 0, 0, 0, 0, 0], D1DignityTier::Enemy),
        // Sun in Cp(9), Saturn in Cp(9) -> dist=0(临时敌-1) + 自然敌(1) = 0 大敌
        (0, 275.0, [9, 0, 0, 0, 0, 0, 9, 0, 0], D1DignityTier::GreatEnemy),
    ];
    for (p, lon, signs, expected) in samples {
        let entry = classify_d1_dignity(p, lon, &signs);
        assert_eq!(entry.tier, expected);
        seen_d1.insert(entry.rank);
    }
    assert_eq!(seen_d1.len(), 9, "all 9 D1 tiers must be reachable");

    // 分盘六档全部可达
    let mut seen_varga = BTreeSet::new();
    for (sign, expected) in [
        (0, VargaDignityTier::Exalted),     // Sun in Ar
        (4, VargaDignityTier::OwnSign),     // Sun in Le
        (3, VargaDignityTier::Friend),      // Sun in Cn (Moon)
        (2, VargaDignityTier::Neutral),     // Sun in Ge (Mercury)
        (9, VargaDignityTier::Enemy),       // Sun in Cp (Saturn)
        (6, VargaDignityTier::Debilitated), // Sun in Li
    ] {
        let entry = classify_varga_dignity(0, sign, &d1_signs_friend_setup);
        assert_eq!(entry.tier, expected);
        seen_varga.insert(entry.rank);
    }
    assert_eq!(seen_varga.len(), 6, "all 6 divisional tiers must be reachable");

    // 真实 case96 核验
    let b96 = make_birth(
        "2020-12-20",
        "23:17:29",
        -9.0,
        61.0 + 13.0 / 60.0 + 5.0 / 3600.0,
        -(149.0 + 54.0 / 60.0 + 1.0 / 3600.0),
    );
    let c96 = generate_chart_with_ini_str(&b96, None).unwrap();
    let dig = &c96["vedic"]["dignity"];
    assert_eq!(dig["d1"]["Mars"]["tier"], "Moolatrikona"); // Mars 0Ar02
    assert_eq!(dig["d1"]["Jupiter"]["tier"], "Debilitated"); // Jupiter 7Cp23
    assert_eq!(dig["d1"]["Saturn"]["tier"], "OwnSign"); // Saturn 7Cp26
    assert_eq!(dig["vargas"].as_object().unwrap().len(), 23);
    assert_eq!(dig["vargas"]["D9"]["Mars"]["tier"], "OwnSign"); // D9 Ar
    assert_eq!(dig["vargas"]["D9"]["Jupiter"]["tier"], "OwnSign"); // D9 Pi
}

/// 7 & 8. Vargottama 与 Karakamsha：对照 case21.txt 与 case96.txt 原版 Rasi/Navamsa/AK 核验。
#[test]
fn verify_07_and_08_vargottama_and_karakamsha_against_local_cases() {
    // case21: Mars (Ge/Ge) 是唯一 Vargottama；AK=Saturn (D9=Ge)，Lagna=Pi => Karakamsha 在第 4 宫
    let b21 = make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);
    let c21 = generate_chart_with_ini_str(&b21, None).unwrap();
    assert_eq!(
        c21["vedic"]["vargottama"]["vargottama_list"],
        serde_json::json!(["Mars"])
    );
    let km21 = &c21["vedic"]["karakamsha"];
    assert_eq!(km21["atmakaraka"], "Saturn");
    assert_eq!(km21["karakamsha_sign"], "Ge");
    assert_eq!(km21["house_from_d1_lagna"], 4);
    assert_eq!(km21["d1_planets_from_karakamsha"]["Mars"], 1);
    assert_eq!(km21["d9_planets_from_karakamsha"]["Saturn"], 1);
    assert_eq!(km21["d9_planets_from_karakamsha"]["Mars"], 1);

    // case96: Mars (Ar/Ar) 与 Venus (Sc/Sc) 为 Vargottama；AK=Moon (D9=Ge)，Lagna=Le => 第 11 宫
    let b96 = make_birth(
        "2020-12-20",
        "23:17:29",
        -9.0,
        61.0 + 13.0 / 60.0 + 5.0 / 3600.0,
        -(149.0 + 54.0 / 60.0 + 1.0 / 3600.0),
    );
    let c96 = generate_chart_with_ini_str(&b96, None).unwrap();
    assert_eq!(
        c96["vedic"]["vargottama"]["vargottama_list"],
        serde_json::json!(["Mars", "Venus"])
    );
    let km96 = &c96["vedic"]["karakamsha"];
    assert_eq!(km96["atmakaraka"], "Moon");
    assert_eq!(km96["karakamsha_sign"], "Ge");
    assert_eq!(km96["house_from_d1_lagna"], 11);
}

/// 9. Vimshottari PD（第三级运期）：验证 729 段连续性、120 年总和及与主期/子期严格对齐。
#[test]
fn verify_09_vimsottari_pd_continuity_and_maha_antara_alignment() {
    for profile in ["ini", "traditional"] {
        let mut birth = make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);
        birth.jhora_profile = Some(profile.into());
        let chart = generate_chart_with_ini_str(&birth, None).unwrap();

        let pds = chart["vedic"]["vimsottari_pd"].as_array().unwrap();
        let ads = chart["vedic"]["vimsottari"].as_array().unwrap();
        let mds = chart["vedic"]["vimsottari_maha"].as_array().unwrap();

        assert_eq!(pds.len(), 729);

        // 总时长精确等于 120 年
        let total_years: f64 = pds.iter().map(|r| r["duration_years"].as_f64().unwrap()).sum();
        assert!((total_years - 120.0).abs() < 1e-10, "profile={profile}: {total_years}");

        // 全程无缝衔接
        for i in 0..728 {
            assert_eq!(
                pds[i]["end_timestamp"], pds[i + 1]["start_timestamp"],
                "gap at PD index {i} ({profile})"
            );
            assert!(pds[i]["duration_days"].as_f64().unwrap() > 0.0);
        }

        // 与全部 9 段主运秒级起止严格同秒对齐
        for m in 0..9 {
            assert_eq!(pds[m * 81]["maha"], mds[m]["maha"]);
            assert_eq!(pds[m * 81]["start_timestamp"], mds[m]["start"]);
            assert_eq!(pds[m * 81 + 80]["end_timestamp"], mds[m]["end"]);
        }

        // 与全部 81 段子运（AD）日期与时长严格对齐，且每段 AD 首位 PD 等于 AD 主星
        for a in 0..81 {
            assert_eq!(pds[a * 9]["maha"], ads[a]["maha"]);
            assert_eq!(pds[a * 9]["antara"], ads[a]["antara"]);
            assert_eq!(pds[a * 9]["pratyantara"], ads[a]["antara"]);
            assert_eq!(pds[a * 9]["start"], ads[a]["start"]);
            let ad_pd_sum: f64 = pds[a * 9..(a + 1) * 9]
                .iter()
                .map(|r| r["duration_years"].as_f64().unwrap())
                .sum();
            let ad_dur = ads[a]["duration_years"].as_f64().unwrap();
            assert!((ad_pd_sum - ad_dur).abs() < 1e-11);
        }
    }
}

#[test]
fn jhora_vimsottari_boundaries_match_with_and_without_pd() {
    let b_ini = repo_root().join("cases/第三轮/B/jhora.ini");
    let default_ini = repo_root().join("cases/待验收/默认/jhora.ini");
    let case96 = parse_jhora_case_txt(&repo_root().join("cases/第三轮/B/case96.txt"));
    for (mut birth, ini, maha, antara, expected) in [
        (
            case96.birth,
            &b_ini,
            "Jup",
            "Moon",
            include_str!("fixtures/jhora8/96-Jup-Moon.txt"),
        ),
        (
            make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0),
            &default_ini,
            "Sat",
            "Ket",
            include_str!("fixtures/jhora8/21-Sat-Ket.txt"),
        ),
        (
            make_birth("2025-03-20", "07:19:00", 8.0, 39.9, 116.0 + 23.0 / 60.0),
            &b_ini,
            "Jup",
            "Sun",
            include_str!("fixtures/jhora8/mid-Jup-Sun.txt"),
        ),
    ] {
        birth.include_extended_metrics = Some(FlexBool::Bool(false));
        let basic = generate_chart(&birth, Some(ini)).unwrap();
        assert!(basic["vedic"].get("vimsottari_pd").is_none());
        birth.include_extended_metrics = Some(FlexBool::Bool(true));
        let full = generate_chart(&birth, Some(ini)).unwrap();
        let v = &full["vedic"];
        assert_eq!(basic["vedic"]["vimsottari"], v["vimsottari"]);
        assert_eq!(basic["vedic"]["vimsottari_maha"], v["vimsottari_maha"]);
        let ad = v["vimsottari"]
            .as_array()
            .unwrap()
            .iter()
            .position(|r| r["maha"] == maha && r["antara"] == antara)
            .unwrap();
        let pds = &v["vimsottari_pd"].as_array().unwrap()[ad * 9..ad * 9 + 9];
        assert_eq!(expected.lines().count(), pds.len());
        for (pd, line) in pds.iter().zip(expected.lines()) {
            let mut fields = line.split_whitespace();
            assert_eq!(pd["pratyantara"], fields.next().unwrap());
            for key in ["start", "end"] {
                let timestamp = fields.next().unwrap();
                assert_eq!(pd[key], &timestamp[..10]);
                let parse = |s: &str| {
                    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap()
                };
                let actual = pd[format!("{key}_timestamp")].as_str().unwrap();
                assert!(
                    (parse(actual) - parse(timestamp)).num_seconds().abs() <= 1,
                    "{line} vs {actual}"
                );
            }
        }
        assert_eq!(v["vimsottari"][ad]["start"], pds[0]["start"]);
        if antara == "Sun" {
            assert_eq!(pds[0]["start_timestamp"], "2132-06-25T00:00:00");
        }
    }
}

// 原版 B 组。每行依次为主运、起日、年数、已展开的 Parasara 及 K.N. Rao 子运顺序。
#[test]
fn jhora_chara_d1_cycles_and_antardasas() {
    for (id, expected) in [
        (81, include_str!("fixtures/jhora8/case81-Chara.txt")),
        (86, include_str!("fixtures/jhora8/case86-Chara.txt")),
        (96, include_str!("fixtures/jhora8/case96-Chara.txt")),
    ] {
        let mut case =
            parse_jhora_case_txt(&repo_root().join(format!("cases/第三轮/B/case{id}.txt")));
        case.birth.include_extended_metrics = Some(FlexBool::Bool(true));
        let chart = generate_chart(&case.birth, Some(&case.ini_path)).unwrap();
        let ext = &chart["vedic"]["extended_dasa"];
        for (table, count, order_col) in [("chara", 24, 3), ("chara_kn_rao", 12, 4)] {
            let rows = ext[table].as_array().unwrap();
            assert_eq!(rows.len(), count * 12);
            assert_eq!(expected.lines().count(), 24);
            assert_eq!(
                ext[format!("{table}_maha_sequence")]
                    .as_array()
                    .unwrap()
                    .len(),
                count
            );
            for (i, line) in expected.lines().take(count).enumerate() {
                let fields: Vec<_> = line.split_whitespace().collect();
                let group = &rows[i * 12..i * 12 + 12];
                let context = format!("case{id} {table} #{i} {line}");
                assert_eq!(group[0]["maha"], fields[0], "{context}");
                assert_eq!(group[0]["start"], fields[1], "{context}");
                let years: f64 = fields[2].parse().unwrap();
                for row in group {
                    assert_eq!(row["maha"], fields[0]);
                    assert_eq!(row["duration_years"], years / 12.0, "{context}");
                }
                if let Some(order) = fields.get(order_col) {
                    let actual: String = group
                        .iter()
                        .map(|r| r["antara"].as_str().unwrap())
                        .collect();
                    assert_eq!(actual, *order, "{context}");
                }
            }
        }
    }
}

#[test]
fn jhora_chara_co_lords_and_exaltation_exception() {
    // 双主星的选择会改变首轮年数。切换默认配置时只调整 Parasara 旺落。
    for (id, config, sign, para, rao) in [
        (83, "第三轮/B", "Aq", 6, 3),
        (87, "第三轮/B", "Sc", 6, 4),
        (87, "待验收/默认", "Sc", 5, 4),
        (93, "第三轮/B", "Sc", 11, 2),
    ] {
        let mut case =
            parse_jhora_case_txt(&repo_root().join(format!("cases/第三轮/B/case{id}.txt")));
        case.birth.include_extended_metrics = Some(FlexBool::Bool(true));
        let ini = repo_root().join(format!("cases/{config}/jhora.ini"));
        let chart = generate_chart(&case.birth, Some(&ini)).unwrap();
        for (table, years) in [("chara", para), ("chara_kn_rao", rao)] {
            let rows = chart["vedic"]["extended_dasa"][table].as_array().unwrap();
            let first = rows.iter().find(|r| r["maha"] == sign).unwrap();
            assert_eq!(
                first["duration_years"],
                years as f64 / 12.0,
                "{id} {config} {table}"
            );
        }
    }
}

/// 10. Chara Dasha：验证 12 上升点顺逆方向、本宫 12 年、子运起止及 Parasara vs K.N. Rao 差异。
#[test]
fn verify_10_chara_dasha_rules_and_variants() {
    // 1. 验证全部 12 个上升点的主运方向（9th odd-footed => 顺行: Ar, Le, Vi, Li, Aq, Pi）
    let settings = DashaYearSettings {
        year_id: 7,
        year_type: DhasaYearDuration::MeanTropicalYear,
        year_days: 365.24219,
        advance: YearAdvanceMode::FixedDays(365.24219),
    };
    let expected_forward = [0usize, 4, 5, 6, 10, 11];
    let signs_abbr = ["Ar", "Ta", "Ge", "Cn", "Le", "Vi", "Li", "Sc", "Sg", "Cp", "Aq", "Pi"];

    for asc in 0..12 {
        let mut pos = vec![BodyPosition {
            body: BodyId::Ascendant,
            sign: asc,
            degree: 10.0,
        }];
        for p in 0..9 {
            pos.push(BodyPosition {
                body: BodyId::Planet(p),
                sign: (p + 2) % 12,
                degree: 15.0,
            });
        }
        let rows = chara_periods(&pos, CharaDashaMode::KnRao, false, 2460000.5, 8.0, &settings).unwrap();
        assert_eq!(rows.len(), 144);
        assert_eq!(rows[0].maha, signs_abbr[asc]);
        let next_expected = if expected_forward.contains(&asc) {
            (asc + 1) % 12
        } else {
            (asc + 11) % 12
        };
        assert_eq!(rows[12].maha, signs_abbr[next_expected], "asc={asc}");
        // 每个主运的子运须以主运宫本身收尾
        for m in 0..12 {
            assert_eq!(rows[m * 12 + 11].antara, rows[m * 12].maha);
            assert_ne!(rows[m * 12].antara, rows[m * 12].maha);
        }
    }

    // 2. 在真实 case96 上验证 Parasara（旺/落例外）与 K.N. Rao（无例外）差异：
    // case96 中木星落陷于摩羯，射手座（顺数到摩羯 = 2-1 = 1 年）在 Parasara 下 -1 => 0 年，K.N. Rao 下为 1 年；
    // 火星入庙于白羊，两派白羊均为 12 年；Lagna=Le（第9宫 Ar 为 odd-footed => 顺行 Le, Vi, Li, ...）
    let b96 = make_birth(
        "2020-12-20",
        "23:17:29",
        -9.0,
        61.0 + 13.0 / 60.0 + 5.0 / 3600.0,
        -(149.0 + 54.0 / 60.0 + 1.0 / 3600.0),
    );
    let c96 = generate_chart_with_ini_str(&b96, None).unwrap();
    let ext = &c96["vedic"]["extended_dasa"];
    let para = ext["chara"].as_array().unwrap();
    let kn = ext["chara_kn_rao"].as_array().unwrap();
    assert_eq!(para.len(), 288);
    assert_eq!(kn.len(), 144);
    assert_eq!(
        ext["chara_maha_sequence"],
        serde_json::json!(["Le", "Vi", "Li", "Sc", "Sg", "Cp", "Aq", "Pi", "Ar", "Ta", "Ge", "Cn"].repeat(2))
    );

    let sum_maha = |rows: &[serde_json::Value], sign: &str| -> f64 {
        rows.iter()
            .filter(|r| r["maha"] == sign)
            .map(|r| r["duration_years"].as_f64().unwrap())
            .sum()
    };
    assert_eq!(sum_maha(&para[..144], "Sg"), 0.0);
    assert_eq!(sum_maha(&para[144..], "Sg"), 12.0);
    assert_eq!(sum_maha(&para[144..], "Ar"), 0.0);
    assert!((sum_maha(kn, "Sg") - 1.0).abs() < 1e-9);
    assert!((sum_maha(para, "Ar") - 12.0).abs() < 1e-9);
    assert!((sum_maha(kn, "Ar") - 12.0).abs() < 1e-9);
}

/// 11. 行星过运：独立星历反算验证换座亚角秒精度、Sade Sati（星座+±45°）及双过运窗口零漏报/零误报。
#[test]
fn verify_11_transit_ingresses_sade_sati_and_double_transit() {
    let birth = make_birth("2025-03-20", "06:22:36", 8.0, 39.9, 116.0 + 23.0 / 60.0);

    // A. 35 年综合扫描（2000–2035）：覆盖至少完整一轮 Sade Sati + 木土多次换座（含逆行反复跨界）
    let query = TransitQuery {
        birth: birth.clone(),
        transit_date: Some("2025-05-01".into()),
        transit_time: Some("12:00:00".into()),
        transit_timezone: Some(TimezoneSpec::OffsetHours(8.0)),
        start_date: Some("2000-01-01".into()),
        end_date: Some("2035-12-31".into()),
        ingress_planets: Some(vec!["Jupiter".into(), "Saturn".into(), "Mercury".into()]),
        target_houses: None,
        include_sade_sati: Some(FlexBool::Bool(true)),
        include_double_transit: Some(FlexBool::Bool(true)),
        include_ingresses: Some(FlexBool::Bool(true)),
    };

    // 先验证 2022–2026 含水星逆行与土星逆行跨座的精确换座时间
    let mut short_q = query.clone();
    short_q.start_date = Some("2022-01-01".into());
    short_q.end_date = Some("2026-12-31".into());
    let short_rep = compute_transit_report_with_ini_str(&short_q, None).unwrap();
    let ingresses = short_rep.ingresses.as_ref().unwrap();
    assert!(
        ingresses.iter().any(|e| e.direction == "retrograde"),
        "2022–2026 should capture retrograde sign ingresses"
    );
    assert!(
        ingresses.iter().any(|e| e.planet == "Saturn" && e.to_sign == "Pi"),
        "should detect Saturn's 2025 ingress into Pisces"
    );

    // JHora 8 特殊搜索的七个独立样本，时区为北京时间。
    for (planet, time, sign, direction) in [
        ("Mercury", "2025-10-02T12:38:08", "Li", "direct"),
        ("Jupiter", "2025-10-06T16:01:10", "Cn", "direct"),
        ("Mercury", "2025-10-23T16:31:49", "Sc", "direct"),
        ("Mercury", "2025-11-25T00:59:56", "Li", "retrograde"),
        ("Mercury", "2025-12-05T14:57:46", "Sc", "direct"),
        ("Jupiter", "2025-12-18T00:07:10", "Ge", "retrograde"),
        ("Mercury", "2025-12-28T15:37:01", "Sg", "direct"),
    ] {
        assert!(
            ingresses.iter().any(|e| e.planet == planet
                && e.timestamp == time
                && e.to_sign == sign
                && e.direction == direction),
            "{planet} {time}"
        );
    }

    // 抽查前 25 次换座，反算黄经误差 < 0.005°。
    for ev in ingresses.iter().take(25) {
        let mut check_birth = birth.clone();
        check_birth.date = ev.timestamp[..10].to_string();
        check_birth.time = ev.timestamp[11..19].to_string();
        check_birth.include_extended_metrics = Some(FlexBool::Bool(false));
        let snap_chart = generate_chart_with_ini_str(&check_birth, None).unwrap();
        let lon = snap_chart["vedic"]["planet_longitudes"][&ev.planet]
            .as_f64()
            .unwrap();
        let err = angular_separation(lon, ev.boundary_deg);
        assert!(
            err < 0.005,
            "ingress accuracy failed for {} at {} (boundary={}, actual={lon:.6}, err={err:.6}°)",
            ev.planet,
            ev.timestamp,
            ev.boundary_deg
        );
    }

    // B. 35 年 Sade Sati 独立核验（case21 月亮在天蝎 Sc 7°58' => 星座版三座 Li / Sc / Sg）
    let mut ss_q = query.clone();
    ss_q.ingress_planets = Some(vec!["Saturn".into()]);
    ss_q.include_double_transit = Some(FlexBool::Bool(false));
    let ss_rep = compute_transit_report_with_ini_str(&ss_q, None).unwrap();
    let ss = ss_rep.sade_sati.as_ref().unwrap();
    assert_eq!(ss.natal_moon_sign, "Sc");
    assert_eq!(ss.sade_sati_signs, ["Li", "Sc", "Sg"]);
    assert!(!ss.sign_based_cycles.is_empty());
    assert!(!ss.degree_based_cycles.is_empty());

    // 验证星座版完整周期时长约 7~8 年，且每个分段中点土星确实落在声明的星座
    let full_cycle = ss
        .sign_based_cycles
        .iter()
        .find(|c| c.segments.iter().any(|s| s.phase == 1) && c.segments.iter().any(|s| s.phase == 3))
        .expect("35-year window must contain a complete 3-phase Sade Sati cycle");
    assert!(
        (6.8..=8.5).contains(&full_cycle.duration_years),
        "unexpected Sade Sati cycle duration: {} yr",
        full_cycle.duration_years
    );
    for seg in &full_cycle.segments {
        let mid_date = midpoint_date(&seg.start[..10], &seg.end[..10]);
        let mut mid_q = birth.clone();
        mid_q.date = mid_date;
        mid_q.time = "12:00:00".into();
        mid_q.include_extended_metrics = Some(FlexBool::Bool(false));
        let mid_chart = generate_chart_with_ini_str(&mid_q, None).unwrap();
        let sat_rasi = mid_chart["vedic"]["body_details"]["Saturn"]["rasi"]
            .as_str()
            .unwrap();
        assert_eq!(Some(sat_rasi), seg.sign.as_deref());
    }

    // 验证精确 ±45° 弧度版每个分段中点土星相对本命月亮角距严格落在对应区间
    for seg in &ss.degree_based_segments {
        if seg.duration_days < 5.0 {
            continue;
        }
        let mid_date = midpoint_date(&seg.start[..10], &seg.end[..10]);
        let mut mid_q = birth.clone();
        mid_q.date = mid_date;
        mid_q.time = "12:00:00".into();
        mid_q.include_extended_metrics = Some(FlexBool::Bool(false));
        let mid_chart = generate_chart_with_ini_str(&mid_q, None).unwrap();
        let sat_lon = mid_chart["vedic"]["planet_longitudes"]["Saturn"].as_f64().unwrap();
        let diff = signed_angle_diff(sat_lon, ss.natal_moon_longitude);
        match seg.phase {
            1 => assert!((-45.0..=-15.0).contains(&diff), "phase 1 diff={diff}"),
            2 => assert!((-15.0..=15.0).contains(&diff), "phase 2 diff={diff}"),
            3 => assert!((15.0..=45.0).contains(&diff), "phase 3 diff={diff}"),
            _ => unreachable!(),
        }
    }

    // C. 双过运窗口独立核验（2025 全年逐月抽检 + 窗口中点反算验证）
    let dt = short_rep.double_transit.as_ref().unwrap();
    assert!(!dt.windows.is_empty());
    let signs = ["Ar", "Ta", "Ge", "Cn", "Le", "Vi", "Li", "Sc", "Sg", "Cp", "Aq", "Pi"];
    let lagna_idx = signs.iter().position(|&s| s == dt.natal_lagna_sign).unwrap();

    for w in dt.windows.iter().take(20) {
        if w.duration_days < 4.0 {
            continue;
        }
        let mid_date = midpoint_date(&w.start[..10], &w.end[..10]);
        let snap_q = TransitQuery {
            birth: birth.clone(),
            transit_date: Some(mid_date),
            transit_time: Some("12:00:00".into()),
            transit_timezone: Some(TimezoneSpec::OffsetHours(8.0)),
            start_date: Some("2025-01-01".into()),
            end_date: Some("2025-01-02".into()),
            ingress_planets: None,
            target_houses: None,
            include_sade_sati: Some(FlexBool::Bool(false)),
            include_double_transit: Some(FlexBool::Bool(false)),
            include_ingresses: Some(FlexBool::Bool(false)),
        };
        let snap = compute_transit_report_with_ini_str(&snap_q, None).unwrap().snapshot;
        let target_sign = (lagna_idx + w.house - 1) % 12;
        let j_idx = snap.planets["Jupiter"].rasi_index;
        let s_idx = snap.planets["Saturn"].rasi_index;
        assert_eq!(
            jupiter_activation_relation(j_idx, target_sign),
            Some(w.jupiter_relation.as_str())
        );
        assert_eq!(
            saturn_activation_relation(s_idx, target_sign),
            Some(w.saturn_relation.as_str())
        );
        assert!(snap.double_transit_houses.contains(&w.house));
    }

    // D. 2025 年 12 个月快照双过运集合与区间报告严格一致（零漏报、零误报）
    for month in 1..=12 {
        let date_s = format!("2025-{month:02}-15");
        let ts_s = format!("{date_s}T12:00:00");
        let snap_q = TransitQuery {
            birth: birth.clone(),
            transit_date: Some(date_s),
            transit_time: Some("12:00:00".into()),
            transit_timezone: Some(TimezoneSpec::OffsetHours(8.0)),
            start_date: Some("2025-01-01".into()),
            end_date: Some("2025-01-02".into()),
            ingress_planets: None,
            target_houses: None,
            include_sade_sati: Some(FlexBool::Bool(false)),
            include_double_transit: Some(FlexBool::Bool(false)),
            include_ingresses: Some(FlexBool::Bool(false)),
        };
        let snap = compute_transit_report_with_ini_str(&snap_q, None).unwrap().snapshot;
        let expected_from_windows: Vec<usize> = {
            let mut set = BTreeSet::new();
            for w in &dt.windows {
                if w.start <= ts_s && ts_s < w.end {
                    set.insert(w.house);
                }
            }
            set.into_iter().collect()
        };
        assert_eq!(
            snap.double_transit_houses, expected_from_windows,
            "double transit mismatch at {ts_s}"
        );
    }

    // E. 越界过运年份报错校验（1800–2200 BSP，仅 backend-open 适用）
    #[cfg(feature = "backend-open")]
    {
        let mut oob_q = short_q.clone();
        oob_q.end_date = Some("2250-01-01".into());
        let err = compute_transit_report_with_ini_str(&oob_q, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("覆盖范围"), "{err}");
    }

    // 顺带确认默认 INI 内嵌串可用
    assert!(DEFAULT_JHORA_INI.contains("CharaDasaExaltationException"));
}

fn midpoint_date(start_ymd: &str, end_ymd: &str) -> String {
    let a = chrono::NaiveDate::parse_from_str(start_ymd, "%Y-%m-%d").unwrap();
    let b = chrono::NaiveDate::parse_from_str(end_ymd, "%Y-%m-%d").unwrap();
    let mid = a + chrono::Duration::days((b - a).num_days() / 2);
    mid.format("%Y-%m-%d").to_string()
}
