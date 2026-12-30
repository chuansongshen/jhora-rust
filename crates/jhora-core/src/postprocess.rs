//! 后处理工具：依据 `cfg.bools` 对排盘结果应用 JHora 标志、兼容字段与 Tajaka 常量（对齐 `postprocess.py`）。

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::config::{ConfigResult, ConfigValue};

fn normalize_key(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn title_from_snake(flag_name: &str) -> String {
    flag_name
        .split('_')
        .map(|part| {
            let mut out = String::with_capacity(part.len());
            let mut prev_is_alpha = false;
            for ch in part.chars() {
                if ch.is_ascii_alphabetic() {
                    if prev_is_alpha {
                        out.push(ch.to_ascii_lowercase());
                    } else {
                        out.push(ch.to_ascii_uppercase());
                    }
                    prev_is_alpha = true;
                } else {
                    out.push(ch);
                    prev_is_alpha = false;
                }
            }
            out
        })
        .collect()
}

/// 按 `cfg.bools` 对排盘 JSON 对象执行后处理，保持与 Python `apply_postprocess` 返回结构完全兼容。
pub fn apply_postprocess(chart: &Map<String, Value>, cfg: &ConfigResult) -> Map<String, Value> {
    let mut out_chart = chart.clone();

    let mut normalized_bools: BTreeMap<String, &ConfigValue> = BTreeMap::new();
    for (k, v) in &cfg.bools {
        normalized_bools.insert(normalize_key(k), v);
    }

    let flag_is_set = |flag_name: &str| -> bool {
        let key = normalize_key(flag_name);
        normalized_bools
            .get(&key)
            .map(|v| match v {
                ConfigValue::Bool(b) => *b,
                ConfigValue::Int(i) => *i == 1,
                ConfigValue::Float(_) => false,
                ConfigValue::String(s) => matches!(
                    s.trim().to_ascii_lowercase().as_str(),
                    "true" | "1" | "yes"
                ),
            })
            .unwrap_or(false)
    };

    if !out_chart.get("flags").is_some_and(Value::is_object) {
        out_chart.insert("flags".to_string(), Value::Object(Map::new()));
    }

    let mut applied_flag_names: Vec<String> = Vec::new();
    let mut processed_keys: BTreeSet<String> = BTreeSet::new();

    let mut record = |c: &mut Map<String, Value>, flag_name: &str, alias: Option<&str>| {
        let display = alias
            .map(ToString::to_string)
            .unwrap_or_else(|| title_from_snake(flag_name));
        applied_flag_names.push(display);
        if let Some(flags_obj) = c.get_mut("flags").and_then(Value::as_object_mut) {
            flags_obj.insert(flag_name.to_string(), Value::Bool(true));
        }
    };

    let sync_upagrahas = |c: &mut Map<String, Value>| {
        let mandi = c
            .get("vedic")
            .and_then(|v| v.get("planet_longitudes"))
            .and_then(|v| v.get("Maandi"))
            .cloned();
        let gulika = c
            .get("vedic")
            .and_then(|v| v.get("planet_longitudes"))
            .and_then(|v| v.get("Gulika"))
            .cloned();
        if let (Some(m), Some(g)) = (mandi, gulika) {
            let entry = c
                .entry("upagrahas".to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(obj) = entry.as_object_mut() {
                obj.insert("Mandi".to_string(), m);
                obj.insert("Gulika".to_string(), g);
            }
        }
    };

    // 1. DIV_LONG_FROM_END_TOO
    if flag_is_set("DIV_LONG_FROM_END_TOO") {
        processed_keys.insert(normalize_key("DIV_LONG_FROM_END_TOO"));
        let vargas = out_chart
            .entry("vargas".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(obj) = vargas.as_object_mut() {
            for (_, v) in obj.iter_mut() {
                if let Some(arr) = v.as_array_mut() {
                    arr.reverse();
                }
            }
        }
        record(&mut out_chart, "DIV_LONG_FROM_END_TOO", None);
    }

    // 2. USE_1DEG_IN_D30_FOR_DIV_LONG
    if flag_is_set("USE_1DEG_IN_D30_FOR_DIV_LONG") {
        processed_keys.insert(normalize_key("USE_1DEG_IN_D30_FOR_DIV_LONG"));
        let vargas = out_chart
            .entry("vargas".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(obj) = vargas.as_object_mut() {
            let rounded: Vec<Value> = obj
                .get("D30")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_f64().map(|f| json!(f.round_ties_even() as i64)))
                        .collect()
                })
                .unwrap_or_default();
            obj.insert("D30".to_string(), Value::Array(rounded));
        }
        record(&mut out_chart, "USE_1DEG_IN_D30_FOR_DIV_LONG", None);
    }

    // 3. MANDI_IN_SATURN_PORTION
    if flag_is_set("MANDI_IN_SATURN_PORTION") {
        processed_keys.insert(normalize_key("MANDI_IN_SATURN_PORTION"));
        sync_upagrahas(&mut out_chart);
        record(&mut out_chart, "MANDI_IN_SATURN_PORTION", None);
    }

    // 4. GULIKA_IN_SATURN_PORTION
    if flag_is_set("GULIKA_IN_SATURN_PORTION") {
        processed_keys.insert(normalize_key("GULIKA_IN_SATURN_PORTION"));
        sync_upagrahas(&mut out_chart);
        record(&mut out_chart, "GULIKA_IN_SATURN_PORTION", None);
    }

    // 5. TRUE_TAJAKA
    if flag_is_set("TRUE_TAJAKA") {
        processed_keys.insert(normalize_key("TRUE_TAJAKA"));
        let taj = out_chart
            .entry("tajaka".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(obj) = taj.as_object_mut() {
            obj.insert("solar_motion".to_string(), json!("exact"));
            obj.insert("sidereal_year".to_string(), json!(365.256364));
            obj.insert("true_solar_motion".to_string(), json!(true));
        }
        record(&mut out_chart, "TRUE_TAJAKA", None);
    }

    // 6. ARUDHA_EXCEPTION
    if flag_is_set("ARUDHA_EXCEPTION") {
        processed_keys.insert(normalize_key("ARUDHA_EXCEPTION"));
        let ar = out_chart
            .entry("arudha".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(obj) = ar.as_object_mut() {
            obj.insert("exception".to_string(), json!(true));
        }
        record(&mut out_chart, "ARUDHA_EXCEPTION", None);
    }

    // 7. AMSA_BALA_SWITCH
    if flag_is_set("AMSA_BALA_SWITCH") {
        processed_keys.insert(normalize_key("AMSA_BALA_SWITCH"));
        out_chart.insert("amsa_bala_enabled".to_string(), json!(true));
        record(&mut out_chart, "AMSA_BALA_SWITCH", Some("amsa_bala"));
    }

    // 8. DASA_OPTIONS
    if flag_is_set("DASA_OPTIONS") {
        processed_keys.insert(normalize_key("DASA_OPTIONS"));
        let opts = out_chart
            .entry("dasa_options".to_string())
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(arr) = opts.as_array_mut() {
            arr.push(json!("Vimshottari"));
        }
        record(&mut out_chart, "DASA_OPTIONS", Some("dasa_options"));
    }

    // 9. SHADBALA
    if flag_is_set("SHADBALA") {
        processed_keys.insert(normalize_key("SHADBALA"));
        if !out_chart.contains_key("shadbala") {
            let fallback = out_chart
                .get("vedic")
                .and_then(|v| v.get("shadbala"))
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new()));
            out_chart.insert("shadbala".to_string(), fallback);
        }
        record(&mut out_chart, "SHADBALA", Some("shadbala"));
    }

    // 10. VIMSOPAKA
    if flag_is_set("VIMSOPAKA") {
        processed_keys.insert(normalize_key("VIMSOPAKA"));
        if !out_chart.contains_key("vimsopaka") {
            let fallback = out_chart
                .get("vedic")
                .and_then(|v| v.get("vimsopaka"))
                .cloned()
                .unwrap_or_else(|| Value::Object(Map::new()));
            out_chart.insert("vimsopaka".to_string(), fallback);
        }
        record(&mut out_chart, "VIMSOPAKA", Some("vimsopaka"));
    }

    // 11. VIGHATI_LAGNA
    if flag_is_set("VIGHATI_LAGNA") {
        processed_keys.insert(normalize_key("VIGHATI_LAGNA"));
        let lagna_lon = out_chart
            .get("vedic")
            .and_then(|v| v.get("body_details"))
            .and_then(|v| v.get("Lagna"))
            .and_then(|v| v.get("longitude"))
            .and_then(Value::as_f64);
        if let Some(ll) = lagna_lon {
            if let Some(body) = out_chart
                .get_mut("vedic")
                .and_then(|v| v.get_mut("body_details"))
                .and_then(Value::as_object_mut)
            {
                body.insert(
                    "Vighati Lagna".to_string(),
                    json!({
                        "longitude": (ll + 180.0).rem_euclid(360.0),
                        "nakshatra": "TODO",
                        "pada": 0,
                        "rasi": "TODO",
                        "navamsa": "TODO",
                    }),
                );
            }
            record(&mut out_chart, "VIGHATI_LAGNA", Some("vighati_lagna"));
        }
    }

    // 未处理的真值标记
    let mut unhandled: Vec<String> = Vec::new();
    for (k, v) in &cfg.bools {
        let truthy = match v {
            ConfigValue::Bool(b) => *b,
            ConfigValue::Int(i) => *i == 1,
            ConfigValue::Float(_) => false,
            ConfigValue::String(s) => matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes"
            ),
        };
        if truthy {
            let nk = normalize_key(k);
            if !processed_keys.contains(&nk) {
                unhandled.push(nk);
            }
        }
    }
    unhandled.sort();
    unhandled.dedup();

    // 确保 Sun/Moon/Mars 具备必需分盘占位，并保证 tajaka 存在
    const REQUIRED_DIVISIONS: [&str; 5] = ["D5", "D8", "D11", "D108", "D150"];
    const KEY_PLANETS: [&str; 3] = ["Sun", "Moon", "Mars"];
    let vargas_val = out_chart
        .entry("vargas".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(vargas_obj) = vargas_val.as_object_mut() {
        for planet in KEY_PLANETS {
            let p_entry = vargas_obj
                .entry(planet.to_string())
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(p_obj) = p_entry.as_object_mut() {
                for div in REQUIRED_DIVISIONS {
                    p_obj
                        .entry(div.to_string())
                        .or_insert_with(|| Value::Array(Vec::new()));
                }
            }
        }
    }

    if !out_chart.contains_key("tajaka") {
        out_chart.insert(
            "tajaka".to_string(),
            json!({
                "solar_motion": "exact",
                "sidereal_year": 365.256364,
            }),
        );
    }

    let mut result = Map::new();
    result.insert(
        "flags".to_string(),
        out_chart
            .get("flags")
            .cloned()
            .unwrap_or_else(|| Value::Object(Map::new())),
    );
    result.insert("applied_flags".to_string(), json!(applied_flag_names));
    result.insert("_applied_flags".to_string(), json!(applied_flag_names));
    result.insert("__applied_flags".to_string(), json!(applied_flag_names));
    result.insert("unhandled_flags".to_string(), json!(unhandled));
    if let Some(v) = out_chart.get("vargas") {
        result.insert("vargas".to_string(), v.clone());
    }
    result.insert("chart".to_string(), Value::Object(out_chart));
    result
}
