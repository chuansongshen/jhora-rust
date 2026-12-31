//! 面向 Android、iOS、鸿蒙（HarmonyOS NEXT）的跨端 C ABI / JSON 导出层。
//!
//! 特点：
//! - 默认仅启用纯 Rust `backend-open`（零 C 源码、零 AGPLv3/商业授权依赖）；
//! - 所有 FFI 入口均通过 `catch_unwind` 防护，确保 Rust panic 不会跨语言边界展开；
//! - 支持移动端传入私有沙盒中的 `.bsp` 路径，并可使用内嵌默认 `jhora.ini` 实现零外部配置文件排盘；
//! - 所有返回的 `*mut c_char` 须由调用方通过 `jhora_ffi_free_string` 释放一次。

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::path::Path;

use jhora_core::{BirthData, CoreError, TransitQuery};
use serde_json::json;

fn to_c_string(s: String) -> *mut c_char {
    // 清理潜在内部 NUL 字节，确保 CString 构造永不失败
    let sanitized = if s.contains('\0') {
        s.replace('\0', "")
    } else {
        s
    };
    CString::new(sanitized)
        .unwrap_or_else(|_| CString::new("{}").unwrap())
        .into_raw()
}

fn error_type_name(err: &CoreError) -> &'static str {
    match err {
        CoreError::Validation(_) => "ValidationError",
        CoreError::ConfigNotFound(_) => "ConfigNotFoundError",
        CoreError::ConfigLoad(_) => "ConfigLoadError",
        CoreError::EphemerisConfig(_) => "EphemerisConfigError",
        CoreError::Calculation(_) => "CalculationError",
    }
}

fn envelope_ok(chart: serde_json::Value) -> *mut c_char {
    let body = json!({
        "ok": true,
        "chart": chart,
    });
    to_c_string(body.to_string())
}

fn envelope_ok_key(key: &str, payload: serde_json::Value) -> *mut c_char {
    let body = json!({
        "ok": true,
        key: payload,
    });
    to_c_string(body.to_string())
}

fn envelope_err(error_type: &str, message: impl Into<String>) -> *mut c_char {
    let body = json!({
        "ok": false,
        "error_type": error_type,
        "error": message.into(),
    });
    to_c_string(body.to_string())
}

/// 返回 `jhora-core` 版本号（UTF-8 C 字符串，需调用 `jhora_ffi_free_string` 释放）。
#[no_mangle]
pub extern "C" fn jhora_ffi_core_version() -> *mut c_char {
    to_c_string(jhora_core::core_version().to_string())
}

/// 返回当前星历后端版本字符串（UTF-8 C 字符串，需调用 `jhora_ffi_free_string` 释放）。
#[no_mangle]
pub extern "C" fn jhora_ffi_swisseph_version() -> *mut c_char {
    to_c_string(ephemeris::version())
}

/// 显式指定 NASA JPL DE431 `.bsp` 文件路径（移动端沙盒推荐入口）；成功返回 0，失败返回 -1。
///
/// # Safety
/// `path` 必须为有效的以 NUL 结尾的 UTF-8 C 字符串指针。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_set_bsp_path(path: *const c_char) -> i32 {
    if path.is_null() {
        return -1;
    }
    let Ok(s) = CStr::from_ptr(path).to_str() else {
        return -1;
    };
    #[cfg(feature = "backend-open")]
    {
        if ephemeris::set_bsp_path(Path::new(s)).is_ok() {
            0
        } else {
            -1
        }
    }
    #[cfg(not(feature = "backend-open"))]
    {
        let _ = s;
        -1
    }
}

/// 初始化本地星历目录；成功返回 0，失败返回 -1。
///
/// # Safety
/// `path` 必须为有效的以 NUL 结尾的 UTF-8 C 字符串指针。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_set_ephe_path(path: *const c_char) -> i32 {
    if path.is_null() {
        return -1;
    }
    let Ok(s) = CStr::from_ptr(path).to_str() else {
        return -1;
    };
    if ephemeris::set_ephe_path(s).is_ok() {
        0
    } else {
        -1
    }
}

/// 按 JSON 出生资料与可选 INI 文件路径排盘，返回 UTF-8 JSON 结果包：
/// - 成功：`{"ok": true, "chart": {...}}`
/// - 失败：`{"ok": false, "error_type": "...", "error": "..."}`
///
/// 当 `config_path` 为 NULL 或空串时使用默认配置（优先环境/工作目录，回退内嵌推荐 INI）。
///
/// # Safety
/// `birth_json` 必须为有效 UTF-8 C 字符串；`config_path` 可为 NULL 或有效 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_generate_chart_json(
    birth_json: *const c_char,
    config_path: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        if birth_json.is_null() {
            return envelope_err("ValidationError", "birth_json pointer is null");
        }
        let Ok(birth_str) = CStr::from_ptr(birth_json).to_str() else {
            return envelope_err("ValidationError", "birth_json is not valid UTF-8");
        };
        let cfg_path_opt: Option<&Path> = if config_path.is_null() {
            None
        } else {
            match CStr::from_ptr(config_path).to_str() {
                Ok(s) if !s.trim().is_empty() => Some(Path::new(s)),
                Ok(_) => None,
                Err(_) => return envelope_err("ValidationError", "config_path is not valid UTF-8"),
            }
        };

        let birth: BirthData = match serde_json::from_str(birth_str) {
            Ok(b) => b,
            Err(e) => return envelope_err("ValidationError", format!("Invalid birth_json: {e}")),
        };
        match jhora_core::generate_chart(&birth, cfg_path_opt) {
            Ok(chart) => envelope_ok(chart),
            Err(e) => envelope_err(error_type_name(&e), e.to_string()),
        }
    });

    match result {
        Ok(ptr) => ptr,
        Err(_) => envelope_err("InternalPanic", "Unexpected panic inside jhora_ffi_generate_chart_json"),
    }
}

/// 按 JSON 出生资料与可选内存 INI 文本排盘（移动端零外部 INI 文件推荐入口）。
///
/// 当 `ini_text` 为 NULL 时直接使用内嵌的默认推荐 `config/jhora.ini`。
///
/// # Safety
/// `birth_json` 必须为有效 UTF-8 C 字符串；`ini_text` 可为 NULL 或有效 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_generate_chart_with_ini_json(
    birth_json: *const c_char,
    ini_text: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        if birth_json.is_null() {
            return envelope_err("ValidationError", "birth_json pointer is null");
        }
        let Ok(birth_str) = CStr::from_ptr(birth_json).to_str() else {
            return envelope_err("ValidationError", "birth_json is not valid UTF-8");
        };
        let ini_opt: Option<&str> = if ini_text.is_null() {
            None
        } else {
            match CStr::from_ptr(ini_text).to_str() {
                Ok(s) => Some(s),
                Err(_) => return envelope_err("ValidationError", "ini_text is not valid UTF-8"),
            }
        };

        let birth: BirthData = match serde_json::from_str(birth_str) {
            Ok(b) => b,
            Err(e) => return envelope_err("ValidationError", format!("Invalid birth_json: {e}")),
        };
        match jhora_core::generate_chart_with_ini_str(&birth, ini_opt) {
            Ok(chart) => envelope_ok(chart),
            Err(e) => envelope_err(error_type_name(&e), e.to_string()),
        }
    });

    match result {
        Ok(ptr) => ptr,
        Err(_) => envelope_err(
            "InternalPanic",
            "Unexpected panic inside jhora_ffi_generate_chart_with_ini_json",
        ),
    }
}

/// 按 JSON 过运查询参数与可选 INI 文件路径计算过运报告（快照、换座时间、Sade Sati、双过运）。
///
/// 返回 UTF-8 JSON 结果包：
/// - 成功：`{"ok": true, "transit": {...}}`
/// - 失败：`{"ok": false, "error_type": "...", "error": "..."}`
///
/// # Safety
/// `query_json` 必须为有效 UTF-8 C 字符串；`config_path` 可为 NULL 或有效 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_compute_transit_json(
    query_json: *const c_char,
    config_path: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        if query_json.is_null() {
            return envelope_err("ValidationError", "query_json pointer is null");
        }
        let Ok(query_str) = CStr::from_ptr(query_json).to_str() else {
            return envelope_err("ValidationError", "query_json is not valid UTF-8");
        };
        let cfg_path_opt: Option<&Path> = if config_path.is_null() {
            None
        } else {
            match CStr::from_ptr(config_path).to_str() {
                Ok(s) if !s.trim().is_empty() => Some(Path::new(s)),
                Ok(_) => None,
                Err(_) => return envelope_err("ValidationError", "config_path is not valid UTF-8"),
            }
        };

        let query: TransitQuery = match serde_json::from_str(query_str) {
            Ok(q) => q,
            Err(e) => return envelope_err("ValidationError", format!("Invalid query_json: {e}")),
        };
        match jhora_core::compute_transit_report(&query, cfg_path_opt) {
            Ok(report) => match serde_json::to_value(report) {
                Ok(val) => envelope_ok_key("transit", val),
                Err(e) => envelope_err("CalculationError", e.to_string()),
            },
            Err(e) => envelope_err(error_type_name(&e), e.to_string()),
        }
    });

    match result {
        Ok(ptr) => ptr,
        Err(_) => envelope_err("InternalPanic", "Unexpected panic inside jhora_ffi_compute_transit_json"),
    }
}

/// 按 JSON 过运查询参数与可选内存 INI 文本计算过运报告（移动端零外部 INI 推荐入口）。
///
/// # Safety
/// `query_json` 必须为有效 UTF-8 C 字符串；`ini_text` 可为 NULL 或有效 UTF-8 C 字符串。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_compute_transit_with_ini_json(
    query_json: *const c_char,
    ini_text: *const c_char,
) -> *mut c_char {
    let result = std::panic::catch_unwind(|| {
        if query_json.is_null() {
            return envelope_err("ValidationError", "query_json pointer is null");
        }
        let Ok(query_str) = CStr::from_ptr(query_json).to_str() else {
            return envelope_err("ValidationError", "query_json is not valid UTF-8");
        };
        let ini_opt: Option<&str> = if ini_text.is_null() {
            None
        } else {
            match CStr::from_ptr(ini_text).to_str() {
                Ok(s) => Some(s),
                Err(_) => return envelope_err("ValidationError", "ini_text is not valid UTF-8"),
            }
        };

        let query: TransitQuery = match serde_json::from_str(query_str) {
            Ok(q) => q,
            Err(e) => return envelope_err("ValidationError", format!("Invalid query_json: {e}")),
        };
        match jhora_core::compute_transit_report_with_ini_str(&query, ini_opt) {
            Ok(report) => match serde_json::to_value(report) {
                Ok(val) => envelope_ok_key("transit", val),
                Err(e) => envelope_err("CalculationError", e.to_string()),
            },
            Err(e) => envelope_err(error_type_name(&e), e.to_string()),
        }
    });

    match result {
        Ok(ptr) => ptr,
        Err(_) => envelope_err(
            "InternalPanic",
            "Unexpected panic inside jhora_ffi_compute_transit_with_ini_json",
        ),
    }
}

/// 释放由本库返回的 C 字符串。
///
/// # Safety
/// `ptr` 必须来自本库返回且仅释放一次。
#[no_mangle]
pub unsafe extern "C" fn jhora_ffi_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        let _ = CString::from_raw(ptr);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    unsafe fn take_string(ptr: *mut c_char) -> String {
        assert!(!ptr.is_null());
        let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        jhora_ffi_free_string(ptr);
        s
    }

    #[test]
    fn ffi_version_and_error_handling() {
        unsafe {
            let cv = take_string(jhora_ffi_core_version());
            assert!(!cv.is_empty());
            let sv = take_string(jhora_ffi_swisseph_version());
            assert!(!sv.is_empty());

            // NULL 输入安全返回错误 JSON
            let err_json = take_string(jhora_ffi_generate_chart_json(
                std::ptr::null(),
                std::ptr::null(),
            ));
            let parsed: serde_json::Value = serde_json::from_str(&err_json).unwrap();
            assert_eq!(parsed["ok"], false);
            assert_eq!(parsed["error_type"], "ValidationError");
            let invalid = CString::new(
                r#"{"date":"20250322","time":"12:00:00+中1","timezone":8,"lat":39.9,"lon":116.4}"#,
            )
            .unwrap();
            let error = take_string(jhora_ffi_generate_chart_with_ini_json(
                invalid.as_ptr(),
                std::ptr::null(),
            ));
            let parsed: serde_json::Value = serde_json::from_str(&error).unwrap();
            assert_eq!(parsed["error_type"], "ValidationError");
        }
    }

    #[test]
    fn ffi_generate_chart_roundtrip_with_embedded_ini() {
        let bsp = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/de431_1800_2200.bsp");
        unsafe {
            let c_bsp = CString::new(bsp.to_str().unwrap()).unwrap();
            #[cfg(feature = "backend-open")]
            assert_eq!(
                jhora_ffi_set_bsp_path(c_bsp.as_ptr()),
                0,
                "缺少 BSP，未验收"
            );
            #[cfg(not(feature = "backend-open"))]
            {
                assert_eq!(jhora_ffi_set_bsp_path(c_bsp.as_ptr()), -1);
                let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../ephe");
                ephemeris::validate_required_de431_files(&dir).expect("缺少 Swiss 星历，未验收");
            }

            let birth = CString::new(
                r#"{
                    "date": "2025-03-22",
                    "time": "02:03:03",
                    "timezone": 8,
                    "lat": 39.9,
                    "lon": 116.38333333333334,
                    "jhora_profile": "traditional",
                    "include_extended_metrics": true
                }"#,
            )
            .unwrap();
            let out = take_string(jhora_ffi_generate_chart_with_ini_json(
                birth.as_ptr(),
                std::ptr::null(),
            ));
            let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
            assert_eq!(parsed["ok"], true, "unexpected error: {out}");
            let moon = &parsed["chart"]["vedic"]["body_details"]["Moon"];
            assert_eq!(moon["rasi"], "Sc");
            assert_eq!(moon["nakshatra"], "Jye");
            assert_eq!(moon["pada"], 4);
            assert_eq!(moon["navamsa"], "Pi");

            // 验证新增本命字段与过运 C ABI 入口
            assert!(parsed["chart"]["vedic"]["bhava_houses"]["boundaries"].is_array());
            assert!(parsed["chart"]["vedic"]["planet_motions"]["Mercury"]["is_retrograde"].is_boolean());
            assert_eq!(parsed["chart"]["vedic"]["vimsottari_pd"].as_array().unwrap().len(), 729);
            let vedic = &parsed["chart"]["vedic"];
            let dasas = &vedic["extended_dasa"];
            assert_eq!(dasas["chara"].as_array().unwrap().len(), 288);
            assert_eq!(dasas["chara_kn_rao"].as_array().unwrap().len(), 144);
            assert_eq!(vedic["planetary_war_jhora"].as_object().unwrap().len(), 9);

            let transit_q = CString::new(
                r#"{
                    "birth": {
                        "date": "2025-03-20",
                        "time": "06:22:36",
                        "timezone": 8,
                        "lat": 39.9,
                        "lon": 116.38333333333334
                    },
                    "transit_date": "2025-05-01",
                    "transit_time": "12:00:00",
                    "start_date": "2024-01-01",
                    "end_date": "2026-12-31",
                    "ingress_planets": ["Saturn", "Jupiter"]
                }"#,
            )
            .unwrap();
            let tr_out = take_string(jhora_ffi_compute_transit_with_ini_json(
                transit_q.as_ptr(),
                std::ptr::null(),
            ));
            let tr_parsed: serde_json::Value = serde_json::from_str(&tr_out).unwrap();
            assert_eq!(tr_parsed["ok"], true, "unexpected transit error: {tr_out}");
            assert!(tr_parsed["transit"]["snapshot"]["planets"]["Saturn"]["rasi"].is_string());
            assert!(!tr_parsed["transit"]["ingresses"].as_array().unwrap().is_empty());
            assert!(!tr_parsed["transit"]["double_transit"]["windows"].as_array().unwrap().is_empty());
        }
    }
}
