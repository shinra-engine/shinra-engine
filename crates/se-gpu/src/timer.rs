//! Elapsed time for `last_cost`. `std::time::Instant` panics on
//! wasm32-unknown-unknown, where nothing reads the cost, so it reports zero.

use std::time::Duration;

pub(crate) struct Timer(#[cfg(not(target_arch = "wasm32"))] std::time::Instant);

impl Timer {
    pub(crate) fn start() -> Timer {
        Timer(
            #[cfg(not(target_arch = "wasm32"))]
            std::time::Instant::now(),
        )
    }

    pub(crate) fn elapsed(&self) -> Duration {
        #[cfg(not(target_arch = "wasm32"))]
        return self.0.elapsed();
        #[cfg(target_arch = "wasm32")]
        return Duration::ZERO;
    }
}
