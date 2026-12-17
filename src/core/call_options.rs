//! Per-call behavior shared by builders and the HTTP layer.

#![allow(clippy::redundant_pub_crate)]

use std::future::Future;

use crate::core::cache::CacheMode;
use crate::core::diagnostics::DataQuality;
use crate::core::retry::RetryConfig;

tokio::task_local! {
    static ACTIVE_CALL_OPTIONS: CallOptions;
}

/// Per-call cache, retry, and data-quality overrides.
#[derive(Clone, Debug)]
pub struct CallOptions {
    pub(crate) cache_mode: CacheMode,
    retry_override: Option<RetryConfig>,
    pub(crate) data_quality: DataQuality,
}

impl CallOptions {
    /// Create default options (`CacheMode::Default`, client retry, best-effort quality).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cache_mode: CacheMode::Default,
            retry_override: None,
            data_quality: DataQuality::BestEffort,
        }
    }

    pub(crate) const fn cache_mode(&self) -> CacheMode {
        self.cache_mode
    }

    pub(crate) const fn retry_override(&self) -> Option<&RetryConfig> {
        self.retry_override.as_ref()
    }

    pub(crate) const fn data_quality(&self) -> DataQuality {
        self.data_quality
    }

    pub(crate) fn with_retry_policy(mut self, cfg: Option<RetryConfig>) -> Self {
        self.retry_override = cfg;
        self
    }
}

impl Default for CallOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// Run `fut` with `options` visible to the HTTP layer via a task-local.
pub(crate) async fn with_call_options<F, Fut, T>(options: CallOptions, f: F) -> T
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = T>,
{
    ACTIVE_CALL_OPTIONS.scope(options, f()).await
}

/// Active call options for this task, or defaults when unset.
pub(crate) fn current_call_options() -> CallOptions {
    ACTIVE_CALL_OPTIONS
        .try_with(Clone::clone)
        .unwrap_or_default()
}

macro_rules! impl_call_option_setters {
    () => {
        $crate::core::impl_call_option_setters!(
            strict_doc = "Fails when provider data cannot be projected losslessly."
        );
    };
    (strict_doc = $strict_doc:literal) => {
        /// Sets the cache mode for this request.
        #[must_use]
        pub const fn cache_mode(mut self, mode: $crate::core::CacheMode) -> Self {
            self.options.cache_mode = mode;
            self
        }

        /// Overrides the retry policy for this request.
        #[must_use]
        pub fn retry_policy(mut self, cfg: Option<$crate::core::RetryConfig>) -> Self {
            self.options = self.options.with_retry_policy(cfg);
            self
        }

        /// Sets how provider projection issues are handled.
        #[must_use]
        pub const fn data_quality(mut self, policy: $crate::core::DataQuality) -> Self {
            self.options.data_quality = policy;
            self
        }

        #[doc = $strict_doc]
        #[must_use]
        pub const fn strict(self) -> Self {
            self.data_quality($crate::core::DataQuality::Strict)
        }
    };
}

pub(crate) use impl_call_option_setters;
