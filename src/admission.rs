use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};

use crate::{api_error::ApiError, config::KeyConfig};

const TOKEN: u128 = 1_000_000_000;

struct Bucket {
    credits: u128,
    capacity: u128,
    rate: u128,
    last: Instant,
}

impl Bucket {
    fn new(rate: u32, burst: u32, now: Instant) -> Self {
        let capacity = u128::from(burst) * TOKEN;
        Self {
            credits: capacity,
            capacity,
            rate: u128::from(rate),
            last: now,
        }
    }

    fn charge(&mut self, now: Instant) -> Result<(), Duration> {
        if let Some(elapsed) = now.checked_duration_since(self.last) {
            self.credits = self
                .credits
                .saturating_add(elapsed.as_nanos().saturating_mul(self.rate))
                .min(self.capacity);
            self.last = now;
        }
        if let Some(remaining) = self.credits.checked_sub(TOKEN) {
            self.credits = remaining;
            Ok(())
        } else {
            let delay_ns = (TOKEN - self.credits).div_ceil(self.rate);
            // At most one second because configured rates are positive integers.
            Err(Duration::from_nanos(delay_ns as u64))
        }
    }
}

pub(crate) struct Key {
    pub(crate) config: KeyConfig,
    capacity: Arc<Semaphore>,
    tenant: Option<Arc<Semaphore>>,
    bucket: Mutex<Bucket>,
}

pub(crate) struct RequestPermits {
    _global: OwnedSemaphorePermit,
    _key: OwnedSemaphorePermit,
    _tenant: Option<OwnedSemaphorePermit>,
}

impl Key {
    pub(crate) fn new(config: KeyConfig, tenant: Option<Arc<Semaphore>>, now: Instant) -> Self {
        Self {
            capacity: Arc::new(Semaphore::new(config.concurrency)),
            tenant,
            bucket: Mutex::new(Bucket::new(config.rate_per_second, config.burst, now)),
            config,
        }
    }

    pub(crate) fn admit(
        &self,
        global: &Arc<Semaphore>,
        now: Instant,
    ) -> Result<RequestPermits, ApiError> {
        // Reject a full tenant before touching shared capacity. Every later
        // failure drops any acquired permits without waiting for a queue.
        let tenant = self
            .tenant
            .as_ref()
            .map(|pool| {
                pool.clone()
                    .try_acquire_owned()
                    .map_err(|_| ApiError::TenantCapacity)
            })
            .transpose()?;
        let global = global
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError::Capacity)?;
        let key = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError::KeyCapacity)?;
        self.bucket
            .lock()
            .map_err(|_| ApiError::Internal)?
            .charge(now)
            .map_err(|delay| {
                ApiError::RateLimited(delay.as_secs() + u64::from(delay.subsec_nanos() != 0))
            })?;
        Ok(RequestPermits {
            _global: global,
            _key: key,
            _tenant: tenant,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn burst_refill_rounding_and_backward_clock() {
        let start = Instant::now();
        let mut bucket = Bucket::new(3, 2, start);
        assert!(bucket.charge(start).is_ok());
        assert!(bucket.charge(start).is_ok());
        assert_eq!(
            bucket.charge(start).unwrap_err(),
            Duration::from_nanos(333_333_334)
        );
        tokio::time::advance(Duration::from_nanos(333_333_333)).await;
        assert_eq!(
            bucket.charge(Instant::now()).unwrap_err(),
            Duration::from_nanos(1)
        );
        assert_eq!(bucket.charge(start).unwrap_err(), Duration::from_nanos(1));
        tokio::time::advance(Duration::from_nanos(1)).await;
        assert!(bucket.charge(Instant::now()).is_ok());
        tokio::time::advance(Duration::from_secs(100)).await;
        assert!(bucket.charge(Instant::now()).is_ok());
        assert!(bucket.charge(Instant::now()).is_ok());
        assert!(bucket.charge(Instant::now()).is_err());
    }

    #[test]
    fn tenant_slots_return_on_global_key_and_rate_rejection() {
        let now = Instant::now();
        let tenant = Arc::new(Semaphore::new(2));
        let global = Arc::new(Semaphore::new(2));
        let key = Key::new(
            KeyConfig {
                digest: [0; 32],
                aliases: Default::default(),
                concurrency: 1,
                burst: 1,
                rate_per_second: 1,
            },
            Some(tenant.clone()),
            now,
        );
        let shared = global.try_acquire_many(2).unwrap();
        assert!(matches!(key.admit(&global, now), Err(ApiError::Capacity)));
        assert_eq!(tenant.available_permits(), 2);
        drop(shared);
        let held = key.admit(&global, now).unwrap();
        assert!(matches!(
            key.admit(&global, now),
            Err(ApiError::KeyCapacity)
        ));
        assert_eq!(tenant.available_permits(), 1);
        drop(held);
        assert!(matches!(
            key.admit(&global, now),
            Err(ApiError::RateLimited(1))
        ));
        assert_eq!(tenant.available_permits(), 2);
        assert_eq!(global.available_permits(), 2);
    }

    #[test]
    fn concurrent_rate_admission_charges_only_one_token() {
        let now = Instant::now();
        let key = Key::new(
            KeyConfig {
                digest: [0; 32],
                aliases: Default::default(),
                concurrency: 8,
                burst: 1,
                rate_per_second: 1,
            },
            None,
            now,
        );
        let global = Arc::new(Semaphore::new(8));
        let barrier = std::sync::Barrier::new(8);
        let wins = std::thread::scope(|scope| {
            let threads: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        usize::from(key.admit(&global, now).is_ok())
                    })
                })
                .collect();
            threads
                .into_iter()
                .map(|thread| thread.join().unwrap())
                .sum::<usize>()
        });
        assert_eq!(wins, 1);
        assert_eq!(global.available_permits(), 8);
    }
}
