//! In-memory limit on failed login attempts (the server is on the public internet).
//!
//! Each key (a client IP, a username) may fail `max_failures` times per `window`; after that it
//! is blocked until the window that started with its first failure ends. State is lost on
//! restart, which is fine for this purpose.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Above this many tracked keys, expired entries are dropped on the next failure.
const PRUNE_ABOVE: usize = 10_000;

pub struct RateLimiter {
    max_failures: u32,
    window: Duration,
    entries: Mutex<HashMap<String, Entry>>,
}

struct Entry {
    window_start: Instant,
    failures: u32,
}

impl RateLimiter {
    pub fn new(max_failures: u32, window: Duration) -> Self {
        Self {
            max_failures,
            window,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// `Err(retry_after)` when `key` has used up its failures in the current window.
    pub fn check(&self, key: &str) -> Result<(), Duration> {
        let now = Instant::now();
        let entries = self.entries.lock().unwrap();
        match entries.get(key) {
            Some(e) if e.failures >= self.max_failures => {
                let elapsed = now.duration_since(e.window_start);
                match self.window.checked_sub(elapsed) {
                    Some(left) if !left.is_zero() => Err(left),
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    pub fn record_failure(&self, key: &str) {
        let now = Instant::now();
        let mut entries = self.entries.lock().unwrap();
        if entries.len() > PRUNE_ABOVE {
            entries.retain(|_, e| now.duration_since(e.window_start) < self.window);
        }
        let entry = entries.entry(key.to_owned()).or_insert(Entry {
            window_start: now,
            failures: 0,
        });
        if now.duration_since(entry.window_start) >= self.window {
            *entry = Entry {
                window_start: now,
                failures: 0,
            };
        }
        entry.failures += 1;
    }

    /// Forgets the failures of `key` (after a successful login).
    pub fn reset(&self, key: &str) {
        self.entries.lock().unwrap().remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_max_failures_then_resets() {
        let limiter = RateLimiter::new(3, Duration::from_secs(60));
        for _ in 0..3 {
            assert!(limiter.check("ip:1.2.3.4").is_ok());
            limiter.record_failure("ip:1.2.3.4");
        }
        let retry = limiter.check("ip:1.2.3.4").unwrap_err();
        assert!(retry <= Duration::from_secs(60) && retry > Duration::from_secs(50));
        assert!(limiter.check("ip:5.6.7.8").is_ok(), "other keys unaffected");

        limiter.reset("ip:1.2.3.4");
        assert!(limiter.check("ip:1.2.3.4").is_ok());
    }

    #[test]
    fn window_expiry_unblocks() {
        let limiter = RateLimiter::new(1, Duration::from_millis(20));
        limiter.record_failure("k");
        assert!(limiter.check("k").is_err());
        std::thread::sleep(Duration::from_millis(30));
        assert!(limiter.check("k").is_ok());
        // A new failure starts a fresh window.
        limiter.record_failure("k");
        assert!(limiter.check("k").is_err());
    }
}
