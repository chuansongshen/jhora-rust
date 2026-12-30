//! 可选的 Swiss Ephemeris 2.10.03 C 参考后端（仅在开启 `backend-swe` feature 时编译，用于黄金对拍验收）。

use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use libc::{c_char, c_double, c_int};

use crate::{EphemerisError, Result};

static SWE_LOCK: Mutex<f64> = Mutex::new(crate::ffi::SE_DELTAT_AUTOMATIC);

fn lock_swe() -> MutexGuard<'static, f64> {
    let default = SWE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // C 后端的状态可能按线程保存，每次在同一把锁内应用本次调用的 ΔT。
    let days = crate::SCOPED_DELTA_T.get().unwrap_or(*default);
    unsafe { swe_sys::swe_set_delta_t_userdef(days) };
    default
}

fn cstr_from_buf(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .trim()
        .to_string()
}

pub fn version() -> String {
    let _guard = lock_swe();
    let mut buf = [0 as c_char; 256];
    unsafe {
        swe_sys::swe_version(buf.as_mut_ptr());
    }
    cstr_from_buf(&buf)
}

pub fn set_ephe_path(path: &str) -> Result<()> {
    let c_path = CString::new(path)?;
    let _guard = lock_swe();
    unsafe {
        swe_sys::swe_set_ephe_path(c_path.as_ptr());
    }
    Ok(())
}

pub fn validate_required_de431_files(dir: &Path) -> Result<()> {
    let required = ["sepl_18.se1", "semo_18.se1"];
    let missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|name| {
            let p = dir.join(name);
            !p.is_file() || std::fs::metadata(&p).map(|m| m.len() == 0).unwrap_or(true)
        })
        .collect();
    if !missing.is_empty() {
        return Err(EphemerisError::MissingRequiredFiles(missing.join(", ")));
    }
    Ok(())
}

pub fn set_topo(geolon: f64, geolat: f64, geoalt: f64) {
    let _guard = lock_swe();
    unsafe {
        swe_sys::swe_set_topo(geolon, geolat, geoalt);
    }
}

pub fn set_sid_mode(sid_mode: i32, t0: f64, ayan_t0: f64) -> Result<()> {
    let _guard = lock_swe();
    unsafe {
        swe_sys::swe_set_sid_mode(sid_mode, t0, ayan_t0);
    }
    Ok(())
}

pub fn set_delta_t_userdef(dt_days: f64) {
    *lock_swe() = dt_days;
}

pub fn close() {
    let mut default = lock_swe();
    *default = crate::ffi::SE_DELTAT_AUTOMATIC;
    unsafe {
        swe_sys::swe_close();
    }
}

pub fn calc(tjd_et: f64, ipl: i32, iflag: i32) -> Result<([f64; 6], i32)> {
    let _guard = lock_swe();
    let mut xx = [0.0 as c_double; 6];
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_calc(tjd_et, ipl as c_int, iflag, xx.as_mut_ptr(), serr.as_mut_ptr())
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((xx, ret))
}

pub fn calc_ut(tjd_ut: f64, ipl: i32, iflag: i32) -> Result<([f64; 6], i32)> {
    let _guard = lock_swe();
    let mut xx = [0.0 as c_double; 6];
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_calc_ut(tjd_ut, ipl, iflag, xx.as_mut_ptr(), serr.as_mut_ptr())
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((xx, ret))
}

pub fn fixstar(star: &str, tjd_et: f64, iflag: i32) -> Result<([f64; 6], String, i32)> {
    let c_star = CString::new(star)?;
    let _guard = lock_swe();
    let mut star_buf = [0 as c_char; swe_sys::SE_MAX_STNAME * 2];
    let bytes = c_star.as_bytes_with_nul();
    let copy_len = bytes.len().min(star_buf.len() - 1);
    for (dst, &src) in star_buf.iter_mut().take(copy_len).zip(bytes.iter()) {
        *dst = src as c_char;
    }
    let mut xx = [0.0 as c_double; 6];
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_fixstar(
            star_buf.as_mut_ptr(),
            tjd_et,
            iflag,
            xx.as_mut_ptr(),
            serr.as_mut_ptr(),
        )
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((xx, cstr_from_buf(&star_buf), ret))
}

pub fn fixstar_ut(star: &str, tjd_ut: f64, iflag: i32) -> Result<([f64; 6], String, i32)> {
    let c_star = CString::new(star)?;
    let _guard = lock_swe();
    let mut star_buf = [0 as c_char; swe_sys::SE_MAX_STNAME * 2];
    let bytes = c_star.as_bytes_with_nul();
    let copy_len = bytes.len().min(star_buf.len() - 1);
    for (dst, &src) in star_buf.iter_mut().take(copy_len).zip(bytes.iter()) {
        *dst = src as c_char;
    }
    let mut xx = [0.0 as c_double; 6];
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_fixstar_ut(
            star_buf.as_mut_ptr(),
            tjd_ut,
            iflag,
            xx.as_mut_ptr(),
            serr.as_mut_ptr(),
        )
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((xx, cstr_from_buf(&star_buf), ret))
}

pub fn get_ayanamsa_ex(tjd_et: f64, iflag: i32) -> Result<(i32, f64)> {
    let _guard = lock_swe();
    let mut daya: c_double = 0.0;
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_get_ayanamsa_ex(tjd_et, iflag, &mut daya, serr.as_mut_ptr())
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((ret, daya))
}

pub fn get_ayanamsa_ex_ut(tjd_ut: f64, iflag: i32) -> Result<(i32, f64)> {
    let _guard = lock_swe();
    let mut daya: c_double = 0.0;
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_get_ayanamsa_ex_ut(tjd_ut, iflag, &mut daya, serr.as_mut_ptr())
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((ret, daya))
}

pub fn get_ayanamsa_ut(tjd_ut: f64) -> f64 {
    let _guard = lock_swe();
    unsafe { swe_sys::swe_get_ayanamsa_ut(tjd_ut) }
}

pub fn get_ayanamsa(tjd_et: f64) -> f64 {
    let _guard = lock_swe();
    unsafe { swe_sys::swe_get_ayanamsa(tjd_et) }
}

pub fn deltat(tjd: f64) -> f64 {
    let _guard = lock_swe();
    unsafe { swe_sys::swe_deltat(tjd) }
}

pub fn deltat_ex(tjd: f64, iflag: i32) -> Result<f64> {
    let _guard = lock_swe();
    let mut serr = [0 as c_char; 256];
    let dt = unsafe { swe_sys::swe_deltat_ex(tjd, iflag, serr.as_mut_ptr()) };
    let msg = cstr_from_buf(&serr);
    if !msg.is_empty() && !dt.is_finite() {
        return Err(EphemerisError::SweError {
            code: -1,
            message: msg,
        });
    }
    Ok(dt)
}

pub fn julday(year: i32, month: i32, day: i32, hour: f64, gregflag: i32) -> f64 {
    let _guard = lock_swe();
    unsafe {
        swe_sys::swe_julday(
            year as c_int,
            month as c_int,
            day as c_int,
            hour,
            gregflag as c_int,
        )
    }
}

pub fn revjul(jd: f64, gregflag: i32) -> (i32, i32, i32, f64) {
    let _guard = lock_swe();
    let mut y: c_int = 0;
    let mut m: c_int = 0;
    let mut d: c_int = 0;
    let mut h: c_double = 0.0;
    unsafe {
        swe_sys::swe_revjul(jd, gregflag as c_int, &mut y, &mut m, &mut d, &mut h);
    }
    (y as i32, m as i32, d as i32, h)
}

pub fn houses_ex(
    tjd_ut: f64,
    geolat: f64,
    geolon: f64,
    hsys: u8,
    iflag: i32,
) -> Result<([f64; 12], [f64; 8])> {
    let _guard = lock_swe();
    let mut raw_cusps = [0.0 as c_double; 37];
    let mut ascmc = [0.0 as c_double; 10];
    let ret = unsafe {
        swe_sys::swe_houses_ex(
            tjd_ut,
            iflag,
            geolat,
            geolon,
            hsys as c_int,
            raw_cusps.as_mut_ptr(),
            ascmc.as_mut_ptr(),
        )
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: format!("swe_houses_ex failed for house system '{}'", hsys as char),
        });
    }
    let mut cusps = [0.0_f64; 12];
    cusps.copy_from_slice(&raw_cusps[1..13]);
    let mut angles = [0.0_f64; 8];
    angles.copy_from_slice(&ascmc[0..8]);
    Ok((cusps, angles))
}

pub fn cotrans(xpo: [f64; 3], eps: f64) -> [f64; 3] {
    let _guard = lock_swe();
    let mut input = xpo;
    let mut output = [0.0_f64; 3];
    unsafe {
        swe_sys::swe_cotrans(input.as_mut_ptr(), output.as_mut_ptr(), eps);
    }
    output
}

pub fn azalt(
    tjd_ut: f64,
    calc_flag: i32,
    geopos: [f64; 3],
    atpress: f64,
    attemp: f64,
    xin: [f64; 3],
) -> [f64; 3] {
    let _guard = lock_swe();
    let mut geo = geopos;
    let mut input = xin;
    let mut xaz = [0.0_f64; 3];
    unsafe {
        swe_sys::swe_azalt(
            tjd_ut,
            calc_flag,
            geo.as_mut_ptr(),
            atpress,
            attemp,
            input.as_mut_ptr(),
            xaz.as_mut_ptr(),
        );
    }
    xaz
}

pub fn rise_trans(
    tjd_ut: f64,
    ipl: i32,
    starname: Option<&str>,
    epheflag: i32,
    rsmi: i32,
    geopos: [f64; 3],
    atpress: f64,
    attemp: f64,
) -> Result<(i32, [f64; 10])> {
    let mut star_buf = [0 as c_char; swe_sys::SE_MAX_STNAME * 2];
    let star_ptr = if let Some(name) = starname {
        let c_name = CString::new(name)?;
        let bytes = c_name.as_bytes_with_nul();
        let copy_len = bytes.len().min(star_buf.len() - 1);
        for (dst, &src) in star_buf.iter_mut().take(copy_len).zip(bytes.iter()) {
            *dst = src as c_char;
        }
        star_buf.as_mut_ptr()
    } else {
        std::ptr::null_mut()
    };

    let _guard = lock_swe();
    let mut geo = geopos;
    let mut tret = [0.0 as c_double; 10];
    let mut serr = [0 as c_char; 256];
    let ret = unsafe {
        swe_sys::swe_rise_trans(
            tjd_ut,
            ipl,
            star_ptr,
            epheflag,
            rsmi,
            geo.as_mut_ptr(),
            atpress,
            attemp,
            tret.as_mut_ptr(),
            serr.as_mut_ptr(),
        )
    };
    if ret < 0 {
        return Err(EphemerisError::SweError {
            code: ret,
            message: cstr_from_buf(&serr),
        });
    }
    Ok((ret, tret))
}

pub fn day_of_week(jd: f64) -> i32 {
    let _guard = lock_swe();
    unsafe { swe_sys::swe_day_of_week(jd) as i32 }
}

pub fn sidtime(tjd_ut: f64) -> f64 {
    let _guard = lock_swe();
    unsafe { swe_sys::swe_sidtime(tjd_ut) }
}

pub fn solcross_ut(x2cross: f64, jd_ut: f64, flag: i32) -> Result<f64> {
    let _guard = lock_swe();
    let mut serr = [0 as c_char; 256];
    let ret = unsafe { swe_sys::swe_solcross_ut(x2cross, jd_ut, flag, serr.as_mut_ptr()) };
    let msg = cstr_from_buf(&serr);
    if !msg.is_empty() && ret < 0.0 {
        return Err(EphemerisError::SweError {
            code: -1,
            message: msg,
        });
    }
    Ok(ret)
}
