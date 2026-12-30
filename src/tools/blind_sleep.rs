//! A blind long `sleep` as the first command of a foreground bash call is
//! refused and pointed at a bounded wait (#1429). A blind `sleep 540` costs
//! its whole length even when the job it waits on ended long before; `bash_job`
//! with action `wait` and `timeout_secs` is bounded and returns as soon as the
//! job ends. Installed only on a bash that has a job tracker, so the message
//! never names a tool the agent lacks. Refused once per exact command text
//! (Day 305): an identical re-send runs, so a user who asked for the sleep
//! gets it (`blind_sleep_refusal_once`).
//!
//! Design, limits and the live measurement:
//! docs/architecture/src/tools/blind_sleep.rs.md.

/// The shortest blind sleep refused. Short sleeps are legitimate backoff
/// between polls (anthropics/claude-code#48280), so this is not Claude Code's 2 s.
pub(crate) const MIN_BLIND_SLEEP_SECS: f64 = 30.0;

/// The refusal's opening, listed in `tool_wrappers::BASH_REFUSAL_STEMS` so
/// the recovery-hint wrapper and `-p` auto-retry treat it as a deliberate
/// refusal (no "check the command exists" advice, no whole-prompt re-run).
pub(crate) const REFUSAL_STEM: &str = "Not run: this command opens with a blind `";

/// Seconds `sleep`'s operands add up to (`sleep 1m 30s` is 90), `None` when
/// any operand is not a literal duration (`sleep $N`, `sleep --help`).
/// `infinity` is infinite.
fn sleep_seconds(operands: &[&str]) -> Option<f64> {
    if operands.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for op in operands {
        if *op == "infinity" || *op == "inf" {
            return Some(f64::INFINITY);
        }
        let (num, mult) = match op.chars().last()? {
            's' => (op.strip_suffix('s')?, 1.0),
            'm' => (op.strip_suffix('m')?, 60.0),
            'h' => (op.strip_suffix('h')?, 3600.0),
            'd' => (op.strip_suffix('d')?, 86400.0),
            _ => (*op, 1.0),
        };
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit() || c == '.') {
            return None;
        }
        let n: f64 = num.parse().ok()?;
        total += n * mult;
    }
    Some(total)
}

/// How a sleep's length is said: `540 s`, or `9 min` when whole minutes.
fn length_text(secs: f64) -> String {
    if secs.is_infinite() {
        return "forever".to_string();
    }
    if secs >= 60.0 && secs % 60.0 == 0.0 {
        return format!("{} min", secs / 60.0);
    }
    format!("{secs} s")
}

/// The refusal for `command` when its first simple command is `sleep N` with
/// N ≥ [`MIN_BLIND_SLEEP_SECS`] and the sleep is not itself backgrounded
/// (`sleep 300 &`); `None` otherwise, including when the command cannot be
/// parsed (this is a nudge toward a cheaper road, not a safety guard, so it
/// fails open). `running_jobs` are the agent's tracked jobs still running,
/// as `(id, command)`; the message names them and the exact `wait` call.
pub(crate) fn blind_sleep_refusal(command: &str, running_jobs: &[(u32, String)]) -> Option<String> {
    let simple = crate::bash_parse::extract_simple_commands(command).ok()?;
    let first = simple.first()?;
    let trimmed = command.trim_start();
    // The first simple command must open the command line, so `make; sleep 60`
    // and `echo $(sleep 60)` stay silent.
    let rest = trimmed.strip_prefix(first.as_str())?;
    let rest = rest.trim_start_matches([' ', '\t']);
    if rest.starts_with('&') && !rest.starts_with("&&") {
        return None; // `sleep 300 &` waits for nothing.
    }
    let mut words = first.split_whitespace();
    if words.next()? != "sleep" {
        return None;
    }
    let operands: Vec<&str> = words.collect();
    let secs = sleep_seconds(&operands)?;
    if secs < MIN_BLIND_SLEEP_SECS {
        return None;
    }
    let length = length_text(secs);
    let mut msg = format!(
        "{REFUSAL_STEM}{first}`. A blind wait costs its full length ({length}) \
         even if what it waits for ended long before, and it says nothing about how that ended. "
    );
    if running_jobs.is_empty() {
        msg.push_str(
            "Start long work with bash `run_in_background: true`, then call `bash_job` with \
             {\"action\":\"wait\",\"id\":<job id>,\"timeout_secs\":<seconds>}: it returns as soon as the job ends, \
             with its exit code and the end of its output. For a process already started another way \
             (`nohup ... &`), start a background job that watches its PID, \
             `while kill -0 PID 2>/dev/null; do sleep 5; done`, and `bash_job` `wait` on that job.",
        );
    } else {
        msg.push_str("Your running background jobs: ");
        let listed: Vec<String> = running_jobs
            .iter()
            .map(|(id, cmd)| {
                format!(
                    "job {id} ({})",
                    crate::format::truncate_with_ellipsis(cmd, 80)
                )
            })
            .collect();
        msg.push_str(&listed.join(", "));
        let id = running_jobs[0].0;
        msg.push_str(&format!(
            ". To wait for one, call `bash_job` with {{\"action\":\"wait\",\"id\":{id},\"timeout_secs\":<seconds>}}: \
             it returns as soon as the job ends. For a process started another way (`nohup ... &`), start a \
             background job `while kill -0 PID 2>/dev/null; do sleep 5; done` and `bash_job` `wait` on it."
        ));
    }
    msg.push_str(&format!(" {RESEND_SENTENCE}"));
    Some(msg)
}

/// The refusal's last sentence: the guard refuses once, not always (#1429,
/// Day 305), so a user who asked for the sleep gets it.
pub(crate) const RESEND_SENTENCE: &str = "If the request itself asked for this foreground sleep, \
     send the identical command again and it will run.";

/// Command texts already refused once in this process. Process-wide on
/// purpose: a rebuilt agent (`/model`, fallback) keeps the same bash road,
/// and the same text from any agent in the session is the same decision.
static REFUSED_ONCE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::OnceLock::new();

/// `blind_sleep_refusal`, but once per exact command text: the
/// first send is refused, an identical re-send runs. A different long sleep
/// is a new command and is refused its first time too.
pub(crate) fn blind_sleep_refusal_once(
    command: &str,
    running_jobs: &[(u32, String)],
) -> Option<String> {
    let refusal = blind_sleep_refusal(command, running_jobs)?;
    let seen = REFUSED_ONCE.get_or_init(Default::default);
    let mut seen = crate::sync_util::lock_or_recover(seen);
    seen.insert(command.to_string()).then_some(refusal)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fires(cmd: &str) -> bool {
        blind_sleep_refusal(cmd, &[]).is_some()
    }

    #[test]
    fn a_long_sleep_opening_the_command_is_refused() {
        for cmd in [
            "sleep 540",
            "  sleep 300 && cat out.txt",
            "sleep 9m",
            "sleep 1.5m; tail log",
            "sleep 30",
            "sleep 1m 30s",
            "sleep 300 > /dev/null",
            "sleep 300 || true",
            "sleep infinity",
            "sleep 600\ncat result.txt",
        ] {
            assert!(fires(cmd), "should refuse: {cmd:?}");
        }
    }

    #[test]
    fn short_later_quoted_backgrounded_or_unreadable_sleeps_run() {
        for cmd in [
            "sleep 2",
            "sleep 29",
            "sleep 29s",
            "make; sleep 60",
            "cd build && sleep 60",
            // The shape the integration tests use for "a long tool call".
            "true && sleep 30",
            "echo \"sleep 600\"",
            "echo 'sleep 600'",
            "echo $(sleep 600)",
            "sleep 300 &",
            "sleep 300 & wait",
            "sleep $N",
            "sleep",
            "sleep --help",
            "sleepy 600",
            "while true; do sleep 60; done",
            "nohup ./job.sh > out 2>&1 &",
        ] {
            assert!(!fires(cmd), "should run: {cmd:?}");
        }
    }

    #[test]
    fn the_message_names_the_bounded_road() {
        let msg = blind_sleep_refusal("sleep 540", &[]).unwrap();
        assert!(msg.starts_with(REFUSAL_STEM), "{msg}");
        assert!(
            crate::tool_wrappers::is_deterministic_refusal(&msg),
            "{msg}"
        );
        assert!(msg.contains("9 min"), "{msg}");
        assert!(msg.contains("run_in_background: true"), "{msg}");
        assert!(msg.contains("`bash_job`"), "{msg}");
        assert!(msg.contains("timeout_secs"), "{msg}");
        assert!(msg.contains("while kill -0 PID"), "{msg}");
        // Bounded: no unbounded `until` loop (anthropics/claude-code#90475),
        // and no GNU-only `tail --pid`.
        assert!(!msg.contains("until"), "{msg}");
        assert!(!msg.contains("--pid"), "{msg}");
    }

    #[test]
    fn a_running_job_is_named_with_the_exact_wait_call() {
        let jobs = vec![(7, "./job.sh".to_string()), (9, "make".to_string())];
        let msg = blind_sleep_refusal("sleep 300 && cat result.txt", &jobs).unwrap();
        assert!(msg.contains("job 7 (./job.sh)"), "{msg}");
        assert!(msg.contains("job 9 (make)"), "{msg}");
        assert!(
            msg.contains("{\"action\":\"wait\",\"id\":7,\"timeout_secs\":<seconds>}"),
            "{msg}"
        );
        assert!(msg.contains("(5 min)"), "{msg}");
        let odd = blind_sleep_refusal("sleep 45", &[]).unwrap();
        assert!(odd.contains("(45 s)"), "{odd}");
    }

    #[test]
    fn refused_once_then_the_identical_command_runs() {
        // Unique texts: the refused-once set is process-wide.
        let cmd = "sleep 540 # refused_once_then_the_identical_command_runs";
        let first = blind_sleep_refusal_once(cmd, &[]).expect("first send refused");
        assert!(first.starts_with(REFUSAL_STEM), "{first}");
        assert!(first.ends_with(RESEND_SENTENCE), "{first}");
        assert_eq!(blind_sleep_refusal_once(cmd, &[]), None, "re-send runs");
        assert_eq!(
            blind_sleep_refusal_once(cmd, &[]),
            None,
            "and keeps running"
        );
        // Exact text: a different spelling is a new command, refused once.
        assert!(blind_sleep_refusal_once(&format!("  {cmd}"), &[]).is_some());
    }

    #[test]
    fn a_different_long_sleep_is_refused_its_first_time() {
        let a = "sleep 540 # a_different_long_sleep";
        let b = "sleep 300 # a_different_long_sleep";
        assert!(blind_sleep_refusal_once(a, &[]).is_some());
        assert!(blind_sleep_refusal_once(b, &[]).is_some());
        assert!(blind_sleep_refusal_once(a, &[]).is_none());
        assert!(blind_sleep_refusal_once(b, &[]).is_none());
    }

    #[test]
    fn short_sleeps_are_never_refused_and_never_remembered() {
        let short = "sleep 29 # short_sleeps_are_never_refused";
        for _ in 0..3 {
            assert!(blind_sleep_refusal_once(short, &[]).is_none());
        }
        // Not consumed by the short sends: a long one is still refused first.
        let long = "sleep 30 # short_sleeps_are_never_refused";
        assert!(blind_sleep_refusal_once(long, &[]).is_some());
    }

    #[test]
    fn both_message_shapes_end_with_the_resend_sentence() {
        let jobs = [(3, "./job.sh".to_string())];
        for running in [&[][..], &jobs[..]] {
            let msg = blind_sleep_refusal("sleep 120", running).unwrap();
            assert!(msg.ends_with(RESEND_SENTENCE), "{msg}");
        }
    }

    /// The wiring: a foreground `sleep 600` on a bash with a tracker comes back
    /// at once refused and naming the job it could wait on; the same command
    /// with `run_in_background` starts; a bash without a tracker (sub_agent
    /// children without jobs, explore, --lite) is not guarded.
    #[cfg(unix)]
    #[tokio::test]
    async fn foreground_is_refused_fast_background_and_trackerless_bash_are_not() {
        use crate::commands_bg::BackgroundJobTracker;
        use crate::tools::StreamingBashTool;
        use yoagent::types::{AgentTool, Content, ToolContext, ToolError};
        let ctx = || ToolContext::new("call-blind-sleep", "bash");
        let tracker = BackgroundJobTracker::new();
        let bash = StreamingBashTool {
            bg_jobs: Some(tracker.clone()),
            ..Default::default()
        };
        let started = std::time::Instant::now();
        let bg = serde_json::json!({ "command": "sleep 600", "run_in_background": true });
        let r = bash.execute(bg, ctx()).await.expect("background start");
        let Content::Text { text } = &r.content[0] else {
            panic!("expected text")
        };
        assert!(text.starts_with("Started background job "), "{text}");
        let id = r.details["job_id"].as_u64().unwrap();

        let fg = serde_json::json!({ "command": "sleep 600" });
        let err = bash.execute(fg, ctx()).await.expect_err("refused");
        let ToolError::Failed(msg) = err else {
            panic!("expected Failed")
        };
        assert!(msg.starts_with("Not run:"), "{msg}");
        assert!(msg.contains(&format!("\"id\":{id}")), "{msg}");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));

        // Refuse once: the identical re-send runs (stopped by its 1 s
        // timeout here, so the error is the timeout, not the refusal).
        let again = serde_json::json!({ "command": "sleep 600", "timeout": 1 });
        let err = bash.execute(again, ctx()).await.expect_err("timed out");
        let ToolError::Failed(msg) = err else {
            panic!("expected Failed")
        };
        assert!(!msg.starts_with("Not run:"), "re-send was refused: {msg}");
        tracker.stop_running().await;

        // No tracker: not guarded, so a short-timeout run proves it ran
        // (killed by the timeout rather than refused before running).
        let plain = StreamingBashTool::default();
        let fg = serde_json::json!({ "command": "sleep 45", "timeout": 1 });
        let err = plain.execute(fg, ctx()).await.expect_err("timed out");
        let ToolError::Failed(msg) = err else {
            panic!("expected Failed")
        };
        assert!(!msg.starts_with("Not run:"), "{msg}");
    }
}
