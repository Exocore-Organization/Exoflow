//! Per-provider worker admission. Ordinary chat does not use the worker queue.
use super::*;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use tokio::time::Instant as Tick;
static NEXT: OnceLock<Mutex<HashMap<String, Tick>>> = OnceLock::new();
fn provider(model: &str) -> String {
    if let Some(p) = exoflow_sdk::providers::find(model) {
        return reqwest::Url::parse(&p.endpoint)
            .map(|v| v.origin().ascii_serialization())
            .unwrap_or_else(|_| p.name);
    }
    model
        .split_once('/')
        .map(|v| v.0)
        .unwrap_or("exocore")
        .to_owned()
}
pub fn interval(size: usize, config: &Value) -> Duration {
    let (key, base) = match size {
        0..=2 => ("small", 5),
        3..=5 => ("medium", 10),
        _ => ("large", 20),
    };
    Duration::from_secs(
        config["workerCooldown"][key]
            .as_u64()
            .unwrap_or(base)
            .clamp(1, 120),
    )
}
pub async fn admit(
    model: &str,
    interval: Duration,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let key = provider(model);
    let slots = NEXT.get_or_init(Default::default);
    loop {
        if cancel.is_cancelled() {
            return Err("Worker cancelled.".into());
        }
        let deadline = {
            let mut queue = slots.lock().await;
            let now = Tick::now();
            queue.retain(|_, t| *t > now);
            if let Some(t) = queue.get(&key) {
                *t
            } else {
                queue.insert(key.clone(), now + interval);
                return Ok(());
            }
        };
        tokio::select! {_=cancel.cancelled()=>return Err("Worker cancelled.".into()),_=tokio::time::sleep_until(deadline)=>{}}
    }
}
pub async fn throttle(model: &str, delay: Duration) {
    let key = provider(model);
    let until = Tick::now() + delay;
    let mut queue = NEXT.get_or_init(Default::default).lock().await;
    let slot = queue.entry(key).or_insert(until);
    *slot = until.max(*slot)
}
pub fn backoff(base: u64, header: Option<u64>) -> Duration {
    let jitter = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos() as u64
        % 501;
    Duration::from_millis(base.saturating_add(jitter))
        .max(Duration::from_secs(header.unwrap_or(0).min(86400)))
}
pub fn slots() -> usize {
    let available = fs::read_to_string("/proc/meminfo").ok().and_then(|v| {
        v.lines()
            .find(|l| l.starts_with("MemAvailable:"))?
            .split_whitespace()
            .nth(1)?
            .parse::<u64>()
            .ok()
    });
    if available.is_some_and(|kb| kb < 512 * 1024) {
        1
    } else {
        super::subagents::MAX_SUBAGENT_CONCURRENCY
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_cooldown_and_retry_after() {
        for (n, t) in [(2, 5), (4, 10), (8, 20)] {
            assert_eq!(interval(n, &json!({})).as_secs(), t)
        }
        assert!(backoff(3000, Some(23)) >= Duration::from_secs(23));
    }
    #[tokio::test]
    async fn cancellation_and_provider_isolation() {
        let token = CancellationToken::new();
        admit("one/worker", Duration::from_secs(2), &token)
            .await
            .unwrap();
        admit("two/worker", Duration::from_secs(2), &token)
            .await
            .unwrap();
        token.cancel();
        assert!(
            admit("one/second", Duration::from_secs(2), &token)
                .await
                .is_err()
        );
    }
}
