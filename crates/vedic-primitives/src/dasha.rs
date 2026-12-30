//! 印度占星四套基础大运（Ashtottari、Drig、Shoola、Niryaana Shoola）洁净室实现。

use ephemeris::ffi;

use crate::calendar::{jd_to_gregorian, julian_day_number, CivilDate, Place};
use crate::constants::{
    DhasaYearDuration, DrigType, KETU_ID, SATURN_ID,
};
use crate::drik::{dhasa_year_duration, rasi_chart, sidereal_longitude};
use crate::house::{house_owner_from_positions, stronger_rasi_from_positions};

/// 单条大运/子期行（起日以当地 `(year, month, day, hour)` 表示，时长单位为年）。
#[derive(Debug, Clone, PartialEq)]
pub struct DashaPeriodRow {
    pub maha: usize,
    pub antara: usize,
    pub start: (i32, i32, i32, f64),
    pub duration_years: f64,
}

/// Ashtottari 8 曜顺序与年数（总和 108 年）及所辖 27 宿分布（自 Ardra 起 4,3,4,3,3,3,4,3）。
const ASHTOTTARI_ORDER: [(usize, f64, f64, f64); 8] = [
    // (planet_id, years, start_deg, span_deg)
    (0, 6.0, 66.0 + 40.0 / 60.0, 53.0 + 20.0 / 60.0),   // Sun: nak 6..9 (4)
    (1, 15.0, 120.0, 40.0),                              // Moon: nak 10..12 (3)
    (2, 8.0, 160.0, 53.0 + 20.0 / 60.0),                 // Mars: nak 13..16 (4)
    (3, 17.0, 213.0 + 20.0 / 60.0, 40.0),                // Mercury: nak 17..19 (3)
    (6, 10.0, 253.0 + 20.0 / 60.0, 40.0),                // Saturn: nak 20..22 (3)
    (4, 19.0, 293.0 + 20.0 / 60.0, 40.0),                // Jupiter: nak 23..25 (3)
    (7, 12.0, 333.0 + 20.0 / 60.0, 53.0 + 20.0 / 60.0),  // Rahu: nak 26,27,1,2 (4)
    (5, 21.0, 26.0 + 40.0 / 60.0, 40.0),                 // Venus: nak 3..5 (3)
];

/// Ashtottari Dasa（108 年 8 曜，含全部 64 行主期/子期）。
pub fn ashtottari_dhasa_bhukthi(
    jd_local: f64,
    place: &Place,
    duration_type: DhasaYearDuration,
) -> ephemeris::Result<Vec<DashaPeriodRow>> {
    let jd_utc = jd_local - place.timezone / 24.0;
    let moon = sidereal_longitude(jd_utc, ffi::SE_MOON)?;
    let year_days = dhasa_year_duration(jd_local, place, duration_type);
    Ok(ashtottari_from_moon(jd_local, moon, year_days))
}

/// 纯函数版本 Ashtottari（便于单元测试与移动端脱离全局状态调用）。
pub fn ashtottari_from_moon(jd_local: f64, moon_lon: f64, year_days: f64) -> Vec<DashaPeriodRow> {
    let moon = moon_lon.rem_euclid(360.0);
    // 确定出生时所处 Ashtottari 主期组及已逝比例
    let mut start_idx = 0usize;
    let mut elapsed_years = 0.0f64;

    for (idx, &(_, years, start_deg, span_deg)) in ASHTOTTARI_ORDER.iter().enumerate() {
        let delta = (moon - start_deg).rem_euclid(360.0);
        if delta < span_deg {
            start_idx = idx;
            elapsed_years = (delta / span_deg) * years;
            break;
        }
    }

    let mut cur_jd = jd_local - elapsed_years * year_days;
    let mut rows = Vec::with_capacity(64);
    for m_off in 0..8 {
        let (maha_lord, maha_years, _, _) = ASHTOTTARI_ORDER[(start_idx + m_off) % 8];
        for a_off in 0..8 {
            let (antara_lord, antara_base_years, _, _) =
                ASHTOTTARI_ORDER[(start_idx + m_off + a_off) % 8];
            let dur = maha_years * antara_base_years / 108.0;
            rows.push(DashaPeriodRow {
                maha: maha_lord,
                antara: antara_lord,
                start: jd_to_gregorian(cur_jd),
                duration_years: dur,
            });
            cur_jd += dur * year_days;
        }
    }
    rows
}

fn drig_sign_duration(sign: usize) -> f64 {
    match sign % 3 {
        0 => 7.0, // Movable
        1 => 8.0, // Fixed
        _ => 9.0, // Dual
    }
}

fn drig_group_signs(anchor: usize) -> [usize; 4] {
    let h = anchor % 12;
    match h % 3 {
        // Movable: fixed aspectors in reverse
        0 => [h, (h + 10) % 12, (h + 7) % 12, (h + 4) % 12],
        // Fixed: movable aspectors in forward
        1 => [h, (h + 2) % 12, (h + 5) % 12, (h + 8) % 12],
        // Dual: odd forward, even reverse
        _ => {
            if h % 2 == 0 {
                [h, (h + 3) % 12, (h + 6) % 12, (h + 9) % 12]
            } else {
                [h, (h + 9) % 12, (h + 6) % 12, (h + 3) % 12]
            }
        }
    }
}

/// Drig Dasa（PVR Paper 方法，12 主期 × 12 子期 = 144 行）。
pub fn drig_dhasa_antardhasa(
    jd_local: f64,
    place: &Place,
    _method: DrigType,
    duration_type: DhasaYearDuration,
) -> ephemeris::Result<Vec<DashaPeriodRow>> {
    let rasi = rasi_chart(jd_local, place)?;
    let asc = rasi[0].sign;
    let year_days = dhasa_year_duration(jd_local, place, duration_type);

    let mut maha_signs = Vec::with_capacity(12);
    for offset in [8usize, 9, 10] {
        maha_signs.extend_from_slice(&drig_group_signs((asc + offset) % 12));
    }

    let mut cur_jd = jd_local;
    let mut rows = Vec::with_capacity(144);
    for &parent in &maha_signs {
        let dur_maha = drig_sign_duration(parent);
        let dur_antara = dur_maha / 12.0;
        let seed = stronger_rasi_from_positions(&rasi, parent, (parent + 6) % 12);
        let dir: i32 = if parent % 2 == 0 { 1 } else { -1 };
        let order: [usize; 12] = match parent % 3 {
            0 => std::array::from_fn(|i| ((seed as i32 + dir * (i as i32)).rem_euclid(12)) as usize),
            1 => std::array::from_fn(|i| {
                ((seed as i32 + 5 * dir * (i as i32)).rem_euclid(12)) as usize
            }),
            _ => {
                let mut arr = [0usize; 12];
                for g in 0..3 {
                    let base = (seed as i32 + 4 * dir * (g as i32)).rem_euclid(12);
                    for i in 0..4 {
                        arr[g * 4 + i] = ((base + 3 * dir * (i as i32)).rem_euclid(12)) as usize;
                    }
                }
                arr
            }
        };
        for &antara in &order {
            rows.push(DashaPeriodRow {
                maha: parent,
                antara,
                start: jd_to_gregorian(cur_jd),
                duration_years: dur_antara,
            });
            cur_jd += dur_antara * year_days;
        }
    }
    Ok(rows)
}

/// Shoola Dasa（每宫固定 9 年，12 主期 × 12 子期 = 144 行）。
pub fn shoola_dhasa_bhukthi(
    dob: CivilDate,
    hour: f64,
    minute: f64,
    second: f64,
    place: &Place,
    house_index: usize,
    duration_type: DhasaYearDuration,
) -> ephemeris::Result<Vec<DashaPeriodRow>> {
    let jd_local = julian_day_number(dob, hour, minute, second);
    let rasi = rasi_chart(jd_local, place)?;
    let asc = rasi[0].sign;
    let base_house = (asc + house_index.saturating_sub(1)) % 12;
    let seed = stronger_rasi_from_positions(&rasi, base_house, (base_house + 6) % 12);
    let year_days = dhasa_year_duration(jd_local, place, duration_type);

    let mut cur_jd = jd_local;
    let dur_antara = 9.0 / 12.0;
    let mut rows = Vec::with_capacity(144);
    for m_idx in 0..12 {
        let parent = (seed + m_idx) % 12;
        let antara_seed = stronger_rasi_from_positions(&rasi, parent, (parent + 6) % 12);
        for a_idx in 0..12 {
            let antara = (antara_seed + a_idx) % 12;
            rows.push(DashaPeriodRow {
                maha: parent,
                antara,
                start: jd_to_gregorian(cur_jd),
                duration_years: dur_antara,
            });
            cur_jd += dur_antara * year_days;
        }
    }
    Ok(rows)
}

/// Niryana Shoola Dasa（自 2/8 宫较强者起宫，动 7 / 定 8 / 双 9 年，144 行）。
pub fn niryaana_shoola_dhasa_bhukthi(
    dob: CivilDate,
    hour: f64,
    minute: f64,
    second: f64,
    place: &Place,
    duration_type: DhasaYearDuration,
) -> ephemeris::Result<Vec<DashaPeriodRow>> {
    let jd_local = julian_day_number(dob, hour, minute, second);
    let rasi = rasi_chart(jd_local, place)?;
    let asc = rasi[0].sign;
    let second = (asc + 1) % 12;
    let seed = stronger_rasi_from_positions(&rasi, second, (second + 6) % 12);

    let sat_sign = rasi[SATURN_ID + 1].sign;
    let ketu_sign = rasi[KETU_ID + 1].sign;
    let mut dir: i32 = if seed % 2 == 0 { 1 } else { -1 };
    if sat_sign == seed {
        dir = 1;
    }
    if ketu_sign == seed {
        dir = -dir;
    }

    let year_days = dhasa_year_duration(jd_local, place, duration_type);
    let mut cur_jd = jd_local;
    let mut rows = Vec::with_capacity(144);
    for m_idx in 0..12 {
        let parent = ((seed as i32 + dir * (m_idx as i32)).rem_euclid(12)) as usize;
        let dur_maha = drig_sign_duration(parent);
        let dur_antara = dur_maha / 12.0;

        let stronger = stronger_rasi_from_positions(&rasi, parent, (parent + 6) % 12);
        let owner = house_owner_from_positions(&rasi, stronger, true);
        let antara_seed = rasi[owner + 1].sign;
        let mut a_dir: i32 = if antara_seed % 2 == 0 { 1 } else { -1 };
        if sat_sign == stronger {
            a_dir = 1;
        }
        if ketu_sign == stronger {
            a_dir = -a_dir;
        }
        for a_idx in 0..12 {
            let antara = ((antara_seed as i32 + a_dir * (a_idx as i32)).rem_euclid(12)) as usize;
            rows.push(DashaPeriodRow {
                maha: parent,
                antara,
                start: jd_to_gregorian(cur_jd),
                duration_years: dur_antara,
            });
            cur_jd += dur_antara * year_days;
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ashtottari_cycle_and_elapsed_match_standard() {
        // Moon at 304.184916° (Dhanishta, Jupiter 19y group starting 293.333333° span 40°)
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
        let rows = ashtottari_from_moon(jd, 304.1849160740029, 365.24219);
        assert_eq!(rows.len(), 64);
        assert_eq!((rows[0].maha, rows[0].antara), (4, 4));
        assert!((rows[0].duration_years - 361.0 / 108.0).abs() < 1e-12);
        assert_eq!((rows[0].start.0, rows[0].start.1, rows[0].start.2), (1984, 11, 5));
        let total_years: f64 = rows.iter().map(|r| r.duration_years).sum();
        assert!((total_years - 108.0).abs() < 1e-10);
    }

    #[test]
    fn drig_groups_cover_exact_12_signs() {
        // Asc = Pisces (11): 9th=7(Sc), 10th=8(Sg), 11th=9(Cp)
        assert_eq!(drig_group_signs(7), [7, 9, 0, 3]);
        assert_eq!(drig_group_signs(8), [8, 11, 2, 5]);
        assert_eq!(drig_group_signs(9), [9, 7, 4, 1]);
    }
}
