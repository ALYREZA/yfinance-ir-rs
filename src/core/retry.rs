//! Retry configuration for transient HTTP failures.

use std::time::Duration;

/// Backoff strategy between retries.
#[derive(Debug, Clone, PartialEq)]
pub enum Backoff {
    /// Fixed delay between attempts.
    Fixed(Duration),
    /// Exponential backoff with optional jitter.
    Exponential {
        /// Initial delay.
        base: Duration,
        /// Multiplier applied each attempt.
        factor: f64,
        /// Maximum delay cap.
        max: Duration,
        /// Whether to add random jitter.
        jitter: bool,
    },
}

impl Default for Backoff {
    fn default() -> Self {
        Self::Exponential {
            base: Duration::from_millis(200),
            factor: 2.0,
            max: Duration::from_secs(3),
            jitter: true,
        }
    }
}

/// Retry policy applied by [`crate::YfClient`].
#[derive(Debug, Clone, PartialEq)]
pub struct RetryConfig {
    /// When false, requests are not retried.
    pub enabled: bool,
    /// Maximum number of retries after the first attempt.
    pub max_retries: u32,
    /// Backoff between attempts.
    pub backoff: Backoff,
    /// HTTP statuses that trigger a retry.
    pub retry_on_status: Vec<u16>,
    /// Retry on request timeouts.
    pub retry_on_timeout: bool,
    /// Retry on connection errors.
    pub retry_on_connect: bool,
}

impl Default for RetryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_retries: 4,
            backoff: Backoff::default(),
            retry_on_status: vec![408, 429, 500, 502, 503, 504],
            retry_on_timeout: true,
            retry_on_connect: true,
        }
    }
}

impl RetryConfig {
    /// Delay before the `attempt`-th retry (0-based).
    #[must_use]
    pub fn delay_for_attempt(&self, attempt: u32) -> Duration {
        match &self.backoff {
            Backoff::Fixed(d) => *d,
            Backoff::Exponential {
                base,
                factor,
                max,
                jitter,
            } => {
                let mult = factor.powi(i32::try_from(attempt).unwrap_or(i32::MAX));
                #[allow(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "retry delay is capped and intentionally coarse"
                )]
                let mut millis = (base.as_secs_f64() * 1000.0 * mult) as u64;
                let max_millis = u64::try_from(max.as_millis()).unwrap_or(u64::MAX);
                if millis > max_millis {
                    millis = max_millis;
                }
                if *jitter && millis > 0 {
                    // Deterministic-ish jitter from attempt index (no RNG dependency).
                    let j = u64::from(attempt.wrapping_mul(37) % 25);
                    millis = millis.saturating_add(j);
                    if millis > max_millis {
                        millis = max_millis;
                    }
                }
                Duration::from_millis(millis)
            }
        }
    }
}
