//! 印度占星基础原语（洁净室 Rust 实现）。
//!
//! 覆盖本仓库实际依赖的第三方占星基础能力，按里程碑 M1–M3 分层组织：
//! - M1：`constants`、`calendar`、`drik`、`charts`、`house`
//! - M2：`ashtakavarga`、`strength`
//! - M3：`dasha`（Ashtottari、Drig、Shoola、Niryaana）

pub mod ashtakavarga;
pub mod calendar;
pub mod charts;
pub mod constants;
pub mod dasha;
pub mod drik;
pub mod house;
pub mod strength;

#[cfg(test)]
fn setup_ephemeris() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    #[cfg(feature = "backend-open")]
    ephemeris::set_bsp_path(&root.join("data/de431_1800_2200.bsp")).expect("缺少 BSP，未验收");
    #[cfg(not(feature = "backend-open"))]
    {
        let dir = root.join("ephe");
        ephemeris::validate_required_de431_files(&dir).expect("缺少 Swiss 星历，未验收");
        ephemeris::set_ephe_path(dir.to_str().unwrap()).unwrap();
    }
}
