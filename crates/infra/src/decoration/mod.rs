//! 06 装修模块基础设施：页面/区块/版本、导航、主题、店铺信息、条款与同意记录。

pub mod service;
pub mod terms;

pub use service::{DecorationService, DecorationServiceDeps};
pub use terms::{
    apply_login_terms, ensure_terms_accepted, ensure_terms_accepted_on, load_current_terms_meta,
    pending_terms_for_user, CurrentTermsMeta,
};
