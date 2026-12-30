//! 在原始 DE431 上重建 JHora 8 使用的分段插值和量化。只存分段参数，
//! 不读取 .se1，不改变 SPK 原始记录。月球速度也必须从同一段多项式求导。

use super::*;
use crate::open::precession::{mat3_mul, mat3_transpose, mat3_vec, rot_x, rot_z, Mat3};
use std::f64::consts::PI;
use std::sync::OnceLock;

struct Orbit {
    start: f64, // JD
    span: f64,  // 天
    n: usize,
    step: f64,         // AU
    ellipse: [f64; 2], // 参考半长轴（AU）和偏心率，木土两星直接展开
    p: [f64; 2],
    q: [f64; 2],
    peri: [f64; 2],
}

// 与项目锁定的 DE431 数据格式对应的轨道参数。p、q、近日点经度各为
// 历元值及每千年变化率。月球用升交点经度和半倾角正切表示轨道极。
// 用参考椭圆的近、远点及开普勒方程恢复 a、e，无需保存参考系数表。
const ORBITS: [Orbit; 7] = [
    Orbit {
        // 月球
        start: 2378487.555370702,
        span: 27.5545514309491,
        n: 29,
        step: 2e-12,
        ellipse: [0.00256955528995458, 0.054900489],
        p: [-31.592279224810884, -337.81426356819856],
        q: [0.04481857927257889, -0.0005850429795548525],
        peri: [72.43343938844163, 709.9330481913535],
    },
    Orbit {
        // 地月质心（相对太阳和相对太阳系质心共用）
        start: 2378495.580455287,
        span: 365.259631152438,
        n: 26,
        step: 1e-9,
        ellipse: [1.00000101778, 0.01666645555804],
        p: [0.00001110803460686, 0.0001305593968746243],
        q: [0.20732943335146758, -0.0011766544424492615],
        peri: [1.8022325805068327, 0.056482662015986396],
    },
    Orbit {
        // 水星
        start: 2378487.7270665597,
        span: 87.96934964454672,
        n: 39,
        step: 7.5e-10,
        ellipse: [0.38709830982, 0.20565212639628],
        p: [0.048364948097182565, -0.0013495366484523228],
        q: [0.24985970560881604, 0.0007141836259873708],
        peri: [1.3737131917150762, 0.02718054208926013],
    },
    Orbit {
        // 金星
        start: 2378485.762310084,
        span: 224.7008345677527,
        n: 21,
        step: 1e-9,
        ellipse: [0.72332981996, 0.00672422640232],
        p: [0.03011954695840982, -0.00043807053891325304],
        q: [0.21454287704230302, 0.0014448575724612667],
        peri: [2.308244567925714, -0.0005521028728106003],
    },
    Orbit {
        // 火星
        start: 2377999.4796800744,
        span: 686.995803698292,
        n: 26,
        step: 2e-9,
        ellipse: [1.52367934191, 0.09348979809385],
        p: [0.01275883544854142, -0.0011409115459407096],
        q: [0.218378848536745, 0.00016359061685502124],
        peri: [5.878061219048694, 0.07687295345449208],
    },
    Orbit {
        // 木星
        start: 2378496.5,
        span: 4000.0,
        n: 26,
        step: 5e-9,
        ellipse: [0.0; 2],
        p: [0.011705762217271968, -0.0002478524202517765],
        q: [0.20533129299365394, -0.0003237162904840921],
        peri: [0.0; 2],
    },
    Orbit {
        // 土星
        start: 2378496.5,
        span: 4000.0,
        n: 26,
        step: 1e-8,
        ellipse: [0.0; 2],
        p: [0.02055005868513297, 0.000630167430674793],
        q: [0.1981202333939745, 0.0008238005093053058],
        peri: [0.0; 2],
    },
];

struct Grid {
    offsets: Vec<f64>,
    weights: Vec<Vec<f64>>,
    reference: Vec<[f64; 3]>,
}

impl Orbit {
    // 各段的切比雪夫节点、离散余弦变换和未旋转的参考椭圆完全相同。
    fn grid(&self) -> Grid {
        let n = self.n;
        let angles: Vec<_> = (0..n).map(|i| (i as f64 + 0.5) * PI / n as f64).collect();
        let offsets = angles.iter().map(|x| x.cos() * self.span / 2.0).collect();
        let weights: Vec<Vec<_>> = (0..n)
            .map(|k| {
                angles
                    .iter()
                    .map(|x| (k as f64 * x).cos() * 2.0 / n as f64)
                    .collect()
            })
            .collect();
        let [a, e] = self.ellipse;
        let points: Vec<_> = angles
            .iter()
            .map(|x| {
                let mean = PI * (1.0 + x.cos());
                let mut u = mean;
                for _ in 0..6 {
                    u -= (u - e * u.sin() - mean) / (1.0 - e * u.cos());
                }
                [a * (u.cos() - e), a * (1.0 - e * e).sqrt() * u.sin(), 0.0]
            })
            .collect();
        let reference = weights.iter().map(|w| project(w, &points)).collect();
        Grid {
            offsets,
            weights,
            reference,
        }
    }

    fn basis(&self, mid: f64, lunar: bool) -> (Mat3, Mat3) {
        let epoch = if self.ellipse[0] == 0.0 {
            self.start
        } else {
            self.start + 109575.0
        };
        let t = (mid - epoch) / 365250.0;
        let advance = |[v, rate]: [f64; 2]| v + rate * t;
        let (mut p, mut q) = (advance(self.p), advance(self.q));
        if lunar {
            (p, q) = (q * p.sin(), q * p.cos());
        }
        let k = 2.0 / (1.0 + p * p + q * q);
        let mut basis = [
            [1.0 - k * p * p, k * p * q, k * p],
            [k * p * q, 1.0 - k * q * q, -k * q],
            [-k * p, k * q, k - 1.0],
        ];
        if lunar {
            // 核心层在输出黄经时另做 2.10 → 2.02 的黄赤交角换算。
            basis = mat3_mul(rot_x(-0.409092804), basis);
        }
        (basis, rot_z(-advance(self.peri)))
    }
}

fn project(weights: &[f64], samples: &[[f64; 3]]) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for (w, sample) in weights.iter().zip(samples) {
        for j in 0..3 {
            sum[j] += w * sample[j];
        }
    }
    sum
}

pub(super) struct Block {
    coefficients: Vec<[f64; 3]>,
}

impl Block {
    fn state(&self, x: f64, span: f64) -> StateVec {
        let mut out = StateVec {
            pos: [0.0; 3],
            vel: [0.0; 3],
        };
        // T_{-1}(x) = T_1(x) = x，使位置和导数从常数项起共用同一递推。
        let (mut prev, mut v) = (x, 1.0);
        let (mut dprev, mut dv) = (1.0, 0.0);
        for c in &self.coefficients {
            for (j, coefficient) in c.iter().enumerate() {
                out.pos[j] += coefficient * v;
                out.vel[j] += coefficient * dv;
            }
            (prev, v) = (v, 2.0 * x * v - prev);
            (dprev, dv) = (dv, 2.0 * prev + 2.0 * x * dv - dprev);
        }
        out.vel.iter_mut().for_each(|v| *v *= 2.0 / span);
        out
    }
}

impl SpkKernel {
    fn build_block(
        &mut self,
        id: i32,
        orbit: &Orbit,
        grid: &Grid,
        mid: f64,
        eval_mid: f64,
    ) -> Result<Block> {
        let (basis, peri) = orbit.basis(mid, id == NAIF_MOON);
        let to_plane = mat3_transpose(basis);
        // 恢复参考椭圆时，轨道极和近点也要使用求值时的段中心。
        let (to_icrs, eval_peri) = if mid == eval_mid {
            (basis, peri)
        } else {
            orbit.basis(eval_mid, id == NAIF_MOON)
        };
        let mut samples = Vec::with_capacity(orbit.n);
        for offset in &grid.offsets {
            let et = (mid + offset - J2000_JD) * SECONDS_PER_DAY;
            let body = self.eval_segment(id, et)?;
            let relative = match id {
                NAIF_MOON => body.scale((1.0 + self.emrat) / self.emrat),
                NAIF_SUN => self.eval_segment(NAIF_EMB, et)?.sub(body),
                NAIF_MERCURY_BARY | NAIF_VENUS_BARY => body.sub(self.eval_segment(NAIF_SUN, et)?),
                _ => body,
            };
            samples.push(mat3_vec(to_plane, relative.pos));
        }

        let mut coefficients = Vec::with_capacity(orbit.n);
        for (weights, reference) in grid.weights.iter().zip(&grid.reference) {
            let mut c = project(weights, &samples);
            let base = mat3_vec(peri, *reference);
            let restored = mat3_vec(eval_peri, *reference);
            for j in 0..3 {
                c[j] = restored[j] + ((c[j] - base[j]) / orbit.step).round() * orbit.step;
            }
            coefficients.push(mat3_vec(to_icrs, c));
        }
        // 兼容格式取末个有效项的下标为求值项数，常数项按半权求值。
        let count = coefficients
            .iter()
            .rposition(|c| c.iter().map(|v| v.abs()).sum::<f64>() > 1e-14)
            .unwrap_or(1)
            .max(1);
        coefficients.truncate(count);
        if let Some(c) = coefficients.first_mut() {
            c.iter_mut().for_each(|v| *v *= 0.5);
        }
        Ok(Block { coefficients })
    }

    /// 兼容层返回与原 SPK 段相同的中心和单位。裁剪边缘不够生成一整段时
    /// 直接求原记录，既不访问窗外数据也不将近似多项式向外推算。
    pub(super) fn chart_state(&mut self, id: i32, jd: f64) -> Result<StateVec> {
        let et = (jd - J2000_JD) * SECONDS_PER_DAY;
        let Some(cache) = &self.jhora8 else {
            return self.eval_segment(id, et);
        };
        // 这些分段参数仅对应 1800–2399 这组 DE431 数据。
        if !(2378496.5..2597641.5).contains(&jd) {
            return self.eval_segment(id, et);
        }
        let index = match id {
            NAIF_MOON => 0,
            NAIF_EMB | NAIF_SUN => 1,
            NAIF_MERCURY_BARY => 2,
            NAIF_VENUS_BARY => 3,
            NAIF_MARS_BARY => 4,
            NAIF_JUPITER_BARY => 5,
            NAIF_SATURN_BARY => 6,
            _ => return self.eval_segment(id, et),
        };
        let orbit = &ORBITS[index];
        let segment = ((jd - orbit.start) / orbit.span).floor() as i32;
        let start = orbit.start + segment as f64 * orbit.span;
        let end = start + orbit.span;
        // 分段采样时分两步算起点，求值则使用融合乘加。分开舍入会使
        // 部分段偏移 1 个 JD 末位（约 40 微秒），经月亮黄经放大后可跨交运秒界。
        let origin = (segment as f64).mul_add(orbit.span, orbit.start);
        let x = 2.0 * (jd - origin) / orbit.span - 1.0;
        let key = (id, segment);
        let v = if let Some(block) = cache.get(&key) {
            block.state(x, orbit.span)
        } else {
            let available = |body| {
                self.segments.get(&body).is_some_and(|s| {
                    s.t0 <= (start - J2000_JD) * SECONDS_PER_DAY
                        && s.t1 >= (end - J2000_JD) * SECONDS_PER_DAY
                })
            };
            if !available(id)
                || (id == NAIF_SUN && !available(NAIF_EMB))
                || (matches!(id, NAIF_MERCURY_BARY | NAIF_VENUS_BARY) && !available(NAIF_SUN))
            {
                return self.eval_segment(id, et);
            }
            static GRIDS: OnceLock<[Grid; ORBITS.len()]> = OnceLock::new();
            let grid = &GRIDS.get_or_init(|| ORBITS.each_ref().map(Orbit::grid))[index];
            let block = self.build_block(
                id,
                orbit,
                grid,
                start + orbit.span / 2.0,
                origin + orbit.span / 2.0,
            )?;
            let value = block.state(x, orbit.span);
            if let Some(cache) = &mut self.jhora8 {
                if cache.len() >= 2048 {
                    cache.clear();
                }
                cache.insert(key, block);
            }
            value
        };
        match id {
            NAIF_MOON => Ok(v.scale(self.emrat / (1.0 + self.emrat))),
            NAIF_SUN => Ok(self.chart_state(NAIF_EMB, jd)?.sub(v)),
            NAIF_MERCURY_BARY | NAIF_VENUS_BARY => Ok(v.add(self.chart_state(NAIF_SUN, jd)?)),
            _ => Ok(v),
        }
    }
}

#[cfg(test)]
#[test]
fn clipped_lunar_segment_limits_solar_returns_even_with_an_earth_segment() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/de431_1800_2200.bsp");
    let mut kernel = SpkKernel::open(&path).unwrap();
    // 只模拟独立地球段的覆盖范围，月球段从 J2000 开始，首个兼容分段不完整。
    let coverage = kernel.segments[&NAIF_MOON].clone();
    kernel.segments.insert(NAIF_EARTH, coverage);
    kernel.segments.get_mut(&NAIF_MOON).unwrap().t0 = 0.0;
    assert!(kernel.solar_coverage_jd().unwrap().0 < J2000_JD);
    let raw = kernel.eval_segment(NAIF_MOON, 0.0).unwrap();

    kernel.enable_jhora8();
    assert_eq!(kernel.solar_coverage_jd().unwrap().0, J2000_JD);
    let edge = kernel.chart_state(NAIF_MOON, J2000_JD).unwrap();
    assert_eq!(edge.pos, raw.pos);
    assert_eq!(edge.vel, raw.vel);
    assert!(kernel.earth_barycentric(J2000_JD - 1.0).is_err());
}
