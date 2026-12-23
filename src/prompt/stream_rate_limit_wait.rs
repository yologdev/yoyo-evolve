//! The `providerRetry` NDJSON line for a rate-limit wait (#1365, Day 298).
//!
//! yoyo's `Transient5xxRetry` wrapper (src/agent_builder/transient_5xx.rs)
//! waits out a 429/503/529 inside the provider call, within
//! `YOYO_RATE_LIMIT_WINDOW_SECS`. yoagent never sees that wait, so it sends
//! no `AgentEvent::ProviderRetry`, and before this a stream-json script saw
//! silence for up to the whole window: a wait and a hang looked the same.
//!
//! The wrapper cannot reach the agent's event channel, so this is a
//! process-wide switch: the two stream-json entry points in `prompt.rs` turn
//! it on, and the wrapper calls [`emit_rate_limit_wait`] for every wait. The
//! line is a real `AgentEvent::ProviderRetry` (yoagent's own constructor),
//! written by the same writer as every other stream-json event
//! (`write_stream_event`, which holds the stdout lock for the whole line), so
//! a script needs one rule and lines never interleave.
//!
//! Field choices, since a window is not a fixed number of attempts:
//! - `attempt`: the 1-based count of waits in this provider call;
//! - `maxAttempts`: `0`, meaning "no fixed count: the time window bounds it";
//! - `error`: the wrapper's own stderr wait line (names HTTP 429/503/529);
//! - `delayMs`: the wait.
//!
//! Limits: the line is written straight to stdout from the provider task,
//! not through the agent's channel, so its order against yoagent events
//! still queued in that channel is not guaranteed (the 429 comes after an
//! HTTP round trip, by which time they have been written). A sub-agent's
//! wait is emitted too, since its silence is just as long. Slated to go with
//! the wrapper's rate-limit loop when yoagent ships per-kind budgets (#1377).

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use yoagent::AgentEvent;

/// Whether this process is writing stream-json to stdout.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Turn the event on: called by both stream-json entry points.
pub(crate) fn activate() {
    ACTIVE.store(true, Ordering::Relaxed);
}

/// The event for one wait.
pub(crate) fn rate_limit_wait_event(wait_number: usize, line: &str, wait: Duration) -> AgentEvent {
    AgentEvent::provider_retry(wait_number, 0, line, wait)
}

/// Write the event for one wait, when stream-json is on; otherwise nothing.
pub(crate) fn emit_rate_limit_wait(wait_number: usize, line: &str, wait: Duration) {
    if ACTIVE.load(Ordering::Relaxed) {
        super::stream_session_restored::write_stream_event(&rate_limit_wait_event(
            wait_number,
            line,
            wait,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape a script reads: yoagent's `providerRetry`, with the wait's
    /// own values in it.
    #[test]
    fn the_event_is_yoagents_provider_retry_shape() {
        let ev =
            rate_limit_wait_event(2, "rate limited (HTTP 429/503/529)", Duration::from_secs(3));
        let v: serde_json::Value = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["type"], "providerRetry");
        assert_eq!(v["attempt"], 2);
        assert_eq!(v["maxAttempts"], 0);
        assert_eq!(v["delayMs"], 3000);
        assert_eq!(v["error"], "rate limited (HTTP 429/503/529)");
    }
}
