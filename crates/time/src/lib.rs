//! The core's clock. Every crate reads time here; the types are std's own.

pub use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The wall clock since the Unix epoch; zero for a clock set before it.
pub fn since_epoch() -> Duration {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// Monotonic time since the process first asked.
pub fn monotonic() -> Duration {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

/// The wall clock in milliseconds since the Unix epoch.
pub fn unix_ms() -> i64 {
    since_epoch().as_millis() as i64
}

/// This device's clock for remote timing, µs: monotonic, and running on while the device sleeps
/// (CLOCK_BOOTTIME, which Android's `SystemClock.elapsedRealtimeNanos` reads).
#[allow(clippy::unnecessary_cast, reason = "time_t and c_long are 32 bits on 32-bit Android")]
pub fn device_us() -> i64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is a valid timespec to write into.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t) };
    t.tv_sec as i64 * 1_000_000 + t.tv_nsec as i64 / 1_000
}

