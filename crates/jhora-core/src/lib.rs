//! `jhora-core`：Jagannatha Hora 8.0 排盘系统的完整纯 Rust 复刻核心库。
//!
//! 覆盖原 Python 工程 `jhora_replication/` 的全部计算模块与后处理管线：
//! - `config`：`jhora.ini` 解析与内嵌默认配置（支持移动端零外部 INI 离线运行）；
//! - `datetime`：ISO-8601 解析与完整 IANA 时区/夏令时校验（`chrono-tz`）；
//! - `ephemeris_compat`：JHora 8.0 时间兼容（SE 2.02 ΔT 表、J2000 月球倾角校准、True Pushya）；
//! - `panchanga`：Tithi / Nakshatra / Yoga / Karana；
//! - `planet_states`：Chara Karaka 与九曜状态；
//! - `varga`：23 套分盘、Chandra Kala Nadi 非等分 D150 与 Vimsopaka；
//! - `aux_markers`：AL、A2–A11、UL、SL、BB、PP；
//! - `bala`：Shadbala（含六分项与 Phala）、Pinda 与 Bhava Bala；
//! - `dasa_ext`：Vimsottari（含三级运期）、Ashtottari、两种 D1 Chara 与其他扩展大运；
//! - `postprocess` 与 `engine`：线程安全统一排盘入口 `generate_chart`。

pub mod analysis;
pub mod aux_markers;
pub mod bala;
pub mod config;
pub mod dasa_ext;
pub mod datetime;
pub mod engine;
pub mod ephemeris_compat;
pub mod error;
pub mod panchanga;
pub mod planet_states;
pub mod postprocess;
pub mod transit;
pub mod varga;

pub use config::{load_config, parse_config_str, ConfigResult, DEFAULT_JHORA_INI};
pub use datetime::{validate_birth_data, BirthData, FlexBool, TimezoneSpec, ValidatedBirth};
pub use engine::{generate_chart, generate_chart_with_config, generate_chart_with_ini_str};
pub use error::{CoreError, Result};
pub use transit::{
    compute_transit_report, compute_transit_report_with_config,
    compute_transit_report_with_ini_str, TransitQuery, TransitReport,
};

pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
