//! 01 商品模块领域模型、校验规则与外部契约适配 trait。

pub mod dto;
pub mod error;
pub mod gateway;
pub mod validation;

pub use dto::*;
pub use error::{AppError, ErrorKind};
pub use gateway::*;
pub use validation::*;
