//! 03 订单模块领域模型、校验规则、状态与外部契约。

pub mod gateway;
pub mod model;
pub mod validation;

pub use gateway::*;
pub use model::*;
pub use validation::*;
