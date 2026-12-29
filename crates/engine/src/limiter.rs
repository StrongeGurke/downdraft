use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

/// Token bucket shared by any number of connections. A rate of 0 is unlimited.
#[derive(Debug)]
pub struct Limiter {
    rate: AtomicU64,
    bucket: Mutex<(Instant, f64)>,
}

impl Limiter {
    pub fn new(rate: u64) -> Self {
        Self { rate: AtomicU64::new(rate), bucket: Mutex::new((Instant::now(), 0.0)) }
    }

    pub fn rate(&self) -> u64 {
        self.rate.load(Ordering::Relaxed)
    }

    pub fn set_rate(&self, rate: u64) {
        if self.rate.swap(rate, Ordering::Relaxed) != rate {
            *self.bucket.lock().unwrap() = (Instant::now(), 0.0);
        }
    }

    /// Accounts for `n` bytes and waits until they fit the configured rate.
    pub async fn acquire(&self, n: usize) {
        let mut wait = {
            let rate = self.rate.load(Ordering::Relaxed) as f64;
            if rate == 0.0 {
                return;
            }
            let mut b = self.bucket.lock().unwrap();
            let now = Instant::now();
            // Allow at most 100 ms worth of burst.
            let level = (b.1 + now.duration_since(b.0).as_secs_f64() * rate).min(rate * 0.1);
            *b = (now, level - n as f64);
            Duration::from_secs_f64((-b.1 / rate).max(0.0))
        };
        let started_with = self.rate.load(Ordering::Relaxed);
        while !wait.is_zero() {
            let nap = wait.min(Duration::from_millis(200));
            tokio::time::sleep(nap).await;
            wait -= nap;
            // A changed limit takes effect right away.
            if self.rate.load(Ordering::Relaxed) != started_with {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn enforces_rate_across_tasks() {
        let l = std::sync::Arc::new(Limiter::new(1_000_000));
        let start = Instant::now();
        let tasks: Vec<_> = (0..4)
            .map(|_| {
                let l = l.clone();
                tokio::spawn(async move {
                    for _ in 0..10 {
                        l.acquire(12_500).await;
                    }
                })
            })
            .collect();
        for t in tasks {
            t.await.unwrap();
        }
        let secs = start.elapsed().as_secs_f64();
        assert!((0.35..0.9).contains(&secs), "took {secs}");
    }

    #[tokio::test]
    async fn unlimited_does_not_wait() {
        let l = Limiter::new(0);
        let start = Instant::now();
        l.acquire(usize::MAX).await;
        assert!(start.elapsed() < Duration::from_millis(50));
    }
}
