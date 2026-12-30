# JHora Replication — Rust Core

**English** · [简体中文](README.zh-CN.md) | [Setup](#setup) · [Usage](#usage) · [Backends and ephemeris](#backends-and-ephemeris) · [Crates and APIs](#crates-and-apis) · [Accuracy](#accuracy) · [Validation](#validation) · [Licensing](#licensing)

This repository is the complete pure-Rust replication of **JHora Replication** (upstream Python library `jhora_replication`). It includes the pure-Rust astronomical ephemeris (`ephemeris`), clean-room Vedic astrology primitives (`vedic-primitives`), full JHora 8.0 chart orchestration (`jhora-core`), and a panic-safe C ABI / JSON export layer (`ffi-mobile`) ready for Android, iOS, and HarmonyOS NEXT integration. Default builds require zero C code, zero AGPLv3 dependencies, and no commercial ephemeris license. See [PLAN.md](PLAN.md) for the migration plan and audit results.

- **For native Rust and mobile integration**, `jhora-core` embeds the default recommended `config/jhora.ini`, the `JHora8Asellus` star anchor, and the full IANA timezone database via `chrono-tz`. Combined with `ephemeris` (default `backend-open` reading a clipped NASA JPL DE431 `.bsp`), charts run completely offline. `ffi-mobile` exports a C ABI with [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h).
- **For parity checking against the Python repository**, `jhora-py-bridge` (PyO3) and [`python/jhora_rust_compat`](python/jhora_rust_compat/__init__.py) route `generate_chart` directly through Rust `jhora-core` with original `swisseph` and `jhora` imports blocked, executing all **3,860** Python tests.

**Current status (M0–M4 core replication and C ABI complete).**
- Both the default pure Rust backend and optional Swiss backend passed **3,469/3,469** formal acceptance and precision checks. Across 103 JHora 8 exports, all displayed main longitudes and dasha start dates matched. Vimsottari maha timestamps differed by at most one second. See [Accuracy](#accuracy).
- Python passed **3,860/3,860** tests. Each Rust backend passed **3,859/3,860** in the full suite. The one failing test checks an internal Python call.
- Native tests passed **39/39** with the default backend, **34/34** with Swiss alone and **41/41** with both features.

## Setup

The four default packages built by `cargo build --locked` require Rust 1.80 or later. The optional `jhora-py-bridge` requires Rust 1.83 (PyO3 0.28.3). Building with `--workspace` also selects the bridge and `swe-sys`, which needs Swiss sources. Run the commands from the **repository root** with Python 3.10+.

```bash
python3 scripts/install_de431_bsp.py
cargo test --locked
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge
```

The first command uses HTTP Range requests to slice the 8 Vedic body segments for 1800–2200 from NASA NAIF's public-domain `de431_part-2.bsp` into `data/de431_1800_2200.bsp` (~29.5 MB) and verifies its SHA-256 hash.

**Choosing birth years.** `--start-year` and `--end-year` specify ephemeris years. Dashas can require solar returns well outside the birth year. A raw 1900–2100 slice runs out of data for the 2025 example below. Under the installer's conservative estimate, the default file covers births in 1821–2043. Other years depend on the actual dasha dates.

For births in 1900–2100 inclusive, use the following command. The installer reserves up to 21 years before and 156 years after the birth range for the Sun, Moon and Earth–Moon barycenter.

```bash
python3 scripts/install_de431_bsp.py --birth-start-year 1900 --birth-end-year 2100
```

Set `birth.ephemeris_path` to the resulting `data/de431_birth_1900_2100.bsp` (about 22.64 MB). Choose one pair of year options per run. Offline installation takes `--source-file /path/to/de431_part-2.bsp` and requires a source covering the padded range.

To check an existing file, repeat its year options with `--verify-only`. The default slice and the birth-year slice above have pinned SHA-256 digests. Other windows get SPK structure, segment and coverage checks plus a calculated digest. Pass `--sha256` to compare against a trusted digest. With `--force` the installer verifies the temporary file before replacing the target.

## Usage

### 1. Native Rust via `jhora-core`

This example uses `jhora_core::generate_chart_with_ini_str` with the embedded default `config/jhora.ini` (no external INI file needed) to reproduce the 1-second Moon sign, Nakshatra, Pada, and D9 crossing in Beijing on `2025-03-22`:

```rust
use std::path::Path;
use jhora_core::{generate_chart_with_ini_str, BirthData, FlexBool, TimezoneSpec};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ephemeris::set_bsp_path(Path::new("data/de431_1800_2200.bsp"))?;

    for time in ["02:03:03", "02:03:04"] {
        let birth = BirthData {
            date: "2025-03-22".into(),
            time: time.into(),
            timezone: TimezoneSpec::Iana("Asia/Shanghai".into()), // or OffsetHours(8.0)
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

Output:

```text
02:03:03 Sc Jye 4 Pi
02:03:04 Sg Mool 1 Ar
```

- **Thread safety**: `jhora-core` serializes chart runs via `ENGINE_LOCK` so concurrent calls with different profiles, ayanamsa overrides, or compatibility modes never leak global ephemeris state.
- **Custom INI files**: call `jhora_core::generate_chart(&birth, Some(Path::new("path/to/jhora.ini")))` or pass custom INI text to `generate_chart_with_ini_str`.

### 2. Cross-platform C ABI (`ffi-mobile`)

See [`crates/ffi-mobile/include/jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h) for the full C interface:

```c
#include "jhora_ffi.h"

jhora_ffi_set_bsp_path("/sandbox/de431_1800_2200.bsp");
char *resp = jhora_ffi_generate_chart_with_ini_json(
    "{\"date\":\"2025-03-22\",\"time\":\"02:03:03\",\"timezone\":\"Asia/Shanghai\","
    "\"lat\":39.9,\"lon\":116.38333333333334,\"jhora_profile\":\"traditional\","
    "\"include_extended_metrics\":true}",
    NULL /* NULL uses the embedded default config/jhora.ini */
);
/* Success: {"ok":true,"chart":{...}}; Error: {"ok":false,"error_type":"...","error":"..."} */
jhora_ffi_free_string(resp);
```

## Backends and ephemeris

All core workspace crates forward two Cargo features, defaulting strictly to `backend-open`:

| Feature | Ephemeris data | C / `unsafe` | License boundary | Purpose |
| --- | --- | --- | --- | --- |
| `backend-open` (default) | NASA JPL DE431 `.bsp` | Pure Rust, zero C, zero `unsafe` in SPK reader | MIT + BSD-3-Clause (ERFA/IAU) + Public Domain data | Default runtime and mobile release builds |
| `backend-swe` (optional) | Astrodienst DE431 `.se1` | Compiles vendored Swiss Ephemeris 2.10.03 C via `swe-sys` | AGPLv3 / Commercial dual license | Local development golden comparison only |

Chart generation with `backend-open` uses the following search order.

1. The file or directory in `birth.ephemeris_path`, scoped to the current chart even on error.
2. The application file set with `ephemeris::set_bsp_path` or `jhora_ffi_set_bsp_path`.
3. The first nonempty environment variable among `JHORA_BSP_PATH` and `JHORA_EPHE_PATH`.
4. Directories passed to `ephemeris::set_ephe_path`, then the default file under `data` or `ephe`.

Directory selection prefers `de431_1800_2200.bsp`, then files containing `de431`, then any other BSP. In `vedic.ephemeris`, `path` and `required_files` give the actual absolute path and filename. `data_release` comes from SPK segment identifiers and may be `UNKNOWN` or `MIXED`. Strict mode requires DE431. `moon_backend` and `node_backend` retain the compatibility API flag names.

Each dasha calculation checks its solar return interval. Insufficient coverage or a failed requested dasha returns a Rust error or `ok=false` via C with the module and cause.

The low-level house API supports `P/W/E/A/V/O`. Unsupported systems, polar Placidus and unavailable ayanamsas such as `SURYASIDDHANTA` raise errors. Rust callers must handle the `Result` from `ephemeris::set_sid_mode` and `vedic_primitives::drik::set_ayanamsa_mode`.

For `JHORA_8`, the [DE431 interpolator](crates/ephemeris/src/open/spk/jhora8.rs) reconstructs and quantizes Chebyshev coefficients in the orbital plane using segment parameters from the pinned ephemeris. Lunar velocity comes from the same polynomial. The default backend reads only the `.bsp` and requires no Swiss runtime or `.se1` data.

The [compatibility model](crates/ephemeris/src/open/precession.rs) uses the obliquity in [Vondrák et al. (2011), Eq. 10 and Table 3](https://www.aanda.org/articles/aa/pdf/2011/10/aa17274-11.pdf#page=5) and IAU 2000B nutation. It follows the [Swiss Ephemeris sidereal time model](https://www.astro.com/swisseph/swisseph.pdf#page=71) at the 1850 and 2050 transitions. Long-term calculations use [Earth's mean longitude from Simon et al. (1994)](https://articles.adsabs.harvard.edu/pdf/1994A%26A...282..663S#page=13) with offsets measured from the pinned `sidtime0` at zero ΔT and zero nutation.

## Crates and APIs

| Crate | Status | Responsibility |
| --- | --- | --- |
| [`ephemeris`](crates/ephemeris/src/lib.rs) | Complete | Thread-safe engine exposing 24 Swiss Ephemeris-compatible functions (including `get_ayanamsa_ex`) plus Rust helpers |
| [`vedic-primitives`](crates/vedic-primitives/src/lib.rs) | Complete | Clean-room Vedic astrology primitives replacing `PyJHora` across 8 modules |
| [`jhora-core`](crates/jhora-core/src/lib.rs) | Complete | Full Rust port of all 11 `jhora_replication/` modules with exact JSON schema parity |
| [`ffi-mobile`](crates/ffi-mobile/src/lib.rs) | C ABI complete | Panic-safe C ABI / JSON export layer (`rlib`, `staticlib`, `cdylib`) and [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h) |
| [`jhora-py-bridge`](crates/py-bridge/src/lib.rs) | Parity bridge | PyO3 extension exposing `ephemeris`, `vedic-primitives`, and `jhora-core` to Python |
| [`swe-sys`](crates/swe-sys/src/lib.rs) | Optional dev | Swiss Ephemeris 2.10.03 C bindings, excluded from the default build |

## Accuracy

### 1. Python and Rust comparison

In both full `--core` runs, the only failing test was `test_arudha_node_flags_are_forwarded_from_config`. It intercepts an internal Python function that Rust chart generation bypasses. The [native integration tests](crates/jhora-core/tests/integration_cases.rs) toggle each option independently and check A6 and A3. With Python orchestration retained, `--compat-only` passed all 15 house system and parity tests (`jhora_replication/tests/test_rust_parity.py` in the upstream Python repo).

The same-sign PiK, non-Parasara Drik and exact varga boundary cases use Python as the reference. Across 29 varga variants, 44,868 boundary and adjacent inputs matched PyJHora 4.8.7. Independent JHora 8 exports for these cases are still pending.

A [separate comparison](crates/ephemeris/tests/jhora8_vs_swe.rs) covered 390 instants outside the chart samples, including both sidereal time transitions and one second on either side. With ΔT fixed at 62 seconds, the maximum circular difference in geometric longitude across the Sun, Moon, five planets and true node was about `0.00002362″`. The maximum sidereal time difference expressed as an angle was about `0.00000021″`.

### 2. Default pure Rust backend against 103 JHora 8 exports

| Metric | Pure-Rust `jhora-core` (`backend-open`) | Notes |
| --- | --- | --- |
| All 19,112 continuous fields | **19,081 S / 31 A / 0 B / 0 F** | 99.84% matched the display. The other 31 met the precision target. The largest circular difference was about `0.00629″` for Sookshma TriSphuta. |
| Main longitudes | **1,030/1,030** displayed values matched | At `0.01″` resolution. Maximum lunar difference about `0.00497″`. |
| Lagna | Maximum difference about `0.00491″` | Includes charts before 1850 |
| Rahu / Ketu | Maximum difference below `0.005″` | Includes true and mean nodes |
| Vargas, D150, Panchanga categories, Pindas, states, rankings | **100% exact match** | 0 discrete discrepancies |
| 12 dasha systems | **165,418/165,418** rows matched | Names, sequence and start dates |
| 1,494 Vimsottari maha start and end times in 83 charts | 918 matched JHora to the second and 576 differed by one second | All 1,494 matched Python to the second. Shared boundaries count twice. |

Rust and Python produced the same display and grade on every continuous field. The table uses the configured ayanamsa. In the separate diagnostic run with the printed, rounded ayanamsa, both implementations differed from JHora by one day on the same eight rows.

### Current limits

- **Mobile SDK packaging pending target toolchains**: `ffi-mobile` ships a ready-to-link C ABI (`staticlib` / `cdylib`) and [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h), while Android NDK / HarmonyOS NDK / `uniffi-bindgen` packaging and on-device verification remain to be run on a host with those SDKs installed.
- **Precision scope**. The results above apply to `JHORA_8` and the pinned DE431. The segment parameters cover 1800–2399. Outside that range or at a clipped file boundary with an incomplete segment, the engine evaluates the raw SPK record without extrapolating. The same display precision is unverified in those cases and in `MODERN`. Only dates were checked for other dashas and subperiods.
- **Default time window and bodies**: `de431_1800_2200.bsp` spans 1800–2200 for the 8 Vedic body segments (omitting Uranus, Neptune, and Pluto).

## Validation

Run from the repository root. Missing data for the selected backend fails the tests. Both unfiltered `--core` runs below currently exit with nonzero status.

```bash
# 1. Pure-Rust unit, integration, and C ABI tests (default backend-open, zero C code)
cargo test --locked

# 2. Verify default core, mobile FFI, and bridge dependency trees exclude swe-sys
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge

# 3. Build default pure-Rust PyO3 bridge and run upstream Python tests through Rust jhora-core
python3 scripts/build_py_bridge.py
export JHORA_PYTHON_REPO=/path/to/Jagannatha\ Hora
python3 scripts/run_python_tests_on_rust.py --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_formal_acceptance.py"
python3 scripts/run_python_tests_on_rust.py --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests"
python3 scripts/run_python_tests_on_rust.py --compat-only -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_house_system.py" "$JHORA_PYTHON_REPO/jhora_replication/tests/test_rust_parity.py"

# 4. Generate field-level reports through the default Rust backend
PYTHONPATH="python:$JHORA_PYTHON_REPO" python3 - <<'PY'
from pathlib import Path
import jhora_rust_compat

jhora_rust_compat.install_rust_core(block_original=True)
from scripts.compare_jhora import compare

compare(Path("tmp/rust-precision"))
PY
```

### Optional Swiss comparison via `backend-swe`

Install `ephe/sepl_18.se1` and `ephe/semo_18.se1` before running the comparison.

```bash
python3 scripts/install_swisseph_src.py
cargo test --locked --no-default-features --features backend-swe
cargo test --locked --features backend-swe
python3 scripts/build_py_bridge.py --backend-swe
python3 scripts/run_python_tests_on_rust.py --python-repo "$JHORA_PYTHON_REPO" --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests"
# Switch back to default pure-Rust backend-open afterward
python3 scripts/build_py_bridge.py
```

## Project layout

| Purpose | Files |
| --- | --- |
| Workspace and plan | [Workspace manifest](Cargo.toml) · [Migration plan](PLAN.md) · [macOS link config](.cargo/config.toml) |
| Config, stars, and cases | [Default INI](config/jhora.ini) · [Custom star catalog](data/sefstars.txt) · [Reference cases](cases/) · [Round 2 table](docs/JHora第二轮录入表.csv) · [Round 3 table](docs/JHora第三轮录入表.csv) |
| Pure-Rust ephemeris | [Crate entry](crates/ephemeris/src/lib.rs) · [SPK reader](crates/ephemeris/src/open/spk.rs) · [Precession](crates/ephemeris/src/open/precession.rs) · [Nutation](crates/ephemeris/src/open/nutation.rs) · [ΔT](crates/ephemeris/src/open/deltat.rs) · [Stars](crates/ephemeris/src/open/stars.rs) · [Engine](crates/ephemeris/src/open/engine.rs) · [Golden test](crates/ephemeris/tests/golden_vs_swe.rs) |
| Vedic primitives | [Crate entry](crates/vedic-primitives/src/lib.rs) · [Drik](crates/vedic-primitives/src/drik.rs) · [Vargas](crates/vedic-primitives/src/charts.rs) · [Houses](crates/vedic-primitives/src/house.rs) · [Ashtakavarga](crates/vedic-primitives/src/ashtakavarga.rs) · [Strengths](crates/vedic-primitives/src/strength.rs) · [Dashas](crates/vedic-primitives/src/dasha.rs) |
| JHora 8 core engine | [Crate entry](crates/jhora-core/src/lib.rs) · [Engine](crates/jhora-core/src/engine.rs) · [Config](crates/jhora-core/src/config.rs) · [Datetime/TZ](crates/jhora-core/src/datetime.rs) · [Ephemeris compat](crates/jhora-core/src/ephemeris_compat.rs) · [Vargas & D150](crates/jhora-core/src/varga.rs) · [Bala](crates/jhora-core/src/bala.rs) · [12 Dashas](crates/jhora-core/src/dasa_ext.rs) · [Planet states](crates/jhora-core/src/planet_states.rs) · [Aux markers](crates/jhora-core/src/aux_markers.rs) · [Panchanga](crates/jhora-core/src/panchanga.rs) · [Postprocess](crates/jhora-core/src/postprocess.rs) · [Integration tests](crates/jhora-core/tests/integration_cases.rs) |
| FFI and bridge | [Mobile C ABI](crates/ffi-mobile/src/lib.rs) · [C header](crates/ffi-mobile/include/jhora_ffi.h) · [PyO3 bridge](crates/py-bridge/src/lib.rs) · [Python shim](python/jhora_rust_compat/__init__.py) · [Optional C FFI](crates/swe-sys/src/lib.rs) |
| Data and build scripts | [DE431 BSP slicer](scripts/install_de431_bsp.py) · [SwissEph source installer](scripts/install_swisseph_src.py) · [Bridge builder](scripts/build_py_bridge.py) · [Isolated pytest runner](scripts/run_python_tests_on_rust.py) |

## Licensing

- **Default release builds (`backend-open`)**: All original Rust code in this repository is released under the [MIT License](LICENSE). `chrono-tz`, `chrono`, `serde`, and `thiserror` are MIT or MIT/Apache-2.0. Precession, nutation, and equation-of-equinoxes coefficients come from ERFA / IAU SOFA (BSD-3-Clause). Ephemeris data comes from NASA / JPL DE431 (U.S. Government Public Domain). Default builds contain zero AGPLv3 dependencies and require no commercial ephemeris license.
- **Optional development reference (`backend-swe` / `swe-sys`)**: Swiss Ephemeris 2.10.03 C sources fetched into `vendor/swisseph/` are dual-licensed under AGPLv3 or a commercial license from Astrodienst, excluded via `.gitignore`, and compiled when selecting `backend-swe`, `-p swe-sys` or `--workspace`.

This independent project is unaffiliated with Jagannatha Hora or Astrodienst.
