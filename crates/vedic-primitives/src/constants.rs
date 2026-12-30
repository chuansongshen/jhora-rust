//! 印度占星标准静态常量与规则表（BPHS / JHora 口径）。

use serde::{Deserialize, Serialize};

pub const ASCENDANT_SYMBOL: &str = "L";
pub const PP_COUNT_UPTO_KETU: usize = 10;

// 星座尊贵/强弱枚举编码（与现有 Python 合约保持一致）
pub const DEBILITATED_NEECHAM: i32 = 0;
pub const NEUTRAL_SAMAM: i32 = 2;
pub const EXALTED_UCCHAM: i32 = 4;

// 九曜标准索引（Sun=0 .. Ketu=8）
pub const SUN_ID: usize = 0;
pub const MOON_ID: usize = 1;
pub const MARS_ID: usize = 2;
pub const MERCURY_ID: usize = 3;
pub const JUPITER_ID: usize = 4;
pub const VENUS_ID: usize = 5;
pub const SATURN_ID: usize = 6;
pub const RAHU_ID: usize = 7;
pub const KETU_ID: usize = 8;

// Swiss Ephemeris 天体编号别名（供 bala.py 兼容层使用）
pub const SWE_MARS: i32 = 4;
pub const SWE_MERCURY: i32 = 2;
pub const SWE_JUPITER: i32 = 5;
pub const SWE_VENUS: i32 = 3;
pub const SWE_SATURN: i32 = 6;

// 十二星座索引（Aries=0 .. Pisces=11）
pub const ARIES: usize = 0;
pub const TAURUS: usize = 1;
pub const GEMINI: usize = 2;
pub const CANCER: usize = 3;
pub const LEO: usize = 4;
pub const VIRGO: usize = 5;
pub const LIBRA: usize = 6;
pub const SCORPIO: usize = 7;
pub const SAGITTARIUS: usize = 8;
pub const CAPRICORN: usize = 9;
pub const AQUARIUS: usize = 10;
pub const PISCES: usize = 11;

pub const ODD_SIGNS: [usize; 6] = [0, 2, 4, 6, 8, 10];
pub const EVEN_SIGNS: [usize; 6] = [1, 3, 5, 7, 9, 11];
pub const MOVABLE_SIGNS: [usize; 4] = [0, 3, 6, 9];
pub const FIXED_SIGNS: [usize; 4] = [1, 4, 7, 10];
pub const DUAL_SIGNS: [usize; 4] = [2, 5, 8, 11];
pub const EVEN_FOOTED_SIGNS: [usize; 6] = [3, 4, 5, 9, 10, 11];

/// 十二星座传统宫主（Ar..Pi）。
pub const HOUSE_OWNERS: [usize; 12] = [2, 5, 3, 1, 0, 3, 5, 2, 4, 6, 6, 4];

/// 九曜本垣（Moola Trikona）星座。
pub const MOOLA_TRIKONA_OF_PLANETS: [usize; 9] = [4, 1, 0, 5, 8, 6, 10, 5, 11];

/// 七曜深旺黄经（度）。
pub const PLANET_DEEP_EXALTATION_LONGITUDES: [f64; 7] =
    [10.0, 33.0, 298.0, 165.0, 95.0, 357.0, 200.0];

/// 七曜深落黄经（度）。
pub const PLANET_DEEP_DEBILITATION_LONGITUDES: [f64; 7] =
    [190.0, 213.0, 118.0, 345.0, 275.0, 177.0, 20.0];

/// 自然友敌矩阵（5=自身, 3=友, 2=中, 1=敌）。
pub const PLANET_RELATIONS: [[i32; 9]; 9] = [
    [5, 3, 3, 2, 3, 1, 1, 1, 2],
    [3, 5, 2, 3, 2, 2, 2, 2, 2],
    [3, 3, 5, 1, 3, 2, 2, 2, 2],
    [3, 1, 2, 5, 2, 3, 2, 2, 1],
    [3, 3, 3, 1, 5, 1, 2, 1, 2],
    [1, 1, 2, 3, 2, 5, 3, 3, 2],
    [1, 1, 1, 3, 2, 3, 5, 3, 1],
    [1, 1, 1, 2, 2, 3, 3, 5, 2],
    [3, 2, 3, 2, 2, 1, 1, 2, 5],
];

/// 临时友星宫位差（距行星第 2、3、4、10、11、12 宫，0-based 为 1,2,3,9,10,11）。
pub const TEMPORARY_FRIEND_RAASI_POSITIONS: [usize; 6] = [1, 2, 3, 9, 10, 11];

/// 九曜在十二星座的尊贵等级表（5=本宫, 4=旺, 3=友, 2=中, 1=敌, 0=落）。
pub const HOUSE_STRENGTHS_OF_PLANETS: [[i32; 12]; 9] = [
    [4, 1, 2, 2, 5, 2, 0, 3, 3, 1, 1, 3],
    [2, 4, 3, 5, 3, 3, 2, 0, 2, 2, 2, 2],
    [5, 2, 1, 0, 3, 1, 2, 5, 3, 4, 2, 3],
    [2, 3, 5, 1, 3, 5, 3, 2, 2, 2, 2, 0],
    [3, 1, 1, 4, 3, 3, 1, 3, 5, 0, 2, 5],
    [2, 5, 3, 1, 1, 0, 5, 2, 3, 3, 3, 4],
    [0, 3, 3, 1, 1, 3, 4, 1, 2, 5, 5, 2],
    [1, 4, 4, 1, 1, 3, 3, 0, 0, 3, 1, 3],
    [1, 0, 0, 1, 1, 3, 3, 4, 4, 3, 1, 3],
];

/// 昼间八段主星表（按星期日=0 .. 星期六=6，-1 为无主段）。
pub const DAY_RULERS: [[i32; 8]; 7] = [
    [0, 1, 2, 3, 4, 5, 6, -1],
    [1, 2, 3, 4, 5, 6, -1, 0],
    [2, 3, 4, 5, 6, -1, 0, 1],
    [3, 4, 5, 6, -1, 0, 1, 2],
    [4, 5, 6, -1, 0, 1, 2, 3],
    [5, 6, -1, 0, 1, 2, 3, 4],
    [6, -1, 0, 1, 2, 3, 4, 5],
];

/// 夜间八段主星表（按星期日=0 .. 星期六=6）。
pub const NIGHT_RULERS: [[i32; 8]; 7] = [
    [4, 5, 6, -1, 0, 1, 2, 3],
    [5, 6, -1, 0, 1, 2, 3, 4],
    [6, -1, 0, 1, 2, 3, 4, 5],
    [0, 1, 2, 3, 4, 5, 6, -1],
    [1, 2, 3, 4, 5, 6, -1, 0],
    [2, 3, 4, 5, 6, -1, 0, 1],
    [3, 4, 5, 6, -1, 0, 1, 2],
];

/// 行星小时（Hora）迦勒底顺序（Sat, Jup, Mar, Sun, Ven, Mer, Moo）。
pub const HORA_BALA_HORA_ORDER: [usize; 7] = [6, 4, 2, 0, 5, 3, 1];

/// Abdhipati / Masadhipati 星期映射表。
pub const ABDAHIPATHI_WEEKDAYS: [usize; 7] = [2, 3, 4, 5, 6, 0, 1];

/// Sapta Varga 7 分盘倍数。
pub const SAPTHAVARGAJA_FACTORS: [usize; 7] = [1, 2, 3, 7, 9, 12, 30];

/// 七曜 Shadbala 合格线（Rupa）。
pub const SHAD_BALA_FACTORS: [f64; 7] = [5.0, 6.0, 5.0, 7.0, 6.5, 5.5, 5.0];

/// 1900 Ujjain 历元七曜平黄经（度，月亮项保留 -1 哨兵）。
pub const PLANET_MEAN_POSITIONS_EPOCH_UJJAIN_1900: [f64; 7] =
    [257.4568, -1.0, 270.22, 164.0, 220.04, 328.51, 236.74];

/// 各行星每日平均运动量（按 Swiss Ephemeris ID 查表）。
pub fn daily_mean_motion(swe_planet_id: i32) -> Option<f64> {
    match swe_planet_id {
        0 => Some(0.9855609323563241),
        1 => Some(13.176135332820786),
        2 => Some(4.0923181),
        3 => Some(1.6021464),
        4 => Some(0.5240193),
        5 => Some(0.0830963),
        6 => Some(0.0334393),
        11 | -10 => Some(-0.05280146039251785),
        _ => None,
    }
}

/// Bhava DigBala 四向黄经区间（Nara/Jalachara/Chatushpada/Keeta）。
pub const NARA_RASI_LONGITUDES: [(f64, f64); 5] = [
    (60.0, 90.0),
    (150.0, 180.0),
    (180.0, 210.0),
    (240.0, 255.0),
    (300.0, 330.0),
];
pub const JALACHARA_RASI_LONGITUDES: [(f64, f64); 3] =
    [(90.0, 120.0), (285.0, 300.0), (330.0, 360.0)];
pub const CHATUSHPADA_RASIS: [(f64, f64); 5] = [
    (0.0, 30.0),
    (30.0, 60.0),
    (120.0, 150.0),
    (255.0, 270.0),
    (270.0, 285.0),
];
pub const KEETA_RASIS: [(f64, f64); 1] = [(210.0, 240.0)];

/// Ashtakavarga 星座乘数与行星乘数。
pub const ASHTAKAVARGA_RASIMANA_MULTIPLIERS: [i32; 12] = [7, 10, 8, 4, 10, 6, 7, 8, 9, 5, 11, 12];
pub const ASHTAKAVARGA_GRAHAMANA_MULTIPLIERS: [i32; 7] = [5, 5, 8, 5, 10, 7, 5];

/// Vimsopaka 评分阶梯与四套分盘权重表。
pub const VIMSOPAKA_BALA_SCORES: [i32; 5] = [5, 7, 10, 15, 18];

pub const SHADVARGA_AMSA_VIMSOPAKA: [(usize, f64); 6] =
    [(1, 6.0), (2, 2.0), (3, 4.0), (9, 5.0), (12, 2.0), (30, 1.0)];

pub const SAPTHAVARGA_AMSA_VIMSOPAKA: [(usize, f64); 7] = [
    (1, 5.0),
    (2, 2.0),
    (3, 3.0),
    (7, 1.0),
    (9, 2.5),
    (12, 4.5),
    (30, 2.0),
];

pub const DHASAVARGA_AMSA_VIMSOPAKA: [(usize, f64); 10] = [
    (1, 3.0),
    (2, 1.5),
    (3, 1.5),
    (7, 1.5),
    (9, 1.5),
    (10, 1.5),
    (12, 1.5),
    (16, 1.5),
    (30, 1.5),
    (60, 5.0),
];

pub const SHODHASA_VARGA_AMSA_VIMSOPAKA: [(usize, f64); 16] = [
    (1, 3.5),
    (2, 1.0),
    (3, 1.0),
    (4, 0.5),
    (7, 0.5),
    (9, 3.0),
    (10, 0.5),
    (12, 0.5),
    (16, 2.0),
    (20, 0.5),
    (24, 0.5),
    (27, 0.5),
    (30, 1.0),
    (40, 0.5),
    (45, 0.5),
    (60, 4.0),
];

/// Vimsottari 九星年限表（按顺序 Ketu..Mercury）。
pub const VIMSOTTARI_YEARS: [(usize, u32); 9] = [
    (8, 7),
    (5, 20),
    (0, 6),
    (1, 10),
    (2, 7),
    (7, 18),
    (4, 16),
    (6, 19),
    (3, 17),
];

/// Kalachakra 各星座年数（Ar..Pi）。
pub const KALACHAKRA_DHASA_DURATION: [u32; 12] = [7, 16, 9, 21, 5, 9, 16, 7, 10, 4, 4, 10];

/// Kalachakra 27 星宿四 Pada 对应星座起宿表。
pub const KALACHAKRA_NAVAMSA: [[usize; 4]; 27] = [
    [0, 1, 2, 3],
    [4, 5, 6, 7],
    [8, 9, 10, 11],
    [7, 6, 5, 3],
    [4, 2, 1, 0],
    [11, 10, 9, 8],
    [0, 1, 2, 3],
    [4, 5, 6, 7],
    [8, 9, 10, 11],
    [7, 6, 5, 3],
    [4, 2, 1, 0],
    [11, 10, 9, 8],
    [0, 1, 2, 3],
    [4, 5, 6, 7],
    [8, 9, 10, 11],
    [7, 6, 5, 3],
    [4, 2, 1, 0],
    [11, 10, 9, 8],
    [0, 1, 2, 3],
    [4, 5, 6, 7],
    [8, 9, 10, 11],
    [7, 6, 5, 3],
    [4, 2, 1, 0],
    [11, 10, 9, 8],
    [0, 1, 2, 3],
    [4, 5, 6, 7],
    [8, 9, 10, 11],
];

/// Narayana Dasa 常规推进序列（按起宫 0..11）。
pub const NARAYANA_NORMAL_PROGRESSION: [[usize; 12]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    [1, 8, 3, 10, 5, 0, 7, 2, 9, 4, 11, 6],
    [2, 10, 6, 5, 1, 9, 8, 4, 0, 11, 7, 3],
    [3, 2, 1, 0, 11, 10, 9, 8, 7, 6, 5, 4],
    [4, 9, 2, 7, 0, 5, 10, 3, 8, 1, 6, 11],
    [5, 9, 1, 2, 6, 10, 11, 3, 7, 8, 0, 4],
    [6, 7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5],
    [7, 2, 9, 4, 11, 6, 1, 8, 3, 10, 5, 0],
    [8, 4, 0, 11, 7, 3, 2, 10, 6, 5, 1, 9],
    [9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 11, 10],
    [10, 3, 8, 1, 6, 11, 4, 9, 2, 7, 0, 5],
    [11, 3, 7, 8, 0, 4, 5, 9, 1, 2, 6, 10],
];

/// Narayana Dasa 土星在起宫时的例外序列（顺行逐宫）。
pub const NARAYANA_SATURN_EXCEPTION_PROGRESSION: [[usize; 12]; 12] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
    [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0],
    [2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1],
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2],
    [4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2, 3],
    [5, 6, 7, 8, 9, 10, 11, 0, 1, 2, 3, 4],
    [6, 7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5],
    [7, 8, 9, 10, 11, 0, 1, 2, 3, 4, 5, 6],
    [8, 9, 10, 11, 0, 1, 2, 3, 4, 5, 6, 7],
    [9, 10, 11, 0, 1, 2, 3, 4, 5, 6, 7, 8],
    [10, 11, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
    [11, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
];

/// Narayana Dasa 计都在起宫时的例外序列（反向推进）。
pub const NARAYANA_KETU_EXCEPTION_PROGRESSION: [[usize; 12]; 12] = [
    [0, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1],
    [1, 6, 11, 4, 9, 2, 7, 0, 5, 10, 3, 8],
    [2, 6, 10, 11, 3, 7, 8, 0, 4, 5, 9, 1],
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 1, 2],
    [4, 11, 6, 1, 8, 3, 10, 5, 0, 7, 2, 9],
    [5, 1, 9, 8, 4, 0, 11, 7, 3, 2, 10, 6],
    [6, 5, 4, 3, 2, 1, 0, 11, 10, 9, 8, 7],
    [7, 0, 5, 10, 3, 8, 1, 6, 11, 4, 9, 2],
    [8, 0, 4, 5, 9, 1, 2, 6, 10, 11, 3, 7],
    [9, 10, 11, 0, 1, 2, 3, 4, 5, 6, 7, 8],
    [10, 5, 0, 7, 2, 9, 4, 11, 6, 1, 8, 3],
    [11, 7, 3, 2, 10, 6, 5, 1, 9, 8, 4, 0],
];

/// 大运年长定义枚举（编号与 JHora / PyJHora 合约对齐）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum DhasaYearDuration {
    MeanSiderealYear = 1,
    TrueSiderealYear = 2,
    MeanTropicalYear = 3,
    TrueTropicalYear = 4,
    SavanaYear = 5,
    MeanLunarYear = 6,
    TrueLunarYear = 7,
    GregorianYear = 8,
}

impl DhasaYearDuration {
    pub fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::MeanSiderealYear),
            2 => Some(Self::TrueSiderealYear),
            3 => Some(Self::MeanTropicalYear),
            4 => Some(Self::TrueTropicalYear),
            5 => Some(Self::SavanaYear),
            6 => Some(Self::MeanLunarYear),
            7 => Some(Self::TrueLunarYear),
            8 => Some(Self::GregorianYear),
            _ => None,
        }
    }
}

/// 大运展开层级。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum MahaDhasaDepth {
    MahaDhasaOnly = 1,
    Antara = 2,
    Pratyantara = 3,
    Sookshma = 4,
    Prana = 5,
    Deha = 6,
}

/// Drig Dasa 算法变体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i32)]
pub enum DrigType {
    PvrPaper = 1,
    PvrBook = 2,
}
