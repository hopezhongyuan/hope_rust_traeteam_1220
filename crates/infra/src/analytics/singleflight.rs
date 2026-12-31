//! 2-4 分析接口同键在途请求合并（single-flight）。
//!
//! 合并键 = 接口 + 全部归一化参数 + effective scope + actor（见 `super::merge_key_for`）。
//! 只合并**同一进程、同一 `AnalyticsService` 实例内**的在途回源；不写缓存、不落库、
//! 不引入分布式锁、不跨实例协调。
//!
//! 缓存 key / TTL / 降级口径保持现状：领跑者执行**原有回源块**（含既有降级路径），
//! 等待方只复用领跑者的**同一份结果**（成功、既有降级响应或同一错误），
//! 不返回空数据、不返回旧值、不新增错误路径。

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use shop_domain::product::AppError;
use tokio::sync::watch;

/// 等待方最多接管次数：仅领跑者放弃（`Abandoned`）后重新登记一次，超出后直接自行回源，避免活锁。
const MAX_TAKEOVERS: usize = 1;

/// 等待方在途等待的额外余量（毫秒）：等待上限 = 查询超时 + 200ms。
pub(crate) const WAIT_MARGIN_MS: u64 = 200;

/// 领跑者回源结果（成功 / 既有降级响应 / 错误）的共享句柄，按具体响应类型 downcast。
type SharedResult = Arc<dyn Any + Send + Sync>;

#[derive(Debug, Clone)]
enum FlightState {
    Pending,
    Done(SharedResult),
    /// 领跑者 panic / 被取消 / 未发布结果就结束。
    Abandoned,
}

struct Flight {
    tx: watch::Sender<FlightState>,
}

enum Role<'a> {
    Leader(LeaderGuard<'a>),
    Waiter(Arc<Flight>, watch::Receiver<FlightState>),
}

/// 领跑者守卫：正常结束时 `finish` 发布结果；被取消 / panic / 提前返回时由 `Drop`
/// 释放等待方并清理在途登记，保证不会永久挂住。
struct LeaderGuard<'a> {
    flights: &'a SingleFlight,
    key: String,
    flight: Arc<Flight>,
    published: bool,
}

impl LeaderGuard<'_> {
    /// 领跑者完成回源：先移除在途登记（后续请求可重新回源），再把同一份结果广播给已登记等待方。
    fn finish(mut self, shared: SharedResult) {
        self.flights.remove(&self.key, &self.flight);
        let _ = self.flight.tx.send(FlightState::Done(shared));
        self.published = true;
    }
}

impl<'a> Drop for LeaderGuard<'a> {
    fn drop(&mut self) {
        if !self.published {
            self.flights.remove(&self.key, &self.flight);
            let _ = self.flight.tx.send(FlightState::Abandoned);
        }
    }
}

/// 进程内在途登记表；条目只在在途期间存在，完成或放弃即移除。
pub(crate) struct SingleFlight {
    map: Mutex<HashMap<String, Arc<Flight>>>,
}

impl Default for SingleFlight {
    fn default() -> Self {
        Self {
            map: Mutex::new(HashMap::new()),
        }
    }
}

impl SingleFlight {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<Flight>>> {
        // 领跑者 panic 不会在持锁期间发生（锁内不做回源），这里仍兜底避免 PoisonError 扩散。
        self.map.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// 登记或加入在途请求：返回领跑者守卫或等待方订阅。
    fn acquire(&self, key: &str) -> Role<'_> {
        let mut guard = self.lock();
        if let Some(existing) = guard.get(key) {
            let rx = existing.tx.subscribe();
            return Role::Waiter(existing.clone(), rx);
        }
        let (tx, _rx) = watch::channel(FlightState::Pending);
        let flight = Arc::new(Flight { tx });
        guard.insert(key.to_string(), flight.clone());
        Role::Leader(LeaderGuard {
            flights: self,
            key: key.to_string(),
            flight,
            published: false,
        })
    }

    /// 仅当登记的仍是同一个 flight 时移除，避免误删同键的新在途登记。
    fn remove(&self, key: &str, flight: &Arc<Flight>) {
        let mut guard = self.lock();
        if let Some(current) = guard.get(key) {
            if Arc::ptr_eq(current, flight) {
                guard.remove(key);
            }
        }
    }

    /// 当前在途登记条数（测试断言无泄漏用）。
    pub(crate) fn len(&self) -> usize {
        self.lock().len()
    }
}

/// 等待方：等到终态（`Done` / `Abandoned`）为止；发送端全部消失视为 `Abandoned`。
async fn wait_terminal(rx: &mut watch::Receiver<FlightState>) -> FlightState {
    loop {
        {
            let guard = rx.borrow();
            if !matches!(*guard, FlightState::Pending) {
                return (*guard).clone();
            }
        }
        if rx.changed().await.is_err() {
            return FlightState::Abandoned;
        }
    }
}

/// 同键在途合并入口。
///
/// - 领跑者执行 `compute`（原有回源块，含既有降级），并把**同一份结果**共享给等待方；
/// - 等待方在 `wait_timeout` 内等待：**等待超时立即自行 `compute()` 回源且不重新登记**，
///   不再开始下一轮等待；仅领跑者放弃（`Abandoned`）时最多接管 `MAX_TAKEOVERS` 次，
///   超出后直接自行回源（走原有降级逻辑），**不返回空数据或旧值**；
/// - 领跑者 panic / 被取消时由 `LeaderGuard::drop` 释放等待方并清理登记。
pub(crate) async fn coalesce<T, F, Fut>(
    flights: &SingleFlight,
    key: &str,
    wait_timeout: Duration,
    compute: F,
) -> Result<T, AppError>
where
    T: Clone + Send + Sync + 'static,
    F: Fn() -> Fut,
    Fut: Future<Output = Result<T, AppError>>,
{
    let mut takeovers = 0usize;
    loop {
        match flights.acquire(key) {
            Role::Leader(guard) => {
                // 领跑者回源；若此处 panic / 被取消，guard 在 unwind / drop 中释放等待方。
                let result = compute().await;
                let out = result.clone();
                guard.finish(Arc::new(result));
                return out;
            }
            Role::Waiter(flight, mut rx) => {
                let outcome = tokio::time::timeout(wait_timeout, wait_terminal(&mut rx)).await;
                drop(flight);
                match outcome {
                    Ok(FlightState::Done(shared)) => {
                        if let Ok(arc) = shared.downcast::<Result<T, AppError>>() {
                            return (*arc).clone();
                        }
                        // 类型不符（当前合并键不会发生）：直接自行回源，不再等待。
                        return compute().await;
                    }
                    // 等待超时：立即自行回源，不重新登记、不再等下一轮。
                    Err(_) | Ok(FlightState::Pending) => return compute().await,
                    // 仅领跑者放弃时允许接管，上限 MAX_TAKEOVERS。
                    Ok(FlightState::Abandoned) => {
                        if takeovers >= MAX_TAKEOVERS {
                            return compute().await;
                        }
                        takeovers += 1;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering};

    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Payload {
        value: u64,
    }

    fn payload(value: u64) -> Result<Payload, AppError> {
        Ok(Payload { value })
    }

    #[tokio::test]
    async fn leader_result_is_shared_with_waiters() {
        let flights = SingleFlight::default();
        let guard = match flights.acquire("k") {
            Role::Leader(guard) => guard,
            Role::Waiter(..) => panic!("expected leader"),
        };
        let (_flight, mut rx) = match flights.acquire("k") {
            Role::Waiter(flight, rx) => (flight, rx),
            Role::Leader(_) => panic!("expected waiter"),
        };
        assert_eq!(flights.len(), 1);

        guard.finish(Arc::new(payload(7)));

        let state = wait_terminal(&mut rx).await;
        match state {
            FlightState::Done(shared) => {
                let arc = match shared.downcast::<Result<Payload, AppError>>() {
                    Ok(arc) => arc,
                    Err(_) => panic!("downcast failed"),
                };
                match &*arc {
                    Ok(value) => assert_eq!(value.value, 7),
                    Err(_) => panic!("unexpected error"),
                }
            }
            _ => panic!("expected Done"),
        }
        assert_eq!(flights.len(), 0, "完成后在途登记必须清空");
    }

    #[tokio::test]
    async fn different_keys_do_not_share() {
        let flights = SingleFlight::default();
        let a = flights.acquire("a");
        let b = flights.acquire("b");
        assert!(matches!(a, Role::Leader(_)));
        assert!(matches!(b, Role::Leader(_)));
        assert_eq!(flights.len(), 2);
        drop(a);
        drop(b);
        assert_eq!(flights.len(), 0);
    }

    #[tokio::test]
    async fn leader_error_is_propagated_to_all_waiters() {
        let flights = SingleFlight::default();
        let guard = match flights.acquire("k") {
            Role::Leader(guard) => guard,
            Role::Waiter(..) => panic!("expected leader"),
        };
        let mut waiters = Vec::new();
        for _ in 0..4 {
            match flights.acquire("k") {
                Role::Waiter(_flight, rx) => waiters.push(rx),
                Role::Leader(_) => panic!("expected waiter"),
            }
        }

        guard.finish(Arc::new(Err::<Payload, AppError>(AppError::internal(
            "boom",
        ))));

        for mut rx in waiters {
            let state = wait_terminal(&mut rx).await;
            match state {
                FlightState::Done(shared) => {
                    let arc = match shared.downcast::<Result<Payload, AppError>>() {
                        Ok(arc) => arc,
                        Err(_) => panic!("downcast failed"),
                    };
                    match &*arc {
                        Err(err) => assert_eq!(err.message, "boom"),
                        Ok(_) => panic!("expected error"),
                    }
                }
                _ => panic!("expected Done"),
            }
        }
        assert_eq!(flights.len(), 0);
    }

    #[tokio::test]
    async fn leader_cancelled_releases_waiters_and_clears_registry() {
        let flights = Arc::new(SingleFlight::default());
        let (registered_tx, registered_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let leader = {
            let flights = flights.clone();
            tokio::spawn(async move {
                let guard = match flights.acquire("k") {
                    Role::Leader(guard) => guard,
                    Role::Waiter(..) => panic!("expected leader"),
                };
                let _ = registered_tx.send(());
                let _ = release_rx.await;
                // 模拟客户端断开：future 被取消时 guard 随之 drop。
                drop(guard);
            })
        };

        registered_rx.await.unwrap();
        let (_flight, mut rx) = match flights.acquire("k") {
            Role::Waiter(flight, rx) => (flight, rx),
            Role::Leader(_) => panic!("expected waiter"),
        };
        let _ = release_tx.send(());
        leader.await.unwrap();

        let state = wait_terminal(&mut rx).await;
        assert!(matches!(state, FlightState::Abandoned));
        assert_eq!(flights.len(), 0, "领跑者被取消后登记必须清空");
    }

    #[tokio::test]
    async fn leader_panic_releases_waiters_and_clears_registry() {
        let flights = Arc::new(SingleFlight::default());
        let (registered_tx, registered_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
        let leader = {
            let flights = flights.clone();
            tokio::spawn(async move {
                let _guard = match flights.acquire("k") {
                    Role::Leader(guard) => guard,
                    Role::Waiter(..) => panic!("expected leader"),
                };
                let _ = registered_tx.send(());
                let _ = release_rx.await;
                panic!("leader boom");
            })
        };

        registered_rx.await.unwrap();
        let (_flight, mut rx) = match flights.acquire("k") {
            Role::Waiter(flight, rx) => (flight, rx),
            Role::Leader(_) => panic!("expected waiter"),
        };
        let _ = release_tx.send(());
        assert!(leader.await.is_err(), "领跑者应以 panic 结束");

        let state = wait_terminal(&mut rx).await;
        assert!(matches!(state, FlightState::Abandoned));
        assert_eq!(flights.len(), 0, "领跑者 panic 后登记必须清空");
    }

    #[tokio::test]
    async fn waiter_timeout_falls_back_to_own_compute_without_leak() {
        let flights = SingleFlight::default();
        // 手工占住一个永不完成的领跑者，等待方必然超时。
        let leader_guard = match flights.acquire("k") {
            Role::Leader(guard) => guard,
            Role::Waiter(..) => panic!("expected leader"),
        };
        let calls = Arc::new(AtomicUsize::new(0));

        let out = coalesce(&flights, "k", Duration::from_millis(50), || {
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, AtomicOrdering::SeqCst);
                payload(3)
            }
        })
        .await
        .unwrap();

        assert_eq!(out.value, 3, "超时后必须自行回源，不得返回空数据或旧值");
        assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(flights.len(), 1, "等待方自行回源不登记，条目仍属原领跑者");
        drop(leader_guard);
        assert_eq!(flights.len(), 0);
    }

    /// P1 回归：等待超时后必须立即自行回源（单轮等待），不得重新登记再等一整轮。
    #[tokio::test]
    async fn waiter_timeout_computes_after_single_wait_round() {
        let flights = SingleFlight::default();
        let wait_timeout = Duration::from_millis(200);
        // 手工占住一个永不完成的领跑者，等待方必然超时。
        let leader_guard = match flights.acquire("k") {
            Role::Leader(guard) => guard,
            Role::Waiter(..) => panic!("expected leader"),
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let compute_at_ms = Arc::new(AtomicU64::new(u64::MAX));
        let started = std::time::Instant::now();

        let out = coalesce(&flights, "k", wait_timeout, || {
            let calls = calls.clone();
            let compute_at_ms = compute_at_ms.clone();
            async move {
                compute_at_ms.store(started.elapsed().as_millis() as u64, AtomicOrdering::SeqCst);
                calls.fetch_add(1, AtomicOrdering::SeqCst);
                payload(9)
            }
        })
        .await
        .unwrap();

        let compute_at = compute_at_ms.load(AtomicOrdering::SeqCst);
        let wait_ms = wait_timeout.as_millis() as u64;
        println!("waiter_timeout_compute_at_ms={compute_at} wait_timeout_ms={wait_ms}");
        // 单轮：回源起点 ≈ 1×wait_timeout；旧实现重新登记再等一轮 ≈ 2×wait_timeout。
        assert!(
            compute_at < wait_ms * 3 / 2,
            "等待超时后应立即自行回源（单轮等待），实际回源起点 {compute_at}ms，wait_timeout={wait_ms}ms"
        );
        assert!(
            compute_at + 5 >= wait_ms,
            "回源起点不得早于等待超时：{compute_at}ms / wait_timeout={wait_ms}ms"
        );
        assert_eq!(out.value, 9, "超时后必须自行回源并返回自己的计算结果");
        assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(
            flights.len(),
            1,
            "超时后自行回源不重新登记，条目仍属原领跑者"
        );
        drop(leader_guard);
        assert_eq!(flights.len(), 0);
    }

    #[tokio::test]
    async fn coalesce_runs_compute_once_without_contention() {
        let flights = SingleFlight::default();
        let calls = Arc::new(AtomicUsize::new(0));

        let out = coalesce(&flights, "k", Duration::from_secs(1), || {
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, AtomicOrdering::SeqCst);
                payload(5)
            }
        })
        .await
        .unwrap();

        assert_eq!(out.value, 5);
        assert_eq!(calls.load(AtomicOrdering::SeqCst), 1);
        assert_eq!(flights.len(), 0, "完成后在途登记必须清空");
    }
}
