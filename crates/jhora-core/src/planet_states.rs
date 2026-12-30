//! 本命盘的 Chara Karaka、年龄（Baladi）、清醒程度（Jagradadi）、情绪（Deeptadi/Lajjitadi）和活动状态（Sayanadi）。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use vedic_primitives::calendar::{BodyId, BodyPosition};
use vedic_primitives::constants::{
    AQUARIUS, HOUSE_OWNERS, JUPITER_ID, KETU_ID, MARS_ID, MERCURY_ID, MOON_ID,
    MOOLA_TRIKONA_OF_PLANETS, NEUTRAL_SAMAM, ODD_SIGNS, PLANET_DEEP_EXALTATION_LONGITUDES,
    PLANET_RELATIONS, RAHU_ID, SATURN_ID, SCORPIO, SUN_ID, TAURUS,
    TEMPORARY_FRIEND_RAASI_POSITIONS,
};
use vedic_primitives::house;

pub const PLANETS: [&str; 9] = [
    "Sun", "Moon", "Mars", "Mercury", "Jupiter", "Venus", "Saturn", "Rahu", "Ketu",
];

pub const ROLES: [&str; 8] = ["AK", "AmK", "BK", "MK", "PiK", "PK", "GK", "DK"];

const AGES: [&str; 5] = ["Baala", "Kumara", "Yuva", "Vriddha", "Mrita"];

const ACTIVITIES: [&str; 12] = [
    "Sayana",
    "Upavesana",
    "Netrapani",
    "Prakasana",
    "Gamana",
    "Aagamana",
    "Sabha",
    "Aagama",
    "Bhojana",
    "NrityaLipsa",
    "Kautuka",
    "Nidra",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanetState {
    pub age: String,
    pub alertness: String,
    pub mood: Vec<String>,
    pub activity: String,
}

/// 将排盘入口的实际黄经转换为 `vedic_primitives::calendar::BodyPosition` 序列（Lagna + Sun..Ketu）。
pub fn d1_positions(longitudes: &BTreeMap<String, f64>) -> Vec<BodyPosition> {
    let mut positions = Vec::with_capacity(10);
    let lagna = longitudes.get("Lagna").copied().unwrap_or(0.0);
    positions.push(BodyPosition::from_longitude(BodyId::Ascendant, lagna));
    for (idx, name) in PLANETS.iter().enumerate() {
        let lon = longitudes.get(*name).copied().unwrap_or(0.0);
        positions.push(BodyPosition::from_longitude(BodyId::Planet(idx), lon));
    }
    positions
}

/// 按八星制或七、八星混合制分配 Chara Karaka 角色。
pub fn chara_karakas(
    longitudes: &BTreeMap<String, f64>,
    eight_planets: bool,
    shadbala: Option<&[f64]>,
) -> BTreeMap<String, String> {
    let mut degrees: Vec<f64> = PLANETS[..7]
        .iter()
        .map(|name| longitudes.get(*name).copied().unwrap_or(0.0).rem_euclid(30.0))
        .collect();

    if eight_planets {
        let rahu_deg = longitudes.get("Rahu").copied().unwrap_or(0.0).rem_euclid(30.0);
        degrees.push(30.0 - rahu_deg);
        let mut order: Vec<usize> = (0..8).collect();
        order.sort_by(|&a, &b| degrees[b].total_cmp(&degrees[a]));
        let mut out = BTreeMap::new();
        for (role, p) in ROLES.iter().zip(order) {
            out.insert((*role).to_string(), PLANETS[p].to_string());
        }
        return out;
    }

    let mut unique_int_degs = std::collections::BTreeSet::new();
    for &d in &degrees {
        unique_int_degs.insert(d.floor() as i32);
    }
    if unique_int_degs.len() == 7 {
        let mut order: Vec<usize> = (0..7).collect();
        order.sort_by(|&a, &b| degrees[b].total_cmp(&degrees[a]));
        let mk_planet = order[3];
        order.insert(5, mk_planet);
        let mut out = BTreeMap::new();
        for (role, p) in ROLES.iter().zip(order) {
            out.insert((*role).to_string(), PLANETS[p].to_string());
        }
        return out;
    }

    let rahu_deg = longitudes.get("Rahu").copied().unwrap_or(0.0).rem_euclid(30.0);
    degrees.push(30.0 - rahu_deg);
    let mut order: Vec<usize> = (0..8).collect();
    order.sort_by(|&a, &b| degrees[b].total_cmp(&degrees[a]));

    let mut result = BTreeMap::new();
    result.insert("AK".to_string(), PLANETS[order[0]].to_string());

    let positions = d1_positions(longitudes);
    let sthira = house::sthira_karakas(&positions);
    let father = sthira[0];
    let mut mother = sthira[1];
    // 混合制的 MK 空缺由月亮、火星中六力较强者补位。
    if let Some(sb) = shadbala {
        if sb.len() >= 3 && (sb[1] - sb[2]).abs() > 0.0 {
            mother = if sb[1] > sb[2] { 1 } else { 2 };
        }
    }

    let fixed_for = |role: &str| -> &'static str {
        match role {
            "AmK" => "Mercury",
            "BK" => "Mars",
            "MK" => PLANETS[mother],
            "PiK" => PLANETS[father],
            "PK" => "Saturn",
            "GK" => "Mercury",
            _ => PLANETS[order[0]],
        }
    };

    let mut index = 1usize;
    let rest = &order[1..];
    let mut cursor = 0usize;
    while cursor < rest.len() {
        let key_deg = degrees[rest[cursor]].floor() as i32;
        let start = cursor;
        while cursor < rest.len() && (degrees[rest[cursor]].floor() as i32) == key_deg {
            cursor += 1;
        }
        let tied = &rest[start..cursor];
        let roles = &ROLES[index..index + tied.len()];
        for &role in &roles[..roles.len() - 1] {
            result.insert(role.to_string(), fixed_for(role).to_string());
        }
        result.insert(
            roles[roles.len() - 1].to_string(),
            PLANETS[tied[0]].to_string(),
        );
        index += tied.len();
    }

    result
}

/// 返回自然关系和复合关系。两交点共用自然关系，临时关系按各自位置取。
pub fn relationships(planet: usize, owner: usize, signs: &[usize; 9]) -> (i32, i32) {
    let natural = PLANET_RELATIONS[planet.min(RAHU_ID)][owner];
    let distance = (signs[owner] + 12 - signs[planet]) % 12;
    let adjustment = if TEMPORARY_FRIEND_RAASI_POSITIONS.contains(&distance) {
        1
    } else {
        -1
    };
    (natural, natural + adjustment)
}

pub fn is_home(planet: usize, sign: usize) -> bool {
    HOUSE_OWNERS[sign % 12] == planet
        || (planet == RAHU_ID && sign % 12 == AQUARIUS)
        || (planet == KETU_ID && sign % 12 == SCORPIO)
}

/// 擢升为 1，落陷为 -1，其余为 0。水星在处女座兼有本宫和擢升身份。
pub fn dignity(planet: usize, sign: usize) -> i32 {
    let s = sign % 12;
    let exalted = if planet == RAHU_ID {
        TAURUS
    } else if planet == KETU_ID {
        SCORPIO
    } else {
        ((PLANET_DEEP_EXALTATION_LONGITUDES[planet] / 30.0).floor() as usize) % 12
    };
    i32::from(s == exalted) - i32::from(s == (exalted + 6) % 12)
}

/// 计算九曜状态（年龄、清醒程度、情绪列表与活动）。
pub fn planet_states(
    longitudes: &BTreeMap<String, f64>,
    elapsed_seconds: f64,
    use_compound: bool,
) -> BTreeMap<String, PlanetState> {
    let asc = ((longitudes.get("Lagna").copied().unwrap_or(0.0).rem_euclid(360.0) / 30.0).floor()
        as usize)
        % 12;
    let mut signs = [0usize; 9];
    for (p, name) in PLANETS.iter().enumerate() {
        let lon = longitudes.get(*name).copied().unwrap_or(0.0).rem_euclid(360.0);
        signs[p] = ((lon / 30.0).floor() as usize) % 12;
    }
    let sun_lon = longitudes.get("Sun").copied().unwrap_or(0.0).rem_euclid(360.0);
    let moon_lon = longitudes.get("Moon").copied().unwrap_or(0.0).rem_euclid(360.0);
    let birth_star = (moon_lon * 27.0 / 360.0).floor() as isize + 1;
    let ghati = (elapsed_seconds / 1440.0).floor() as isize + 1;
    let malefics = [SUN_ID, MARS_ID, SATURN_ID, RAHU_ID, KETU_ID];

    let mut result = BTreeMap::new();
    for (p, &name) in PLANETS.iter().enumerate() {
        let longitude = longitudes.get(name).copied().unwrap_or(0.0).rem_euclid(360.0);
        let sign = signs[p];
        let degree = longitude.rem_euclid(30.0);
        let age_index = ((degree / 6.0).floor() as usize).min(4);
        let owner = HOUSE_OWNERS[sign];
        let own = is_home(p, sign);
        let exalted = dignity(p, sign) == 1;
        let (natural, compound) = relationships(p, owner, &signs);
        let relation = if use_compound { compound } else { natural };

        let alertness = if own || exalted {
            "Jaagrita"
        } else if relation < NEUTRAL_SAMAM {
            "Sushupta"
        } else {
            "Swapna"
        };

        let mut mood = Vec::new();
        if exalted {
            mood.push("Deepta".to_string());
        }
        if own {
            mood.push("Swastha".to_string());
        }
        if owner != p {
            const COMPOUND_MOODS: [&str; 5] =
                ["Duhkhita", "Duhkhita", "Deena", "Saanta", "Mudita"];
            let idx = compound.clamp(0, 4) as usize;
            mood.push(COMPOUND_MOODS[idx].to_string());
        }
        let companions = malefics
            .iter()
            .filter(|&&q| q != p && signs[q] == sign)
            .count();
        if companions >= 2 {
            mood.push("Vikala".to_string());
        }
        if malefics.contains(&owner) {
            mood.push("Khala".to_string());
        }
        let distance = ((longitude - sun_lon + 180.0).rem_euclid(360.0) - 180.0).abs();
        if p != SUN_ID && distance < 6.0 {
            mood.push("Kopita".to_string());
        }
        if (sign + 12 - asc) % 12 == 4 && companions > 0 {
            mood.push("Lajjita".to_string());
        }
        if exalted || sign == MOOLA_TRIKONA_OF_PLANETS[p] {
            mood.push("Garvita".to_string());
        }

        let star = (longitude * 27.0 / 360.0).floor() as isize + 1;
        let navamsa = (degree * 9.0 / 30.0).floor() as isize + 1;
        let activity = star * ((p + 1) as isize) * navamsa + birth_star + ghati + (asc as isize) + 1;
        let act_idx = (activity - 1).rem_euclid(12) as usize;
        let age = if ODD_SIGNS.contains(&sign) {
            AGES[age_index]
        } else {
            AGES[4 - age_index]
        };

        result.insert(
            name.to_string(),
            PlanetState {
                age: age.to_string(),
                alertness: alertness.to_string(),
                mood,
                activity: ACTIVITIES[act_idx].to_string(),
            },
        );
    }

    // 保留对 MERCURY_ID/JUPITER_ID 引用的编译安静检查
    let _ = (MOON_ID, MERCURY_ID, JUPITER_ID);
    result
}
