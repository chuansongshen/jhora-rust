//! `jhora-core` 统一错误定义。

use thiserror::Error;

/// 排盘核心错误类型，区分输入校验、配置文件、星历配置与计算异常。
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("{0}")]
    Validation(String),

    #[error("Configuration file not found: {0}")]
    ConfigNotFound(String),

    #[error("{0}")]
    ConfigLoad(String),

    #[error("{0}")]
    EphemerisConfig(String),

    #[error("{0}")]
    Calculation(String),
}

impl From<ephemeris::EphemerisError> for CoreError {
    fn from(err: ephemeris::EphemerisError) -> Self {
        Self::Calculation(err.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;
