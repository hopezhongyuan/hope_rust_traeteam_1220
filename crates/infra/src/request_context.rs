//! 请求上下文传递：HTTP 层统一解析 `RequestMeta` 并注入当前异步任务，
//! 供统一操作日志网关落库 `ip/user_agent/request_id`。

use std::future::Future;

use shop_domain::settings::RequestMeta;

tokio::task_local! {
    static REQUEST_META: RequestMeta;
}

/// 在当前异步任务内绑定请求上下文；任务结束后自动恢复，不跨请求泄漏。
pub async fn scope_request_meta<F>(meta: RequestMeta, future: F) -> F::Output
where
    F: Future,
{
    REQUEST_META.scope(meta, future).await
}

/// 读取当前异步任务的请求上下文；定时任务、后台 worker 等无请求场景返回 `None`。
pub fn current_request_meta() -> Option<RequestMeta> {
    REQUEST_META.try_with(|meta| meta.clone()).ok()
}
