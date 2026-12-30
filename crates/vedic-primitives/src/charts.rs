//! 印度占星 23 套标准分盘（D1–D150）及其 JHora 变体方法实现。
//!
//! 洁净室依据 Parashara (BPHS) 与 JHora 公开分盘规则实现，覆盖当前工程全部 29 种
//! `(divisional_chart_factor, chart_method)` 组合。

use crate::calendar::BodyPosition;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ChartError {
    #[error("不支持的分盘组合: D{factor} (method={method})")]
    UnsupportedVarga { factor: usize, method: usize },
}

/// 计算单颗天体在指定分盘及变体下的 `(sign, in_sign_degree)`。
pub fn divisional_sign_and_degree(
    sign: usize,
    degree: f64,
    factor: usize,
    method: usize,
) -> Result<(usize, f64), ChartError> {
    let s = sign % 12;
    let deg = degree.rem_euclid(30.0);
    if factor == 1 {
        return Ok((s, deg));
    }

    let is_odd = s % 2 == 0; // 白羊(0)、双子(2)... 为阳性奇数宫
    let out_deg = (deg * (factor as f64)).rem_euclid(30.0);

    if factor == 30 && method == 1 {
        // Parashara Trimsamsa（非等分五段）
        let target = if is_odd {
            if deg <= 5.0 {
                0 // Aries
            } else if deg <= 10.0 {
                10 // Aquarius
            } else if deg <= 18.0 {
                8 // Sagittarius
            } else if deg <= 25.0 {
                2 // Gemini
            } else {
                6 // Libra
            }
        } else if deg <= 5.0 {
            1 // Taurus
        } else if deg <= 12.0 {
            5 // Virgo
        } else if deg <= 20.0 {
            11 // Pisces
        } else if deg <= 25.0 {
            9 // Capricorn
        } else {
            7 // Scorpio
        };
        return Ok((target, out_deg));
    }

    if factor == 0 {
        return Err(ChartError::UnsupportedVarga { factor, method });
    }
    if method == 1 && matches!(factor, 108 | 144) {
        // 复合分盘须先算外层宫内度数，分界处无法用一次等分替代。
        let outer = if factor == 108 { 9 } else { 12 };
        let (sign, degree) = divisional_sign_and_degree(s, deg, outer, 1)?;
        return divisional_sign_and_degree(sign, degree, 12, 1);
    }
    let step = 30.0 / (factor as f64);
    // 对齐 Python 浮点整除，先求余可保留 10° // (30° / 9) 等边界差异。
    let div = (((deg - deg % step) / step).round() as usize).min(factor - 1);

    let target_sign: usize = match (factor, method) {
        // D2 Hora: Uma-Shambhu (method 1)
        (2, 1) => {
            if is_odd {
                (2 * s + div) % 12
            } else {
                (2 * s + 1 - div) % 12
            }
        }
        // D3 Drekkana: Parashara Traditional (1) & Uma-Shambhu (5)
        (3, 1) => (s + 4 * div) % 12,
        (3, 5) => {
            if is_odd {
                (3 * s + div) % 12
            } else {
                (3 * s + 2 - div) % 12
            }
        }
        // D4 Chaturthamsa: Parashara
        (4, 1) => (s + 3 * div) % 12,
        // D5 Panchamsa: Parashara
        (5, 1) => {
            const ODD_D5: [usize; 5] = [0, 10, 8, 2, 6];
            const EVEN_D5: [usize; 5] = [1, 5, 11, 9, 7];
            if is_odd {
                ODD_D5[div]
            } else {
                EVEN_D5[div]
            }
        }
        // D6 Shashthamsa
        (6, 1) => {
            if is_odd {
                div % 12
            } else {
                (6 + div) % 12
            }
        }
        // D7 Saptamsa: Traditional (1) & 7-1 reverse (2)
        (7, 1) => {
            if is_odd {
                (s + div) % 12
            } else {
                (s + 6 + div) % 12
            }
        }
        (7, 2) => {
            if is_odd {
                (s + div) % 12
            } else {
                (s + 6 + 12 - (div % 12)) % 12
            }
        }
        // D8 Ashtamsa: Movable->Ar, Fixed->Sg, Dual->Le
        (8, 1) => {
            let start = match s % 3 {
                0 => 0,
                1 => 8,
                _ => 4,
            };
            (start + div) % 12
        }
        // D9 Navamsa: Parashara
        (9, 1) => (9 * s + div) % 12,
        // D10 Dasamsa: Traditional (1) & 5-8 reverse (3)
        (10, 1) => {
            if is_odd {
                (s + div) % 12
            } else {
                (s + 8 + div) % 12
            }
        }
        (10, 3) => {
            if is_odd {
                (s + div) % 12
            } else {
                (s + 4 + 12 - (div % 12)) % 12
            }
        }
        // D11 Rudramsa: start at (12 - s) % 12, proceed forward
        (11, 1) => (12 - s + div) % 12,
        // D12 Dwadasamsa
        (12, 1) => (s + div) % 12,
        // D16 Shodasamsa: Traditional (1) & Reverse for even signs (2)
        (16, 1) => ((s % 3) * 4 + div) % 12,
        (16, 2) => {
            if is_odd {
                ((s % 3) * 4 + div) % 12
            } else {
                ((s % 3) * 4 + 3 + 24 - div) % 12
            }
        }
        // D20 Vimsamsa: Movable->Ar, Fixed->Sg, Dual->Le
        (20, 1) => {
            let start = match s % 3 {
                0 => 0,
                1 => 8,
                _ => 4,
            };
            (start + div) % 12
        }
        // D24 Siddhamsa: Traditional (1) & Reverse for even signs (2)
        (24, 1) => {
            if is_odd {
                (4 + div) % 12
            } else {
                (3 + div) % 12
            }
        }
        (24, 2) => {
            if is_odd {
                (4 + div) % 12
            } else {
                (3 + 24 - (div % 12)) % 12
            }
        }
        // D27 Bhamsha: Fire->Ar, Earth->Cn, Air->Li, Water->Cp
        (27, 1) => ((s % 4) * 3 + div) % 12,
        // D40 Khavedamsa
        (40, 1) => {
            if is_odd {
                div % 12
            } else {
                (6 + div) % 12
            }
        }
        // D45 Akshavedamsa
        (45, 1) => ((s % 3) * 4 + div) % 12,
        // D60 Shashtiamsa: Traditional (1) & Reverse from Aries/Pisces (3)
        (60, 1) => (s + div) % 12,
        (60, 3) => {
            if is_odd {
                div % 12
            } else {
                (11 + 12 - (div % 12)) % 12
            }
        }
        // D81 Navamsa-Navamsa (continuous from D9 start)
        (81, 1) => (9 * s + div) % 12,
        // D150 Nadiamsa equal-division chart
        (150, 1) => {
            if is_odd {
                div % 12
            } else {
                (6 + div) % 12
            }
        }
        _ => return Err(ChartError::UnsupportedVarga { factor, method }),
    };

    Ok((target_sign, out_deg))
}

/// 批量将 D1 位置映射到目标分盘位置。
pub fn divisional_positions_from_rasi(
    rasi_positions: &[BodyPosition],
    factor: usize,
    method: usize,
) -> Result<Vec<BodyPosition>, ChartError> {
    rasi_positions
        .iter()
        .map(|pos| {
            let (sign, degree) = divisional_sign_and_degree(pos.sign, pos.degree, factor, method)?;
            Ok(BodyPosition {
                body: pos.body,
                sign,
                degree,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::BodyId;

    #[test]
    fn exact_varga_boundaries_match_python() {
        for (sign, edge, factor, expected) in [
            (0, 5.0, 30, 0),
            (0, 10.0, 30, 10),
            (0, 18.0, 30, 8),
            (0, 25.0, 30, 2),
            (1, 5.0, 30, 1),
            (1, 12.0, 30, 5),
            (1, 20.0, 30, 11),
            (1, 25.0, 30, 9),
            (0, 10.0, 9, 2),
            (0, 10.0, 108, 2),
            (0, 10.0, 27, 8),
            (0, 10.0, 150, 1),
        ] {
            assert_eq!(
                divisional_sign_and_degree(sign, edge, factor, 1).unwrap(),
                (expected, 0.0)
            );
        }
        assert_eq!(
            divisional_sign_and_degree(0, 10.0000001, 9, 1).unwrap().0,
            3
        );
    }

    #[test]
    fn key_vargas_match_classical_rules() {
        assert_eq!(divisional_sign_and_degree(0, 1.0, 2, 1).unwrap().0, 0);
        assert_eq!(divisional_sign_and_degree(1, 1.0, 2, 1).unwrap().0, 3);
        assert_eq!(divisional_sign_and_degree(1, 20.0, 2, 1).unwrap().0, 2);
        assert_eq!(divisional_sign_and_degree(1, 1.0, 3, 5).unwrap().0, 5);
        assert_eq!(divisional_sign_and_degree(1, 25.0, 3, 5).unwrap().0, 3);
        assert_eq!(divisional_sign_and_degree(0, 4.9, 30, 1).unwrap().0, 0);
        assert_eq!(divisional_sign_and_degree(0, 5.1, 30, 1).unwrap().0, 10);
        assert_eq!(divisional_sign_and_degree(1, 11.9, 30, 1).unwrap().0, 5);
        assert_eq!(divisional_sign_and_degree(0, 30.0 * 12.5 / 108.0, 108, 1).unwrap().0, 1);
        let batch = divisional_positions_from_rasi(
            &[BodyPosition {
                body: BodyId::Planet(0),
                sign: 0,
                degree: 15.0,
            }],
            9,
            1,
        )
        .unwrap();
        assert_eq!(batch[0].sign, 4);
    }
}
