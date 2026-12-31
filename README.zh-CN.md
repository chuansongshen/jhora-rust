# jhora-rust

[English](README.md) · **简体中文** | [快速开始](#快速开始) · [使用示例](#使用示例) · [后端与星历](#后端与星历) · [模块能力](#模块能力) · [复刻精度与限制](#复刻精度与限制) · [验证](#验证) · [目录结构](#目录结构) · [许可边界](#许可边界)

**jhora-rust**（[github.com/chuansongshen/jhora-rust](https://github.com/chuansongshen/jhora-rust)）是基于 Python 项目 [**jhora_replication**](https://github.com/chuansongshen/jhora_replication) 实现的纯 Rust 版本，面向桌面、服务端与移动端（Android / iOS / HarmonyOS NEXT）提供完整的 **Jagannatha Hora 8.0**（简称 JHora 8）印度占星（Jyotisha）离线排盘引擎、天文星历库与跨端 C ABI。默认构建**零 C 代码、零 AGPLv3 依赖、无需商业星历授权**。

- **项目渊源与定位**：上游 Python 工程 [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) 完成了对 Jagannatha Hora 8.0.0.0 的算法逆向与 103 组原版导出回归验收；`jhora-rust` 在此基础上将天文星历引擎（`ephemeris`）、洁净室占星原语（`vedic-primitives`）、JHora 8 排盘主核心（`jhora-core`）及跨端 C ABI（`ffi-mobile`）全量迁入纯 Rust，彻底脱离 Python 运行时、`PyJHora` 与 Swiss Ephemeris C 库依赖。
- **默认完全离线排盘**：`jhora-core` 内嵌默认推荐 [`config/jhora.ini`](config/jhora.ini)、`JHora8Asellus` 恒星坐标与 `chrono-tz` 完整 IANA 时区/夏令时数据库；配合 `ephemeris`（默认 `backend-open`，读取裁剪后的 NASA JPL DE431 `.bsp`）即可完全离线计算。[`ffi-mobile`](crates/ffi-mobile/src/lib.rs) 提供带 panic 防护的 C ABI / JSON 导出接口与 [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)。
- **随仓样本与验证桥接**：本仓库随附 [`cases/`](cases/) 下全部 **103 组** JHora 8.0.0.0 参考导出样本（配套 [`docs/`](docs/) 录入表），同时保留可选的 PyO3 桥接（`jhora-py-bridge`）与可选 Swiss Ephemeris 参考后端（`backend-swe` / `swe-sys`），支持将上游 [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) 测试套件直接切换至 Rust 底座跑批核验。

## 快速开始

默认 `cargo build --locked` / `cargo test --locked` 构建 4 个核心包（`ephemeris`、`vedic-primitives`、`jhora-core`、`ffi-mobile`），最低要求 **Rust 1.80+**；可选的 `jhora-py-bridge` 要求 **Rust 1.83+**（`pyo3` 0.28.3）；使用 `--workspace` 会额外编译 `jhora-py-bridge` 与依赖 Swiss C 源码的 `swe-sys`。辅助脚本需要 **Python 3.10+**。以下命令在仓库根目录执行：

```bash
git clone https://github.com/chuansongshen/jhora-rust.git
cd jhora-rust

# 1. 拉取并校验公有领域 NASA JPL DE431 星历切片（1800–2200 年，约 29.5 MB）
python3 scripts/install_de431_bsp.py

# 2. 运行纯 Rust 单元测试、集成测试与 C ABI 测试（59/59 通过）
cargo test --locked

# 3. 核验默认核心库、移动端 FFI 与桥接层依赖树不含 swe-sys
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge
```

### 星历裁剪选项

`scripts/install_de431_bsp.py` 通过 HTTP Range 从 NASA NAIF 官方公有领域 `de431_part-2.bsp` 裁剪 1800–2200 年印度占星必需的 8 个天体段，生成 `data/de431_1800_2200.bsp`（约 29.5 MB）并校验锁定的 SHA-256，无需下载完整 1.87 GB 文件。

**按出生年份裁剪。** `--start-year` 和 `--end-year` 指定原始星历年份，而大运计算常需用到出生前后的太阳回归（单纯裁剪 1900–2100 年会使下文 2025 年示例越界）。按安装脚本的保守估算，默认 `1800–2200` 文件可覆盖 **1821–2043 年**出生者的大运计算，其他年份取决于实际起止日期。

如需覆盖 **1900–2100 年**出生者（含末年），运行以下命令。脚本会为太阳、月球和地月质心额外预留向前 21 年和向后 156 年的数据：

```bash
python3 scripts/install_de431_bsp.py --birth-start-year 1900 --birth-end-year 2100
```

生成的 `data/de431_birth_1900_2100.bsp` 约 22.64 MB（同样锁定 SHA-256）。使用时将 `birth.ephemeris_path` 或 `ephemeris::set_bsp_path` 指向该文件即可。两组年份参数不可混用。

- **离线裁剪**：追加 `--source-file /path/to/de431_part-2.bsp`（源文件须覆盖预留年份）。
- **校验与覆盖**：保留原年份参数并追加 `--verify-only` 可校验已有文件（自定义窗口会校验 SPK 结构、天体段和覆盖范围并输出摘要，可传 `--sha256` 核对可信摘要）；使用 `--force` 时会先校验临时文件，通过后再替换目标文件。

## 使用示例

### 1. Rust 原生调用 `jhora-core`

在项目 `Cargo.toml` 中引入 `jhora-core` 与 `ephemeris`（本地路径或 Git 依赖）：

```toml
[dependencies]
jhora-core = { git = "https://github.com/chuansongshen/jhora-rust.git" }
ephemeris = { git = "https://github.com/chuansongshen/jhora-rust.git" }
```

以下示例调用 `jhora_core::generate_chart_with_ini_str`（使用内嵌默认 [`config/jhora.ini`](config/jhora.ini)，无需外部 INI 文件），复现北京 `2025-03-22 02:03:03` 与 `02:03:04` 的月亮跨座、跨宿与 D9 切换：

```rust
use std::path::Path;
use jhora_core::{generate_chart_with_ini_str, BirthData, FlexBool, TimezoneSpec};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ephemeris::set_bsp_path(Path::new("data/de431_1800_2200.bsp"))?;

    for time in ["02:03:03", "02:03:04"] {
        let birth = BirthData {
            date: "2025-03-22".into(),
            time: time.into(),
            timezone: TimezoneSpec::Iana("Asia/Shanghai".into()), // 也支持 OffsetHours(8.0)
            lat: 39.9,
            lon: 116.0 + 23.0 / 60.0,
            altitude: 0.0,
            ayanamsa: None,
            true_nodes: None,
            include_extended_metrics: Some(FlexBool::Bool(true)),
            ephemeris_path: None,
            strict_ephemeris: Some(FlexBool::Bool(true)),
            jhora_compatibility: Some("JHORA_8".into()),
            jhora_profile: Some("traditional".into()),
        };

        let chart = generate_chart_with_ini_str(&birth, None)?;
        let moon = &chart["vedic"]["body_details"]["Moon"];
        println!(
            "{time} {} {} {} {}",
            moon["rasi"].as_str().unwrap(),
            moon["nakshatra"].as_str().unwrap(),
            moon["pada"],
            moon["navamsa"].as_str().unwrap(),
        );
    }
    Ok(())
}
```

输出：

```text
02:03:03 Sc Jye 4 Pi
02:03:04 Sg Mool 1 Ar
```

- **线程安全**：`jhora-core` 通过 `ENGINE_LOCK` 串行保护排盘管线中的全局星历状态，多线程并发调用不同配置、岁差覆盖或兼容模式时互不串扰。
- **自定义 INI**：需要加载外部 JHora 偏好文件时，调用 `jhora_core::generate_chart(&birth, Some(Path::new("path/to/jhora.ini")))` 或向 `generate_chart_with_ini_str` 传入内存 INI 文本。
- **扩展本命分析与过运查询**。在 `chart["vedic"]` 下读取 `bhava_houses`、`planet_motions`、`graha_drishti`、`combustion`、`planetary_war`、`planetary_war_jhora`、`dignity`、`vargottama`、`karakamsha`。开启 `include_extended_metrics` 后还会输出 `vimsottari_pd` 和 `extended_dasa` 下的 `chara`、`chara_kn_rao`。过运查询调用 `jhora_core::compute_transit_report_with_ini_str(&query, None)`。

### 2. 跨端 C ABI（`ffi-mobile`）

编译 Release 静态库与动态库（生成 `target/release/libffi_mobile.a` 及 `libffi_mobile.dylib` / `libffi_mobile.so` / `ffi_mobile.dll`）：

```bash
cargo build --release --locked -p ffi-mobile
```

头文件见 [`crates/ffi-mobile/include/jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)。移动端在应用启动时将 `.bsp` 释放至沙盒目录并传入路径，随后以 JSON 传入出生资料即可离线排盘：

```c
#include "jhora_ffi.h"

jhora_ffi_set_bsp_path("/sandbox/de431_1800_2200.bsp");
char *resp = jhora_ffi_generate_chart_with_ini_json(
    "{\"date\":\"2025-03-22\",\"time\":\"02:03:03\",\"timezone\":\"Asia/Shanghai\","
    "\"lat\":39.9,\"lon\":116.38333333333334,\"jhora_profile\":\"traditional\","
    "\"include_extended_metrics\":true}",
    NULL /* NULL 表示使用内嵌默认 config/jhora.ini */
);
/* 成功返回 {"ok":true,"chart":{...}}，失败返回 {"ok":false,"error_type":"...","error":"..."} */
jhora_ffi_free_string(resp);
```

导出 C 符号：`jhora_ffi_core_version`、`jhora_ffi_swisseph_version`、`jhora_ffi_set_bsp_path`、`jhora_ffi_set_ephe_path`、`jhora_ffi_generate_chart_json`、`jhora_ffi_generate_chart_with_ini_json`、`jhora_ffi_compute_transit_json`、`jhora_ffi_compute_transit_with_ini_json` 与 `jhora_ffi_free_string`。

## 后端与星历

Workspace 各核心 crate 统一支持 `backend-open`（默认）与 `backend-swe`（可选）特性转发，默认仅启用 `backend-open`：

| Feature | 星历数据 | C 代码与 `unsafe` | 许可边界 | 用途 |
| --- | --- | --- | --- | --- |
| `backend-open`（默认） | NASA JPL DE431 `.bsp` | 纯 Rust、零 C 代码、SPK 读取器零 `unsafe` | MIT + BSD-3-Clause（ERFA/IAU）+ 公有领域数据 | 默认运行与移动端发布构建 |
| `backend-swe`（可选） | Astrodienst DE431 `.se1` | 经 `swe-sys` 编译本地 Swiss Ephemeris 2.10.03 C 源码 | AGPLv3 / 商业双重授权 | 仅用于本地开发黄金对拍 |

`backend-open` 排盘时按下列优先级选择星历：

1. 本次 `birth.ephemeris_path` 指定的文件或目录（无论排盘成功或失败，均只作用于本次调用）。
2. 应用通过 `ephemeris::set_bsp_path` 或 `jhora_ffi_set_bsp_path` 设置的文件。
3. 环境变量 `JHORA_BSP_PATH`、`JHORA_EPHE_PATH`，按顺序取首个非空值。
4. `ephemeris::set_ephe_path` 设置的目录，其次是 `data/`、`ephe/` 中的默认文件。

传入目录时优先选 `de431_1800_2200.bsp`，其次是文件名含 `de431` 的 BSP，最后是其他 BSP。`vedic.ephemeris` 中的 `path` 和 `required_files` 记录实际文件的绝对路径和文件名；`data_release` 来自 SPK 段标识，无法识别或版本混用时为 `UNKNOWN` 或 `MIXED`。严格模式只接受 DE431。`moon_backend` 和 `node_backend` 保留兼容接口的标志名。

每次大运计算都会校验所需的太阳回归区间；星历覆盖不足或请求的扩展大运计算失败时，Rust 返回 `Err`、C 接口返回 `ok=false`，并指出出错模块与原因。

底层宫制接口支持 `P/W/E/A/V/O`。不支持的宫制、极区无法计算的 Placidus 和未实现的岁差模式（如 `SURYASIDDHANTA`）会返回错误。调用 `ephemeris::set_sid_mode` 和 `vedic_primitives::drik::set_ayanamsa_mode` 时需处理返回的 `Result`。

<details>
<summary>backend-open 采用的天文模型</summary>

- **SPK 读取器**（[`spk.rs`](crates/ephemeris/src/open/spk.rs)）：零 `unsafe` NAIF DAF/SPK Type 2 切比雪夫多项式求值器，解析计算位置与速度，并通过 DE431 地月质量比（`EMRAT = 81.30056907419062`）由地月质心和月球段反算地球位置。
- **JHora 8 插值**（[`jhora8.rs`](crates/ephemeris/src/open/spk/jhora8.rs)）：在 DE431 的原始数据上，按项目锁定星历的分段参数，在轨道平面重建切比雪夫系数并量化；月球速度由同一多项式求导。运行时只读取 `.bsp`，无需 `.se1` 和 Swiss 运行库。
- **岁差、章动和恒星时**（[`precession.rs`](crates/ephemeris/src/open/precession.rs)、[`nutation.rs`](crates/ephemeris/src/open/nutation.rs)）：兼容模式采用 [Vondrák 等（2011）式 (10) 和表 3](https://www.aanda.org/articles/aa/pdf/2011/10/aa17274-11.pdf#page=5) 的黄赤交角与 IAU 2000B 章动，按 [Swiss Ephemeris 的恒星时模型](https://www.astro.com/swisseph/swisseph.pdf#page=71) 在 1850、2050 年切换，长期计算采用 [Simon 等（1994）的地球平黄经](https://articles.adsabs.harvard.edu/pdf/1994A%26A...282..663S#page=13)；两时段零点由锁定版本的 `sidtime0` 在 ΔT 为零、无章动时确定。
- **相对论修正与真交点**（[`engine.rs`](crates/ephemeris/src/open/engine.rs)）：光行时迭代、太阳引力偏折、周年光行差、WGS-84 站心修正与地心光行时瞬时月球交点。
- **ΔT 与恒星星表**（[`deltat.rs`](crates/ephemeris/src/open/deltat.rs)、[`stars.rs`](crates/ephemeris/src/open/stars.rs)）：USNO/IERS 1800–2026 年 ΔT 实测年表（DE431 潮汐加速度 `-25.80″/cy²`）及长期外推；支持解析 `sefstars.txt` 并内置 Hipparcos-2 基准恒星（含 `Spica`、`Asellus Australis`、`JHora8Asellus`、`Revati`、`Shaula` 等）。

</details>

## 模块能力

| Crate | 定位 | 职责 |
| --- | --- | --- |
| [`ephemeris`](crates/ephemeris/src/lib.rs) | 核心星历引擎 | 线程安全星历引擎，提供 24 个 Swiss Ephemeris 兼容接口（含 `get_ayanamsa_ex`）及 Rust 辅助函数（`set_bsp_path`、`active_bsp_path`、`validate_required_de431_files`） |
| [`vedic-primitives`](crates/vedic-primitives/src/lib.rs) | 占星基础原语 | 洁净室印度占星原语库，8 个子模块替代 `PyJHora` |
| [`jhora-core`](crates/jhora-core/src/lib.rs) | 排盘主引擎 | 完整复刻 [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) 全部 11 个排盘模块与后处理管线（JSON 输出与上游对齐），并增量提供本命扩展分析、Vimshottari PD、Chara Dasha 与行星过运模块 |
| [`ffi-mobile`](crates/ffi-mobile/src/lib.rs) | 跨端 C ABI | 带 `catch_unwind` 防护的跨端 C ABI / JSON 导出层（`rlib` / `staticlib` / `cdylib`）与 [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h) |
| [`jhora-py-bridge`](crates/py-bridge/src/lib.rs) | 可选验证桥接 | PyO3 扩展，向 Python 暴露 `ephemeris`、`vedic-primitives` 与 `jhora-core` 完整接口 |
| [`swe-sys`](crates/swe-sys/src/lib.rs) | 可选参考绑定 | Swiss Ephemeris 2.10.03 C 库原始 FFI 绑定，默认构建不包含此包 |

<details>
<summary>jhora-core 模块与功能覆盖清单</summary>

- **`config`**：`jhora.ini` 解析（支持重复键末值生效、混用 `YearDefinition` 拦截、必需键与宫制枚举校验）及内嵌默认推荐配置 `DEFAULT_JHORA_INI`。
- **`datetime`**：ISO-8601 日期时间解析与基于 `chrono-tz` 的完整 IANA 时区/夏令时校验（重复时刻默认取首次或按显式偏移、跳过时刻报错、偏移冲突报错）。
- **`ephemeris_compat`**：JHora 8.0 时间兼容（Swiss Ephemeris 2.02 1800–2019 ΔT 年表与四阶 Bessel 插值）、`JHora8Asellus` 岁差锚点、月球/真交点 J2000 黄赤交角换算与 RAII 状态恢复。
- **`panchanga`**：出生时 Tithi、Nakshatra、Yoga、Karana 名称、序号与剩余比例。
- **`planet_states`**：八星/七八混合 Chara Karaka（含同度补位与 MK 六力破平）及九曜年龄、清醒程度、情绪（含 Kopita 6° 界线）与活动状态。
- **`varga`**：23 套标准分盘（D2–D150）与 INI 变体映射、Chandra Kala Nadi 非等分 D150 专表（150 项精确有理数分界与 A/B 组规则）、四套 Vimsopaka 与有利分盘计数。
- **`aux_markers`**：度数法与星座法 Bhava Arudha（AL、A2–A11、UL，含宫中点例外与共同宫主比较）及 SL、BB、PP。
- **`bala`**：七曜 Shadbala 六分项修正、Ishta/Kashta Phala、Ashtakavarga Pinda（含 Trikona/Ekadhipatya 削减）与 12 宫 Bhava Bala。
- **`dasa_ext`**：Vimsottari（含秒级主期、恒星太阳年校准及三级运期）、Ashtottari 及扩展大运（Lagna Kendradi、Drig、Shoola、Niryana Shoola、Yogini、Vimsottari Tribhagi、Moola、Kalachakra、Narayana、Sudasa，以及两种 D1 Chara Dasha）与真太阳回归求根时钟。
  - `vimsottari_pd` 包含 729 段。主运、子运和三级运期共用当地时间边界，日期从舍入后的时刻提取。
  - `chara` 对应 Parasara 两轮 24 段主运、288 段子运。第二轮各星座年数与第一轮互补至 12 年，保留零年主运。`CharaDasaExaltationException` 控制旺落修正。`chara_kn_rao` 为一轮 12 段主运、144 段子运，不应用该修正。
- **`analysis`** 提供等宫实际落宫、顺逆行与速度、整宫照射与九曜连续照射强度、D1 九档与分盘六档尊贵度、Vargottama 和 Karakamsha。
  - `combustion` 中的 `is_combust` 使用分星顺逆行阈值。`is_combust_jhora` 对应原版五星表，日距小于 6°，启用 `CombustionSpecialRuleVenusMercury` 时豁免逆行水星和顺行金星。
  - `planetary_war` 列出五星逐对明细。默认在 1° 内按最短角距取黄经前方者胜，近乎同度时用六力破平。`planetary_war_jhora` 汇总九曜各自的 `wins` 和 `loses`，同一颗星可以两项都为真。
- **`transit`**：单时刻过运盘（`snapshot`）、自适应步长+二分求根的精确换座时间（`ingresses`，含逆行反复跨座）、Sade Sati（星座版与 `±45°` 弧度版）及木土双过运精确交集窗口（`double_transit`）。
- **`postprocess` / `engine`**：与 Python `generate_chart` 逐字段对齐的 JSON 输出与后处理标志管线。

</details>

## 复刻精度与限制

本项目从**底层星历与天文模型（`ephemeris`）**、**占星基础原语（`vedic-primitives`）**、**103 组 Jagannatha Hora 8.0.0.0 原版整盘对照（`jhora-core`）**以及**上游 Python [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) 全量回归**四个层面验证复刻精度。

### 1. 底层星历与天文模型精度（`ephemeris`）

- **NASA JPL `testpo.431` 核验（1800–2200 年 26 条官方矢量）**：纯 Rust SPK Type 2 读取器位置最大误差 **`4.44×10⁻¹⁶ AU`**，解析速度最大误差 **`3.47×10⁻¹⁸ AU/天`**。
- **黄金全接口对拍（vs. Swiss Ephemeris 2.10.03 + DE431 `.se1`）**：[`golden_vs_swe.rs`](crates/ephemeris/tests/golden_vs_swe.rs) 在 1898–2026 年 12 个历元、6 种宫制（`P/W/E/A/V/O`）与 3 种标志组合下验证，全部 12 个宫头与 8 个交角环形误差均在 `0.0005″` 以内。12 历元实测最大偏差如下：

| 评测维度 | 实测最大差异（`backend-open` vs. `swe 2.10.03`） | 差异来源与说明 |
| --- | --- | --- |
| 纯天文模型层 | 岁差 `0.00000″`；章动 `0.00005″`（`Δψ=0.00005″`、`Δε=0.00002″`、`ε₀=0.00003″`）；光行时+光行差+引力偏折 `0.00000″` | 数学模型与参考实现对齐至亚微角秒/亚毫角秒级 |
| 日、月与五大行星（视黄经） | 月球 `0.00035″`、土星 `0.00042″`、木星 `0.00045″`、金星 `0.00050″`、太阳 `0.00068″`、火星 `0.00089″`、水星 `0.00097″` | `.se1` 采用有损切比雪夫压缩（标称约 `0.001″`），`.bsp` 为未压缩 64 位原表 |
| 月球交点 | 平均交点 `0.00005″`；真交点 `0.01201″` | `.se1` 块边界量化跳变使瞬时真交点存在 `~0.01″–0.16″` 阶跃 |
| 恒星与岁差 | `JHora8Asellus` `0.00000″`、`TrueCitra` `0.00000″`、`Lahiri` `0.00019″`、`SIDM_USER (+10y)` `0.00006″` | JHora 8 恒星锚点完全零差对齐 |
| 宫位、恒星时、日出与回归 | `ASC (NUT)` `0.00010″`、`ASC (NONUT)` `0.00002″`、`MC (NUT)` `0.00003″`、恒星时 `0.000003s`、印度日出 `0.00084s`、太阳回归 `0.02402s` | `cotrans` `0.000000″`；站心太阳高度 `0.00073″` |

- **390 时刻 JHora 8 兼容插值独立对拍**（[`jhora8_vs_swe.rs`](crates/ephemeris/tests/jhora8_vs_swe.rs)）：在固定样本外取 384 个时刻及 1850、2050 恒星时模型切换点前后 `±1s` 共 390 个时刻，在固定 `ΔT = 62s` 下比较几何黄经：

| 天体 / 物理量 | 实测最大差异（`JHORA_8` `.bsp` vs. `swe 2.10.03`） |
| --- | --- |
| 太阳 / 水星 / 金星 / 火星 / 木星 / 土星 | `7.67×10⁻⁹″` – `3.37×10⁻⁸″` |
| 月球 | `0.00002362″`（`2.36×10⁻⁵″`） |
| 真交点 | `0.00001436″`（`1.44×10⁻⁵″`） |
| 恒星时（换算为角度） | `0.00000021″` |

### 2. 占星原语与分盘边界精度（`vedic-primitives`）

- 覆盖 **23 套分盘（29 种 INI 变体）**，**44,868 个分盘边界及邻近输入**与 `PyJHora 4.8.7` **100% 一致**。
- `vedic-primitives` 全部 **14/14** 项原生单元测试在 `backend-open` 与 `backend-swe` 下均通过。

### 3. 对照 103 组 JHora 8.0.0.0 原版导出的整盘复刻精度（`jhora-core`）

本仓库 [`cases/`](cases/) 保存了全部 **103 组** Jagannatha Hora 8.0.0.0 原版导出样盘：`case1`–`20`（20 组基础样盘）、[`cases/待验收/`](cases/待验收/)（27 组含真/平均交点对照）、[`cases/第二轮/`](cases/第二轮/)（26 组定向与盲测 + case25 4 组配置对照）以及 [`cases/第三轮/`](cases/第三轮/)（30 组 A/B 盲测）。整盘对照结果如下：

| 验收维度 | 纯 Rust `jhora-core` (`backend-open`) 实测结果 | 对照基准与说明 |
| --- | --- | --- |
| 19,112 项连续数值指标 | **19,081 S / 31 A / 0 B / 0 F** | **99.84%** 与 JHora 8 显示完全一致，其余 31 项均满足高精度 A 级上限；最大环形差约 `0.00629″`（Sookshma TriSphuta）。19,112 项中 Rust 与 Python [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) 显示值与评级逐项一致 |
| 主盘核心黄经（1,030 项） | **1,030/1,030 显示一致** | 按 JHora 8 的 `0.01″` 分辨率核对：月亮最大差约 `0.00497″`，Lagna 约 `0.00491″`（含 1850 年前历史盘），Rahu/Ketu 小于 `0.005″`（含真交点和平均交点） |
| 离散结构与专项表 | **100% 完全一致（0 项差异）** | 覆盖 18,260 个分盘落座（D2–D150）、4,648 行 Chandra Kala Nadi 非等分 D150 专表、Panchanga 分类、Ashtakavarga 与 Pinda、Chara Karaka（含同度补位与破平）、九曜状态与 12 宫 Bhava Bala 排序 |
| 12 套大运（165,418 行） | **165,418/165,418 行一致** | 配置计算岁差下名称、顺序与起日逐行一致（另用原版打印的舍入岁差做诊断时，Rust 与 Python 均有相同 8 行起日相差 1 天） |
| Vimsottari 秒级主期（83 组 1,494 个起止时刻） | **与 Python 1,494/1,494 全部同秒**；**与 JHora 8 918 个同秒，576 个相差 1 秒** | 相邻主期交接各计两次；其他 11 套大运及子期验证至日期精度 |

### 4. 自动化测试通过率汇总

- **本仓库 Rust 原生测试套件**：默认 `backend-open` 下 **59/59** 通过；仅启用 `--no-default-features --features backend-swe` 下 **54/54** 通过；双后端 `--features backend-swe` 下 **61/61** 通过。
  - [扩展算法专项测试](crates/jhora-core/tests/extended_algorithms.rs) 15 项通过。逆行标记核对 97 份原版文本、873 条九曜记录。另使用 [JHora 8 专表样本](crates/jhora-core/tests/fixtures/jhora8) 核对 D1 照射、燃烧、战争、两种 Chara、三级运期及选定换座时刻。
- **上游 [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) 测试套件（经 PyO3 桥接运行）**：
  - 正式验收与精度回归：**3,469/3,469** 通过（`backend-open` 与 `backend-swe` 均全通过）。
  - 全量 Python 测试套件：Python 原实现 **3,860/3,860** 通过，Rust 两后端各 **3,859/3,860** 通过；唯一失败的 `test_arudha_node_flags_are_forwarded_from_config` 仅因测试通过 monkeypatch 拦截 Python 内部辅助函数所致（Rust 整盘排盘不经过该函数，`NodesInArudhas` / `HousesFromNodesReversed` 对 `A6`、`A3` 的实际切换结果已在 [`integration_cases.rs`](crates/jhora-core/tests/integration_cases.rs) 直接验证）。
  - `--compat-only` 宫制与对照测试：**15/15** 通过。

### 当前限制

- **移动端 SDK 打包待在目标机构建**：`ffi-mobile` 已提供可直接链接的 C ABI（`staticlib` / `cdylib`）与 [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)，Android `.aar`/Kotlin、iOS `XCFramework`/Swift 与鸿蒙 `.har`/ArkTS NAPI 的交叉编译打包与真机验证需在具备相应 SDK 的构建机上执行。
- **适用范围**：上述 JHora 8 复刻精度结论针对 `JHORA_8` 与锁定 DE431。分段参数适用年份为 `1800–2399`；超出该范围或裁剪文件边缘不足一整段时，引擎按原始 SPK 记录求值而不向外推算，此情形及 `MODERN` 模式未验证是否保持同等显示精度。非 Vimsottari 大运及子期仅验证到日期。
- **默认星历窗口与天体范围**：`de431_1800_2200.bsp` 覆盖 1800–2200 年印度占星必需的 8 个天体段，不含天王星、海王星与冥王星；行星过运、换座与 Sade Sati 查询区间受当前 `.bsp` 时间范围约束。
- **扩展算法的核对范围**。D1 Chara 核对主运起日、年数和已展开的子运，Vimsottari 三级运期抽查 27 段，起止日期一致，时刻最多相差 1 秒。原版战争表只提供逐星胜负。六力破平、尊贵度分档、双过运与 Sade Sati 区间通过规则或星历反算检验，仍缺少相应的原版专项对照。

## 验证

以下命令均在**仓库根目录**执行，测试需要对应后端的星历数据文件。

### 1. 纯 Rust 仓库自检（默认 `backend-open`，开箱即跑）

```bash
python3 scripts/install_de431_bsp.py
cargo test --locked
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge
cargo build --release --locked -p ffi-mobile
```

### 2. 可选 Swiss Ephemeris 黄金对拍（`backend-swe`）

仅限本地开发精度核验（需先在 `ephe/` 备妥 `sepl_18.se1` 与 `semo_18.se1`，均已由 `.gitignore` 排除）：

```bash
python3 scripts/install_swisseph_src.py
cargo test --locked --no-default-features --features backend-swe
cargo test --locked --features backend-swe
```

### 3. 可选上游 `jhora_replication` 跨语言回归

本独立仓库不包含上游 Python 的 `jhora_replication/tests` 套件与 `scripts/compare_jhora.py`。如需在 Rust 底座上运行全量 Python 回归测试，请另行检出 [`jhora_replication`](https://github.com/chuansongshen/jhora_replication)：

```bash
git clone https://github.com/chuansongshen/jhora_replication.git /path/to/jhora_replication
python3 scripts/build_py_bridge.py
export JHORA_PYTHON_REPO=/path/to/jhora_replication
python3 scripts/run_python_tests_on_rust.py --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_formal_acceptance.py"
python3 scripts/run_python_tests_on_rust.py --compat-only -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_house_system.py" "$JHORA_PYTHON_REPO/jhora_replication/tests/test_rust_parity.py"
# 注：全量 `--core` 会因 test_arudha_node_flags_are_forwarded_from_config 拦截 Python 内部函数而以非零状态退出（3,859/3,860 通过）
```

如需临时以 `backend-swe` 编译 Python 桥接进行对拍，可传入 `python3 scripts/build_py_bridge.py --backend-swe`，完成后再执行 `python3 scripts/build_py_bridge.py` 切回纯 Rust 默认后端。

## 目录结构

| 用途 | 路径 |
| --- | --- |
| Workspace 与文档 | [Cargo.toml](Cargo.toml) · [PLAN.md](PLAN.md) · [macOS 链接配置](.cargo/config.toml) · [LICENSE](LICENSE) |
| 配置、星表与样本 | [默认配置](config/jhora.ini) · [自定义星表](data/sefstars.txt) · [103 组 JHora 8.0 导出样本](cases/)（`case1`–`20`、`待验收/` 27 组、`第二轮/` 与 `第三轮/` 56 组）· [第二轮录入表](docs/JHora第二轮录入表.csv) · [第三轮录入表](docs/JHora第三轮录入表.csv) |
| 纯 Rust 星历 (`ephemeris`) | [lib.rs](crates/ephemeris/src/lib.rs) · [spk.rs](crates/ephemeris/src/open/spk.rs) · [jhora8.rs](crates/ephemeris/src/open/spk/jhora8.rs) · [precession.rs](crates/ephemeris/src/open/precession.rs) · [nutation.rs](crates/ephemeris/src/open/nutation.rs) · [deltat.rs](crates/ephemeris/src/open/deltat.rs) · [stars.rs](crates/ephemeris/src/open/stars.rs) · [engine.rs](crates/ephemeris/src/open/engine.rs) · [golden_vs_swe.rs](crates/ephemeris/tests/golden_vs_swe.rs) · [jhora8_vs_swe.rs](crates/ephemeris/tests/jhora8_vs_swe.rs) |
| 占星原语 (`vedic-primitives`) | [lib.rs](crates/vedic-primitives/src/lib.rs) · [drik.rs](crates/vedic-primitives/src/drik.rs) · [charts.rs](crates/vedic-primitives/src/charts.rs) · [house.rs](crates/vedic-primitives/src/house.rs) · [ashtakavarga.rs](crates/vedic-primitives/src/ashtakavarga.rs) · [strength.rs](crates/vedic-primitives/src/strength.rs) · [dasha.rs](crates/vedic-primitives/src/dasha.rs) |
| 排盘核心 (`jhora-core`) | [lib.rs](crates/jhora-core/src/lib.rs) · [engine.rs](crates/jhora-core/src/engine.rs) · [config.rs](crates/jhora-core/src/config.rs) · [datetime.rs](crates/jhora-core/src/datetime.rs) · [ephemeris_compat.rs](crates/jhora-core/src/ephemeris_compat.rs) · [varga.rs](crates/jhora-core/src/varga.rs) · [bala.rs](crates/jhora-core/src/bala.rs) · [dasa_ext.rs](crates/jhora-core/src/dasa_ext.rs) · [planet_states.rs](crates/jhora-core/src/planet_states.rs) · [aux_markers.rs](crates/jhora-core/src/aux_markers.rs) · [panchanga.rs](crates/jhora-core/src/panchanga.rs) · [analysis.rs](crates/jhora-core/src/analysis.rs) · [transit.rs](crates/jhora-core/src/transit.rs) · [postprocess.rs](crates/jhora-core/src/postprocess.rs) · [integration_cases.rs](crates/jhora-core/tests/integration_cases.rs) · [extended_algorithms.rs](crates/jhora-core/tests/extended_algorithms.rs) |
| 跨端 FFI 与桥接 | [ffi-mobile](crates/ffi-mobile/src/lib.rs) · [jhora_ffi.h](crates/ffi-mobile/include/jhora_ffi.h) · [py-bridge](crates/py-bridge/src/lib.rs) · [jhora_rust_compat](python/jhora_rust_compat/__init__.py) · [swe-sys](crates/swe-sys/src/lib.rs) |
| 数据与构建脚本 | [install_de431_bsp.py](scripts/install_de431_bsp.py) · [install_swisseph_src.py](scripts/install_swisseph_src.py) · [build_py_bridge.py](scripts/build_py_bridge.py) · [run_python_tests_on_rust.py](scripts/run_python_tests_on_rust.py) |

## 许可边界

- **默认发布构建（`backend-open`）**：本仓库自研 Rust 源码采用 [MIT 许可证](LICENSE)；`chrono-tz` / `chrono` / `serde` / `thiserror` 均为 MIT 或 MIT/Apache-2.0；岁差、章动与二分点差公开数值系数源自 ERFA / IAU SOFA（BSD-3-Clause）；星历数据源自 NASA / JPL DE431（美国政府公有领域，Public Domain）。默认构建零 AGPLv3 依赖、无需购买商业星历授权，可直接闭源集成至 Android、iOS 与鸿蒙应用。
- **可选开发对拍（`backend-swe` / `swe-sys`）**：拉取至 `vendor/swisseph/` 的 Swiss Ephemeris 2.10.03 C 源码采用 AGPLv3 / 商业双重授权，已由 `.gitignore` 排除，仅在选择 `backend-swe`、`-p swe-sys` 或 `--workspace` 时编译。

本项目为独立复刻实现，与 Jagannatha Hora 及 Astrodienst 官方无隶属关系。
