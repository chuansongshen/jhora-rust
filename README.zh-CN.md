# JHora Replication — Rust 核心库

[English](README.md) · **简体中文** | [安装与搭建](#安装与搭建) · [使用示例](#使用示例) · [后端与星历](#后端与星历) · [模块能力](#模块能力) · [精度与限制](#精度与限制) · [验证](#验证) · [许可边界](#许可边界)

本仓库是 **JHora Replication**（上游 Python 主库 `jhora_replication`）的完整纯 Rust 复刻，包含天文星历引擎（`ephemeris`）、洁净室印度占星原语（`vedic-primitives`）、完整 JHora 8.0 排盘核心（`jhora-core`）以及面向 Android、iOS 与鸿蒙（HarmonyOS NEXT）的 C ABI 导出层（`ffi-mobile`）。默认构建零 C 代码、零 AGPLv3 依赖、无需商业星历授权。迁移路线与验收记录见 [`PLAN.md`](PLAN.md)。

- **用于原生 Rust 与移动端集成**：`jhora-core` 内嵌默认推荐 `config/jhora.ini`、`JHora8Asellus` 恒星坐标和 `chrono-tz` 完整 IANA 时区库，配合 `ephemeris`（默认 `backend-open`，读取裁剪后的 NASA JPL DE431 `.bsp`）即可完全离线排盘。`ffi-mobile` 暴露带 panic 防护的 C ABI / JSON 接口与 [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)。
- **用于对照 Python 仓库核验一致性**：`jhora-py-bridge`（PyO3）配合 [`python/jhora_rust_compat`](python/jhora_rust_compat/__init__.py) 可在屏蔽原版 `swisseph` 和 `jhora` 的隔离模式下，将 `generate_chart` 整条链路切至 Rust `jhora-core` 运行本仓库全部 **3,860 项**回归与正式验收测试。

**当前进展（M0–M4 核心复刻与 C ABI 已完成）。**
- 默认纯 Rust 后端和可选 Swiss 后端均通过 **3,469/3,469** 项正式验收与精度回归。按 103 组原版导出核对，主盘黄经显示和大运起日全部一致，Vimsottari 主期起止时刻最多相差 1 秒。详见[精度与限制](#精度与限制)。
- 全量测试中 Python 原实现通过 **3,860/3,860** 项。两个 Rust 后端各通过 **3,859/3,860** 项，均有 1 项检查 Python 内部调用的测试失败。
- Rust 原生测试在默认后端通过 **39/39** 项，仅启用 Swiss 时通过 **34/34** 项，同时编译两个后端时通过 **41/41** 项。

## 安装与搭建

默认 `cargo build --locked` 只构建四个核心包，最低 Rust 1.80。单独构建 `jhora-py-bridge` 需要 Rust 1.83（PyO3 0.28.3）。`--workspace` 会额外构建桥接层和需要 Swiss 源码的 `swe-sys`。辅助脚本需要 Python 3.10 或更高版本。以下命令在**仓库根目录**执行。

```bash
python3 scripts/install_de431_bsp.py
cargo test --locked
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge
```

第一条命令通过 HTTP Range 从 NASA NAIF 官方公有领域 `de431_part-2.bsp` 裁剪 1800–2200 年印度占星必需的 8 个天体段，生成 `data/de431_1800_2200.bsp`（约 29.5 MB）并校验 SHA-256。

**按出生年份裁剪。** `--start-year` 和 `--end-year` 指定星历年份。大运可能用到出生前后的太阳回归，单纯裁剪 1900–2100 年会使下文的 2025 年示例越界。按安装脚本的保守估算，默认文件可覆盖 1821–2043 年出生者的大运计算，其他年份取决于实际起止日期。

如需覆盖 1900–2100 年出生者（含末年），运行以下命令。脚本会为太阳、月球和地月质心额外预留向前 21 年和向后 156 年的数据。

```bash
python3 scripts/install_de431_bsp.py --birth-start-year 1900 --birth-end-year 2100
```

生成文件 `data/de431_birth_1900_2100.bsp` 约 22.64 MB。要使用该文件，请把 `birth.ephemeris_path` 指向具体文件。两组年份参数不能混用。离线裁剪可追加 `--source-file /path/to/de431_part-2.bsp`，源文件必须覆盖预留年份。

校验已有文件时，保留原年份参数并追加 `--verify-only`。默认文件和上述出生年文件均锁定 SHA-256。其他窗口检查 SPK 结构、天体段和覆盖范围，并打印计算所得摘要。提供 `--sha256` 可额外核对可信摘要。使用 `--force` 时，脚本会先校验临时文件，成功后再替换目标。

## 使用示例

### 1. Rust 原生调用 `jhora-core`

以下示例直接调用 `jhora_core::generate_chart_with_ini_str`（使用内嵌默认 `config/jhora.ini`，无需外部 INI 文件），复现 README 中北京 `2025-03-22 02:03:03` 与 `02:03:04` 的月亮跨座、跨宿与 D9 切换：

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

- **线程安全**：`jhora-core` 通过 `ENGINE_LOCK` 串行化排盘管线中的全局星历配置状态，多线程并发调用不同配置/兼容模式的 `generate_chart` 互不串扰。
- **自定义 INI**：需要加载自定义 JHora 偏好文件时，调用 `jhora_core::generate_chart(&birth, Some(Path::new("path/to/jhora.ini")))` 或向 `generate_chart_with_ini_str` 传入内存 INI 文本。

### 2. 跨端 C ABI（`ffi-mobile`）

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

## 后端与星历

Workspace 各核心 crate 统一支持 `backend-open`（默认）与 `backend-swe`（可选）特性转发，默认仅启用 `backend-open`。

| Feature | 星历数据 | C 代码与 `unsafe` | 许可边界 | 用途 |
| --- | --- | --- | --- | --- |
| `backend-open`（默认） | NASA JPL DE431 `.bsp` | 纯 Rust、零 C 代码、SPK 读取器零 `unsafe` | MIT + BSD-3-Clause（ERFA/IAU）+ 公有领域数据 | 默认运行与移动端发布构建 |
| `backend-swe`（可选） | Astrodienst DE431 `.se1` | 经 `swe-sys` 编译本地 Swiss Ephemeris 2.10.03 C 源码 | AGPLv3 / 商业双重授权 | 仅用于本地开发黄金对拍 |

`backend-open` 排盘时按下列优先级选择星历。

1. 本次 `birth.ephemeris_path` 指定的文件或目录。无论排盘成功或失败，该设置都只影响本次调用。
2. 应用通过 `ephemeris::set_bsp_path` 或 `jhora_ffi_set_bsp_path` 设置的文件。
3. 环境变量 `JHORA_BSP_PATH`、`JHORA_EPHE_PATH`，按顺序取首个非空值。
4. `ephemeris::set_ephe_path` 设置的目录，其次是 `data`、`ephe` 中的默认文件。

传入目录时优先选 `de431_1800_2200.bsp`，其次是文件名含 `de431` 的 BSP，最后是其他 BSP。`vedic.ephemeris` 中的 `path` 和 `required_files` 记录实际文件的绝对路径和文件名。`data_release` 来自 SPK 段标识，无法识别或版本混用时为 `UNKNOWN` 或 `MIXED`。严格模式只接受 DE431。`moon_backend` 和 `node_backend` 保留兼容接口的标志名。

大运计算会检查所需的太阳回归区间。星历覆盖不足或请求的扩展大运计算失败时，Rust 返回错误，C 接口返回 `ok=false`，并指出出错的模块和原因。

底层宫制接口支持 `P/W/E/A/V/O`。不支持的宫制、极区无法计算的 Placidus 和未实现的岁差模式（如 `SURYASIDDHANTA`）会报错。调用 `ephemeris::set_sid_mode` 和 `vedic_primitives::drik::set_ayanamsa_mode` 时需处理返回的 `Result`。

<details>
<summary>backend-open 采用的天文模型</summary>

- **SPK 读取器**（[`spk.rs`](crates/ephemeris/src/open/spk.rs)）：零 `unsafe` NAIF DAF/SPK Type 2 切比雪夫多项式求值器，解析计算位置与速度，并通过 DE431 地月质量比（`EMRAT = 81.30056907419062`）由地月质心和月球段反算地球位置。
- **JHora 8 插值**（[`jhora8.rs`](crates/ephemeris/src/open/spk/jhora8.rs)）。在 DE431 的原始数据上，按项目锁定星历的分段参数，在轨道平面重建切比雪夫系数并量化。月球速度由同一多项式求导。运行时只读取 `.bsp`，无需 `.se1` 和 Swiss 运行库。
- **岁差、章动和恒星时**（[`precession.rs`](crates/ephemeris/src/open/precession.rs)）。兼容模式采用 [Vondrák 等（2011）式 (10) 和表 3](https://www.aanda.org/articles/aa/pdf/2011/10/aa17274-11.pdf#page=5) 的黄赤交角与 IAU 2000B 章动。按 [Swiss Ephemeris 的恒星时模型](https://www.astro.com/swisseph/swisseph.pdf#page=71) 在 1850、2050 年切换，长期计算采用 [Simon 等（1994）的地球平黄经](https://articles.adsabs.harvard.edu/pdf/1994A%26A...282..663S#page=13)。两个时间段的零点由锁定版本的 `sidtime0` 在 ΔT 为零、无章动时确定。
- **相对论修正与真交点**（[`engine.rs`](crates/ephemeris/src/open/engine.rs)）：光行时迭代、太阳引力偏折、周年光行差、WGS-84 站心修正与地心光行时瞬时月球交点。
- **ΔT 与恒星星表**（[`deltat.rs`](crates/ephemeris/src/open/deltat.rs)、[`stars.rs`](crates/ephemeris/src/open/stars.rs)）：USNO/IERS 1800–2026 年 ΔT 实测年表（DE431 潮汐加速度 `-25.80″/cy²`）及长期外推；支持解析 `sefstars.txt` 并内置 Hipparcos-2 基准恒星（含 `Spica`、`Asellus Australis`、`JHora8Asellus`、`Revati`、`Shaula` 等）。

</details>

## 模块能力

| Crate | 状态 | 职责 |
| --- | --- | --- |
| [`ephemeris`](crates/ephemeris/src/lib.rs) | 已完成 | 线程安全星历引擎，提供 24 个 Swiss Ephemeris 兼容接口（含 `get_ayanamsa_ex`）及 Rust 辅助函数 |
| [`vedic-primitives`](crates/vedic-primitives/src/lib.rs) | 已完成 | 洁净室印度占星原语库，8 个子模块替代 `PyJHora` |
| [`jhora-core`](crates/jhora-core/src/lib.rs) | 已完成 | 完整复刻 `jhora_replication/` 全部 11 个排盘模块与后处理管线，输出结构与 Python 完全对齐 |
| [`ffi-mobile`](crates/ffi-mobile/src/lib.rs) | C ABI 已完成 | 面向 Android/iOS/鸿蒙的跨端 C ABI / JSON 导出层与 [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)（`rlib` / `staticlib` / `cdylib`） |
| [`jhora-py-bridge`](crates/py-bridge/src/lib.rs) | 验证桥接 | PyO3 扩展，向 Python 暴露 `ephemeris`、`vedic-primitives` 与 `jhora-core` 完整接口 |
| [`swe-sys`](crates/swe-sys/src/lib.rs) | 可选参考 | Swiss Ephemeris 2.10.03 C 库原始 FFI 绑定，默认构建不包含此包 |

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
- **`dasa_ext`**：Vimsottari（含秒级主期与恒星太阳年校准）、Ashtottari 及 10 套扩展大运（Lagna Kendradi、Drig、Shoola、Niryana Shoola、Yogini、Vimsottari Tribhagi、Moola、Kalachakra、Narayana、Sudasa）与真太阳回归求根时钟。
- **`postprocess` / `engine`**：与 Python `generate_chart` 逐字段对齐的 JSON 输出与后处理标志管线。

</details>

## 精度与限制

### 1. Python 与 Rust 对照

`--core` 全量运行中，两个后端唯一的失败项均为 `test_arudha_node_flags_are_forwarded_from_config`。它拦截 Python 内部函数检查传参，Rust 整盘计算不调用该函数。[原生集成测试](crates/jhora-core/tests/integration_cases.rs) 分别切换两个选项并检查 A6、A3 的实际值。保留 Python 编排的 `--compat-only` 在宫制与上游 Python 仓库的 `jhora_replication/tests/test_rust_parity.py` 中通过 15/15 项。

PiK 同宫补位、非 Parasara 相位力和分盘精确分界以 Python 为对照。29 种分盘变体的 44,868 个边界及邻近输入与 PyJHora 4.8.7 一致，尚无对应的 JHora 8 原版导出可独立验收。

另用[双后端测试](crates/ephemeris/tests/jhora8_vs_swe.rs)在固定样本以外比较 390 个时刻，含两个恒星时切换点的前后 1 秒及当秒。固定 ΔT 为 62 秒，日、月、五大行星和真交点的几何黄经最大环形差约 `0.00002362″`，恒星时换算成角度后最大差约 `0.00000021″`。

### 2. 默认纯 Rust 后端与 103 组 JHora 8 导出对照

| 验收维度 | 纯 Rust `jhora-core` (`backend-open`) 实测结果 | 说明 |
| --- | --- | --- |
| 19,112 项连续指标 | **19,081 S / 31 A / 0 B / 0 F** | 99.84% 显示一致，另 31 项均满足高精度上限。角度最大环形差约 `0.00629″`，出现在 Sookshma TriSphuta |
| 主盘黄经 | **1,030/1,030** 显示一致 | 按 `0.01″` 显示，月亮最大差约 `0.00497″` |
| 主盘 Lagna | 最大差约 `0.00491″` | 包括 1850 年前的历史盘 |
| 主盘 Rahu / Ketu | 最大差小于 `0.005″` | 含真交点和平均交点 |
| 全部分盘、D150、Panchanga 分类、Pinda、状态与排序 | **100% 完全一致** | 0 项离散差异 |
| 12 套大运 | **165,418/165,418** 行一致 | 逐行核对名称、顺序和起日 |
| 83 组 Vimsottari 主期的 1,494 个起止值 | 与原版 918 个同秒，576 个相差 1 秒 | 与 Python 逐项对照，1,494 个全部同秒。相邻主期的交接各计两次 |

Rust 与 Python 的 19,112 项连续指标逐项显示和评级一致。上表使用配置计算的岁差。另用文本打印的舍入岁差做诊断时，两版均有相同的 8 行起日与原版相差一天。

### 当前限制

- **移动端 SDK 打包待在目标机构建**：`ffi-mobile` 已提供可直接链接的 C ABI（`staticlib` / `cdylib`）与 [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)，但本机未安装 Android NDK、HarmonyOS NDK 与 `uniffi-bindgen`，Android `.aar`/Kotlin、iOS `XCFramework`/Swift 与鸿蒙 `.har`/ArkTS NAPI 的交叉编译打包与真机验证尚未执行。
- **适用范围**。以上精度针对 `JHORA_8` 和锁定的 DE431。分段参数适用年份为 1800–2399。超出该范围或裁剪文件边缘不足一整段时，按原始 SPK 记录求值，不向外推算。此时以及使用 `MODERN` 时，未验证能否保持同样的显示精度。其他大运及子期只验证到日期。
- **默认星历窗口与天体范围**：`de431_1800_2200.bsp` 覆盖 1800–2200 年印度占星必需的 8 个天体段，不含天王星、海王星与冥王星。

## 验证

在仓库根目录执行。测试需要对应后端的星历文件，缺失时会失败。下列两次 `--core` 全量测试均保留所有用例，按当前结果会以非零状态退出。

```bash
# 1. 运行纯 Rust 单元测试、集成测试与 C ABI 测试（默认 backend-open，零 C 代码）
cargo test --locked

# 2. 核验核心库、移动端 FFI 与桥接层默认依赖树不含 swe-sys
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge

# 3. 编译默认纯 Rust 桥接并在屏蔽 PyJHora/pyswisseph 下运行上游 Python 测试套件
python3 scripts/build_py_bridge.py
export JHORA_PYTHON_REPO=/path/to/Jagannatha\ Hora
python3 scripts/run_python_tests_on_rust.py --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_formal_acceptance.py"
python3 scripts/run_python_tests_on_rust.py --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests"
python3 scripts/run_python_tests_on_rust.py --compat-only -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_house_system.py" "$JHORA_PYTHON_REPO/jhora_replication/tests/test_rust_parity.py"

# 4. 用上游对照脚本生成默认 Rust 后端的逐项报告
PYTHONPATH="python:$JHORA_PYTHON_REPO" python3 - <<'PY'
from pathlib import Path
import jhora_rust_compat

jhora_rust_compat.install_rust_core(block_original=True)
from scripts.compare_jhora import compare

compare(Path("tmp/rust-precision"))
PY
```

### 使用可选的 `backend-swe` 做同源对照

仅限本地精度核验（需先在 `ephe/` 安装 `sepl_18.se1`、`semo_18.se1`，并在 `vendor/swisseph/` 安装 Swiss 2.10.03 源码）：

```bash
python3 scripts/install_swisseph_src.py
cargo test --locked --no-default-features --features backend-swe
cargo test --locked --features backend-swe
python3 scripts/build_py_bridge.py --backend-swe
python3 scripts/run_python_tests_on_rust.py --python-repo "$JHORA_PYTHON_REPO" --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests"
# 验证完成后切回默认纯 Rust backend-open
python3 scripts/build_py_bridge.py
```

## 目录结构

| 用途 | 入口 |
| --- | --- |
| Workspace 与方案 | [Workspace 配置](Cargo.toml) · [迁移方案](PLAN.md) · [macOS 链接配置](.cargo/config.toml) |
| 配置、星表与样本 | [默认配置](config/jhora.ini) · [自定义星表](data/sefstars.txt) · [案例样本](cases/) · [第二轮录入表](docs/JHora第二轮录入表.csv) · [第三轮录入表](docs/JHora第三轮录入表.csv) |
| 纯 Rust 星历引擎 | [对外入口](crates/ephemeris/src/lib.rs) · [SPK 读取器](crates/ephemeris/src/open/spk.rs) · [岁差与恒星时](crates/ephemeris/src/open/precession.rs) · [章动辐角](crates/ephemeris/src/open/nutation.rs) · [ΔT](crates/ephemeris/src/open/deltat.rs) · [恒星传播](crates/ephemeris/src/open/stars.rs) · [24 接口引擎](crates/ephemeris/src/open/engine.rs) · [黄金对拍测试](crates/ephemeris/tests/golden_vs_swe.rs) |
| 印度占星原语 | [模块入口](crates/vedic-primitives/src/lib.rs) · [历法与采样](crates/vedic-primitives/src/drik.rs) · [分盘](crates/vedic-primitives/src/charts.rs) · [宫位关系](crates/vedic-primitives/src/house.rs) · [八分盘](crates/vedic-primitives/src/ashtakavarga.rs) · [力量原语](crates/vedic-primitives/src/strength.rs) · [基础大运](crates/vedic-primitives/src/dasha.rs) |
| JHora 8 排盘核心 | [核心入口](crates/jhora-core/src/lib.rs) · [主引擎](crates/jhora-core/src/engine.rs) · [INI 配置](crates/jhora-core/src/config.rs) · [时间与时区](crates/jhora-core/src/datetime.rs) · [星历兼容](crates/jhora-core/src/ephemeris_compat.rs) · [分盘与 D150](crates/jhora-core/src/varga.rs) · [力量](crates/jhora-core/src/bala.rs) · [12 套大运](crates/jhora-core/src/dasa_ext.rs) · [行星状态](crates/jhora-core/src/planet_states.rs) · [辅助标记](crates/jhora-core/src/aux_markers.rs) · [历法](crates/jhora-core/src/panchanga.rs) · [后处理](crates/jhora-core/src/postprocess.rs) · [端到端集成测试](crates/jhora-core/tests/integration_cases.rs) |
| 跨端 FFI 与桥接 | [移动端 C ABI](crates/ffi-mobile/src/lib.rs) · [C 头文件](crates/ffi-mobile/include/jhora_ffi.h) · [PyO3 桥接](crates/py-bridge/src/lib.rs) · [Python 兼容层](python/jhora_rust_compat/__init__.py) · [可选 C FFI](crates/swe-sys/src/lib.rs) |
| 数据与构建脚本 | [裁剪 DE431 BSP](scripts/install_de431_bsp.py) · [安装 SwissEph 源码](scripts/install_swisseph_src.py) · [构建桥接模块](scripts/build_py_bridge.py) · [隔离回归运行器](scripts/run_python_tests_on_rust.py) |

## 许可边界

- **默认发布构建（`backend-open`）**：本仓库自研 Rust 源码采用 [MIT 许可证](LICENSE)；`chrono-tz` / `chrono` / `serde` / `thiserror` 均为 MIT 或 MIT/Apache-2.0；岁差、章动与二分点差公开数值系数源自 ERFA / IAU SOFA（BSD-3-Clause）；星历数据源自 NASA / JPL DE431（美国政府公有领域，Public Domain）。默认构建零 AGPLv3 依赖、无需购买商业星历授权，可直接闭源集成至 Android、iOS 与鸿蒙应用。
- **可选开发对拍（`backend-swe` / `swe-sys`）**：拉取至 `vendor/swisseph/` 的 Swiss Ephemeris 2.10.03 C 源码采用 AGPLv3 / 商业双重授权，已由 `.gitignore` 排除，在选择 `backend-swe`、`-p swe-sys` 或 `--workspace` 时编译。

本项目为独立复刻实现，与 Jagannatha Hora 及 Astrodienst 官方无隶属关系。
