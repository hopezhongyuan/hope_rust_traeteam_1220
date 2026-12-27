//! 06 装修缓存适配：Redis（RESP 轻量客户端）与测试用内存实现。
//! 缓存只作为读加速，不作为唯一数据源；Redis 不可用时调用方降级直读数据库。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use shop_domain::decoration::DecorationCache;

const REDIS_TIMEOUT: Duration = Duration::from_millis(400);

#[derive(Debug, Clone)]
struct RedisTarget {
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
    db: i64,
}

/// 校验 `REDIS_URL` 格式是否可被 `RedisTarget` 解析（`redis://` 协议、非空主机与合法端口）。
pub fn is_valid_redis_url(url: &str) -> bool {
    if url.contains('<') || url.contains('>') {
        return false;
    }
    RedisTarget::parse(url).is_some()
}

impl RedisTarget {
    fn parse(url: &str) -> Option<Self> {
        let trimmed = url.trim();
        let rest = trimmed.strip_prefix("redis://")?;
        let (auth, rest) = match rest.rsplit_once('@') {
            Some((auth, rest)) => (Some(auth), rest),
            None => (None, rest),
        };
        let (host_port, db_part) = match rest.split_once('/') {
            Some((hp, db)) => (hp, Some(db)),
            None => (rest, None),
        };
        if host_port.is_empty() {
            return None;
        }
        let (host, port) = match host_port.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().ok()?),
            None => (host_port.to_string(), 6379),
        };
        let (username, password) = match auth {
            Some(auth) if auth.contains(':') => {
                let (u, p) = auth.split_once(':').unwrap_or(("", auth));
                let user = if u.is_empty() {
                    None
                } else {
                    Some(u.to_string())
                };
                (user, Some(p.to_string()))
            }
            Some(auth) if !auth.is_empty() => (None, Some(auth.to_string())),
            _ => (None, None),
        };
        let db = db_part
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0);
        Some(Self {
            host,
            port,
            username,
            password,
            db,
        })
    }
}

/// Redis 缓存适配；未配置 REDIS_URL 时所有操作返回错误，由业务降级直读数据库。
#[derive(Debug, Clone, Default)]
pub struct RedisCache {
    target: Option<RedisTarget>,
}

impl RedisCache {
    pub fn from_env() -> Self {
        let target = std::env::var("REDIS_URL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .and_then(|value| RedisTarget::parse(&value));
        Self { target }
    }

    pub fn from_url(url: &str) -> Self {
        Self {
            target: RedisTarget::parse(url),
        }
    }

    pub fn is_configured(&self) -> bool {
        self.target.is_some()
    }

    async fn command(&self, args: &[&str]) -> Result<Option<String>, String> {
        let Some(target) = self.target.as_ref() else {
            return Err("redis not configured".to_string());
        };
        tokio::time::timeout(REDIS_TIMEOUT, self.command_inner(target, args))
            .await
            .map_err(|_| "redis timeout".to_string())?
    }

    async fn command_inner(
        &self,
        target: &RedisTarget,
        args: &[&str],
    ) -> Result<Option<String>, String> {
        let stream = TcpStream::connect((target.host.as_str(), target.port))
            .await
            .map_err(|err| format!("redis connect: {err}"))?;
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);

        if let Some(password) = target.password.as_deref() {
            let auth_ok = match target.username.as_deref() {
                Some(user) => {
                    send_and_read(&mut reader, &mut write_half, &["AUTH", user, password]).await?
                }
                None => send_and_read(&mut reader, &mut write_half, &["AUTH", password]).await?,
            };
            if auth_ok.is_none() {
                return Err("redis auth failed".to_string());
            }
        }
        if target.db > 0 {
            let db = target.db.to_string();
            send_and_read(&mut reader, &mut write_half, &["SELECT", &db]).await?;
        }
        let response = send_and_read(&mut reader, &mut write_half, args).await?;
        Ok(response)
    }
}

async fn send_and_read(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    args: &[&str],
) -> Result<Option<String>, String> {
    writer
        .write_all(encode_command(args).as_bytes())
        .await
        .map_err(|err| format!("redis write: {err}"))?;
    writer.flush().await.ok();
    read_response(reader).await
}

pub fn encode_command(args: &[&str]) -> String {
    let mut out = format!("*{}\r\n", args.len());
    for arg in args {
        out.push_str(&format!("${}\r\n{}\r\n", arg.len(), arg));
    }
    out
}

async fn read_response(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> Result<Option<String>, String> {
    let prefix = reader
        .read_u8()
        .await
        .map_err(|err| format!("redis read: {err}"))?;
    match prefix {
        b'+' => {
            let line = read_line(reader).await?;
            Ok(Some(line))
        }
        b':' => {
            let line = read_line(reader).await?;
            Ok(Some(line))
        }
        b'-' => {
            let line = read_line(reader).await?;
            Err(format!("redis error: {line}"))
        }
        b'$' => {
            let len_line = read_line(reader).await?;
            let len: i64 = len_line
                .parse()
                .map_err(|_| format!("redis bulk length invalid: {len_line}"))?;
            if len < 0 {
                return Ok(None);
            }
            let mut buf = vec![0u8; len as usize + 2];
            reader
                .read_exact(&mut buf)
                .await
                .map_err(|err| format!("redis bulk read: {err}"))?;
            buf.truncate(len as usize);
            Ok(Some(String::from_utf8_lossy(&buf).to_string()))
        }
        b'*' => {
            let count_line = read_line(reader).await?;
            let count: i64 = count_line
                .parse()
                .map_err(|_| format!("redis array length invalid: {count_line}"))?;
            for _ in 0..count.max(0) {
                let inner_prefix = reader
                    .read_u8()
                    .await
                    .map_err(|err| format!("redis array read: {err}"))?;
                match inner_prefix {
                    b'+' | b':' | b'-' => {
                        let _ = read_line(reader).await?;
                    }
                    b'$' => {
                        let len_line = read_line(reader).await?;
                        let len: i64 = len_line.parse().unwrap_or(-1);
                        if len >= 0 {
                            let mut buf = vec![0u8; len as usize + 2];
                            reader
                                .read_exact(&mut buf)
                                .await
                                .map_err(|err| format!("redis array bulk read: {err}"))?;
                        }
                    }
                    _ => {}
                }
            }
            Ok(Some(String::new()))
        }
        other => Err(format!("redis unexpected prefix: {other}")),
    }
}

async fn read_line(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> Result<String, String> {
    let mut line = String::new();
    let read = reader
        .read_line(&mut line)
        .await
        .map_err(|err| format!("redis line: {err}"))?;
    if read == 0 {
        return Err("redis connection closed".to_string());
    }
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(line)
}

#[async_trait]
impl DecorationCache for RedisCache {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        self.command(&["GET", key]).await
    }

    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String> {
        let ttl = ttl_seconds.max(1).to_string();
        self.command(&["SET", key, value, "EX", &ttl])
            .await
            .map(|_| ())
    }

    async fn del(&self, keys: &[String]) -> Result<(), String> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut args: Vec<&str> = Vec::with_capacity(keys.len() + 1);
        args.push("DEL");
        for key in keys {
            args.push(key.as_str());
        }
        self.command(&args).await.map(|_| ())
    }
}

/// 未配置 Redis 时的空实现：读永远未命中，写静默忽略，保证缓存永不阻断业务。
#[derive(Debug, Clone, Default)]
pub struct NoopCache;

#[async_trait]
impl DecorationCache for NoopCache {
    async fn get(&self, _key: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    async fn set(&self, _key: &str, _value: &str, _ttl_seconds: u64) -> Result<(), String> {
        Ok(())
    }

    async fn del(&self, _keys: &[String]) -> Result<(), String> {
        Ok(())
    }
}

/// 进程内缓存：用于单元/集成测试观察命中、失效、过期与故障降级。
#[derive(Debug, Default)]
pub struct MemoryCache {
    entries: Mutex<HashMap<String, (String, Option<Instant>)>>,
    hits: AtomicU64,
    misses: AtomicU64,
    sets: AtomicU64,
    deletes: AtomicU64,
}

impl MemoryCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_raw(&self, key: &str, value: &str) {
        self.entries
            .lock()
            .unwrap()
            .insert(key.to_string(), (value.to_string(), None));
    }

    pub fn get_raw(&self, key: &str) -> Option<String> {
        let guard = self.entries.lock().unwrap();
        guard.get(key).map(|(v, _)| v.clone())
    }

    pub fn hits(&self) -> u64 {
        self.hits.load(Ordering::SeqCst)
    }

    pub fn misses(&self) -> u64 {
        self.misses.load(Ordering::SeqCst)
    }

    pub fn sets(&self) -> u64 {
        self.sets.load(Ordering::SeqCst)
    }

    pub fn deletes(&self) -> u64 {
        self.deletes.load(Ordering::SeqCst)
    }

    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }
}

impl Clone for MemoryCache {
    fn clone(&self) -> Self {
        Self {
            entries: Mutex::new(self.entries.lock().unwrap().clone()),
            hits: AtomicU64::new(self.hits.load(Ordering::SeqCst)),
            misses: AtomicU64::new(self.misses.load(Ordering::SeqCst)),
            sets: AtomicU64::new(self.sets.load(Ordering::SeqCst)),
            deletes: AtomicU64::new(self.deletes.load(Ordering::SeqCst)),
        }
    }
}

#[async_trait]
impl DecorationCache for MemoryCache {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        let mut guard = self.entries.lock().unwrap();
        if let Some((value, expires_at)) = guard.get(key) {
            if let Some(expires_at) = expires_at {
                if Instant::now() >= *expires_at {
                    guard.remove(key);
                    self.misses.fetch_add(1, Ordering::SeqCst);
                    return Ok(None);
                }
            }
            self.hits.fetch_add(1, Ordering::SeqCst);
            return Ok(Some(value.clone()));
        }
        self.misses.fetch_add(1, Ordering::SeqCst);
        Ok(None)
    }

    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String> {
        self.sets.fetch_add(1, Ordering::SeqCst);
        let expires_at = if ttl_seconds == 0 {
            None
        } else {
            Some(Instant::now() + Duration::from_secs(ttl_seconds))
        };
        self.entries
            .lock()
            .unwrap()
            .insert(key.to_string(), (value.to_string(), expires_at));
        Ok(())
    }

    async fn del(&self, keys: &[String]) -> Result<(), String> {
        let mut guard = self.entries.lock().unwrap();
        for key in keys {
            if guard.remove(key).is_some() {
                self.deletes.fetch_add(1, Ordering::SeqCst);
            }
        }
        Ok(())
    }
}

#[async_trait]
impl shop_domain::analytics::AnalyticsCache for RedisCache {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        <Self as DecorationCache>::get(self, key).await
    }

    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String> {
        <Self as DecorationCache>::set(self, key, value, ttl_seconds).await
    }

    async fn del(&self, keys: &[String]) -> Result<(), String> {
        <Self as DecorationCache>::del(self, keys).await
    }
}

#[async_trait]
impl shop_domain::analytics::AnalyticsCache for NoopCache {
    async fn get(&self, _key: &str) -> Result<Option<String>, String> {
        Ok(None)
    }

    async fn set(&self, _key: &str, _value: &str, _ttl_seconds: u64) -> Result<(), String> {
        Ok(())
    }

    async fn del(&self, _keys: &[String]) -> Result<(), String> {
        Ok(())
    }
}

#[async_trait]
impl shop_domain::analytics::AnalyticsCache for MemoryCache {
    async fn get(&self, key: &str) -> Result<Option<String>, String> {
        <Self as DecorationCache>::get(self, key).await
    }

    async fn set(&self, key: &str, value: &str, ttl_seconds: u64) -> Result<(), String> {
        <Self as DecorationCache>::set(self, key, value, ttl_seconds).await
    }

    async fn del(&self, keys: &[String]) -> Result<(), String> {
        <Self as DecorationCache>::del(self, keys).await
    }
}

pub fn cache_from_env() -> std::sync::Arc<dyn DecorationCache> {
    let redis = RedisCache::from_env();
    if redis.is_configured() {
        std::sync::Arc::new(redis)
    } else {
        std::sync::Arc::new(NoopCache)
    }
}

pub fn analytics_cache_from_env() -> std::sync::Arc<dyn shop_domain::analytics::AnalyticsCache> {
    let redis = RedisCache::from_env();
    if redis.is_configured() {
        std::sync::Arc::new(redis)
    } else {
        std::sync::Arc::new(NoopCache)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redis_target_parses_url_with_auth_and_db() {
        let target = RedisTarget::parse("redis://user:pass@127.0.0.1:6380/2").unwrap();
        assert_eq!(target.host, "127.0.0.1");
        assert_eq!(target.port, 6380);
        assert_eq!(target.username.as_deref(), Some("user"));
        assert_eq!(target.password.as_deref(), Some("pass"));
        assert_eq!(target.db, 2);
        assert!(RedisTarget::parse("http://127.0.0.1:6379").is_none());
    }

    #[test]
    fn encode_command_uses_resp_arrays() {
        let encoded = encode_command(&["SET", "k", "v", "EX", "60"]);
        assert_eq!(
            encoded,
            "*5\r\n$3\r\nSET\r\n$1\r\nk\r\n$1\r\nv\r\n$2\r\nEX\r\n$2\r\n60\r\n"
        );
    }

    #[tokio::test]
    async fn memory_cache_expires_and_tracks_counters() {
        let cache = MemoryCache::new();
        cache.set("k", "v", 60).await.unwrap();
        assert_eq!(cache.get("k").await.unwrap().as_deref(), Some("v"));
        assert_eq!(cache.hits(), 1);
        cache.del(&["k".to_string()]).await.unwrap();
        assert_eq!(cache.get("k").await.unwrap(), None);
        assert_eq!(cache.misses(), 1);
        assert_eq!(cache.deletes(), 1);
    }

    async fn read_command(
        reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    ) -> Option<Vec<String>> {
        let mut line = String::new();
        if reader.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        let count: usize = line.trim().strip_prefix('*')?.parse().ok()?;
        let mut args = Vec::with_capacity(count);
        for _ in 0..count {
            let mut len_line = String::new();
            reader.read_line(&mut len_line).await.ok()?;
            let len: usize = len_line.trim().strip_prefix('$')?.parse().ok()?;
            let mut buf = vec![0u8; len + 2];
            reader.read_exact(&mut buf).await.ok()?;
            buf.truncate(len);
            args.push(String::from_utf8_lossy(&buf).to_string());
        }
        Some(args)
    }

    #[tokio::test]
    async fn redis_cache_roundtrips_over_resp() {
        use std::sync::Arc;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let store: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
        let store_clone = store.clone();
        let server = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let store = store_clone.clone();
                tokio::spawn(async move {
                    let (read_half, mut write_half) = stream.into_split();
                    let mut reader = BufReader::new(read_half);
                    let Some(args) = read_command(&mut reader).await else {
                        return;
                    };
                    let response = match args.first().map(String::as_str) {
                        Some("GET") => {
                            let value = store
                                .lock()
                                .unwrap()
                                .get(args.get(1).map(String::as_str).unwrap_or(""))
                                .cloned();
                            match value {
                                Some(v) => format!("${}\r\n{}\r\n", v.len(), v),
                                None => "$-1\r\n".to_string(),
                            }
                        }
                        Some("SET") => {
                            store
                                .lock()
                                .unwrap()
                                .insert(args[1].clone(), args[2].clone());
                            "+OK\r\n".to_string()
                        }
                        Some("DEL") => {
                            let mut n = 0;
                            for key in args.iter().skip(1) {
                                if store.lock().unwrap().remove(key).is_some() {
                                    n += 1;
                                }
                            }
                            format!(":{n}\r\n")
                        }
                        _ => "+OK\r\n".to_string(),
                    };
                    let _ = write_half.write_all(response.as_bytes()).await;
                });
            }
        });
        let cache = RedisCache::from_url(&format!("redis://{addr}/0"));
        cache.set("k", "v", 60).await.unwrap();
        assert_eq!(cache.get("k").await.unwrap().as_deref(), Some("v"));
        cache.del(&["k".to_string()]).await.unwrap();
        assert_eq!(cache.get("k").await.unwrap(), None);
        server.abort();
    }
}
