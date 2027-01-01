//! Only a rate-limited origin delays subsequent turns. No token or path is stored.
use crate::{Result, SdkError};
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::Duration,
};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

type Deadlines = BTreeMap<String, Instant>;
static COOLDOWNS: OnceLock<Mutex<Deadlines>> = OnceLock::new();

fn origin(url: &str) -> Result<String> {
    reqwest::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .map_err(|_| SdkError::new("Invalid provider URL"))
}
fn deadline(key: &str, seconds: Option<u64>) -> Option<Instant> {
    let mut entries = COOLDOWNS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let now = Instant::now();
    entries.retain(|_, end| *end > now);
    if let Some(seconds) = seconds {
        let until = now + Duration::from_secs(seconds.clamp(1, 86400));
        if entries.len() >= 128
            && !entries.contains_key(key)
            && let Some(earliest) = entries
                .iter()
                .min_by_key(|(_, t)| **t)
                .map(|(k, _)| k.clone())
        {
            entries.remove(&earliest);
        }
        entries
            .entry(key.into())
            .and_modify(|t| *t = (*t).max(until))
            .or_insert(until);
    }
    entries.get(key).copied()
}
pub(crate) fn throttle(url: &str, retry_after: Option<u64>) -> Result<()> {
    deadline(&origin(url)?, Some(retry_after.unwrap_or(10)));
    Ok(())
}
pub(crate) async fn wait(url: &str, cancel: &CancellationToken) -> Result<()> {
    let key = origin(url)?;
    loop {
        if cancel.is_cancelled() {
            return Err(SdkError::new("Request cancelled"));
        }
        let Some(until) = deadline(&key, None) else {
            return Ok(());
        };
        tokio::select! {
            _=cancel.cancelled()=>return Err(SdkError::new("Request cancelled")),
            _=tokio::time::sleep_until(until)=>{}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn normal_turns_have_no_cooldown_and_throttles_are_scoped() {
        let token = CancellationToken::new();
        for _ in 0..2 {
            wait("https://a.example.test/chat", &token).await.unwrap();
        }
        throttle("https://a.example.test/chat", Some(5)).unwrap();
        assert!(deadline("https://a.example.test", None).is_some());
        assert!(deadline("https://b.example.test", None).is_none());
        wait("https://b.example.test/chat", &token).await.unwrap();
        let child = token.clone();
        tokio::spawn(async move {
            tokio::task::yield_now().await;
            child.cancel();
        });
        let r = tokio::time::timeout(
            Duration::from_secs(1),
            wait("https://a.example.test/responses", &token),
        )
        .await
        .unwrap();
        assert!(r.is_err());
    }
}
