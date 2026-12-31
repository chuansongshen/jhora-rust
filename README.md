# jhora-rust

**English** · [简体中文](README.zh-CN.md) | [Quick Start](#quick-start) · [Usage](#usage) · [Backends and Ephemeris](#backends-and-ephemeris) · [Crates and Capabilities](#crates-and-capabilities) · [Replication Precision and Limits](#replication-precision-and-limits) · [Validation](#validation) · [Repository Layout](#repository-layout) · [Licensing](#licensing)

**jhora-rust** ([github.com/chuansongshen/jhora-rust](https://github.com/chuansongshen/jhora-rust)) is the pure-Rust implementation of the Python project [**jhora_replication**](https://github.com/chuansongshen/jhora_replication), replicating **Jagannatha Hora 8.0** (JHora 8) for offline Vedic astrology (Jyotisha) calculations across desktop, server, and mobile platforms (Android, iOS, HarmonyOS NEXT). Default builds require **zero C code**, **zero AGPLv3 dependencies**, and **no commercial ephemeris license**.

- **Origin and architecture**: Upstream [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) established JHora 8.0 calculation parity in Python against 103 reference chart exports; `jhora-rust` ports the entire stack—astronomical ephemeris (`ephemeris`), clean-room Vedic primitives (`vedic-primitives`), JHora 8 orchestration (`jhora-core`), and a panic-safe C ABI (`ffi-mobile`)—into standalone Rust crates while removing runtime dependencies on Python, `PyJHora`, and Swiss Ephemeris C sources.
- **Offline-ready by default**: `jhora-core` embeds the default recommended [`config/jhora.ini`](config/jhora.ini), the `JHora8Asellus` star anchor, and the full IANA timezone database via `chrono-tz`. Combined with `ephemeris` (default `backend-open`, reading a sliced NASA JPL DE431 `.bsp` file), charts run completely offline. [`ffi-mobile`](crates/ffi-mobile/src/lib.rs) exports a C ABI / JSON layer with [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h).
- **Reference datasets and parity tooling**: This repository ships all **103** JHora 8.0.0.0 reference exports under [`cases/`](cases/) (with input tables under [`docs/`](docs/)), an optional PyO3 bridge (`jhora-py-bridge`) for running [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) tests directly on Rust, and an optional `backend-swe` feature (`swe-sys`) for local Swiss Ephemeris golden comparisons.

## Quick Start

Default `cargo build --locked` / `cargo test --locked` builds the four core crates (`ephemeris`, `vedic-primitives`, `jhora-core`, `ffi-mobile`) and requires **Rust 1.80+**. The optional `jhora-py-bridge` requires **Rust 1.83+** (`pyo3` 0.28.3). Running with `--workspace` also selects `jhora-py-bridge` and `swe-sys` (which expects Swiss Ephemeris C sources). Helper scripts require **Python 3.10+**.

```bash
git clone https://github.com/chuansongshen/jhora-rust.git
cd jhora-rust

# 1. Slice and verify the public-domain NASA JPL DE431 ephemeris (1800–2200, ~29.5 MB)
python3 scripts/install_de431_bsp.py

# 2. Run pure-Rust unit, integration, and C ABI tests (59/59 pass)
cargo test --locked

# 3. Verify default core, mobile FFI, and bridge dependency trees exclude swe-sys
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge
```

### Ephemeris Slicing Options

`scripts/install_de431_bsp.py` uses HTTP Range requests against NASA NAIF's public-domain `de431_part-2.bsp` to assemble `data/de431_1800_2200.bsp` (~29.5 MB, 8 Vedic body segments) and verifies its pinned SHA-256 hash without downloading the full 1.87 GB kernel.

**Choosing birth years.** `--start-year` and `--end-year` specify raw ephemeris years, whereas dashas can require solar returns well outside the birth year (a raw 1900–2100 slice runs out of data for the 2025 example below). Under the installer's conservative estimate, the default `1800–2200` file covers births in **1821–2043**; other years depend on actual dasha dates.

To cover births in **1900–2100 inclusive**, run:

```bash
python3 scripts/install_de431_bsp.py --birth-start-year 1900 --birth-end-year 2100
```

This reserves up to 21 years before and 156 years after the birth range for the Sun, Moon, and Earth–Moon barycenter, producing `data/de431_birth_1900_2100.bsp` (~22.64 MB, also SHA-256 pinned). Point `birth.ephemeris_path` or `ephemeris::set_bsp_path` to that file when using it. Do not mix `--start-year`/`--end-year` and `--birth-start-year`/`--birth-end-year` in one invocation.

- **Offline slicing**: pass `--source-file /path/to/de431_part-2.bsp` (must cover the padded range).
- **Verification**: repeat the same year flags with `--verify-only` (custom windows verify SPK structure, segments, and coverage, and accept `--sha256` for a trusted digest). Passing `--force` validates a temporary file before replacing the target.

## Usage

### 1. Native Rust via `jhora-core`

Add `jhora-core` and `ephemeris` to your `Cargo.toml` (via path or Git dependency):

```toml
[dependencies]
jhora-core = { git = "https://github.com/chuansongshen/jhora-rust.git" }
ephemeris = { git = "https://github.com/chuansongshen/jhora-rust.git" }
```

The example below uses `jhora_core::generate_chart_with_ini_str` with the embedded default [`config/jhora.ini`](config/jhora.ini) (no external INI file required) to reproduce the 1-second Moon sign, Nakshatra, Pada, and D9 crossing in Beijing on `2025-03-22`:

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
- **Extended natal analysis and transits**. Under `chart["vedic"]`, read `bhava_houses`, `planet_motions`, `graha_drishti`, `combustion`, `planetary_war`, `planetary_war_jhora`, `dignity`, `vargottama`, and `karakamsha`. Enabling `include_extended_metrics` adds `vimsottari_pd`, `extended_dasa.chara`, and `extended_dasa.chara_kn_rao`. Call `jhora_core::compute_transit_report_with_ini_str(&query, None)` for transits.

### 2. Cross-Platform C ABI (`ffi-mobile`)

Build the release static and dynamic libraries (`target/release/libffi_mobile.a`, plus `libffi_mobile.dylib` / `libffi_mobile.so` / `ffi_mobile.dll`):

```bash
cargo build --release --locked -p ffi-mobile
```

Pair the compiled library with [`crates/ffi-mobile/include/jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h). On mobile platforms, bundle the `.bsp` file into the app sandbox at startup, pass its path via `jhora_ffi_set_bsp_path`, and compute charts completely offline via JSON:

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

Exported C symbols: `jhora_ffi_core_version`, `jhora_ffi_swisseph_version`, `jhora_ffi_set_bsp_path`, `jhora_ffi_set_ephe_path`, `jhora_ffi_generate_chart_json`, `jhora_ffi_generate_chart_with_ini_json`, `jhora_ffi_compute_transit_json`, `jhora_ffi_compute_transit_with_ini_json`, and `jhora_ffi_free_string`.

## Backends and Ephemeris

All core workspace crates forward two Cargo features, defaulting strictly to `backend-open`:

| Feature | Ephemeris data | C / `unsafe` | License boundary | Purpose |
| --- | --- | --- | --- | --- |
| `backend-open` (default) | NASA JPL DE431 `.bsp` | Pure Rust, zero C, zero `unsafe` in SPK reader | MIT + BSD-3-Clause (ERFA/IAU) + Public Domain data | Default runtime and mobile release builds |
| `backend-swe` (optional) | Astrodienst DE431 `.se1` | Compiles vendored Swiss Ephemeris 2.10.03 C via `swe-sys` | AGPLv3 / Commercial dual license | Local development golden comparison only |

Chart generation with `backend-open` locates the `.bsp` file in this order:

1. The file or directory in `birth.ephemeris_path`, scoped to the current chart even on error.
2. The application file set via `ephemeris::set_bsp_path` or `jhora_ffi_set_bsp_path`.
3. The first nonempty environment variable among `JHORA_BSP_PATH` and `JHORA_EPHE_PATH`.
4. Directories passed to `ephemeris::set_ephe_path`, then the default file under `data/` or `ephe/`.

When given a directory, selection prefers `de431_1800_2200.bsp`, then filenames containing `de431`, then any other `.bsp`. In `vedic.ephemeris`, `path` and `required_files` report the resolved absolute path and filename; `data_release` is read from SPK segment identifiers (`UNKNOWN` or `MIXED` if unrecognized or mixed). Strict mode accepts DE431 only. `moon_backend` and `node_backend` preserve the compatibility API flag names.

Each dasha calculation verifies its required solar return interval. Insufficient ephemeris coverage or a failed extended dasha returns a Rust `Err` (or `ok=false` via C) identifying the module and cause.

The low-level house API supports `P/W/E/A/V/O`. Unsupported house systems, polar Placidus singularities, and unavailable ayanamsas such as `SURYASIDDHANTA` return errors. Rust callers must handle the `Result` from `ephemeris::set_sid_mode` and `vedic_primitives::drik::set_ayanamsa_mode`.

<details>
<summary>Astronomical models implemented in backend-open</summary>

- **SPK reader** ([`spk.rs`](crates/ephemeris/src/open/spk.rs)): Zero-`unsafe` NAIF DAF/SPK Type 2 Chebyshev polynomial evaluator computing analytical positions and velocities, recovering Earth from EMB and Moon segments via the DE431 Earth–Moon mass ratio (`EMRAT = 81.30056907419062`).
- **JHora 8 interpolator** ([`jhora8.rs`](crates/ephemeris/src/open/spk/jhora8.rs)): Reconstructs and quantizes Chebyshev coefficients in the orbital plane from raw DE431 records using segment parameters from the pinned ephemeris; lunar velocity comes from the same polynomial. Requires only `.bsp` at runtime.
- **Precession, nutation, and sidereal time** ([`precession.rs`](crates/ephemeris/src/open/precession.rs), [`nutation.rs`](crates/ephemeris/src/open/nutation.rs)): Compatibility mode uses obliquity from [Vondrák et al. (2011), Eq. 10 and Table 3](https://www.aanda.org/articles/aa/pdf/2011/10/aa17274-11.pdf#page=5) and IAU 2000B nutation, following the [Swiss Ephemeris sidereal time model](https://www.astro.com/swisseph/swisseph.pdf#page=71) across the 1850 and 2050 transitions, with long-term Earth mean longitude from [Simon et al. (1994)](https://articles.adsabs.harvard.edu/pdf/1994A%26A...282..663S#page=13) referenced to pinned `sidtime0` at zero ΔT and zero nutation.
- **Relativistic corrections and true node** ([`engine.rs`](crates/ephemeris/src/open/engine.rs)): Light-time iteration, solar gravitational deflection, annual aberration, WGS-84 topocentric parallax, and instantaneous osculating lunar node at geocentric light-time.
- **ΔT and star catalogs** ([`deltat.rs`](crates/ephemeris/src/open/deltat.rs), [`stars.rs`](crates/ephemeris/src/open/stars.rs)): USNO/IERS 1800–2026 ΔT table (DE431 tidal acceleration `-25.80″/cy²`) with long-term extrapolation; parses `sefstars.txt` and embeds Hipparcos-2 reference stars (including `Spica`, `Asellus Australis`, `JHora8Asellus`, `Revati`, and `Shaula`).

</details>

## Crates and Capabilities

| Crate | Role | Summary |
| --- | --- | --- |
| [`ephemeris`](crates/ephemeris/src/lib.rs) | Core ephemeris | Thread-safe engine exposing 24 Swiss Ephemeris-compatible functions (including `get_ayanamsa_ex`) plus Rust helpers (`set_bsp_path`, `active_bsp_path`, `validate_required_de431_files`) |
| [`vedic-primitives`](crates/vedic-primitives/src/lib.rs) | Astrological primitives | Clean-room Vedic astrology primitives replacing `PyJHora` across 8 modules |
| [`jhora-core`](crates/jhora-core/src/lib.rs) | Chart engine | Full Rust port of all 11 `jhora_replication` modules and postprocessing pipeline (preserving JSON schema parity), plus extended natal analysis, Vimshottari PD, Chara Dasha, and planetary transit modules |
| [`ffi-mobile`](crates/ffi-mobile/src/lib.rs) | Cross-platform C ABI | Panic-safe (`catch_unwind`) C ABI / JSON export layer (`rlib`, `staticlib`, `cdylib`) and [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h) |
| [`jhora-py-bridge`](crates/py-bridge/src/lib.rs) | Optional Python bridge | PyO3 extension exposing `ephemeris`, `vedic-primitives`, and `jhora-core` to Python |
| [`swe-sys`](crates/swe-sys/src/lib.rs) | Optional dev reference | Raw FFI bindings to Swiss Ephemeris 2.10.03 C sources, excluded from default builds |

<details>
<summary>jhora-core module coverage</summary>

- **`config`**: Parses `jhora.ini` (last-value-wins duplicate keys, rejects mixed `YearDefinition`, validates required keys and house enums) and embeds `DEFAULT_JHORA_INI`.
- **`datetime`**: ISO-8601 date/time parsing with `chrono-tz` IANA timezone and DST fold/gap/offset validation.
- **`ephemeris_compat`**: JHora 8.0 compatibility (Swiss Ephemeris 2.02 1800–2019 ΔT table with 4th-order Bessel interpolation), `JHora8Asellus` ayanamsa anchor, lunar/true-node J2000 ecliptic obliquity conversion, and RAII state guards.
- **`panchanga`**: Birth Tithi, Nakshatra, Yoga, and Karana names, indices, and remaining fractions.
- **`planet_states`**: 8-planet and mixed 7/8-planet Chara Karaka (including same-degree substitution and MK 6-strength tiebreakers), plus Baladi/Jagradadi/Deeptadi/Lajjitadi states (including Kopita 6° boundary).
- **`varga`**: 23 divisional charts (D2–D150) with INI variant mapping, Chandra Kala Nadi non-uniform D150 (150 exact rational thresholds with A/B group rules), 4 Vimsopaka sets, and beneficial division counts.
- **`aux_markers`**: Degree-based and sign-based Bhava Arudhas (AL, A2–A11, UL with midpoint exceptions and co-lord tiebreakers) plus SL, BB, and PP.
- **`bala`**: 7-planet Shadbala with 6-fold breakup corrections, Ishta/Kashta Phala, Ashtakavarga Pindas (Trikona/Ekadhipatya reductions), and 12-house Bhava Bala.
- **`dasa_ext`**: Vimsottari (second-level maha timestamps, sidereal solar-year calibration, and third-level periods), Ashtottari, and extended dasha systems (Lagna Kendradi, Drig, Shoola, Niryana Shoola, Yogini, Vimsottari Tribhagi, Moola, Kalachakra, Narayana, Sudasa, plus two variants of D1 Chara Dasha) with true solar-return root finding.
  - The 729 `vimsottari_pd` periods share local time boundaries with their parent periods. Dates come from the rounded timestamps.
  - `chara` covers two Parasara cycles with 24 main periods and 288 subperiods. The two durations for each sign sum to 12 years, including zero-year periods. `CharaDasaExaltationException` controls exaltation and debilitation adjustments. `chara_kn_rao` covers one cycle with 12 main periods and 144 subperiods, without this adjustment.
- **`analysis`** provides equal-house placements, motion and speed, whole-sign aspects, continuous aspect strength for all nine bodies, nine D1 and six divisional dignity tiers, Vargottama, and Karakamsha.
  - In `combustion`, `is_combust` uses planet-specific direct and retrograde orbs. `is_combust_jhora` models the five-planet JHora table with a solar separation below 6°. Enabling `CombustionSpecialRuleVenusMercury` exempts retrograde Mercury and direct Venus.
  - `planetary_war` lists pairs among the five planets. Within 1°, the default favors the planet ahead in longitude along the shorter arc, using Shadbala for near ties. `planetary_war_jhora` aggregates `wins` and `loses` independently for each of the nine bodies. Both can be true.
- **`transit`**: Transit snapshot (`snapshot`), adaptive-step + bisection sign ingresses (`ingresses`, including retrograde loops), Sade Sati (sign-based and `±45°` degree-based), and Jupiter–Saturn Double Transit windows (`double_transit`).
- **`postprocess` / `engine`**: Thread-safe `generate_chart` pipeline matching the Python JSON schema and `__applied_flags` contract.

</details>

## Replication Precision and Limits

Replication precision has been verified across four layers: raw ephemeris & astronomical models (`ephemeris`), Vedic primitives (`vedic-primitives`), full JHora 8.0 chart outputs (`jhora-core` against 103 JHora 8.0.0.0 exports), and cross-language regression against [`jhora_replication`](https://github.com/chuansongshen/jhora_replication).

### 1. Ephemeris & Astronomical Model Precision (`ephemeris`)

- **NASA JPL `testpo.431` (26 vectors, 1800–2200)**: Pure-Rust SPK Type 2 evaluation matches official JPL coordinates to **`4.44×10⁻¹⁶ AU`** in position and **`3.47×10⁻¹⁸ AU/day`** in analytical velocity.
- **Golden API comparison vs. Swiss Ephemeris 2.10.03 (`DE431 .se1`)**: Across 12 historical and modern epochs (`1898–2026`), 6 house systems (`P/W/E/A/V/O`), and 3 flag sets ([`golden_vs_swe.rs`](crates/ephemeris/tests/golden_vs_swe.rs)), all 12 cusps and 8 angles agree within `0.0005″`. Measured maximum differences across the 12 epochs:

| Category | Measured Max Difference (`backend-open` vs. `swe 2.10.03`) | Notes |
| --- | --- | --- |
| Astronomical models only | Precession `0.00000″`, Nutation `0.00005″` (`Δψ=0.00005″`, `Δε=0.00002″`, `ε₀=0.00003″`), Light-time + Aberration + Deflection `0.00000″` | Model layers aligned to sub-millimilliarcsecond level |
| Sun, Moon & 5 planets (apparent) | Moon `0.00035″`, Saturn `0.00042″`, Jupiter `0.00045″`, Venus `0.00050″`, Sun `0.00068″`, Mars `0.00089″`, Mercury `0.00097″` | Reflects `.se1` lossy Chebyshev compression (~`0.001″`) vs. lossless 64-bit `.bsp` |
| Lunar nodes | Mean Node `0.00005″`, True Node `0.01201″` | `.se1` introduces block-boundary quantization jumps (`~0.01″–0.16″`) on true osculating node |
| Stars & ayanamsas | `JHora8Asellus` `0.00000″`, `TrueCitra` `0.00000″`, `Lahiri` `0.00019″`, `SIDM_USER (+10y)` `0.00006″` | Matches JHora 8 star anchor exactly |
| Houses, sidereal time, rise & solar return | `ASC (NUT)` `0.00010″`, `ASC (NONUT)` `0.00002″`, `MC (NUT)` `0.00003″`, `Sidtime` `0.000003s`, `HinduRise` `0.00084s`, `Solcross` `0.02402s` | `cotrans` difference `0.000000″`; topocentric solar altitude `0.00073″` |

- **390-instant `JHORA_8` interpolation benchmark** ([`jhora8_vs_swe.rs`](crates/ephemeris/tests/jhora8_vs_swe.rs)): Evaluated across 384 epochs plus 6 boundary instants (`±1s` around the 1850 and 2050 sidereal-time model transitions) with fixed `ΔT = 62s`:

| Body / Quantity | Max Difference (`JHORA_8` `.bsp` vs. `swe 2.10.03`) |
| --- | --- |
| Sun / Mercury / Venus / Mars / Jupiter / Saturn | `7.67×10⁻⁹″` to `3.37×10⁻⁸″` |
| Moon | `0.00002362″` (`2.36×10⁻⁵″`) |
| True Node | `0.00001436″` (`1.44×10⁻⁵″`) |
| Sidereal time (as angle) | `0.00000021″` |

### 2. Vedic Primitives & Varga Boundary Parity (`vedic-primitives`)

- Across **23** divisional charts (**29** INI variants), **44,868** exact varga boundary and adjacent degree inputs match `PyJHora 4.8.7` **100%**.
- All **14/14** native unit tests in `vedic-primitives` pass on both `backend-open` and `backend-swe`.

### 3. Full-Chart Parity Against 103 JHora 8.0.0.0 Exports & `jhora_replication`

The [`cases/`](cases/) directory preserves all **103** JHora 8.0.0.0 reference exports used for full-chart verification: 20 baseline charts (`case1`–`20`), 27 round-1 exports under [`cases/待验收/`](cases/待验收/) (including true vs. mean node controls), 26 round-2 targeted/blind exports + 4 `case25` preference-reload controls under [`cases/第二轮/`](cases/第二轮/), and 30 round-3 A/B blind exports under [`cases/第三轮/`](cases/第三轮/).

| Verification Metric | Pure-Rust `jhora-core` (`backend-open`) | Comparison Baseline & Notes |
| --- | --- | --- |
| All 19,112 continuous chart fields | **19,081 S / 31 A / 0 B / 0 F** | **99.84%** matched JHora 8 display text; the other 31 met the high-precision A-grade target (max circular difference ~`0.00629″` for Sookshma TriSphuta). Rust and Python [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) produced identical display values and grades on every field. |
| Main chart longitudes (1,030 values) | **1,030/1,030 displayed values matched** | At `0.01″` JHora 8 resolution: Moon max diff ~`0.00497″`, Lagna max diff ~`0.00491″` (including pre-1850 charts), Rahu/Ketu `< 0.005″` (both true and mean nodes) |
| Discrete structures & tables | **100% exact match (0 discrepancies)** | 18,260 varga signs (D2–D150), 4,648 Chandra Kala Nadi non-uniform D150 rows, Panchanga categories, Ashtakavarga & Pindas, Chara Karakas (including same-degree substitution & tiebreakers), planetary states, and 12-house Bhava Bala rankings |
| 12 dasha systems (165,418 rows) | **165,418/165,418 rows matched** | Names, sequences, and start dates match JHora 8 under the configured ayanamsa (in a separate diagnostic using printed rounded ayanamsa, both Rust and Python differed by 1 day on the same 8 rows) |
| Vimsottari maha second-level bounds (83 charts, 1,494 bounds) | **1,494/1,494 exact to the second vs. Python**; **918 exact + 576 within 1s vs. JHora 8** | Adjacent maha boundaries counted twice; non-Vimsottari dashas and subperiods verified to date precision |

### 4. Automated Test Suite Summary

- **Standalone Rust suite (`jhora-rust`)**: `backend-open` **59/59** passed; `--no-default-features --features backend-swe` **54/54** passed; `--features backend-swe` (both backends) **61/61** passed.
  - All 15 [extended algorithm tests](crates/jhora-core/tests/extended_algorithms.rs) passed. Retrograde marks match 873 records across 97 bundled exports. Additional [JHora 8 reference data](crates/jhora-core/tests/fixtures/jhora8) cover D1 aspects, combustion, war, both Chara variants, third-level Vimsottari periods, and selected sign ingresses.
- **Upstream [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) suite via PyO3 bridge**:
  - Formal acceptance & precision checks: **3,469/3,469** passed on both `backend-open` and `backend-swe`.
  - Full Python suite: Python baseline **3,860/3,860**; both Rust backends **3,859/3,860**. The single failure (`test_arudha_node_flags_are_forwarded_from_config`) monkeypatches an internal Python helper bypassed by Rust full-chart execution; toggling `NodesInArudhas` and `HousesFromNodesReversed` on `A6` and `A3` is verified directly in [`integration_cases.rs`](crates/jhora-core/tests/integration_cases.rs).
  - `--compat-only` house system & parity tests: **15/15** passed.

### Current Limits

- **Mobile SDK packaging pending target toolchains**: `ffi-mobile` ships a ready-to-link C ABI (`staticlib` / `cdylib`) and [`jhora_ffi.h`](crates/ffi-mobile/include/jhora_ffi.h); Android `.aar`/Kotlin, iOS `XCFramework`/Swift, and HarmonyOS `.har`/ArkTS NAPI packaging and on-device verification remain to be run on hosts with target SDKs installed.
- **Precision scope**: The JHora 8 parity results above apply to `JHORA_8` with pinned DE431. Segment parameters cover `1800–2399`; outside that range or at a clipped BSP boundary with an incomplete segment, the engine evaluates the raw SPK record without extrapolating. Display-level parity is unverified in those cases and in `MODERN`, and only dates were checked for non-Vimsottari dashas and subperiods.
- **Default time window and bodies**: `de431_1800_2200.bsp` spans 1800–2200 for the 8 Vedic body segments (omitting Uranus, Neptune, and Pluto); transit, ingress, and Sade Sati queries are bounded by the active `.bsp` coverage window.
- **Extended verification scope**. D1 Chara checks cover main period start dates and durations and selected subperiods. The 27 sampled Vimsottari third-level periods matched both boundary dates with time differences of at most one second. JHora reports war results by body. Shadbala tiebreaks, dignity tiers, Double Transit, and Sade Sati windows have rule or ephemeris checks only, pending independent JHora tables.

## Validation

Run all commands from the **repository root**. Tests require the ephemeris file for the selected backend.

### 1. Standalone Pure-Rust Checks (Default `backend-open`)

```bash
python3 scripts/install_de431_bsp.py
cargo test --locked
cargo tree --locked -p jhora-core -p ffi-mobile -p jhora-py-bridge
cargo build --release --locked -p ffi-mobile
```

### 2. Optional Swiss Ephemeris Golden Comparison (`backend-swe`)

Requires `ephe/sepl_18.se1` and `ephe/semo_18.se1` (DE431, excluded via `.gitignore`):

```bash
python3 scripts/install_swisseph_src.py
cargo test --locked --no-default-features --features backend-swe
cargo test --locked --features backend-swe
```

### 3. Optional Upstream `jhora_replication` Cross-Language Regression

This repository does not bundle the upstream Python `jhora_replication/tests` suite or `scripts/compare_jhora.py`. To run the full Python regression suite on Rust, clone [`jhora_replication`](https://github.com/chuansongshen/jhora_replication) alongside this repo:

```bash
git clone https://github.com/chuansongshen/jhora_replication.git /path/to/jhora_replication
python3 scripts/build_py_bridge.py
export JHORA_PYTHON_REPO=/path/to/jhora_replication
python3 scripts/run_python_tests_on_rust.py --core -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_formal_acceptance.py"
python3 scripts/run_python_tests_on_rust.py --compat-only -q -ra "$JHORA_PYTHON_REPO/jhora_replication/tests/test_house_system.py" "$JHORA_PYTHON_REPO/jhora_replication/tests/test_rust_parity.py"
# Note: full-suite `--core` exits nonzero solely due to test_arudha_node_flags_are_forwarded_from_config (3,859/3,860 pass)
```

To compare against Swiss via the Python bridge, rebuild with `python3 scripts/build_py_bridge.py --backend-swe`, then switch back afterward with `python3 scripts/build_py_bridge.py`.

## Repository Layout

| Area | Paths |
| --- | --- |
| Workspace & docs | [Cargo.toml](Cargo.toml) · [PLAN.md](PLAN.md) · [macOS link config](.cargo/config.toml) · [LICENSE](LICENSE) |
| Config, stars & reference cases | [Default INI](config/jhora.ini) · [Custom star catalog](data/sefstars.txt) · [103 JHora 8.0 exports](cases/) (`case1`–`20`, `待验收/` 27 sets, `第二轮/` & `第三轮/` 56 sets) · [Round 2 table](docs/JHora第二轮录入表.csv) · [Round 3 table](docs/JHora第三轮录入表.csv) |
| Pure-Rust ephemeris (`ephemeris`) | [lib.rs](crates/ephemeris/src/lib.rs) · [spk.rs](crates/ephemeris/src/open/spk.rs) · [jhora8.rs](crates/ephemeris/src/open/spk/jhora8.rs) · [precession.rs](crates/ephemeris/src/open/precession.rs) · [nutation.rs](crates/ephemeris/src/open/nutation.rs) · [deltat.rs](crates/ephemeris/src/open/deltat.rs) · [stars.rs](crates/ephemeris/src/open/stars.rs) · [engine.rs](crates/ephemeris/src/open/engine.rs) · [golden_vs_swe.rs](crates/ephemeris/tests/golden_vs_swe.rs) · [jhora8_vs_swe.rs](crates/ephemeris/tests/jhora8_vs_swe.rs) |
| Vedic primitives (`vedic-primitives`) | [lib.rs](crates/vedic-primitives/src/lib.rs) · [drik.rs](crates/vedic-primitives/src/drik.rs) · [charts.rs](crates/vedic-primitives/src/charts.rs) · [house.rs](crates/vedic-primitives/src/house.rs) · [ashtakavarga.rs](crates/vedic-primitives/src/ashtakavarga.rs) · [strength.rs](crates/vedic-primitives/src/strength.rs) · [dasha.rs](crates/vedic-primitives/src/dasha.rs) |
| JHora 8 engine (`jhora-core`) | [lib.rs](crates/jhora-core/src/lib.rs) · [engine.rs](crates/jhora-core/src/engine.rs) · [config.rs](crates/jhora-core/src/config.rs) · [datetime.rs](crates/jhora-core/src/datetime.rs) · [ephemeris_compat.rs](crates/jhora-core/src/ephemeris_compat.rs) · [varga.rs](crates/jhora-core/src/varga.rs) · [bala.rs](crates/jhora-core/src/bala.rs) · [dasa_ext.rs](crates/jhora-core/src/dasa_ext.rs) · [planet_states.rs](crates/jhora-core/src/planet_states.rs) · [aux_markers.rs](crates/jhora-core/src/aux_markers.rs) · [panchanga.rs](crates/jhora-core/src/panchanga.rs) · [analysis.rs](crates/jhora-core/src/analysis.rs) · [transit.rs](crates/jhora-core/src/transit.rs) · [postprocess.rs](crates/jhora-core/src/postprocess.rs) · [integration_cases.rs](crates/jhora-core/tests/integration_cases.rs) · [extended_algorithms.rs](crates/jhora-core/tests/extended_algorithms.rs) |
| FFI & Python bridge | [ffi-mobile](crates/ffi-mobile/src/lib.rs) · [jhora_ffi.h](crates/ffi-mobile/include/jhora_ffi.h) · [py-bridge](crates/py-bridge/src/lib.rs) · [jhora_rust_compat](python/jhora_rust_compat/__init__.py) · [swe-sys](crates/swe-sys/src/lib.rs) |
| Scripts | [install_de431_bsp.py](scripts/install_de431_bsp.py) · [install_swisseph_src.py](scripts/install_swisseph_src.py) · [build_py_bridge.py](scripts/build_py_bridge.py) · [run_python_tests_on_rust.py](scripts/run_python_tests_on_rust.py) |

## Licensing

- **Default release builds (`backend-open`)**: All original Rust code in this repository is released under the [MIT License](LICENSE). `chrono-tz`, `chrono`, `serde`, and `thiserror` are MIT or MIT/Apache-2.0. Precession, nutation, and equation-of-equinoxes coefficients come from ERFA / IAU SOFA (BSD-3-Clause). Ephemeris data comes from NASA / JPL DE431 (U.S. Government Public Domain). Default builds contain zero AGPLv3 dependencies and require no commercial ephemeris license.
- **Optional development reference (`backend-swe` / `swe-sys`)**: Swiss Ephemeris 2.10.03 C sources downloaded into `vendor/swisseph/` are dual-licensed under AGPLv3 or a commercial license from Astrodienst, excluded via `.gitignore`, and compiled only when selecting `backend-swe`, `-p swe-sys`, or `--workspace`.

This independent project is unaffiliated with Jagannatha Hora or Astrodienst.
