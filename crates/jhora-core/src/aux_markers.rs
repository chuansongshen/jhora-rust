//! 辅助标记：AL、A2–A11、UL、SL、BB、PP（度数法与传统星座法）。

use std::collections::BTreeMap;

use vedic_primitives::calendar::{house_planet_list, BodyId, BodyPosition};
use vedic_primitives::constants::{
    DUAL_SIGNS, FIXED_SIGNS, HOUSE_OWNERS, JUPITER_ID, KETU_ID, MARS_ID, MERCURY_ID, RAHU_ID,
    SATURN_ID,
};
use vedic_primitives::house;

use crate::planet_states::{dignity, PLANETS};

pub const MARKER_ORDER: [&str; 15] = [
    "AL", "A2", "A3", "A4", "A5", "A6", "A7", "A8", "A9", "A10", "A11", "UL", "SL", "BB", "PP",
];

const SIGN_LORDS_TRAD: [usize; 12] = [2, 5, 3, 1, 0, 3, 5, 2, 4, 6, 6, 4];
const SIGN_LORDS_NODES: [usize; 12] = [2, 5, 3, 1, 0, 3, 5, 2, 4, 6, 7, 4];

/// 计算辅助标记绝对黄道经度（0..360）。
pub fn compute_aux_markers(
    planet_longitudes: &BTreeMap<String, f64>,
    nodes_in_arudhas: bool,
    houses_from_nodes_reversed: bool,
) -> BTreeMap<String, f64> {
    let mut markers = BTreeMap::new();
    if let Some(&lagna) = planet_longitudes.get("Lagna") {
        markers.extend(degree_bhava_arudhas(
            lagna,
            planet_longitudes,
            nodes_in_arudhas,
            houses_from_nodes_reversed,
        ));
    }

    let existing_map: [(&str, &[&str]); 3] = [
        ("SL", &["Sree Lagna", "Sree"]),
        ("BB", &["Bhrigu Bindu"]),
        ("PP", &["Pranapada Lagna", "Pranapada"]),
    ];
    for (key, candidates) in existing_map {
        for &cand in candidates {
            if let Some(&val) = planet_longitudes.get(cand) {
                markers.insert(key.to_string(), val.rem_euclid(360.0));
                break;
            }
        }
    }
    markers
}

/// 将辅助标记按固定顺序合入 `planet_longitudes`。
pub fn merge_markers_into_longitudes(
    planet_longitudes: &mut BTreeMap<String, f64>,
    markers: &BTreeMap<String, f64>,
) {
    for &key in &MARKER_ORDER {
        if let Some(&val) = markers.get(key) {
            planet_longitudes.insert(key.to_string(), val);
        }
    }
}

/// 传统盘按星座计数计算 AL / A2–A11 / UL 落座索引（0..12）。
pub fn arudha_signs(
    longitudes: &BTreeMap<String, f64>,
    nodes_in_arudhas: bool,
    houses_from_nodes_reversed: bool,
) -> BTreeMap<String, usize> {
    let asc = ((longitudes.get("Lagna").copied().unwrap_or(0.0).rem_euclid(360.0) / 30.0).floor()
        as usize)
        % 12;
    let mut result = BTreeMap::new();
    for (offset, &marker) in MARKER_ORDER[..12].iter().enumerate() {
        let sign = (asc + offset) % 12;
        let mut lord = SIGN_LORDS_TRAD[sign];
        if nodes_in_arudhas && (sign == 7 || sign == 10) {
            lord = select_node_colord_lord(sign, longitudes, houses_from_nodes_reversed);
        }
        let lord_sign = ((longitudes
            .get(PLANETS[lord])
            .copied()
            .unwrap_or(0.0)
            .rem_euclid(360.0)
            / 30.0)
            .floor() as isize)
            % 12;
        let mut projected = (2 * lord_sign - (sign as isize)).rem_euclid(12);
        if (projected - (sign as isize)).rem_euclid(6) == 0 {
            projected = (projected + 9).rem_euclid(12);
        }
        result.insert(marker.to_string(), projected as usize);
    }
    result
}

/// JHora 风格度数 Arudha（含等宫宫中点例外）。
pub fn degree_bhava_arudhas(
    lagna: f64,
    planet_longitudes: &BTreeMap<String, f64>,
    nodes_in_arudhas: bool,
    houses_from_nodes_reversed: bool,
) -> BTreeMap<String, f64> {
    let lords = if nodes_in_arudhas {
        SIGN_LORDS_NODES
    } else {
        SIGN_LORDS_TRAD
    };
    let mut lord_long: [Option<f64>; 9] = [None; 9];
    for (idx, &name) in PLANETS.iter().enumerate() {
        if let Some(&v) = planet_longitudes.get(name) {
            lord_long[idx] = Some(v.rem_euclid(360.0));
        }
    }

    let mut out = BTreeMap::new();
    let lagna_norm = lagna.rem_euclid(360.0);
    for house_idx in 0..12 {
        let house_sign = (((lagna_norm / 30.0).floor() as usize) + house_idx) % 12;
        let mut lord = lords[house_sign];
        if nodes_in_arudhas && (house_sign == 7 || house_sign == 10) {
            lord = select_node_colord_lord(house_sign, planet_longitudes, houses_from_nodes_reversed);
        }
        let Some(llon) = lord_long[lord] else {
            continue;
        };
        let ref_long = (lagna_norm + (house_idx as f64) * 30.0).rem_euclid(360.0);
        let mut arudha = (2.0 * llon - ref_long).rem_euclid(360.0);
        // ExceptionsInBhavaArudhas：按等宫宫中点判断本宫/对宫。
        let relative_house = ((((arudha - lagna_norm).rem_euclid(360.0) / 30.0) + 0.5).floor()
            as usize)
            % 12;
        if relative_house == house_idx || relative_house == (house_idx + 6) % 12 {
            arudha = (arudha + 270.0).rem_euclid(360.0);
        }

        let key = if house_idx == 0 {
            "AL".to_string()
        } else if house_idx == 11 {
            "UL".to_string()
        } else {
            format!("A{}", house_idx + 1)
        };
        out.insert(key, arudha);
    }
    out
}

/// 按 JHora 共同守护星规则选择天蝎（Mars/Ketu）或水瓶（Saturn/Rahu）宫主。
pub fn select_node_colord_lord(
    sign: usize,
    planet_longitudes: &BTreeMap<String, f64>,
    houses_from_nodes_reversed: bool,
) -> usize {
    let (traditional, node) = match sign {
        7 => (MARS_ID, KETU_ID),
        10 => (SATURN_ID, RAHU_ID),
        _ => return SIGN_LORDS_TRAD[sign % 12],
    };
    if PLANETS.iter().any(|name| !planet_longitudes.contains_key(*name)) {
        return traditional;
    }

    let lagna = planet_longitudes.get("Lagna").copied().unwrap_or(0.0);
    let mut positions = Vec::with_capacity(10);
    positions.push(BodyPosition {
        body: BodyId::Ascendant,
        sign: ((lagna.rem_euclid(360.0) / 30.0).floor() as usize) % 12,
        degree: 0.0,
    });
    let mut p_to_h = [0usize; 9];
    for (idx, &name) in PLANETS.iter().enumerate() {
        let lon = planet_longitudes[name].rem_euclid(360.0);
        let s = ((lon / 30.0).floor() as usize) % 12;
        p_to_h[idx] = s;
        positions.push(BodyPosition {
            body: BodyId::Planet(idx),
            sign: s,
            degree: lon.rem_euclid(30.0),
        });
    }
    let h2p = house_planet_list(&positions);
    let traditional_house = p_to_h[traditional];
    let node_house = p_to_h[node];

    if traditional_house == sign && node_house != sign {
        return node;
    }
    if node_house == sign && traditional_house != sign {
        return traditional;
    }

    let companion_count = |planet: usize, h: usize| -> usize {
        (0..9).filter(|&p| p != planet && p_to_h[p] == h).count()
    };
    let trad_comp = companion_count(traditional, traditional_house);
    let node_comp = companion_count(node, node_house);
    if trad_comp != node_comp {
        return if trad_comp > node_comp {
            traditional
        } else {
            node
        };
    }

    let aspect_score = |h: usize| -> usize {
        let dispositor = HOUSE_OWNERS[h];
        let relevant = [MERCURY_ID, JUPITER_ID, dispositor];
        let aspects = house::aspected_planets_of_raasi(&h2p, h);
        let occ = relevant.iter().filter(|&&p| p_to_h[p] == h).count();
        let asp = relevant.iter().filter(|&&p| aspects.contains(&p)).count();
        occ + asp
    };
    let trad_asp = aspect_score(traditional_house);
    let node_asp = aspect_score(node_house);
    if trad_asp != node_asp {
        return if trad_asp > node_asp {
            traditional
        } else {
            node
        };
    }

    let primary_rank = dignity(traditional, traditional_house);
    let node_rank = dignity(node, node_house);
    if primary_rank != node_rank {
        return if primary_rank > node_rank {
            traditional
        } else {
            node
        };
    }

    let modality_rank = |h: usize| -> usize {
        if DUAL_SIGNS.contains(&h) {
            3
        } else if FIXED_SIGNS.contains(&h) {
            2
        } else {
            1
        }
    };
    let trad_mod = modality_rank(traditional_house);
    let node_mod = modality_rank(node_house);
    if trad_mod != node_mod {
        return if trad_mod > node_mod {
            traditional
        } else {
            node
        };
    }

    let trad_deg = planet_longitudes[PLANETS[traditional]].rem_euclid(30.0);
    let mut node_deg = planet_longitudes[PLANETS[node]].rem_euclid(30.0);
    if houses_from_nodes_reversed {
        node_deg = 30.0 - node_deg;
    }
    if trad_deg > node_deg {
        traditional
    } else {
        node
    }
}
