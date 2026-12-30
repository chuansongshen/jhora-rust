//! Swiss Ephemeris 2.10.03 C 库底层 FFI 声明与常量。
//!
//! 本 crate 仅暴露原始 C 符号；线程安全与错误处理由上层 `ephemeris` 负责。

#![allow(non_camel_case_types, dead_code)]

use libc::{c_char, c_double, c_int};

pub type int32 = i32;

// Calendar flags
pub const SE_JUL_CAL: c_int = 0;
pub const SE_GREG_CAL: c_int = 1;

// Planet / body IDs
pub const SE_ECL_NUT: int32 = -1;
pub const SE_SUN: int32 = 0;
pub const SE_MOON: int32 = 1;
pub const SE_MERCURY: int32 = 2;
pub const SE_VENUS: int32 = 3;
pub const SE_MARS: int32 = 4;
pub const SE_JUPITER: int32 = 5;
pub const SE_SATURN: int32 = 6;
pub const SE_URANUS: int32 = 7;
pub const SE_NEPTUNE: int32 = 8;
pub const SE_PLUTO: int32 = 9;
pub const SE_MEAN_NODE: int32 = 10;
pub const SE_TRUE_NODE: int32 = 11;
pub const SE_MEAN_APOG: int32 = 12;
pub const SE_OSCU_APOG: int32 = 13;
pub const SE_EARTH: int32 = 14;
pub const SE_CHIRON: int32 = 15;
pub const SE_PHOLUS: int32 = 16;
pub const SE_CERES: int32 = 17;
pub const SE_PALLAS: int32 = 18;
pub const SE_JUNO: int32 = 19;
pub const SE_VESTA: int32 = 20;

// Calculation flags
pub const SEFLG_JPLEPH: int32 = 1;
pub const SEFLG_SWIEPH: int32 = 2;
pub const SEFLG_MOSEPH: int32 = 4;
pub const SEFLG_HELCTR: int32 = 8;
pub const SEFLG_TRUEPOS: int32 = 16;
pub const SEFLG_J2000: int32 = 32;
pub const SEFLG_NONUT: int32 = 64;
pub const SEFLG_SPEED3: int32 = 128;
pub const SEFLG_SPEED: int32 = 256;
pub const SEFLG_NOGDEFL: int32 = 512;
pub const SEFLG_NOABERR: int32 = 1024;
pub const SEFLG_ASTROMETRIC: int32 = SEFLG_NOABERR | SEFLG_NOGDEFL;
pub const SEFLG_EQUATORIAL: int32 = 2 * 1024;
pub const SEFLG_XYZ: int32 = 4 * 1024;
pub const SEFLG_RADIANS: int32 = 8 * 1024;
pub const SEFLG_BARYCTR: int32 = 16 * 1024;
pub const SEFLG_TOPOCTR: int32 = 32 * 1024;
pub const SEFLG_TROPICAL: int32 = 0;
pub const SEFLG_SIDEREAL: int32 = 64 * 1024;
pub const SEFLG_ICRS: int32 = 128 * 1024;
pub const SEFLG_DPSIDEPS_1980: int32 = 256 * 1024;
pub const SEFLG_JPLHOR: int32 = SEFLG_DPSIDEPS_1980;
pub const SEFLG_JPLHOR_APPROX: int32 = 512 * 1024;
pub const SEFLG_CENTER_BODY: int32 = 1024 * 1024;
pub const SEFLG_DEFAULTEPH: int32 = SEFLG_SWIEPH;

// Sidereal mode bits & predefined ayanamsas
pub const SE_SIDBITS: int32 = 256;
pub const SE_SIDBIT_ECL_T0: int32 = 256;
pub const SE_SIDBIT_SSY_PLANE: int32 = 512;
pub const SE_SIDBIT_USER_UT: int32 = 1024;
pub const SE_SIDBIT_ECL_DATE: int32 = 2048;

pub const SE_SIDM_FAGAN_BRADLEY: int32 = 0;
pub const SE_SIDM_LAHIRI: int32 = 1;
pub const SE_SIDM_DELUCE: int32 = 2;
pub const SE_SIDM_RAMAN: int32 = 3;
pub const SE_SIDM_USHASHASHI: int32 = 4;
pub const SE_SIDM_KRISHNAMURTI: int32 = 5;
pub const SE_SIDM_DJWHAL_KHUL: int32 = 6;
pub const SE_SIDM_YUKTESHWAR: int32 = 7;
pub const SE_SIDM_JN_BHASIN: int32 = 8;
pub const SE_SIDM_BABYL_KUGLER1: int32 = 9;
pub const SE_SIDM_BABYL_KUGLER2: int32 = 10;
pub const SE_SIDM_BABYL_KUGLER3: int32 = 11;
pub const SE_SIDM_BABYL_HUBER: int32 = 12;
pub const SE_SIDM_BABYL_ETPSC: int32 = 13;
pub const SE_SIDM_ALDEBARAN_15TAU: int32 = 14;
pub const SE_SIDM_HIPPARCHOS: int32 = 15;
pub const SE_SIDM_SASSANIAN: int32 = 16;
pub const SE_SIDM_GALCENT_0SAG: int32 = 17;
pub const SE_SIDM_J2000: int32 = 18;
pub const SE_SIDM_J1900: int32 = 19;
pub const SE_SIDM_B1950: int32 = 20;
pub const SE_SIDM_SURYASIDDHANTA: int32 = 21;
pub const SE_SIDM_SURYASIDDHANTA_MSUN: int32 = 22;
pub const SE_SIDM_ARYABHATA: int32 = 23;
pub const SE_SIDM_ARYABHATA_MSUN: int32 = 24;
pub const SE_SIDM_SS_REVATI: int32 = 25;
pub const SE_SIDM_SS_CITRA: int32 = 26;
pub const SE_SIDM_TRUE_CITRA: int32 = 27;
pub const SE_SIDM_TRUE_REVATI: int32 = 28;
pub const SE_SIDM_TRUE_PUSHYA: int32 = 29;
pub const SE_SIDM_GALCENT_RGILBRAND: int32 = 30;
pub const SE_SIDM_GALEQU_IAU1958: int32 = 31;
pub const SE_SIDM_GALEQU_TRUE: int32 = 32;
pub const SE_SIDM_GALEQU_MULA: int32 = 33;
pub const SE_SIDM_GALALIGN_MARDYKS: int32 = 34;
pub const SE_SIDM_TRUE_MULA: int32 = 35;
pub const SE_SIDM_GALCENT_MULA_WILHELM: int32 = 36;
pub const SE_SIDM_ARYABHATA_522: int32 = 37;
pub const SE_SIDM_BABYL_BRITTON: int32 = 38;
pub const SE_SIDM_TRUE_SHEORAN: int32 = 39;
pub const SE_SIDM_GALCENT_COCHRANE: int32 = 40;
pub const SE_SIDM_GALEQU_FIORENZA: int32 = 41;
pub const SE_SIDM_VALENS_MOON: int32 = 42;
pub const SE_SIDM_LAHIRI_1940: int32 = 43;
pub const SE_SIDM_LAHIRI_VP285: int32 = 44;
pub const SE_SIDM_KRISHNAMURTI_VP291: int32 = 45;
pub const SE_SIDM_LAHIRI_ICRC: int32 = 46;
pub const SE_SIDM_USER: int32 = 255;

// Rise / transit flags
pub const SE_CALC_RISE: int32 = 1;
pub const SE_CALC_SET: int32 = 2;
pub const SE_CALC_MTRANSIT: int32 = 4;
pub const SE_CALC_ITRANSIT: int32 = 8;
pub const SE_BIT_GEOCTR_NO_ECL_LAT: int32 = 128;
pub const SE_BIT_DISC_CENTER: int32 = 256;
pub const SE_BIT_NO_REFRACTION: int32 = 512;
pub const SE_BIT_CIVIL_TWILIGHT: int32 = 1024;
pub const SE_BIT_NAUTIC_TWILIGHT: int32 = 2048;
pub const SE_BIT_ASTRO_TWILIGHT: int32 = 4096;
pub const SE_BIT_DISC_BOTTOM: int32 = 8192;
pub const SE_BIT_FIXED_DISC_SIZE: int32 = 16384;
pub const SE_BIT_HINDU_RISING: int32 =
    SE_BIT_DISC_CENTER | SE_BIT_NO_REFRACTION | SE_BIT_GEOCTR_NO_ECL_LAT;

// Azimuth / altitude flags
pub const SE_ECL2HOR: int32 = 0;
pub const SE_EQU2HOR: int32 = 1;
pub const SE_HOR2ECL: int32 = 0;
pub const SE_HOR2EQU: int32 = 1;

// Delta-T automatic sentinel
pub const SE_DELTAT_AUTOMATIC: c_double = -1e-10;

pub const SE_MAX_STNAME: usize = 256;

extern "C" {
    pub fn swe_version(s: *mut c_char) -> *mut c_char;
    pub fn swe_close();
    pub fn swe_set_ephe_path(path: *const c_char);
    pub fn swe_set_topo(geolon: c_double, geolat: c_double, geoalt: c_double);
    pub fn swe_set_sid_mode(sid_mode: int32, t0: c_double, ayan_t0: c_double);
    pub fn swe_set_delta_t_userdef(dt: c_double);

    pub fn swe_calc(
        tjd: c_double,
        ipl: c_int,
        iflag: int32,
        xx: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_calc_ut(
        tjd_ut: c_double,
        ipl: int32,
        iflag: int32,
        xx: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_fixstar(
        star: *mut c_char,
        tjd: c_double,
        iflag: int32,
        xx: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_fixstar_ut(
        star: *mut c_char,
        tjd_ut: c_double,
        iflag: int32,
        xx: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_get_ayanamsa_ex(
        tjd_et: c_double,
        iflag: int32,
        daya: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_get_ayanamsa_ex_ut(
        tjd_ut: c_double,
        iflag: int32,
        daya: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_get_ayanamsa(tjd_et: c_double) -> c_double;
    pub fn swe_get_ayanamsa_ut(tjd_ut: c_double) -> c_double;

    pub fn swe_julday(
        year: c_int,
        month: c_int,
        day: c_int,
        hour: c_double,
        gregflag: c_int,
    ) -> c_double;

    pub fn swe_revjul(
        jd: c_double,
        gregflag: c_int,
        jyear: *mut c_int,
        jmon: *mut c_int,
        jday: *mut c_int,
        jut: *mut c_double,
    );

    pub fn swe_houses(
        tjd_ut: c_double,
        geolat: c_double,
        geolon: c_double,
        hsys: c_int,
        cusps: *mut c_double,
        ascmc: *mut c_double,
    ) -> c_int;

    pub fn swe_houses_ex(
        tjd_ut: c_double,
        iflag: int32,
        geolat: c_double,
        geolon: c_double,
        hsys: c_int,
        cusps: *mut c_double,
        ascmc: *mut c_double,
    ) -> c_int;

    pub fn swe_azalt(
        tjd_ut: c_double,
        calc_flag: int32,
        geopos: *mut c_double,
        atpress: c_double,
        attemp: c_double,
        xin: *mut c_double,
        xaz: *mut c_double,
    );

    pub fn swe_rise_trans(
        tjd_ut: c_double,
        ipl: int32,
        starname: *mut c_char,
        epheflag: int32,
        rsmi: int32,
        geopos: *mut c_double,
        atpress: c_double,
        attemp: c_double,
        tret: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_rise_trans_true_hor(
        tjd_ut: c_double,
        ipl: int32,
        starname: *mut c_char,
        epheflag: int32,
        rsmi: int32,
        geopos: *mut c_double,
        atpress: c_double,
        attemp: c_double,
        horhgt: c_double,
        tret: *mut c_double,
        serr: *mut c_char,
    ) -> int32;

    pub fn swe_deltat(tjd: c_double) -> c_double;
    pub fn swe_deltat_ex(tjd: c_double, iflag: int32, serr: *mut c_char) -> c_double;
    pub fn swe_cotrans(xpo: *mut c_double, xpn: *mut c_double, eps: c_double);
    pub fn swe_sidtime(tjd_ut: c_double) -> c_double;
    pub fn swe_day_of_week(jd: c_double) -> c_int;
    pub fn swe_solcross_ut(
        x2cross: c_double,
        jd_ut: c_double,
        flag: int32,
        serr: *mut c_char,
    ) -> c_double;
}
