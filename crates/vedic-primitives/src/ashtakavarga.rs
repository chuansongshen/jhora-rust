//! 印度占星八分盘（Ashtakavarga：Bhinna / Samudhaya / Prastara）。
//!
//! 严格按 Parashara (BPHS 第 66–72 章) 标准吉点宫位表独立实现。

use crate::calendar::parse_house_planet_list;

/// BPHS 标准八分盘吉点表（1-based 宫位偏移）。
/// 外层 0..7 依次为目标天体 Sun, Moon, Mars, Mercury, Jupiter, Venus, Saturn, Lagna；
/// 内层 0..7 依次为贡献源 Sun, Moon, Mars, Mercury, Jupiter, Venus, Saturn, Lagna。
const BINDU_OFFSETS: [[&[usize]; 8]; 8] = [
    // 0: Sun (48 bindus)
    [
        &[1, 2, 4, 7, 8, 9, 10, 11],
        &[3, 6, 10, 11],
        &[1, 2, 4, 7, 8, 9, 10, 11],
        &[3, 5, 6, 9, 10, 11, 12],
        &[5, 6, 9, 11],
        &[6, 7, 12],
        &[1, 2, 4, 7, 8, 9, 10, 11],
        &[3, 4, 6, 10, 11, 12],
    ],
    // 1: Moon (49 bindus)
    [
        &[3, 6, 7, 8, 10, 11],
        &[1, 3, 6, 7, 9, 10, 11],
        &[2, 3, 5, 6, 10, 11],
        &[1, 3, 4, 5, 7, 8, 10, 11],
        &[1, 2, 4, 7, 8, 10, 11],
        &[3, 4, 5, 7, 9, 10, 11],
        &[3, 5, 6, 11],
        &[3, 6, 10, 11],
    ],
    // 2: Mars (39 bindus)
    [
        &[3, 5, 6, 10, 11],
        &[3, 6, 11],
        &[1, 2, 4, 7, 8, 10, 11],
        &[3, 5, 6, 11],
        &[6, 10, 11, 12],
        &[6, 8, 11, 12],
        &[1, 4, 7, 8, 9, 10, 11],
        &[1, 3, 6, 10, 11],
    ],
    // 3: Mercury (54 bindus)
    [
        &[5, 6, 9, 11, 12],
        &[2, 4, 6, 8, 10, 11],
        &[1, 2, 4, 7, 8, 9, 10, 11],
        &[1, 3, 5, 6, 9, 10, 11, 12],
        &[6, 8, 11, 12],
        &[1, 2, 3, 4, 5, 8, 9, 11],
        &[1, 2, 4, 7, 8, 9, 10, 11],
        &[1, 2, 4, 6, 8, 10, 11],
    ],
    // 4: Jupiter (56 bindus)
    [
        &[1, 2, 3, 4, 7, 8, 9, 10, 11],
        &[2, 5, 7, 9, 11],
        &[1, 2, 4, 7, 8, 10, 11],
        &[1, 2, 4, 5, 6, 9, 10, 11],
        &[1, 2, 3, 4, 7, 8, 10, 11],
        &[2, 5, 6, 9, 10, 11],
        &[3, 5, 6, 12],
        &[1, 2, 4, 5, 6, 7, 9, 10, 11],
    ],
    // 5: Venus (52 bindus)
    [
        &[8, 11, 12],
        &[1, 2, 3, 4, 5, 8, 9, 11, 12],
        &[3, 4, 6, 9, 11, 12],
        &[3, 5, 6, 9, 11],
        &[5, 8, 9, 10, 11],
        &[1, 2, 3, 4, 5, 8, 9, 10, 11],
        &[3, 4, 5, 8, 9, 10, 11],
        &[1, 2, 3, 4, 5, 8, 9, 11],
    ],
    // 6: Saturn (39 bindus)
    [
        &[1, 2, 4, 7, 8, 10, 11],
        &[3, 6, 11],
        &[3, 5, 6, 10, 11, 12],
        &[6, 8, 9, 10, 11, 12],
        &[5, 6, 11, 12],
        &[6, 11, 12],
        &[3, 5, 6, 11],
        &[1, 3, 4, 6, 10, 11],
    ],
    // 7: Lagna (49 bindus)
    [
        &[3, 4, 6, 10, 11, 12],
        &[3, 6, 10, 11, 12],
        &[1, 3, 6, 10, 11],
        &[1, 2, 4, 6, 8, 10, 11],
        &[1, 2, 4, 5, 6, 7, 9, 10, 11],
        &[1, 2, 3, 4, 5, 8, 9],
        &[1, 3, 4, 6, 10, 11],
        &[3, 6, 10, 11],
    ],
];

/// 八分盘输出结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AshtakavargaResult {
    /// 8 个天体（Sun..Saturn, Lagna）各自的 12 宫 Bhinna 得分。
    pub bhinna: [[i32; 12]; 8],
    /// 七曜合计 Samudhaya Ashtakavarga（12 宫，不含 Lagna，总和固定 337）。
    pub samudhaya: [i32; 12],
    /// Prastara 展开表：`prastara[target][contributor][sign]`（0 或 1）。
    pub prastara: [[[i32; 12]; 8]; 8],
}

/// 由 12 宫盘面字符串数组计算 Bhinna / Samudhaya / Prastara 八分盘。
pub fn compute_ashtakavarga(houses: &[String; 12]) -> AshtakavargaResult {
    let (parsed, asc) = parse_house_planet_list(houses);
    let mut signs = [0usize; 8];
    for (sign, list) in parsed.iter().enumerate() {
        for &p in list {
            if p < 7 {
                signs[p] = sign;
            }
        }
    }
    signs[7] = asc.unwrap_or(0);

    compute_ashtakavarga_from_signs(signs)
}

/// 由七曜 + 上升点所在星座数组（长度 8）计算八分盘。
pub fn compute_ashtakavarga_from_signs(signs: [usize; 8]) -> AshtakavargaResult {
    let mut bhinna = [[0i32; 12]; 8];
    let mut prastara = [[[0i32; 12]; 8]; 8];

    for target in 0..8 {
        for contributor in 0..8 {
            let base = signs[contributor] % 12;
            for &offset in BINDU_OFFSETS[target][contributor] {
                let s = (base + offset - 1) % 12;
                prastara[target][contributor][s] = 1;
                bhinna[target][s] += 1;
            }
        }
    }

    let mut samudhaya = [0i32; 12];
    for s in 0..12 {
        let mut total = 0;
        for target in 0..7 {
            total += bhinna[target][s];
        }
        samudhaya[s] = total;
    }

    AshtakavargaResult {
        bhinna,
        samudhaya,
        prastara,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_bphs_totals_match_337() {
        let res = compute_ashtakavarga_from_signs([0; 8]);
        let totals: Vec<i32> = res.bhinna.iter().map(|r| r.iter().sum()).collect();
        assert_eq!(totals, vec![48, 49, 39, 54, 56, 52, 39, 49]);
        assert_eq!(res.samudhaya.iter().sum::<i32>(), 337);
        assert_eq!(
            res.samudhaya,
            [24, 22, 29, 26, 25, 34, 19, 26, 26, 36, 54, 16]
        );
    }

    #[test]
    fn sample_1990_chart_matches_expected_sav() {
        let h: [String; 12] = [
            "".into(),
            "".into(),
            "4".into(),
            "8".into(),
            "".into(),
            "".into(),
            "".into(),
            "2".into(),
            "0/6".into(),
            "3/5/7".into(),
            "1".into(),
            "L".into(),
        ];
        let res = compute_ashtakavarga(&h);
        assert_eq!(res.bhinna[0], [2, 3, 6, 5, 4, 4, 4, 4, 7, 3, 3, 3]);
        assert_eq!(res.samudhaya, [29, 30, 30, 24, 27, 30, 31, 29, 32, 25, 21, 29]);
    }
}
