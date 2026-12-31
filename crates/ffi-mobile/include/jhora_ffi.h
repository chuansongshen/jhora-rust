#ifndef JHORA_FFI_H
#define JHORA_FFI_H

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Return jhora-core semantic version string (UTF-8).
 * Caller must release the returned pointer with jhora_ffi_free_string().
 */
char *jhora_ffi_core_version(void);

/**
 * Return active ephemeris backend version string (UTF-8).
 * Caller must release the returned pointer with jhora_ffi_free_string().
 */
char *jhora_ffi_swisseph_version(void);

/**
 * Explicitly point the pure-Rust backend-open engine to a local DE431 .bsp file.
 * Returns 0 on success, -1 on failure.
 */
int jhora_ffi_set_bsp_path(const char *path);

/**
 * Set ephemeris search directory (or platform path-separated directory list).
 * Returns 0 on success, -1 on failure.
 */
int jhora_ffi_set_ephe_path(const char *path);

/**
 * Compute a natal chart from a JSON BirthData payload and an optional jhora.ini file path.
 * Pass NULL or "" for config_path to use default/embedded configuration.
 * Returns a JSON envelope:
 *   {"ok": true,  "chart": {...}}
 *   {"ok": false, "error_type": "...", "error": "..."}
 * Caller must release the returned pointer with jhora_ffi_free_string().
 */
char *jhora_ffi_generate_chart_json(const char *birth_json, const char *config_path);

/**
 * Compute a natal chart from a JSON BirthData payload and optional in-memory INI contents.
 * Pass NULL for ini_text to use the built-in default recommended config/jhora.ini.
 * Caller must release the returned pointer with jhora_ffi_free_string().
 */
char *jhora_ffi_generate_chart_with_ini_json(const char *birth_json, const char *ini_text);

/**
 * Compute planetary transit report (snapshot, sign ingresses, Sade Sati, Double Transit)
 * from a JSON TransitQuery payload and an optional jhora.ini file path.
 * Returns a JSON envelope:
 *   {"ok": true,  "transit": {...}}
 *   {"ok": false, "error_type": "...", "error": "..."}
 * Caller must release the returned pointer with jhora_ffi_free_string().
 */
char *jhora_ffi_compute_transit_json(const char *query_json, const char *config_path);

/**
 * Compute planetary transit report from a JSON TransitQuery payload and optional in-memory INI.
 * Pass NULL for ini_text to use the built-in default recommended config/jhora.ini.
 * Caller must release the returned pointer with jhora_ffi_free_string().
 */
char *jhora_ffi_compute_transit_with_ini_json(const char *query_json, const char *ini_text);

/**
 * Release a UTF-8 C string returned by any jhora_ffi_* function.
 * Safe to call with NULL. Must not be called more than once per pointer.
 */
void jhora_ffi_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* JHORA_FFI_H */
