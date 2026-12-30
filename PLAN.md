# Rust 跨平台核心库实施方案

本仓库（`jhora-rust`）用于构建面向 **Android、iOS、鸿蒙（HarmonyOS NEXT）** 及桌面/服务端的纯 Rust 排盘核心库，完整复刻上游 Python 工程 `jhora_replication/`。

M0–M4 已完成核心算法迁移与跨端 C ABI。默认纯 Rust 后端和可选 Swiss 后端均通过全部 3,469 项正式验收与精度回归。移动端打包与真机验证待在具备目标 SDK（Android NDK / Xcode / HarmonyOS NDK）的构建机上执行。

---

## 一、设计目标与合规边界

1. **彻底移除三方商业/传染性授权风险**：
   - **占星原语层 (`vedic-primitives`)**：按印度占星标准算法规范（BPHS / JHora 公开行为）以 Rust 洁净室实现（MIT），彻底移除 AGPLv3 协议的 `PyJHora` 及其冗余传递依赖。
   - **天文星历层 (`ephemeris`, 默认 `backend-open`)**：零 C 代码、零 `unsafe` SPK 读取器的纯 Rust 星历引擎（MIT + BSD-3-Clause ERFA/IAU 学术系数），直接读取经 HTTP Range 裁剪的 **NASA JPL 公有领域（Public Domain）DE431 `.bsp` 文件**（1800–2200 年约 29.5 MB），并内置 `JHora8Asellus` 基准恒星，**闭源商用与上架 iOS App Store / 鸿蒙应用市场无需购买 Swiss Ephemeris 商业授权**。
   - **业务编排层 (`jhora-core`)**：完整迁移 `jhora_replication/` 全部 11 个业务模块（配置与内嵌推荐 INI、`chrono-tz` IANA 时区/夏令时校验、JHora 8 兼容层、Panchanga、Chara Karaka、九曜状态、23 套分盘、Chandra Kala Nadi 非等分 D150、Vimsopaka、辅助标记与 Arudha、Shadbala 与 Bhava Bala、12 套大运含 Vimsottari 秒级主期、后处理与主引擎），零 Python 运行时依赖。
   - **跨端导出层 (`ffi-mobile`)**：提供带 `catch_unwind` 防护的 C ABI / JSON 导出接口（[`include/jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)），支持移动端沙盒 `.bsp` 路径初始化与内嵌 INI 零外部配置文件排盘。
   - **可选黄金对拍参考 (`backend-swe` + `swe-sys`)**：仅作为开发验收期的可选 Cargo feature（默认关闭，不进入 `jhora-core`、`ffi-mobile` 与 `jhora-py-bridge` 默认依赖树），用于将纯 Rust 核心库与锁定 Swiss Ephemeris `2.10.03` `.se1` 做逐项黄金对拍。
2. **全量自动化验收**：通过 `jhora-py-bridge`（PyO3）与 [`run_python_tests_on_rust.py`](scripts/run_python_tests_on_rust.py) 在完全屏蔽原版 `PyJHora` 与 `pyswisseph` 的隔离环境中，将 `generate_chart` 整条排盘链路直接切至 Rust `jhora-core`，对照本仓库全部 **3,860 项自动化测试**（103 组 JHora 8.0 导出样本）完成逐项验证。
3. **线程安全与离线友好**：
   - `ENGINE_LOCK` 串行保护整盘计算。单次排盘的 BSP 选择和临时 ΔT 按线程隔离，退出时还原外层状态。
   - 默认内嵌 `config/jhora.ini` 与 `JHora8Asellus` 恒星坐标，移动端仅需随包或首次启动释放 `.bsp` 星历文件即可离线排盘。

---

## 二、Workspace 分层结构

```text
jhora-rust/
├── PLAN.md                       # 本方案文档
├── README.md / README.zh-CN.md   # 本地搭建、使用示例、精度与许可边界说明
├── Cargo.toml                    # Rust Workspace 配置（支持 backend-open / backend-swe 特性转发）
├── LICENSE                       # MIT 许可证
├── config/
│   └── jhora.ini                 # 默认推荐配置（供 jhora-core 编译期内嵌）
├── cases/                        # JHora 8.0 复刻案例样本副本（case1–98 及配置对照）
├── docs/                         # 第二轮、第三轮案例录入表 CSV
├── scripts/
│   ├── install_de431_bsp.py      # 【默认】从 NASA NAIF 拉取公有领域 DE431 并按 SHA-256 锁定裁剪 .bsp
│   ├── install_swisseph_src.py   # 【可选】仅 --features backend-swe 黄金对拍时拉取 Swiss 2.10.03 C 源码
│   ├── build_py_bridge.py        # 编译安装 PyO3 桥接模块（默认纯 Rust backend-open，支持 --backend-swe）
│   └── run_python_tests_on_rust.py # 指定 --python-repo 屏蔽 PyJHora/pyswisseph 运行上游 pytest（默认 --core）
├── data/
│   ├── sefstars.txt              # JHora8Asellus 自定义恒星记录
│   └── *.bsp                     # (.gitignore 排除) 按星历年份或出生年份裁剪的 DE431 BSP
├── ephe/                         # (.gitignore 排除) 可选黄金对拍用的 DE431 .se1 文件
├── vendor/                       # (.gitignore 排除) 可选黄金对拍用的 Swiss Ephemeris C 源码
├── crates/
│   ├── ephemeris/                # 核心星历引擎（24 个兼容 API，默认纯 Rust backend-open）
│   ├── swe-sys/                  # 可选 Swiss 2.10.03 C 参考库，默认构建不含此包
│   ├── vedic-primitives/         # 洁净室占星原语层（8 个子模块）
│   ├── jhora-core/               # 【M4 已完成】完整复刻 jhora_replication/（12 个子模块 + 端到端集成测试）
│   ├── ffi-mobile/               # 【M4 已完成 C ABI】三端统一 C ABI / JSON 导出层与头文件 include/jhora_ffi.h
│   └── py-bridge/                # 过渡验证层（PyO3）：向 Python 测试套件暴露底座与 jhora-core
└── python/
    └── jhora_rust_compat/        # 零侵入 Python 兼容适配层（支持 --core 与 --compat-only）
```

---

## 三、分阶段里程碑与验收结果

### M0–M3（已完成：第三方库全量纯 Rust 洁净室替代）
- **`ephemeris`（24 个兼容 API，含 `get_ayanamsa_ex`）**：
  - NASA JPL `testpo.431` 核验（1800–2200 年 26 条向量）：位置最大误差 `4.44×10⁻¹⁶ AU`，解析速度 `3.47×10⁻¹⁸ AU/天`。
  - `golden_vs_swe.rs` 在 12 个历元、6 个宫制标识和 3 种标志组合下，对照全部 12 个宫头和 8 个交角，环形误差均在 `0.0005″` 内。
- **`vedic-primitives`** 覆盖 23 套分盘（29 种变体）、宫位强弱与相位、Ashtakavarga、Shadbala/Bhava Bala 及 4 套基础大运。14 项原生测试通过。44,868 个分盘边界及邻近输入与 PyJHora 4.8.7 一致，新增边界尚无对应 JHora 8 原版导出。

### M4（已完成核心复刻与 C ABI；移动端 SDK 打包待目标端环境执行）
- **`jhora-core` 完整复刻**：
  - 完整迁入 `config`、`datetime`（`chrono-tz` IANA 时区 + 夏令时重叠/跳过校验）、`ephemeris_compat`、`panchanga`、`planet_states`、`varga`（含 Chandra Kala Nadi 非等分 D150 与 Vimsopaka）、`aux_markers`、`bala`（Shadbala + Pinda + Bhava Bala）、`dasa_ext`（12 套大运 + 太阳回归求根与秒级主期）、`postprocess`、`engine`。
  - Rust 原生测试在默认后端通过 39/39 项，仅启用 Swiss 通过 34/34 项，两个特性同时编译通过 41/41 项。本轮使用 Rust 1.88。缺少对应星历时相关测试会失败。
  - Python 原实现通过 3,860/3,860 项。默认 `backend-open` 和可选 `backend-swe` 的 `--core` 全量测试各通过 3,859/3,860 项，包含 103 组原版导出的全部 3,469 项正式验收与精度回归。
    - 唯一的失败项 `test_arudha_node_flags_are_forwarded_from_config` 检查 Python 内部调用，整盘由 Rust 计算时不经过该函数。保留 Python 编排的 `--compat-only` 宫制与对照测试通过 15/15 项。Rust 集成测试独立验证两个开关对 A6 和 A3 的影响。
  - 默认 `backend-open` 读取 NASA DE431 `.bsp`，与 Python 原实现和 JHora 8 导出分别对照。
    - 19,112 项连续指标的显示值及等级与 Python 逐项一致。对照 JHora 8，S 级 19,081 项、A 级 31 项、B 级和 F 级均为 0 项。最大环形误差约为 `0.00629″`，出现在 Sookshma TriSphuta。
    - 主盘星座、星宿、Pada、D9、18,260 个分盘落座、4,648 行非等分 D150、165,418 行大运名序、Ashtakavarga、Pinda、Chara Karaka、九曜状态及 12 宫排序均一致。
    - 默认配置下 165,418 行大运起日逐行一致。1,494 个 Vimsottari 主期起止值与 Python 全部同秒，与 JHora 8 的 918 个同秒、576 个相差 1 秒。
    - [独立双后端测试](crates/ephemeris/tests/jhora8_vs_swe.rs)另取 390 个时刻。日、月、五大行星和真交点的几何黄经最大环形差约 `0.00002362″`，恒星时换算成角度后最大差约 `0.00000021″`。
- **`ffi-mobile` 跨端 C ABI**：
  - 导出 `jhora_ffi_core_version`、`jhora_ffi_swisseph_version`、`jhora_ffi_set_bsp_path`、`jhora_ffi_set_ephe_path`、`jhora_ffi_generate_chart_json`、`jhora_ffi_generate_chart_with_ini_json`、`jhora_ffi_free_string`，配套 [`include/jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h)。
  - `cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge` 确认默认依赖树 **零 `swe-sys`**。
- **待目标端 SDK 环境完成**：Android（NDK `.so` / Kotlin 封装）、iOS（XCFramework / Swift 封装）与鸿蒙（HarmonyOS NDK `.so` / ArkTS NAPI 封装）的交叉编译打包与真机验证。

---

## 四、已知限制与注意事项

1. **星历包体与时间窗口**。默认 `de431_1800_2200.bsp` 约 29.5 MB。按保守预算可覆盖 1821–2043 年出生者的大运计算。若需覆盖 1900–2100 年出生者，使用 `python3 scripts/install_de431_bsp.py --birth-start-year 1900 --birth-end-year 2100` 生成约 22.64 MB 的文件，并通过 `birth.ephemeris_path` 指定该文件。详见[安装说明](README.zh-CN.md#安装与搭建)。
2. **外行星支持**：默认 8 段裁剪不含天王星/海王星/冥王星（如需可在 `install_de431_bsp.py` 追加 NAIF `7/8/9` 段，体积仅增约 1.2 MB）。
3. **原版兼容精度的适用范围**
   - `JHORA_8` 使用锁定的 DE431 时，纯 Rust [分段插值](crates/ephemeris/src/open/spk/jhora8.rs)从原始 SPK 重建量化后的切比雪夫系数。黄赤交角、章动和 1850、2050 年的恒星时切换按[兼容模型](README.zh-CN.md#后端与星历)计算。`MODERN` 仍走原有计算路径。
   - 1800–2399 年以外或裁剪边缘不够构造完整分段时，使用原始 SPK 记录，不向窗外推算。这些情况未验证能否达到相同的显示精度。
   - 使用文本打印的舍入岁差做单独诊断时，两个实现都有相同的 8 行起日相差一天。其他大运与子期只检查日期。
4. **跨端时区处理**：`jhora-core` 已内置 `chrono-tz`（IANA 时区数据库，MIT/Apache-2.0），三端既可直接传入系统换算的 UTC 小时偏移，也可直接传入标准 IANA 时区名（如 `America/New_York`、`Asia/Shanghai`）并自动完成历史夏令时校验。
