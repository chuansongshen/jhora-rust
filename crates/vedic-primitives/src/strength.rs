//! Shadbala 与 Bhava Bala 基础原语（BPHS 洁净室实现）。
//!
//! 覆盖七曜六力基础子项及十二宫方向力/相位力底层函数，供上层业务与回归兼容层复用。

use crate::calendar::{
    gregorian_to_jd, house_planet_list, jd_to_gregorian, BodyId, BodyPosition, CivilDate, Place,
};
use crate::charts::divisional_positions_from_rasi;
use crate::constants::{
    daily_mean_motion, ABDAHIPATHI_WEEKDAYS, CHATUSHPADA_RASIS, HORA_BALA_HORA_ORDER,
    HOUSE_OWNERS, JALACHARA_RASI_LONGITUDES, JUPITER_ID, KEETA_RASIS, MERCURY_ID,
    MOOLA_TRIKONA_OF_PLANETS, NARA_RASI_LONGITUDES, PLANET_DEEP_DEBILITATION_LONGITUDES,
    PLANET_MEAN_POSITIONS_EPOCH_UJJAIN_1900, SAPTHAVARGAJA_FACTORS, SHAD_BALA_FACTORS,
    SWE_JUPITER, SWE_MARS, SWE_MERCURY, SWE_SATURN, SWE_VENUS,
};
use crate::drik::{rasi_chart, sunrise, sunset, vaara};
use crate::house::compound_relationships;

/// 距离 1900-01-01 Ujjain（76°E）历元的天数。
pub fn days_from_epoch(jd_local: f64, place: &Place) -> f64 {
    let epoch_jd = gregorian_to_jd(CivilDate {
        year: 1900,
        month: 1,
        day: 1,
    });
    (jd_local - epoch_jd) + (76.0 - place.longitude) / 360.0
}

fn planet_signs_7(positions: &[BodyPosition]) -> [usize; 7] {
    let mut signs = [0usize; 7];
    for pos in positions {
        if let BodyId::Planet(pid) = pos.body {
            if pid < 7 {
                signs[pid] = pos.sign % 12;
            }
        }
    }
    signs
}

fn asc_sign(positions: &[BodyPosition]) -> usize {
    positions
        .iter()
        .find(|p| p.body == BodyId::Ascendant)
        .map(|p| p.sign % 12)
        .unwrap_or(0)
}

/// Sapta Varga 单张分盘尊贵得分（长度 7，对应 Sun..Saturn）。
///
/// D1 中落入 Moola Trikona 记 45，本宫记 30；其余按五重复合友敌记 22.5 / 15 / 7.5 / 3.75 / 1.875。
pub fn sapthavargaja_bala_single(
    positions: &[BodyPosition],
    factor: usize,
    compound_rel: &[[i32; 9]; 9],
) -> [f64; 7] {
    let signs = planet_signs_7(positions);
    let mut scores = [0.0f64; 7];
    for p in 0..7 {
        let s = signs[p];
        if factor == 1 && s == MOOLA_TRIKONA_OF_PLANETS[p] {
            scores[p] = 45.0;
        } else if HOUSE_OWNERS[s] == p {
            scores[p] = 30.0;
        } else {
            let lord = HOUSE_OWNERS[s];
            scores[p] = match compound_rel[p][lord] {
                4 => 22.5,
                3 => 15.0,
                2 => 7.5,
                1 => 3.75,
                _ => 1.875,
            };
        }
    }
    scores
}

/// Ojayugmarasyamsa Bala（本命盘与九分盘阴阳宫得力，每项 15 virupa）。
pub fn ojayugama_bala(rasi_positions: &[BodyPosition], navamsa_positions: &[BodyPosition]) -> [f64; 7] {
    let d1 = planet_signs_7(rasi_positions);
    let d9 = planet_signs_7(navamsa_positions);
    let mut scores = [0.0f64; 7];
    for p in 0..7 {
        let prefers_even = p == 1 || p == 5; // Moon, Venus
        let mut val = 0.0;
        if (d1[p] % 2 == 1) == prefers_even {
            val += 15.0;
        }
        if (d9[p] % 2 == 1) == prefers_even {
            val += 15.0;
        }
        scores[p] = val;
    }
    scores
}

/// Kendradi Bala（四正宫 60 / 续宫 30 / 果宫 15）。
pub fn kendra_bala(rasi_positions: &[BodyPosition]) -> [f64; 7] {
    let asc = asc_sign(rasi_positions);
    let signs = planet_signs_7(rasi_positions);
    let mut scores = [0.0f64; 7];
    for p in 0..7 {
        let house_offset = (signs[p] + 12 - asc) % 12;
        scores[p] = match house_offset % 3 {
            0 => 60.0,
            1 => 30.0,
            _ => 15.0,
        };
    }
    scores
}

/// Tribhaga Bala（木星恒得 60；白昼三段依次水/日/土得 60，黑夜三段依次月/金/火得 60）。
pub fn tribhaga_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 7]> {
    let (_, _, _, birth_hour) = jd_to_gregorian(jd_local);
    let (sr_hour, _, _) = sunrise(jd_local, place)?;
    let (ss_hour, _, _) = sunset(jd_local, place)?;

    let mut scores = [0.0f64; 7];
    scores[JUPITER_ID] = 60.0;

    let winner = if birth_hour >= sr_hour && birth_hour <= ss_hour {
        let span = (ss_hour - sr_hour).max(1e-6);
        let third = (((birth_hour - sr_hour) * 3.0 / span).floor() as usize).min(2);
        [3, 0, 6][third]
    } else if birth_hour < sr_hour {
        let (prev_ss, _, _) = sunset(jd_local - 1.0, place)?;
        let span = ((sr_hour + 24.0) - prev_ss).max(1e-6);
        let third = ((((birth_hour + 24.0) - prev_ss) * 3.0 / span).floor() as usize).min(2);
        [1, 5, 2][third]
    } else {
        let (next_sr, _, _) = sunrise(jd_local + 1.0, place)?;
        let span = ((next_sr + 24.0) - ss_hour).max(1e-6);
        let third = (((birth_hour - ss_hour) * 3.0 / span).floor() as usize).min(2);
        [1, 5, 2][third]
    };

    scores[winner] = 60.0;
    Ok(scores)
}

/// Vara Bala（星期主星得 45 virupa；日出前归属前一日）。
pub fn vaaradhipathi(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 7]> {
    let (_, _, _, birth_hour) = jd_to_gregorian(jd_local);
    let (sr_hour, _, _) = sunrise(jd_local, place)?;
    let effective_jd = if birth_hour < sr_hour {
        jd_local - 1.0
    } else {
        jd_local
    };
    let day_lord = vaara(effective_jd, place) % 7;
    let mut scores = [0.0f64; 7];
    scores[day_lord] = 45.0;
    Ok(scores)
}

fn aspect_virupas(angle: f64, planet: usize, house: bool) -> f64 {
    let base = if angle < 30.0 {
        0.0
    } else if angle < 60.0 {
        0.5 * (angle - 30.0)
    } else if angle < 90.0 {
        angle - 45.0
    } else if angle < 120.0 {
        0.5 * (120.0 - angle) + 30.0
    } else if angle < 150.0 {
        150.0 - angle
    } else if angle < 180.0 {
        2.0 * (angle - 150.0)
    } else if angle < 300.0 {
        0.5 * (300.0 - angle)
    } else {
        0.0
    };

    // 特殊相位在宫位计算中取右端点，在行星计算中取左端点。
    let within = |start: f64| {
        if house {
            start < angle && angle <= start + 30.0
        } else {
            (start..start + 30.0).contains(&angle)
        }
    };
    base + match planet {
        2 if within(90.0) || within(210.0) => 15.0,
        4 if within(120.0) || within(240.0) => 30.0,
        6 if within(60.0) || within(270.0) => 45.0,
        _ => 0.0,
    }
}

/// 非 Parasara 模式的宫位相位力。
pub fn bhava_drik_bala_curve(angle_deg: f64, planet: usize) -> f64 {
    let base = aspect_virupas(angle_deg.rem_euclid(360.0), planet, true);
    if planet == MERCURY_ID || planet == JUPITER_ID {
        base
    } else {
        base * 0.25
    }
}

// 与 Python round(x, 2) 一致，避免先乘 100 将略小于半分的值舍入到半分。
fn round_hundredth(value: f64) -> f64 {
    format!("{value:.2}").parse().expect("formatted f64")
}

/// 基础行星相位力。先按盈亏月和水星同宫关系定吉凶，再逐项舍入。
pub fn planet_drik_bala(rasi: &[BodyPosition]) -> [f64; 7] {
    let longitudes: [f64; 7] = std::array::from_fn(|p| rasi[p + 1].longitude());
    let waxing = (longitudes[1] - longitudes[0]).rem_euclid(360.0) < 180.0;
    let mut benefic = [false, waxing, false, false, true, true, false];
    let mercury = rasi[MERCURY_ID + 1];
    let mut votes = 0_i32;
    let mut nearest = f64::INFINITY;
    let mut nearest_benefic = false;
    let mut companions = 0;
    for pos in rasi {
        if pos.sign != mercury.sign || pos.body == mercury.body {
            continue;
        }
        let positive = match pos.body {
            BodyId::Planet(p) if p < 7 => {
                companions += 1;
                votes += if benefic[p] { 1 } else { -1 };
                benefic[p]
            }
            _ => false,
        };
        // 七曜同票时看距离最近的同宫对象，上升点与交点不参与计票。
        let distance = (pos.degree - mercury.degree).abs();
        if distance < nearest {
            nearest = distance;
            nearest_benefic = positive;
        }
    }
    benefic[MERCURY_ID] = companions == 0 || votes > 0 || (votes == 0 && nearest_benefic);
    std::array::from_fn(|target| {
        let mut sums = [0.0, 0.0];
        for p in 0..7 {
            let arc = round_hundredth((longitudes[target] - longitudes[p]).rem_euclid(360.0));
            sums[benefic[p] as usize] += round_hundredth(aspect_virupas(arc, p, false));
        }
        round_hundredth((sums[1] - sums[0]) / 4.0)
    })
}

/// 12 宫等宫方向力（Bhava DigBala）。
pub fn bhava_dig_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 12]> {
    let rasi = rasi_chart(jd_local, place)?;
    let asc_lon = rasi[0].longitude();
    let mut values = [0.0f64; 12];
    for house in 0..12 {
        let mid = (asc_lon + (house as f64) * 30.0).rem_euclid(360.0);
        let anchor: i32 = if NARA_RASI_LONGITUDES.iter().any(|&(a, b)| mid >= a && mid < b) {
            0
        } else if JALACHARA_RASI_LONGITUDES
            .iter()
            .any(|&(a, b)| mid >= a && mid < b)
        {
            3
        } else if CHATUSHPADA_RASIS.iter().any(|&(a, b)| mid >= a && mid < b) {
            9
        } else if KEETA_RASIS.iter().any(|&(a, b)| mid >= a && mid < b) {
            6
        } else {
            0
        };
        let offset = (((house as i32) - anchor + 6).rem_euclid(12)) - 6;
        values[house] = (60.0 - (offset.abs() as f64) * 10.0).abs();
    }
    Ok(values)
}

/// 12 宫相位力（Bhava Drishti Bala，基础版）。
pub fn bhava_drishti_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 12]> {
    let rasi = rasi_chart(jd_local, place)?;
    let asc_lon = rasi[0].longitude();
    let lons: [f64; 7] = std::array::from_fn(|p| rasi[p + 1].longitude());
    let moon_phase = (lons[1] - lons[0]).rem_euclid(360.0);
    let moon_benefic = (90.0..=270.0).contains(&moon_phase);

    let mut out = [0.0f64; 12];
    for h in 0..12 {
        let mid = (asc_lon + (h as f64) * 30.0).rem_euclid(360.0);
        let mut pos = 0.0;
        let mut neg = 0.0;
        for p in 0..7 {
            let ang = (mid - lons[p]).rem_euclid(360.0);
            let val = bhava_drik_bala_curve(ang, p);
            let is_benefic = matches!(p, 3 | 4 | 5) || (p == 1 && moon_benefic);
            if is_benefic {
                pos += val;
            } else {
                neg += val;
            }
        }
        out[h] = pos - neg;
    }
    Ok(out)
}

fn arc_strength(lon: f64, origin: f64) -> f64 {
    let diff = (lon - origin + 180.0).rem_euclid(360.0) - 180.0;
    diff.abs() / 3.0
}

/// 年主（Abdadhipati, 15 virupa）与月主（Masadhipati, 30 virupa）合计。
pub fn abda_masa_bala(jd_local: f64) -> [f64; 7] {
    let (y, m, d, _) = jd_to_gregorian(jd_local);
    let civil = chrono::NaiveDate::from_ymd_opt(y, m as u32, d as u32)
        .unwrap_or_else(|| chrono::NaiveDate::from_ymd_opt(1951, 12, 31).unwrap());
    let base = chrono::NaiveDate::from_ymd_opt(1951, 12, 31).unwrap();
    let days = 174_i64 + (civil - base).num_days();
    let year_lord = ABDAHIPATHI_WEEKDAYS[((days.div_euclid(360) * 3 + 1).rem_euclid(7)) as usize];
    let month_lord = ABDAHIPATHI_WEEKDAYS[((days.div_euclid(30) * 2 + 1).rem_euclid(7)) as usize];
    let mut scores = [0.0f64; 7];
    scores[year_lord] += 15.0;
    scores[month_lord] += 30.0;
    scores
}

/// Natonnata Bala（按正午/午夜时距的经典 BPHS 昼夜力）。
pub fn nathonnath_bala(jd_local: f64, _place: &Place) -> [f64; 7] {
    let (_, _, _, hour) = jd_to_gregorian(jd_local);
    // 距午夜最短小时数（0..12），按 5 virupa/小时线性映射到 0..60。
    let dist_midnight = hour.min(24.0 - hour);
    let day_s = dist_midnight * 5.0;
    let night_s = 60.0 - day_s;
    [day_s, night_s, night_s, 60.0, day_s, day_s, night_s]
}

/// Paksha Bala（按日月黄经角距的盈亏力）。
pub fn paksha_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 7]> {
    let rasi = rasi_chart(jd_local, place)?;
    let sun = rasi[1].longitude();
    let moon = rasi[2].longitude();
    let sep = (moon - sun).rem_euclid(360.0);
    let shortest = sep.min(360.0 - sep);
    let base = shortest / 3.0;
    let moon_benefic = (90.0..=270.0).contains(&sep);
    let mut out = [0.0f64; 7];
    for p in 0..7 {
        let is_ben = matches!(p, 3 | 4 | 5) || (p == 1 && moon_benefic);
        out[p] = if is_ben { base } else { 60.0 - base };
    }
    out[1] *= 2.0;
    Ok(out)
}

/// Hora Bala（行星小时主星得 60 virupa）。
pub fn hora_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 7]> {
    let (_, _, _, mut birth_hour) = jd_to_gregorian(jd_local);
    let (mut sr_hour, _, _) = sunrise(jd_local, place)?;
    let mut weekday = ((jd_local + 1.5).floor() as i64).rem_euclid(7) as usize;
    if birth_hour < sr_hour {
        weekday = (weekday + 6) % 7;
        birth_hour += 24.0;
        sr_hour = sunrise(jd_local - 1.0, place)?.0;
    }
    let weekday_start = [3usize, 6, 2, 5, 1, 4, 0];
    let elapsed_hours = ((birth_hour - sr_hour).max(0.0).floor()) as usize;
    let lord = HORA_BALA_HORA_ORDER[(weekday_start[weekday] + elapsed_hours) % 7];
    let mut out = [0.0f64; 7];
    out[lord] = 60.0;
    Ok(out)
}

/// Ayana Bala（基于赤纬近似的南北回归力）。
pub fn ayana_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 7]> {
    let rasi = rasi_chart(jd_local, place)?;
    let bases = [0.0, 362.0, 703.0, 1002.0, 1238.0, 1388.0];
    let incs = [362.0, 341.0, 299.0, 236.0, 150.0, 52.0];
    let dirs = [1.0, -1.0, 1.0, 1.0, 1.0, 1.0, -1.0];
    let mut out = [0.0f64; 7];
    for p in 0..7 {
        let tropical = (rasi[p + 1].longitude() + 23.0).rem_euclid(360.0);
        let hemi = if tropical < 180.0 { 1.0 } else { -1.0 };
        let half = tropical.min(360.0 - tropical);
        let quad = half.min(180.0 - half);
        let seg = ((quad / 15.0).floor() as usize).min(5);
        let mut dec = (bases[seg] + (quad - (seg as f64) * 15.0) * incs[seg] / 15.0) / 60.0;
        dec *= hemi * dirs[p];
        if p == 3 {
            dec = dec.abs();
        }
        let s = (24.0 + dec) * 1.25;
        out[p] = if p == 0 { s * 2.0 } else { s };
    }
    Ok(out)
}

/// Yuddha Bala（五星同宫/近距行星战力量转移；胜者加分、负者减分）。
pub fn yuddha_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[f64; 7]> {
    let rasi = rasi_chart(jd_local, place)?;
    let lons: [f64; 7] = std::array::from_fn(|p| rasi[p + 1].longitude());
    let signs: [usize; 7] = std::array::from_fn(|p| rasi[p + 1].sign);
    // BPHS 经典五星视直径参数（Mars, Mercury, Jupiter, Venus, Saturn）
    let diameters: [f64; 7] = [0.0, 0.0, 9.4, 6.6, 190.4, 16.6, 158.0];
    let mut out = [0.0f64; 7];
    for p1 in 2..7 {
        for p2 in (p1 + 1)..7 {
            let sep = (lons[p1] - lons[p2] + 180.0).rem_euclid(360.0) - 180.0;
            if signs[p1] == signs[p2] || sep.abs() <= 1.0 {
                let d_diff = (diameters[p1] - diameters[p2]).abs().max(1.0);
                // 依 BPHS 行星战规则：黄经偏小者在北方/领先侧判胜
                let transfer = 100.0 / d_diff;
                if lons[p1] < lons[p2] {
                    out[p1] += transfer;
                    out[p2] -= transfer;
                } else {
                    out[p2] += transfer;
                    out[p1] -= transfer;
                }
            }
        }
    }
    Ok(out)
}

/// 五星基础运动力（Cheshta Bala，按 1900 历元平日行量与太阳速行点计算）。
pub fn cheshta_bala_base(
    jd_local: f64,
    place: &Place,
    use_epoch_table: bool,
) -> ephemeris::Result<[f64; 7]> {
    let rasi = rasi_chart(jd_local, place)?;
    let true_lons: [f64; 7] = std::array::from_fn(|p| rasi[p + 1].longitude());
    let epoch_jd = gregorian_to_jd(CivilDate {
        year: 1900,
        month: 1,
        day: 1,
    });
    let days = if use_epoch_table {
        days_from_epoch(jd_local, place)
    } else {
        jd_local - epoch_jd
    };
    let epoch = PLANET_MEAN_POSITIONS_EPOCH_UJJAIN_1900;
    let sun_ref = if use_epoch_table {
        (epoch[0] + days * daily_mean_motion(0).unwrap_or(0.9856028)).rem_euclid(360.0)
    } else {
        true_lons[0]
    };
    let swe_ids = [SWE_MARS, SWE_MERCURY, SWE_JUPITER, SWE_VENUS, SWE_SATURN];
    let mut values = [0.0f64; 7];
    for (idx, &swe_id) in swe_ids.iter().enumerate() {
        let p = idx + 2;
        let motion = daily_mean_motion(swe_id).unwrap_or(0.0);
        let mut mean = (epoch[p] + days * motion).rem_euclid(360.0);
        let mut apex = sun_ref;
        if p == 3 || p == 5 {
            std::mem::swap(&mut apex, &mut mean);
        }
        values[p] = arc_strength(apex, 0.5 * (true_lons[p] + mean));
    }
    Ok(values)
}

/// 基础版七曜 Shadbala（9 行 × 7 列：`[sthana, kaala, dig, chesta, naisargika, drik, total_virupas, rupas, ratio]`）。
pub fn shad_bala(jd_local: f64, place: &Place) -> ephemeris::Result<[[f64; 7]; 9]> {
    let rasi = rasi_chart(jd_local, place)?;
    let asc_lon = rasi[0].longitude();
    let lons: [f64; 7] = std::array::from_fn(|p| rasi[p + 1].longitude());
    let h2p = house_planet_list(&rasi);
    let comp = compound_relationships(&h2p);

    // 1. Sthana Bala（Uccha + Saptavargaja + Ojayugma + Kendradi + Drekkana）
    let mut sapta_total = [0.0f64; 7];
    let mut d9_pos = rasi.clone();
    let mut d3_pos = rasi.clone();
    for factor in SAPTHAVARGAJA_FACTORS {
        let pos = if factor == 1 {
            rasi.clone()
        } else {
            divisional_positions_from_rasi(&rasi, factor, 1).unwrap_or_else(|_| rasi.clone())
        };
        if factor == 9 {
            d9_pos = pos.clone();
        }
        if factor == 3 {
            d3_pos = pos.clone();
        }
        let s = sapthavargaja_bala_single(&pos, factor, &comp);
        for p in 0..7 {
            sapta_total[p] += s[p];
        }
    }
    let oja = ojayugama_bala(&rasi, &d9_pos);
    let ken = kendra_bala(&rasi);
    let dreshkon_offsets = [0usize, 8, 0, 4, 0, 8, 4];
    let mut sthana = [0.0f64; 7];
    for p in 0..7 {
        let uccha = arc_strength(lons[p], PLANET_DEEP_DEBILITATION_LONGITUDES[p]);
        let dresh = if d3_pos[p + 1].sign == (rasi[p + 1].sign + dreshkon_offsets[p]) % 12 {
            15.0
        } else {
            0.0
        };
        sthana[p] = uccha + sapta_total[p] + oja[p] + ken[p] + dresh;
    }

    // 2. Kaala Bala（全部九项子力求和：Tribhaga + Vara + Abda/Masa + Nato + Paksha + Hora + Ayana + Yuddha）
    let trib = tribhaga_bala(jd_local, place)?;
    let vara = vaaradhipathi(jd_local, place)?;
    let abda_masa = abda_masa_bala(jd_local);
    let nato = nathonnath_bala(jd_local, place);
    let paksha = paksha_bala(jd_local, place)?;
    let hora = hora_bala(jd_local, place)?;
    let ayana = ayana_bala(jd_local, place)?;
    let yuddha = yuddha_bala(jd_local, place)?;
    let mut kaala = [0.0f64; 7];
    for p in 0..7 {
        kaala[p] = trib[p]
            + vara[p]
            + abda_masa[p]
            + nato[p]
            + paksha[p]
            + hora[p]
            + ayana[p]
            + yuddha[p];
    }

    // 3. Dig Bala
    let dig_offsets = [90.0, 270.0, 90.0, 180.0, 180.0, 270.0, 0.0];
    let mut dig = [0.0f64; 7];
    for p in 0..7 {
        let powerless = (asc_lon + dig_offsets[p]).rem_euclid(360.0);
        let sep = (lons[p] - powerless).rem_euclid(360.0);
        dig[p] = sep.min(360.0 - sep) / 3.0;
    }

    // 4. Cheshta Bala
    let chesta = cheshta_bala_base(jd_local, place, true)?;

    // 5. Naisargika Bala（自然力）
    let naisargika = [60.0, 51.43, 17.14, 25.70, 34.28, 42.85, 8.57];

    let drik = planet_drik_bala(&rasi);

    let mut total_virupas = [0.0f64; 7];
    let mut total_rupas = [0.0f64; 7];
    let mut ratio = [0.0f64; 7];
    for p in 0..7 {
        total_virupas[p] = sthana[p] + kaala[p] + dig[p] + chesta[p] + naisargika[p] + drik[p];
        total_rupas[p] = total_virupas[p] / 60.0;
        ratio[p] = total_rupas[p] / SHAD_BALA_FACTORS[p];
    }

    Ok([
        sthana,
        kaala,
        dig,
        chesta,
        naisargika,
        drik,
        total_virupas,
        total_rupas,
        ratio,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::julian_day_number;

    #[test]
    fn days_from_epoch_and_curves_match_contract() {
        let p_bj = Place::new("bj", 39.9042, 116.4074, 8.0, 0.0);
        let jd = julian_day_number(
            CivilDate {
                year: 1990,
                month: 1,
                day: 1,
            },
            12.0,
            0.0,
            0.0,
        );
        assert!((days_from_epoch(jd, &p_bj) - 32872.38775722222).abs() < 1e-11);

        assert!((bhava_drik_bala_curve(90.0, 0) - 11.25).abs() < 1e-9);
        assert!((bhava_drik_bala_curve(120.0, 2) - 11.25).abs() < 1e-9);
        assert!((bhava_drik_bala_curve(150.0, 4) - 30.0).abs() < 1e-9);
        assert!((bhava_drik_bala_curve(90.0, 6) - 22.5).abs() < 1e-9);

        let am = abda_masa_bala(jd);
        assert!((am.iter().sum::<f64>() - 45.0).abs() < 1e-12);
    }

    #[test]
    fn shad_bala_kaala_equals_sum_of_subcomponents() {
        crate::setup_ephemeris();
        let place = Place::new("bj", 39.9042, 116.4074, 8.0, 0.0);
        let jd = julian_day_number(
            CivilDate {
                year: 1990,
                month: 1,
                day: 1,
            },
            12.0,
            0.0,
            0.0,
        );
        let raw = shad_bala(jd, &place).unwrap();
        let trib = tribhaga_bala(jd, &place).unwrap();
        let vara = vaaradhipathi(jd, &place).unwrap();
        let am = abda_masa_bala(jd);
        let nato = nathonnath_bala(jd, &place);
        let paksha = paksha_bala(jd, &place).unwrap();
        let hora = hora_bala(jd, &place).unwrap();
        let ayana = ayana_bala(jd, &place).unwrap();
        let yuddha = yuddha_bala(jd, &place).unwrap();
        for p in 0..7 {
            let expected =
                trib[p] + vara[p] + am[p] + nato[p] + paksha[p] + hora[p] + ayana[p] + yuddha[p];
            assert!((raw[1][p] - expected).abs() < 1e-12);
        }
    }
}
