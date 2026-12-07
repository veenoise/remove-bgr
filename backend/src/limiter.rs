use crate::error::ApiError;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Bounds concurrent inference jobs and enforces a bounded wait queue.
///
/// In `--demo` mode, `max_concurrent` is locked to `1`, ensuring only one image
/// is processed at a time while briefly queueing bursts up to `queue_wait`.
pub struct ConcurrencyGate {
    semaphore: Arc<Semaphore>,
    waiting: Arc<AtomicUsize>,
    in_flight: Arc<AtomicUsize>,
    max_queue_depth: usize,
    queue_wait: Duration,
}

pub struct JobPermit {
    _permit: OwnedSemaphorePermit,
    in_flight: Arc<AtomicUsize>,
}

impl Drop for JobPermit {
    fn drop(&mut self) {
        self.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

struct WaitingGuard {
    waiting: Arc<AtomicUsize>,
}

impl Drop for WaitingGuard {
    fn drop(&mut self) {
        self.waiting.fetch_sub(1, Ordering::AcqRel);
    }
}

impl ConcurrencyGate {
    pub fn new(max_concurrent: usize, max_queue_depth: usize, queue_wait: Duration) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(max_concurrent.max(1))),
            waiting: Arc::new(AtomicUsize::new(0)),
            in_flight: Arc::new(AtomicUsize::new(0)),
            max_queue_depth: max_queue_depth.max(1),
            queue_wait,
        }
    }

    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Acquire)
    }

    pub async fn acquire(&self) -> Result<JobPermit, ApiError> {
        if let Ok(permit) = self.semaphore.clone().try_acquire_owned() {
            self.in_flight.fetch_add(1, Ordering::AcqRel);
            return Ok(JobPermit {
                _permit: permit,
                in_flight: Arc::clone(&self.in_flight),
            });
        }

        let prev_waiting = self.waiting.fetch_add(1, Ordering::AcqRel);
        let _waiting_guard = WaitingGuard {
            waiting: Arc::clone(&self.waiting),
        };

        if prev_waiting >= self.max_queue_depth {
            return Err(ApiError::QueueFull {
                retry_after_secs: 5,
            });
        }

        match tokio::time::timeout(self.queue_wait, self.semaphore.clone().acquire_owned()).await {
            Ok(Ok(permit)) => {
                self.in_flight.fetch_add(1, Ordering::AcqRel);
                Ok(JobPermit {
                    _permit: permit,
                    in_flight: Arc::clone(&self.in_flight),
                })
            }
            Ok(Err(_)) => Err(ApiError::InferenceFailed(
                "concurrency semaphore closed".to_string(),
            )),
            Err(_) => Err(ApiError::QueueTimeout {
                retry_after_secs: 5,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn demo_gate_serializes_and_times_out_when_busy() {
        let gate = Arc::new(ConcurrencyGate::new(1, 4, Duration::from_millis(80)));

        let permit1 = gate.acquire().await.expect("first permit should succeed");
        assert_eq!(gate.in_flight(), 1);

        let err = match gate.acquire().await {
            Ok(_) => panic!("second concurrent request should time out while first holds slot"),
            Err(e) => e,
        };
        assert!(matches!(err, ApiError::QueueTimeout { .. }));

        drop(permit1);
        assert_eq!(gate.in_flight(), 0);

        let _permit2 = gate.acquire().await.expect("slot should be free now");
    }

    #[tokio::test]
    async fn gate_rejects_when_queue_is_full() {
        let gate = Arc::new(ConcurrencyGate::new(1, 1, Duration::from_secs(2)));
        let _holder = gate.acquire().await.unwrap();

        let gate_waiter = Arc::clone(&gate);
        let waiter = tokio::spawn(async move { gate_waiter.acquire().await });
        tokio::time::sleep(Duration::from_millis(20)).await;

        let err = match gate.acquire().await {
            Ok(_) => panic!("queue depth=1 should reject 2nd waiter"),
            Err(e) => e,
        };
        assert!(matches!(err, ApiError::QueueFull { .. }));

        waiter.abort();
    }
}
