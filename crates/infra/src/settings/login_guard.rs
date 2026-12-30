//! 登录 Argon2id 校验并发保护（D5-A）。
//!
//! 只包住密码校验这一段：全局最多 [`LOGIN_VERIFY_PERMITS`] 个并发校验，
//! 超出者最多排队 [`LOGIN_VERIFY_WAIT_MS`] 毫秒；排队超时返回 429 `LOGIN_BUSY`。
//! 名额以 `OwnedSemaphorePermit` 形式交给阻塞任务持有，成功、失败、超时与 panic
//! 各路径均由 RAII 在阻塞任务结束时归还，不影响其它接口，也不按账号做额外限制。

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use serde_json::json;
use shop_domain::product::AppError;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// 全局同时执行的 Argon2id 校验上限。
pub const LOGIN_VERIFY_PERMITS: usize = 4;
/// 排队等待名额的最长时间（毫秒），超时返回 429 `LOGIN_BUSY`。
pub const LOGIN_VERIFY_WAIT_MS: u64 = 300;

/// 进程级登录校验闸门。
pub struct LoginVerifyGate {
    semaphore: Arc<Semaphore>,
    wait: Duration,
}

impl LoginVerifyGate {
    pub fn new(permits: usize, wait: Duration) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(permits)),
            wait,
        }
    }

    pub fn semaphore(&self) -> Arc<Semaphore> {
        self.semaphore.clone()
    }

    /// 排队取名额：等待窗口内拿到名额返回许可，否则返回 429 `LOGIN_BUSY`。
    /// 未拿到名额时不存在需要归还的许可；信号量被关闭同样按繁忙处理。
    pub async fn acquire(&self) -> Result<OwnedSemaphorePermit, AppError> {
        match tokio::time::timeout(self.wait, self.semaphore.clone().acquire_owned()).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(_)) | Err(_) => Err(busy_error()),
        }
    }
}

fn busy_error() -> AppError {
    AppError::too_many_requests(
        "LOGIN_BUSY",
        format!(
            "登录请求过多，请稍后重试（最多 {LOGIN_VERIFY_PERMITS} 个并发密码校验，排队 {LOGIN_VERIFY_WAIT_MS}ms）"
        ),
    )
    .with_details(json!({
        "limit": LOGIN_VERIFY_PERMITS,
        "wait_ms": LOGIN_VERIFY_WAIT_MS,
    }))
}

static GLOBAL_GATE: LazyLock<LoginVerifyGate> = LazyLock::new(|| {
    LoginVerifyGate::new(
        LOGIN_VERIFY_PERMITS,
        Duration::from_millis(LOGIN_VERIFY_WAIT_MS),
    )
});

/// 全局闸门（进程内所有 `SettingsService` 实例共用）。
pub fn global_gate() -> &'static LoginVerifyGate {
    &GLOBAL_GATE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gate_limits_concurrency_to_permits_and_times_out() {
        let gate = LoginVerifyGate::new(
            LOGIN_VERIFY_PERMITS,
            Duration::from_millis(LOGIN_VERIFY_WAIT_MS),
        );
        let mut held = Vec::new();
        for _ in 0..LOGIN_VERIFY_PERMITS {
            held.push(gate.acquire().await.expect("permit within limit"));
        }
        assert_eq!(gate.semaphore().available_permits(), 0);

        let started = std::time::Instant::now();
        let err = gate
            .acquire()
            .await
            .expect_err("5th permit must be rejected");
        let elapsed = started.elapsed();
        assert_eq!(err.code, "LOGIN_BUSY");
        assert_eq!(err.kind, shop_domain::product::ErrorKind::TooManyRequests);
        assert!(
            elapsed >= Duration::from_millis(LOGIN_VERIFY_WAIT_MS),
            "must wait the full queue window: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(LOGIN_VERIFY_WAIT_MS + 1_000),
            "must not wait far beyond the queue window: {elapsed:?}"
        );

        drop(held);
        assert_eq!(gate.semaphore().available_permits(), LOGIN_VERIFY_PERMITS);
        let permit = gate
            .acquire()
            .await
            .expect("permit returned after release");
        drop(permit);
    }

    #[tokio::test]
    async fn gate_returns_permit_on_panic_path() {
        let gate = Arc::new(LoginVerifyGate::new(
            1,
            Duration::from_millis(LOGIN_VERIFY_WAIT_MS),
        ));
        let permit = gate.acquire().await.expect("first permit");
        let gate_for_task = gate.clone();
        let joined = tokio::spawn(async move {
            let _permit = permit;
            panic!("simulated verification panic");
        })
        .await;
        assert!(joined.is_err(), "task must panic");
        assert_eq!(gate_for_task.semaphore().available_permits(), 1);
        let permit = gate_for_task
            .acquire()
            .await
            .expect("permit returned after panic");
        drop(permit);
    }

    #[tokio::test]
    async fn gate_grants_permit_to_queued_waiter_within_window() {
        let gate = Arc::new(LoginVerifyGate::new(
            1,
            Duration::from_millis(LOGIN_VERIFY_WAIT_MS),
        ));
        let first = gate.acquire().await.expect("first permit");
        let gate_for_waiter = gate.clone();
        let waiter = tokio::spawn(async move { gate_for_waiter.acquire().await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        drop(first);
        let permit = waiter
            .await
            .expect("join")
            .expect("queued waiter gets permit");
        drop(permit);
        assert_eq!(gate.semaphore().available_permits(), 1);
    }
}
