//! 印度占星宫位关系、Jaimini 星座相位（Rasi Drishti）、五重友敌、共同宫主与强弱比较。

use crate::calendar::{parse_house_planet_list, BodyId, BodyPosition};
use crate::constants::{
    AQUARIUS, DUAL_SIGNS, EXALTED_UCCHAM, FIXED_SIGNS, HOUSE_OWNERS, HOUSE_STRENGTHS_OF_PLANETS,
    JUPITER_ID, KETU_ID, MARS_ID, MERCURY_ID, MOON_ID, PLANET_RELATIONS, RAHU_ID, SATURN_ID,
    SCORPIO, SUN_ID, TEMPORARY_FRIEND_RAASI_POSITIONS, VENUS_ID,
};

/// 12 宫各自的四正宫（Kendra，1-based 编号，与 JHora/PyJHora 合约一致）。
pub fn kendras() -> [[usize; 4]; 12] {
    std::array::from_fn(|i| {
        [
            (i % 12) + 1,
            ((i + 3) % 12) + 1,
            ((i + 6) % 12) + 1,
            ((i + 9) % 12) + 1,
        ]
    })
}

/// 返回按 Jaimini Rasi Drishti 向目标星座投射相位的星座列表（长度 3）。
pub fn aspecting_signs_of_rasi(sign: usize) -> [usize; 3] {
    let s = sign % 12;
    match s % 3 {
        // 动宫受非相邻的三个定宫相位
        0 => {
            let adj = (s + 1) % 12;
            let mut out = [0usize; 3];
            let mut idx = 0;
            for fixed in [1, 4, 7, 10] {
                if fixed != adj {
                    out[idx] = fixed;
                    idx += 1;
                }
            }
            out
        }
        // 定宫受非相邻的三个动宫相位
        1 => {
            let adj = (s + 11) % 12;
            let mut out = [0usize; 3];
            let mut idx = 0;
            for movable in [0, 3, 6, 9] {
                if movable != adj {
                    out[idx] = movable;
                    idx += 1;
                }
            }
            out
        }
        // 双体宫受其余三个双体宫相位
        _ => {
            let mut out = [0usize; 3];
            let mut idx = 0;
            for dual in [2, 5, 8, 11] {
                if dual != s {
                    out[idx] = dual;
                    idx += 1;
                }
            }
            out
        }
    }
}

/// 返回在 `houses` 盘面中通过 Jaimini Rasi Drishti 相位照射到 `raasi` 的全部行星编号。
pub fn aspected_planets_of_raasi(houses: &[String; 12], raasi: usize) -> Vec<usize> {
    let (parsed, _) = parse_house_planet_list(houses);
    let mut planets = Vec::new();
    for src in aspecting_signs_of_rasi(raasi) {
        planets.extend_from_slice(&parsed[src]);
    }
    planets
}

/// 依据盘面位置计算九曜五重复合关系矩阵（Panchadha Maitri：0=大敌 .. 4=大友，自身为 0）。
pub fn compound_relationships(houses: &[String; 12]) -> [[i32; 9]; 9] {
    let (parsed, _) = parse_house_planet_list(houses);
    let mut sign_of = [0usize; 9];
    for (sign, list) in parsed.iter().enumerate() {
        for &p in list {
            if p < 9 {
                sign_of[p] = sign;
            }
        }
    }

    let mut matrix = [[0i32; 9]; 9];
    for p1 in 0..9 {
        for p2 in 0..9 {
            if p1 == p2 {
                matrix[p1][p2] = 0;
                continue;
            }
            let natural = PLANET_RELATIONS[p1][p2];
            let dist = (sign_of[p2] + 12 - sign_of[p1]) % 12;
            let temp = if TEMPORARY_FRIEND_RAASI_POSITIONS.contains(&dist) {
                1
            } else {
                -1
            };
            matrix[p1][p2] = natural + temp;
        }
    }
    matrix
}

fn extract_planet_signs_and_degrees(positions: &[BodyPosition]) -> ([usize; 9], [f64; 9]) {
    let mut signs = [0usize; 9];
    let mut degrees = [0.0f64; 9];
    for pos in positions {
        if let BodyId::Planet(pid) = pos.body {
            if pid < 9 {
                signs[pid] = pos.sign % 12;
                degrees[pid] = pos.degree.rem_euclid(30.0);
            }
        }
    }
    (signs, degrees)
}

fn modality_rank(sign: usize) -> usize {
    let s = sign % 12;
    if DUAL_SIGNS.contains(&s) {
        3
    } else if FIXED_SIGNS.contains(&s) {
        2
    } else {
        1
    }
}

fn sign_aspect_support(signs: &[usize; 9], target: usize) -> usize {
    let dispositor = HOUSE_OWNERS[target % 12];
    let aspecting = aspecting_signs_of_rasi(target);
    let relevant = [MERCURY_ID, JUPITER_ID, dispositor];
    let mut score = 0usize;
    for &p in &relevant {
        if signs[p] == target || aspecting.contains(&signs[p]) {
            score += 1;
        }
    }
    score
}

/// 按 Jaimini 规则比较两颗行星在盘面中的强弱，返回较强者。
pub fn stronger_planet_from_positions(
    positions: &[BodyPosition],
    p1: usize,
    p2: usize,
) -> usize {
    let (signs, degrees) = extract_planet_signs_and_degrees(positions);
    let s1 = signs[p1];
    let s2 = signs[p2];

    // 同宫时第一候选擢升优先，否则按宫内原始度数，等度取第二候选。
    if s1 == s2 {
        let first_exalted = HOUSE_STRENGTHS_OF_PLANETS[p1][s1] == EXALTED_UCCHAM;
        return if first_exalted || degrees[p1] > degrees[p2] {
            p1
        } else {
            p2
        };
    }

    // 1. 所在星座同宫伴星数（含自身，即星座行星总数）
    let count1 = signs.iter().filter(|&&s| s == s1).count();
    let count2 = signs.iter().filter(|&&s| s == s2).count();
    if count1 != count2 {
        return if count1 > count2 { p1 } else { p2 };
    }

    // 2. 所在星座受水星、木星及定位星同宫/星座相位支持度
    let sup1 = sign_aspect_support(&signs, s1);
    let sup2 = sign_aspect_support(&signs, s2);
    if sup1 != sup2 {
        return if sup1 > sup2 { p1 } else { p2 };
    }

    // 3. 先判擢升（擢升优先于本宫/入庙），再比尊贵等级
    let ex1 = HOUSE_STRENGTHS_OF_PLANETS[p1][s1] == EXALTED_UCCHAM;
    let ex2 = HOUSE_STRENGTHS_OF_PLANETS[p2][s2] == EXALTED_UCCHAM;
    if ex1 != ex2 {
        return if ex1 { p1 } else { p2 };
    }
    let dig1 = HOUSE_STRENGTHS_OF_PLANETS[p1][s1];
    let dig2 = HOUSE_STRENGTHS_OF_PLANETS[p2][s2];
    if dig1 != dig2 {
        return if dig1 > dig2 { p1 } else { p2 };
    }

    // 4. 星座性质（双体 > 固定 > 变动）
    let mod1 = modality_rank(s1);
    let mod2 = modality_rank(s2);
    if mod1 != mod2 {
        return if mod1 > mod2 { p1 } else { p2 };
    }

    // 5. 宫内度数比较（按原始黄道宫内度数）
    let d1 = degrees[p1];
    let d2 = degrees[p2];
    if d1 >= d2 {
        p1
    } else {
        p2
    }
}

/// 判定某星座的守护星；天蝎（Mars/Ketu）与水瓶（Saturn/Rahu）按盘面强弱选择。
pub fn house_owner_from_positions(
    positions: &[BodyPosition],
    sign: usize,
    check_during_dhasa: bool,
) -> usize {
    let s = sign % 12;
    let (p_trad, p_node) = match s {
        SCORPIO => (MARS_ID, KETU_ID),
        AQUARIUS => (SATURN_ID, RAHU_ID),
        _ => return HOUSE_OWNERS[s],
    };
    let (signs, _) = extract_planet_signs_and_degrees(positions);
    let s_trad = signs[p_trad];
    let s_node = signs[p_node];

    if check_during_dhasa {
        if s_trad == s && s_node != s {
            return p_node;
        }
        if s_node == s && s_trad != s {
            return p_trad;
        }
    }
    stronger_planet_from_positions(positions, p_trad, p_node)
}

/// 按 Jaimini Rasi Bala 规则比较两个星座强弱，返回较强星座索引（`0..12`）。
pub fn stronger_rasi_from_positions(
    positions: &[BodyPosition],
    rasi1: usize,
    rasi2: usize,
) -> usize {
    let r1 = rasi1 % 12;
    let r2 = rasi2 % 12;
    let (signs, degrees) = extract_planet_signs_and_degrees(positions);

    let occ1: Vec<usize> = (0..9).filter(|&p| signs[p] == r1).collect();
    let occ2: Vec<usize> = (0..9).filter(|&p| signs[p] == r2).collect();

    // 1. 占宫行星数
    if occ1.len() != occ2.len() {
        return if occ1.len() > occ2.len() { r1 } else { r2 };
    }

    // 2. 占宫或相位支持（水星、木星、本宫宫主）
    let sup1 = sign_aspect_support(&signs, r1);
    let sup2 = sign_aspect_support(&signs, r2);
    if sup1 != sup2 {
        return if sup1 > sup2 { r1 } else { r2 };
    }

    // 3. 宫内是否有旺星
    let ex1 = occ1
        .iter()
        .any(|&p| HOUSE_STRENGTHS_OF_PLANETS[p][r1] == EXALTED_UCCHAM);
    let ex2 = occ2
        .iter()
        .any(|&p| HOUSE_STRENGTHS_OF_PLANETS[p][r2] == EXALTED_UCCHAM);
    if ex1 != ex2 {
        return if ex1 { r1 } else { r2 };
    }

    // 4. 宫主异奇偶规则（Naisargika/Dasha Rasi Bala）
    let owner1 = house_owner_from_positions(positions, r1, true);
    let owner2 = house_owner_from_positions(positions, r2, true);
    let diff_parity1 = (r1 % 2) != (signs[owner1] % 2);
    let diff_parity2 = (r2 % 2) != (signs[owner2] % 2);
    if diff_parity1 != diff_parity2 {
        return if diff_parity1 { r1 } else { r2 };
    }

    // 5. 星座性质（双体 > 固定 > 变动）
    let mod1 = modality_rank(r1);
    let mod2 = modality_rank(r2);
    if mod1 != mod2 {
        return if mod1 > mod2 { r1 } else { r2 };
    }

    // 6. 宫主宫内度数比较
    let d1 = degrees[owner1];
    let d2 = degrees[owner2];
    if (d1 - d2).abs() > 1e-12 {
        return if d1 > d2 { r1 } else { r2 };
    }

    // 7. 兜底比较宫主本身强弱
    let stronger_lord = stronger_planet_from_positions(positions, owner1, owner2);
    if stronger_lord == owner1 {
        r1
    } else {
        r2
    }
}

/// Jaimini 七固定征象星（Sthira Karakas）：
/// `[Father=stronger(Sun,Ven), Mother=stronger(Moon,Mars), Mars, Mercury, Jupiter, Venus, Saturn]`。
pub fn sthira_karakas(positions: &[BodyPosition]) -> [usize; 7] {
    let father = stronger_planet_from_positions(positions, SUN_ID, VENUS_ID);
    let mother = stronger_planet_from_positions(positions, MOON_ID, MARS_ID);
    [
        father, mother, MARS_ID, MERCURY_ID, JUPITER_ID, VENUS_ID, SATURN_ID,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::house_planet_list;

    #[test]
    fn rasi_drishti_and_compound_relations() {
        let pos = vec![
            BodyPosition { body: BodyId::Ascendant, sign: 11, degree: 17.2 },
            BodyPosition { body: BodyId::Planet(0), sign: 8, degree: 15.8 },
            BodyPosition { body: BodyId::Planet(1), sign: 10, degree: 4.1 },
            BodyPosition { body: BodyId::Planet(2), sign: 7, degree: 15.1 },
            BodyPosition { body: BodyId::Planet(3), sign: 9, degree: 1.1 },
            BodyPosition { body: BodyId::Planet(4), sign: 2, degree: 10.5 },
            BodyPosition { body: BodyId::Planet(5), sign: 9, degree: 11.6 },
            BodyPosition { body: BodyId::Planet(6), sign: 8, degree: 21.0 },
            BodyPosition { body: BodyId::Planet(7), sign: 9, degree: 22.2 },
            BodyPosition { body: BodyId::Planet(8), sign: 3, degree: 22.2 },
        ];
        let h2p = house_planet_list(&pos);
        let mut asp0 = aspected_planets_of_raasi(&h2p, 0);
        asp0.sort();
        assert_eq!(asp0, vec![1, 2]);
        let rel = compound_relationships(&h2p);
        assert_eq!(rel[0], [0, 4, 4, 3, 2, 2, 0, 2, 1]);
        assert_eq!(rel[8], [2, 1, 2, 1, 3, 0, 0, 1, 0]);
        assert_eq!(house_owner_from_positions(&pos, SCORPIO, true), KETU_ID);
    }

    #[test]
    fn same_sign_fixed_karakas_and_co_lords() {
        let mut positions: Vec<_> = (0..9)
            .map(|id| BodyPosition {
                body: BodyId::Planet(id),
                sign: id,
                degree: 8.0,
            })
            .collect();
        positions[SUN_ID].sign = 11;
        positions[SUN_ID].degree = 11.68484514394737;
        positions[VENUS_ID].sign = 11;
        positions[VENUS_ID].degree = 8.24973531764357;
        assert_eq!(sthira_karakas(&positions)[0], SUN_ID);
        positions[SUN_ID].degree = 5.0;
        assert_eq!(sthira_karakas(&positions)[0], VENUS_ID);
        positions[SUN_ID].sign = 0;
        positions[VENUS_ID].sign = 0;
        assert_eq!(sthira_karakas(&positions)[0], SUN_ID);

        positions[SATURN_ID].sign = 2;
        positions[RAHU_ID].sign = 2;
        assert_eq!(
            house_owner_from_positions(&positions, AQUARIUS, true),
            RAHU_ID
        );
        positions[SATURN_ID].degree = 10.0;
        assert_eq!(
            house_owner_from_positions(&positions, AQUARIUS, true),
            SATURN_ID
        );
        positions[KETU_ID].sign = 2;
        assert_eq!(
            house_owner_from_positions(&positions, SCORPIO, true),
            KETU_ID
        );
    }

    #[test]
    fn aquarius_colord_exaltation_and_raw_degree_tiebreakers() {
        // case20 边界：Rahu 在双子座擢升(4)应胜过 Saturn 在摩羯座入庙(5)
        let pos_exalted = vec![
            BodyPosition { body: BodyId::Ascendant, sign: 4, degree: 3.573 },
            BodyPosition { body: BodyId::Planet(0), sign: 5, degree: 15.063 },
            BodyPosition { body: BodyId::Planet(1), sign: 11, degree: 3.031 },
            BodyPosition { body: BodyId::Planet(2), sign: 0, degree: 2.097 },
            BodyPosition { body: BodyId::Planet(3), sign: 6, degree: 10.733 },
            BodyPosition { body: BodyId::Planet(4), sign: 8, degree: 24.906 },
            BodyPosition { body: BodyId::Planet(5), sign: 4, degree: 4.581 },
            BodyPosition { body: BodyId::Planet(6), sign: 9, degree: 2.332 },
            BodyPosition { body: BodyId::Planet(7), sign: 2, degree: 0.163 },
            BodyPosition { body: BodyId::Planet(8), sign: 8, degree: 0.163 },
        ];
        assert_eq!(house_owner_from_positions(&pos_exalted, AQUARIUS, true), RAHU_ID);
        // 金牛(主金星 4.581°) 强于 天蝎(主计都 0.163°)
        assert_eq!(stronger_rasi_from_positions(&pos_exalted, 1, 7), 1);

        // case10 边界：Saturn(18.901°) 与 Rahu(19.48°) 其他条件打平时按原始度数比强弱
        let pos_deg = vec![
            BodyPosition { body: BodyId::Ascendant, sign: 8, degree: 2.773 },
            BodyPosition { body: BodyId::Planet(0), sign: 5, degree: 18.398 },
            BodyPosition { body: BodyId::Planet(1), sign: 6, degree: 22.853 },
            BodyPosition { body: BodyId::Planet(2), sign: 8, degree: 11.564 },
            BodyPosition { body: BodyId::Planet(3), sign: 5, degree: 2.072 },
            BodyPosition { body: BodyId::Planet(4), sign: 5, degree: 12.371 },
            BodyPosition { body: BodyId::Planet(5), sign: 6, degree: 19.89 },
            BodyPosition { body: BodyId::Planet(6), sign: 7, degree: 18.901 },
            BodyPosition { body: BodyId::Planet(7), sign: 4, degree: 19.48 },
            BodyPosition { body: BodyId::Planet(8), sign: 10, degree: 19.48 },
        ];
        assert_eq!(house_owner_from_positions(&pos_deg, AQUARIUS, true), RAHU_ID);
    }
}
