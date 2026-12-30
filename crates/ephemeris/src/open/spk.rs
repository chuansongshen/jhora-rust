//! 纯 Rust NAIF DAF/SPK Type 2（切比雪夫多项式）星历读取器。
//!
//! 零 `unsafe`、无外部依赖，直接读取 NASA JPL 公有领域 `.bsp` 文件（DE431 / DE440s / DE421），
//! 返回天体在 ICRS（J2000 赤道）坐标系下的位置（AU）与解析速度（AU/天）。

mod jhora8;

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::{EphemerisError, Result};

/// IAU 2012 / JPL DE431 天文单位（km）。
pub const AU_KM: f64 = 149_597_870.700;
/// 每天秒数。
pub const SECONDS_PER_DAY: f64 = 86_400.0;
/// J2000.0 儒略日。
pub const J2000_JD: f64 = 2_451_545.0;
/// JPL DE431 精确地月质量比（Folkner et al. 2014, IPN PR 42-196 Table 8）。
pub const EMRAT_DE431: f64 = 81.300_569_074_190_62;
/// 光速（AU / 天）。
pub const C_AU_PER_DAY: f64 = 299_792.458 * SECONDS_PER_DAY / AU_KM;

// NAIF 天体编号
pub const NAIF_SSB: i32 = 0;
pub const NAIF_MERCURY_BARY: i32 = 1;
pub const NAIF_VENUS_BARY: i32 = 2;
pub const NAIF_EMB: i32 = 3;
pub const NAIF_MARS_BARY: i32 = 4;
pub const NAIF_JUPITER_BARY: i32 = 5;
pub const NAIF_SATURN_BARY: i32 = 6;
pub const NAIF_URANUS_BARY: i32 = 7;
pub const NAIF_NEPTUNE_BARY: i32 = 8;
pub const NAIF_PLUTO_BARY: i32 = 9;
pub const NAIF_SUN: i32 = 10;
pub const NAIF_MOON: i32 = 301;
pub const NAIF_EARTH: i32 = 399;

/// ICRS 三维位置（AU）与速度（AU/天）。
#[derive(Debug, Clone, Copy)]
pub struct StateVec {
    pub pos: [f64; 3],
    pub vel: [f64; 3],
}

impl StateVec {
    pub fn sub(self, other: Self) -> Self {
        Self {
            pos: [
                self.pos[0] - other.pos[0],
                self.pos[1] - other.pos[1],
                self.pos[2] - other.pos[2],
            ],
            vel: [
                self.vel[0] - other.vel[0],
                self.vel[1] - other.vel[1],
                self.vel[2] - other.vel[2],
            ],
        }
    }

    pub fn add(self, other: Self) -> Self {
        Self {
            pos: [
                self.pos[0] + other.pos[0],
                self.pos[1] + other.pos[1],
                self.pos[2] + other.pos[2],
            ],
            vel: [
                self.vel[0] + other.vel[0],
                self.vel[1] + other.vel[1],
                self.vel[2] + other.vel[2],
            ],
        }
    }

    pub fn scale(self, k: f64) -> Self {
        Self {
            pos: [self.pos[0] * k, self.pos[1] * k, self.pos[2] * k],
            vel: [self.vel[0] * k, self.vel[1] * k, self.vel[2] * k],
        }
    }

    pub fn norm_pos(self) -> f64 {
        (self.pos[0] * self.pos[0] + self.pos[1] * self.pos[1] + self.pos[2] * self.pos[2]).sqrt()
    }
}

#[derive(Debug, Clone)]
struct SpkSegment {
    release: String,
    t0: f64,
    t1: f64,
    start_byte: u64,
    init: f64,
    intlen: f64,
    rsize: usize,
    n_records: usize,
    n_coeff: usize,
}

/// 标准 NAIF DAF/SPK Type 2 只读读取器（按需加载切比雪夫记录，内存占用极低）。
pub struct SpkKernel {
    path: PathBuf,
    file: File,
    segments: HashMap<i32, SpkSegment>,
    cache: HashMap<(i32, usize), Vec<f64>>,
    jhora8: Option<HashMap<(i32, i32), jhora8::Block>>,
    emrat: f64,
}

fn read_f64_le(bytes: &[u8]) -> f64 {
    let mut arr = [0u8; 8];
    arr.copy_from_slice(&bytes[..8]);
    f64::from_le_bytes(arr)
}

fn read_i32_le(bytes: &[u8]) -> i32 {
    let mut arr = [0u8; 4];
    arr.copy_from_slice(&bytes[..4]);
    i32::from_le_bytes(arr)
}

// JPL 原始段名如 DE-0431LE-0431，裁剪文件使用 DE431 MOON WRT EMB。
fn segment_release(name: &[u8]) -> String {
    let name = String::from_utf8_lossy(name);
    let number = name
        .trim_start()
        .strip_prefix("DE")
        .unwrap_or("")
        .trim_start_matches('-')
        .split(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap_or("");
    match number.parse::<u32>() {
        Ok(value) if value > 0 => format!("DE{value}"),
        _ => "UNKNOWN".to_string(),
    }
}

impl SpkKernel {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).map_err(|e| EphemerisError::SweError {
            code: -1,
            message: format!("无法打开 SPK 星历文件 {}: {e}", path.display()),
        })?;

        let mut hdr = [0u8; 1024];
        file.read_exact(&mut hdr).map_err(|e| EphemerisError::SweError {
            code: -1,
            message: format!("读取 SPK 文件头失败: {e}"),
        })?;

        if &hdr[0..8] != b"DAF/SPK " {
            return Err(EphemerisError::SweError {
                code: -1,
                message: format!("不是有效的 DAF/SPK 文件: {}", path.display()),
            });
        }
        let nd = read_i32_le(&hdr[8..12]);
        let ni = read_i32_le(&hdr[12..16]);
        let fward = read_i32_le(&hdr[76..80]);
        if nd != 2 || ni != 6 || fward < 2 || &hdr[88..96] != b"LTL-IEEE" {
            return Err(EphemerisError::SweError {
                code: -1,
                message: format!("不支持的 DAF 参数: ND={nd} NI={ni} FWARD={fward}"),
            });
        }

        let mut segments = HashMap::new();
        let mut rec = fward;
        let mut srec = [0u8; 1024];
        let mut seen = std::collections::HashSet::new();
        while rec != 0 {
            if rec < 2 || !seen.insert(rec) {
                return Err(EphemerisError::SweError {
                    code: -1,
                    message: format!("无效或重复的 SPK 摘要记录 {rec}"),
                });
            }
            let off = ((rec - 1) as u64) * 1024;
            file.seek(SeekFrom::Start(off)).map_err(|e| EphemerisError::SweError {
                code: -1,
                message: format!("定位摘要记录失败: {e}"),
            })?;
            file.read_exact(&mut srec).map_err(|e| EphemerisError::SweError {
                code: -1,
                message: format!("读取摘要记录失败: {e}"),
            })?;

            let mut names = [0u8; 1024];
            file.read_exact(&mut names)
                .map_err(|e| EphemerisError::SweError {
                    code: -1,
                    message: format!("读取 SPK 段名称失败: {e}"),
                })?;
            let nxt = read_f64_le(&srec[0..8]) as i32;
            let nsum = read_f64_le(&srec[16..24]) as usize;
            let mut pos = 24usize;
            if nsum > 25 {
                return Err(EphemerisError::SweError {
                    code: -1,
                    message: format!("无效的 SPK 段数 {nsum}"),
                });
            }
            for index in 0..nsum {
                let t0 = read_f64_le(&srec[pos..pos + 8]);
                let t1 = read_f64_le(&srec[pos + 8..pos + 16]);
                let target = read_i32_le(&srec[pos + 16..pos + 20]);
                let center = read_i32_le(&srec[pos + 20..pos + 24]);
                let frame = read_i32_le(&srec[pos + 24..pos + 28]);
                let dtype = read_i32_le(&srec[pos + 28..pos + 32]);
                let start_addr = read_i32_le(&srec[pos + 32..pos + 36]);
                let end_addr = read_i32_le(&srec[pos + 36..pos + 40]);
                pos += 40;

                let expected_center = if matches!(target, NAIF_MOON | NAIF_EARTH) {
                    NAIF_EMB
                } else {
                    NAIF_SSB
                };
                if dtype != 2
                    || frame != 1
                    || center != expected_center
                    || start_addr < 1
                    || end_addr.saturating_sub(start_addr) < 4
                {
                    continue;
                }

                // 读取段尾 4 个 f64: (INIT, INTLEN, RSIZE, N)
                let tail_byte = ((end_addr as u64) - 4) * 8;
                let mut tail = [0u8; 32];
                file.seek(SeekFrom::Start(tail_byte)).map_err(|e| EphemerisError::SweError {
                    code: -1,
                    message: format!("定位段尾元数据失败: {e}"),
                })?;
                file.read_exact(&mut tail).map_err(|e| EphemerisError::SweError {
                    code: -1,
                    message: format!("读取段尾元数据失败: {e}"),
                })?;
                let init = read_f64_le(&tail[0..8]);
                let intlen = read_f64_le(&tail[8..16]);
                let rsize = read_f64_le(&tail[16..24]).round() as usize;
                let n_records = read_f64_le(&tail[24..32]).round() as usize;
                if !(5..=98).contains(&rsize)
                    || (rsize - 2) % 3 != 0
                    || n_records == 0
                    || n_records.checked_mul(rsize) != Some((end_addr - start_addr - 3) as usize)
                    || !(t0.is_finite()
                        && t1.is_finite()
                        && t0 < t1
                        && intlen > 0.0
                        && intlen.is_finite()
                        && init.is_finite()
                        && init <= t0
                        && init + intlen * n_records as f64 >= t1)
                {
                    continue;
                }
                let n_coeff = (rsize - 2) / 3;
                segments.insert(
                    target,
                    SpkSegment {
                        release: segment_release(&names[index * 40..(index + 1) * 40]),
                        t0,
                        t1,
                        start_byte: ((start_addr as u64) - 1) * 8,
                        init,
                        intlen,
                        rsize,
                        n_records,
                        n_coeff,
                    },
                );
            }
            rec = nxt;
        }

        if !segments.contains_key(&NAIF_MOON) || !segments.contains_key(&NAIF_EMB) {
            return Err(EphemerisError::SweError {
                code: -1,
                message: format!("SPK 文件缺少月球(301)或地月质心(3)段: {}", path.display()),
            });
        }

        Ok(Self {
            path: path.to_path_buf(),
            file,
            segments,
            cache: HashMap::new(),
            jhora8: None,
            emrat: EMRAT_DE431,
        })
    }

    pub(super) fn enable_jhora8(&mut self) {
        self.jhora8 = Some(HashMap::new());
    }

    pub(super) fn is_jhora8(&self) -> bool {
        self.jhora8.is_some()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 核验排盘必需的天体段，版本来自已打开的段名称，文件名不参与判定。
    pub fn chart_release(&self) -> Result<String> {
        let mut release = None;
        for id in [
            NAIF_MERCURY_BARY,
            NAIF_VENUS_BARY,
            NAIF_EMB,
            NAIF_MARS_BARY,
            NAIF_JUPITER_BARY,
            NAIF_SATURN_BARY,
            NAIF_SUN,
            NAIF_MOON,
            NAIF_EARTH,
        ] {
            if id == NAIF_EARTH && !self.has_target(id) {
                continue;
            }
            let seg = self
                .segments
                .get(&id)
                .ok_or_else(|| EphemerisError::SweError {
                    code: -1,
                    message: format!("{} 缺少有效的天体段 {id}", self.path.display()),
                })?;
            release = match release {
                None => Some(seg.release.as_str()),
                Some(previous) if previous == seg.release => release,
                _ => Some("MIXED"),
            };
        }
        Ok(release.unwrap_or("UNKNOWN").to_string())
    }

    // 兼容模式始终从月球和地月质心反算地球，覆盖检查也必须使用相同的段。
    fn uses_earth_segment(&self) -> bool {
        !self.is_jhora8() && self.has_target(NAIF_EARTH)
    }

    /// 太阳回归同时需要太阳、地月质心和地球（或用于反算地球的月球）。
    pub fn solar_coverage_jd(&self) -> Result<(f64, f64)> {
        let earth = if self.uses_earth_segment() {
            NAIF_EARTH
        } else {
            NAIF_MOON
        };
        let mut range = (f64::NEG_INFINITY, f64::INFINITY);
        for id in [NAIF_SUN, NAIF_EMB, earth] {
            let seg = self
                .segments
                .get(&id)
                .ok_or_else(|| EphemerisError::SweError {
                    code: -1,
                    message: format!("缺少太阳回归所需的天体段 {id}"),
                })?;
            range.0 = range.0.max(J2000_JD + seg.t0 / SECONDS_PER_DAY);
            range.1 = range.1.min(J2000_JD + seg.t1 / SECONDS_PER_DAY);
        }
        Ok(range)
    }

    /// 返回覆盖时间范围（儒略日 TDB）。
    pub fn coverage_jd(&self) -> (f64, f64) {
        let seg = &self.segments[&NAIF_MOON];
        (
            J2000_JD + seg.t0 / SECONDS_PER_DAY,
            J2000_JD + seg.t1 / SECONDS_PER_DAY,
        )
    }

    /// 在指定历书秒（ET = (JD_TDB - J2000) * 86400）下求某段的状态向量（AU, AU/天）。
    fn eval_segment(&mut self, target: i32, et_sec: f64) -> Result<StateVec> {
        let seg = self.segments.get(&target).cloned().ok_or_else(|| {
            EphemerisError::SweError {
                code: -1,
                message: format!("SPK 文件不包含 NAIF 天体段 {target}"),
            }
        })?;

        if et_sec < seg.t0 - 1.0 || et_sec > seg.t1 + 1.0 {
            let jd = J2000_JD + et_sec / SECONDS_PER_DAY;
            let (j0, j1) = (
                J2000_JD + seg.t0 / SECONDS_PER_DAY,
                J2000_JD + seg.t1 / SECONDS_PER_DAY,
            );
            return Err(EphemerisError::SweError {
                code: -1,
                message: format!(
                    "请求历元 JD {jd:.3} 超出 SPK 覆盖范围 [{j0:.1}, {j1:.1}] (target={target})"
                ),
            });
        }

        let raw_idx = ((et_sec - seg.init) / seg.intlen).floor() as isize;
        let idx = raw_idx.clamp(0, (seg.n_records as isize) - 1) as usize;

        if !self.cache.contains_key(&(target, idx)) {
            // 轻量 LRU 截断，防止长跑服务无限占内存
            if self.cache.len() > 2048 {
                self.cache.clear();
            }
            let byte_off = seg.start_byte + (idx * seg.rsize * 8) as u64;
            let mut buf = vec![0u8; seg.rsize * 8];
            self.file
                .seek(SeekFrom::Start(byte_off))
                .and_then(|_| self.file.read_exact(&mut buf))
                .map_err(|e| EphemerisError::SweError {
                    code: -1,
                    message: format!("读取 SPK 切比雪夫记录失败: {e}"),
                })?;
            let coeffs: Vec<f64> = buf.chunks_exact(8).map(read_f64_le).collect();
            self.cache.insert((target, idx), coeffs);
        }

        let rec = &self.cache[&(target, idx)];
        let mid = rec[0];
        let radius = rec[1];
        let tau = (et_sec - mid) / radius;
        let nc = seg.n_coeff;

        let mut t_poly = [0.0f64; 32];
        let mut dt_poly = [0.0f64; 32];
        t_poly[0] = 1.0;
        dt_poly[0] = 0.0;
        if nc > 1 {
            t_poly[1] = tau;
            dt_poly[1] = 1.0;
        }
        for k in 2..nc {
            t_poly[k] = 2.0 * tau * t_poly[k - 1] - t_poly[k - 2];
            dt_poly[k] = 2.0 * t_poly[k - 1] + 2.0 * tau * dt_poly[k - 1] - dt_poly[k - 2];
        }

        let mut pos = [0.0f64; 3];
        let mut vel = [0.0f64; 3];
        for axis in 0..3 {
            let base = 2 + axis * nc;
            let mut p = 0.0;
            let mut v = 0.0;
            // 反向累加，提升浮点精度
            for k in (0..nc).rev() {
                let c = rec[base + k];
                p += c * t_poly[k];
                v += c * dt_poly[k];
            }
            pos[axis] = p / AU_KM;
            vel[axis] = (v / radius) * SECONDS_PER_DAY / AU_KM;
        }

        Ok(StateVec { pos, vel })
    }

    /// 地球相对太阳系质心（SSB）的状态向量（ICRS，AU & AU/天）。
    pub fn earth_barycentric(&mut self, jd_tdb: f64) -> Result<StateVec> {
        let emb = self.chart_state(NAIF_EMB, jd_tdb)?;
        if self.is_jhora8() {
            // 参考程序用固定的月地质量比将地心月球换为地球相对质心的位置。
            // 原始 SPK 的月球段相对地月质心，解码它仍需 DE431 自身的质量比。
            const MOON_EARTH_RATIO: f64 = 0.0123000383;
            let moon = self.moon_geocentric(jd_tdb)?;
            Ok(emb.sub(moon.scale(MOON_EARTH_RATIO / (1.0 + MOON_EARTH_RATIO))))
        } else if self.uses_earth_segment() {
            let et = (jd_tdb - J2000_JD) * SECONDS_PER_DAY;
            let earth_wrt_emb = self.eval_segment(NAIF_EARTH, et)?;
            Ok(emb.add(earth_wrt_emb))
        } else {
            let moon_wrt_emb = self.chart_state(NAIF_MOON, jd_tdb)?;
            let earth_wrt_emb = moon_wrt_emb.scale(-1.0 / self.emrat);
            Ok(emb.add(earth_wrt_emb))
        }
    }

    /// 月球相对地球中心（Geocentric）的状态向量（ICRS，AU & AU/天）。
    pub fn moon_geocentric(&mut self, jd_tdb: f64) -> Result<StateVec> {
        let moon_wrt_emb = self.chart_state(NAIF_MOON, jd_tdb)?;
        if self.uses_earth_segment() {
            let earth_wrt_emb = self.chart_state(NAIF_EARTH, jd_tdb)?;
            Ok(moon_wrt_emb.sub(earth_wrt_emb))
        } else {
            Ok(moon_wrt_emb.scale((1.0 + self.emrat) / self.emrat))
        }
    }

    /// 某天体相对太阳系质心（SSB）的状态向量（ICRS，AU & AU/天）。
    pub fn body_barycentric(&mut self, naif_target: i32, jd_tdb: f64) -> Result<StateVec> {
        if naif_target == NAIF_EARTH {
            return self.earth_barycentric(jd_tdb);
        }
        if naif_target == NAIF_MOON {
            if self.is_jhora8() {
                let earth = self.earth_barycentric(jd_tdb)?;
                return Ok(earth.add(self.moon_geocentric(jd_tdb)?));
            }
            let emb = self.chart_state(NAIF_EMB, jd_tdb)?;
            let moon_wrt_emb = self.chart_state(NAIF_MOON, jd_tdb)?;
            return Ok(emb.add(moon_wrt_emb));
        }
        self.chart_state(naif_target, jd_tdb)
    }

    /// 某天体相对地球中心的纯几何状态向量（ICRS，AU & AU/天）。
    pub fn body_geocentric(&mut self, naif_target: i32, jd_tdb: f64) -> Result<StateVec> {
        if naif_target == NAIF_MOON {
            return self.moon_geocentric(jd_tdb);
        }
        let body = self.body_barycentric(naif_target, jd_tdb)?;
        let earth = self.earth_barycentric(jd_tdb)?;
        Ok(body.sub(earth))
    }

    pub fn has_target(&self, target: i32) -> bool {
        self.segments.contains_key(&target)
    }
}
