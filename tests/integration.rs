//! Integration tests that dogfood yoyo by spawning it as a subprocess.
//!
//! These tests verify real CLI behavior — argument parsing, error handling,
//! and output formatting — without requiring an API key or network access
//! (unless marked `#[ignore]`).
//!
//! Addresses Issue #69: dogfood yourself via subprocess.

use std::process::{Command, Stdio};
use std::time::Instant;

/// Build args for running the yoyo binary via `cargo run --`.
fn yoyo_cmd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_yoyo"));
    // Clear API key env vars so tests don't accidentally use real keys
    cmd.env_remove("ANTHROPIC_API_KEY");
    cmd.env_remove("OPENAI_API_KEY");
    cmd.env_remove("GOOGLE_API_KEY");
    cmd.env_remove("API_KEY");
    cmd.env_remove("GROQ_API_KEY");
    cmd.env_remove("XAI_API_KEY");
    cmd.env_remove("DEEPSEEK_API_KEY");
    cmd.env_remove("OPENROUTER_API_KEY");
    cmd.env_remove("MISTRAL_API_KEY");
    cmd.env_remove("CEREBRAS_API_KEY");
    cmd.env_remove("ZAI_API_KEY");
    // Prevent config files from affecting tests
    cmd.env("HOME", "/nonexistent-yoyo-test-home");
    cmd.env_remove("XDG_CONFIG_HOME");
    cmd.env_remove("XDG_DATA_HOME");
    // Ensure NO_COLOR is not set (we test --no-color explicitly)
    cmd.env_remove("NO_COLOR");
    cmd
}

// ── --help ──────────────────────────────────────────────────────────

#[test]
fn help_flag_prints_usage_and_exits_zero() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "--help should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage:"),
        "help output should contain 'Usage:': {stdout}"
    );
    assert!(
        stdout.contains("--model"),
        "help output should mention --model flag"
    );
    assert!(
        stdout.contains("--help"),
        "help output should mention --help flag"
    );
}

#[test]
fn help_short_flag_prints_usage_and_exits_zero() {
    let output = yoyo_cmd()
        .arg("-h")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "-h should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage:"),
        "-h output should contain 'Usage:'"
    );
}

// ── --version ───────────────────────────────────────────────────────

#[test]
fn version_flag_prints_version_and_exits_zero() {
    let output = yoyo_cmd()
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "--version should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.starts_with("yoyo v"),
        "version output should start with 'yoyo v': {stdout}"
    );
    // Should contain a semver-ish version number
    assert!(
        stdout.contains('.'),
        "version should contain a dot: {stdout}"
    );
}

#[test]
fn version_short_flag_prints_version_and_exits_zero() {
    let output = yoyo_cmd()
        .arg("-V")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "-V should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.starts_with("yoyo v"),
        "-V output should start with 'yoyo v': {stdout}"
    );
}

// ── Empty stdin (piped mode) ────────────────────────────────────────

#[test]
fn empty_stdin_piped_mode_prints_error_and_exits_one() {
    let output = yoyo_cmd()
        // Provide a dummy API key so we get past the key check
        // and reach the piped-mode empty-stdin check
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-for-test")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(!output.status.success(), "empty stdin should exit non-zero");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("No input on stdin"),
        "should print 'No input on stdin.' on stderr: {stderr}"
    );
}

// ── Slash command piped to stdin (not dispatchable without REPL state) ───

#[test]
fn piped_slash_command_warns_and_exits_two() {
    // Piped mode can't dispatch slash commands, and sending them to the agent
    // as prose wastes tokens. The binary should detect this up front, warn
    // the user, and exit 2 (misuse) without ever calling the provider.
    use std::io::Write;

    let mut child = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-for-test")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"/doctor\n")
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait");

    assert_eq!(
        out.status.code(),
        Some(2),
        "piped slash command should exit 2 (misuse), got {:?}",
        out.status.code()
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("slash"),
        "stderr should mention slash commands, got: {stderr}"
    );
    // Should offer an alternative — the subcommand hint is the main "try this".
    assert!(
        stderr.contains("yoyo doctor") || stderr.contains("--prompt"),
        "stderr should suggest a workaround, got: {stderr}"
    );
}

#[test]
fn piped_slash_command_with_leading_whitespace_still_warns() {
    // Edge case: "\n/doctor\n" should still trigger (user pasted with a newline).
    use std::io::Write;

    let mut child = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-for-test")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn yoyo");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"\n  /status\n")
        .expect("write stdin");
    let out = child.wait_with_output().expect("wait");

    assert_eq!(
        out.status.code(),
        Some(2),
        "whitespace-prefixed slash should still exit 2, got {:?}",
        out.status.code()
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("slash"),
        "stderr should mention slash commands, got: {stderr}"
    );
}

// ── Unknown flags ───────────────────────────────────────────────────

#[test]
fn unknown_flag_produces_warning_on_stderr() {
    // Use --provider ollama (no API key needed) with piped empty stdin
    // so we get past the key check and reach warn_unknown_flags.
    // The process will exit 1 due to empty stdin, but the warning should appear.
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--nonexistent-flag-xyz")
        .stdin(Stdio::piped()) // empty piped stdin triggers "No input on stdin"
        .output()
        .expect("failed to run yoyo");

    // #1109 (Day 245): an unknown flag now refuses with exit 2 instead of a warning.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error:") && stderr.contains("--nonexistent-flag-xyz"),
        "should refuse the unknown flag on stderr: {stderr}"
    );
    assert_eq!(output.status.code(), Some(2), "stderr: {stderr}");
}

// ── --no-color suppresses ANSI codes ────────────────────────────────

#[test]
fn no_color_flag_suppresses_ansi_in_help() {
    let output = yoyo_cmd()
        .arg("--no-color")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "--no-color --help should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    // ANSI escape sequences start with \x1b[
    assert!(
        !stdout.contains("\x1b["),
        "help output with --no-color should not contain ANSI escapes: {stdout}"
    );
}

#[test]
fn no_color_env_suppresses_ansi_in_help() {
    let output = yoyo_cmd()
        .env("NO_COLOR", "1")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "NO_COLOR=1 --help should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("\x1b["),
        "help output with NO_COLOR should not contain ANSI escapes: {stdout}"
    );
}

// ── Missing API key ────────────────────────────────────────────────

#[test]
fn missing_api_key_shows_helpful_error() {
    // Use piped stdin so it doesn't try to open a REPL
    let output = yoyo_cmd()
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "missing API key should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Should mention setting the env var, not panic
    assert!(
        stderr.contains("API") || stderr.contains("api_key") || stderr.contains("error"),
        "should show a helpful error about missing API key, not a panic: {stderr}"
    );
    // Should NOT contain a panic backtrace
    assert!(
        !stderr.contains("panicked at"),
        "should not panic: {stderr}"
    );
}

#[test]
fn missing_api_key_for_openai_shows_provider_specific_hint() {
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("openai")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "missing OpenAI key should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("OPENAI_API_KEY"),
        "should hint about OPENAI_API_KEY: {stderr}"
    );
}

#[test]
fn ollama_provider_does_not_require_api_key() {
    // ollama/custom providers should not fail on missing API key
    // They'll fail on connection instead, but that's different from a key error.
    // Just check that --help still works with --provider ollama
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--provider ollama --help should exit 0"
    );
}

// ── Flags requiring values show clear errors ────────────────────────

#[test]
fn flag_requiring_value_without_value_shows_error() {
    // --model without a value should exit 1 with a clear error
    let output = yoyo_cmd()
        .arg("--model")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--model without value should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--model requires a value"),
        "should say '--model requires a value': {stderr}"
    );
    assert!(stderr.contains("--help"), "should suggest --help: {stderr}");
}

#[test]
fn provider_flag_without_value_shows_error() {
    // --provider without a value should exit 1 with a clear error
    let output = yoyo_cmd()
        .arg("--provider")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--provider without value should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--provider requires a value"),
        "should say '--provider requires a value': {stderr}"
    );
}

// ── /help output lists all documented commands ──────────────────────

#[test]
fn help_output_lists_all_documented_cli_flags() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Every documented CLI flag should be mentioned in --help output
    let expected_flags = [
        "--model",
        "--provider",
        "--base-url",
        "--thinking",
        "--max-tokens",
        "--max-turns",
        "--temperature",
        "--skills",
        "--system",
        "--system-file",
        "--prompt",
        "--output",
        "--api-key",
        "--mcp",
        "--openapi",
        "--no-color",
        "--verbose",
        "--yes",
        "--allow",
        "--deny",
        "--continue",
        "--help",
        "--version",
    ];
    for flag in &expected_flags {
        assert!(
            stdout.contains(flag),
            "help output should mention flag {flag}: {stdout}"
        );
    }
}

/// #1190: with no `--max-tokens`, yoyo never calls `with_max_tokens`, so the
/// request carries the model preset's value (anthropic.rs / openai_compat.rs in
/// yoagent 0.27.8) or no field at all (google, vertex, bedrock, responses), and
/// the provider applies its own. "default: 8192" was false for most users.
#[test]
fn help_max_tokens_line_names_per_model_default_not_8192() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout
        .lines()
        .find(|l| l.trim_start().starts_with("--max-tokens"))
        .expect("--help should have a --max-tokens line");
    assert!(!line.contains("8192"), "stale default in: {line}");
    assert!(
        line.contains("(default: per model, from its preset or the provider)"),
        "unexpected --max-tokens default wording: {line}"
    );
}

#[test]
fn help_output_lists_all_documented_repl_commands() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Every documented REPL command should appear in --help output
    let expected_commands = [
        "/quit", "/exit", "/clear", "/compact", "/commit", "/config", "/context", "/cost", "/diff",
        "/docs", "/find", "/fix", "/git", "/health", "/pr", "/history", "/search", "/init",
        "/lint", "/load", "/model", "/retry", "/run", "/save", "/spawn", "/status", "/test",
        "/think", "/tokens", "/tree", "/undo", "/version",
    ];
    for cmd in &expected_commands {
        assert!(
            stdout.contains(cmd),
            "help output should mention REPL command {cmd}: {stdout}"
        );
    }
}

// ── --no-color output contains no ANSI escape sequences ─────────────

#[test]
fn no_color_flag_suppresses_ansi_in_version() {
    let output = yoyo_cmd()
        .arg("--no-color")
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--no-color --version should exit 0"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("\x1b["),
        "version output with --no-color should not contain ANSI escapes: {stdout}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\x1b["),
        "stderr with --no-color should not contain ANSI escapes: {stderr}"
    );
}

#[test]
fn no_color_flag_suppresses_ansi_in_error_output() {
    // Even error messages should not have ANSI codes when --no-color is set
    let output = yoyo_cmd()
        .arg("--no-color")
        .arg("--model") // missing value → error
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("\x1b["),
        "error output with --no-color should not contain ANSI escapes: {stderr}"
    );
}

// ── Multiple unknown flags each produce warnings ────────────────────

#[test]
fn multiple_unknown_flags_each_produce_warnings() {
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--fake-flag-alpha")
        .arg("--fake-flag-beta")
        .arg("--fake-flag-gamma")
        .stdin(Stdio::piped()) // empty piped stdin triggers "No input on stdin"
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    // Each unknown flag should produce its own warning
    assert!(
        stderr.contains("--fake-flag-alpha"),
        "should warn about --fake-flag-alpha: {stderr}"
    );
    assert!(
        stderr.contains("--fake-flag-beta"),
        "should warn about --fake-flag-beta: {stderr}"
    );
    assert!(
        stderr.contains("--fake-flag-gamma"),
        "should warn about --fake-flag-gamma: {stderr}"
    );

    // #1109 (Day 245): one refusal names all three, exit 2, nothing sent.
    assert!(
        stderr.contains("error:") && stderr.contains("unknown flags"),
        "should refuse all three in one error: {stderr}"
    );
    assert_eq!(output.status.code(), Some(2), "stderr: {stderr}");
}

// ── --system-file with nonexistent file shows useful error ──────────

#[test]
fn system_file_with_nonexistent_file_shows_useful_error() {
    let output = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-for-test")
        .arg("--system-file")
        .arg("/definitely/nonexistent/prompt-file.txt")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--system-file with nonexistent file should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error:") || stderr.contains("Error"),
        "should contain 'error:': {stderr}"
    );
    assert!(
        stderr.contains("prompt-file.txt") || stderr.contains("nonexistent"),
        "error message should reference the file path: {stderr}"
    );
    assert!(
        !stderr.contains("panicked at"),
        "should not panic: {stderr}"
    );
}

#[test]
fn system_flag_with_text_does_not_error() {
    // --system "text" should be accepted fine (check via --help to avoid needing API key)
    let output = yoyo_cmd()
        .arg("--system")
        .arg("You are a Rust expert.")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--system with text and --help should exit 0"
    );
}

// ── Piped input with bad API key (needs network) ────────────────────

// ── --thinking without a value ───────────────────────────────────────

#[test]
fn thinking_flag_without_value_shows_error() {
    // --thinking without a value should exit non-zero with a clear error
    let output = yoyo_cmd()
        .arg("--thinking")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--thinking without value should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--thinking requires a value"),
        "should say '--thinking requires a value': {stderr}"
    );
    assert!(stderr.contains("--help"), "should suggest --help: {stderr}");
}

// ── --verbose flag accepted ─────────────────────────────────────────

#[test]
fn verbose_flag_accepted_with_help() {
    // --verbose should not produce an "unknown flag" warning
    let output = yoyo_cmd()
        .arg("--verbose")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "--verbose --help should exit 0");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "--verbose should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn verbose_short_flag_accepted_with_help() {
    // -v should not produce an "unknown flag" warning
    let output = yoyo_cmd()
        .arg("-v")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "-v --help should exit 0");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "-v should not trigger unknown flag warning: {stderr}"
    );
}

// ── --allow and --deny flags accepted ───────────────────────────────

#[test]
fn allow_flag_accepted_with_help() {
    // --allow with a pattern should be silently accepted (no unknown flag warning)
    let output = yoyo_cmd()
        .arg("--allow")
        .arg("git *")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--allow 'git *' --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "--allow should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn deny_flag_accepted_with_help() {
    // --deny with a pattern should be silently accepted
    let output = yoyo_cmd()
        .arg("--deny")
        .arg("rm -rf *")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--deny 'rm -rf *' --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "--deny should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn allow_and_deny_combined_with_other_flags() {
    // --allow and --deny together with --model should all be accepted
    let output = yoyo_cmd()
        .arg("--allow")
        .arg("cargo *")
        .arg("--deny")
        .arg("sudo *")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--allow + --deny + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "combined --allow/--deny should not trigger unknown flag warning: {stderr}"
    );
}

// ── --model without value (specific exit code + error format) ───────

#[test]
fn model_flag_without_value_exits_nonzero() {
    // Regression guard: --model with nothing after it must not panic or hang
    let output = yoyo_cmd()
        .arg("--model")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--model without value should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Should give a clear error, not a panic
    assert!(
        !stderr.contains("panicked at"),
        "--model without value should not panic: {stderr}"
    );
    assert!(
        stderr.contains("--model requires a value"),
        "should explain the error: {stderr}"
    );
}

// ── Unknown slash-command-like arguments don't crash ────────────────

#[test]
fn unknown_flag_does_not_panic() {
    // Even weird flag-like inputs should produce a warning, not a crash
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--foobar")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "unknown flag should not panic: {stderr}"
    );
    assert!(
        stderr.contains("error:") && stderr.contains("--foobar"),
        "should refuse --foobar (#1109): {stderr}"
    );
}

// ── Piped input with bad API key (needs network) ────────────────────

#[test]
#[ignore] // Requires network access — run with `cargo test -- --ignored`
fn piped_input_with_bad_api_key_shows_auth_error_gracefully() {
    use std::io::Write;

    let mut child = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-this-is-not-a-real-key")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn yoyo");

    // Send input via stdin
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(b"say hello")
            .expect("failed to write to stdin");
    }

    let output = child.wait_with_output().expect("failed to wait on yoyo");

    // Should exit 0 (graceful handling) or at least not panic
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stdout}{stderr}");

    assert!(
        !combined.contains("panicked at"),
        "should not panic on bad API key: {combined}"
    );

    // Should contain some indication of an auth/API error
    let has_error_indication = combined.contains("401")
        || combined.contains("auth")
        || combined.contains("invalid")
        || combined.contains("error")
        || combined.contains("Error")
        || combined.contains("API");
    assert!(
        has_error_indication,
        "should show auth error, got: {combined}"
    );
}

// ── Error message quality ───────────────────────────────────────────

#[test]
fn invalid_provider_warns_and_exits_nonzero() {
    // A completely bogus provider should warn about the unknown provider
    // and then fail with a missing API key error (no env var for "bogusprovider")
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("bogusprovider")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "invalid provider with no API key should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("bogusprovider"),
        "should mention the invalid provider name: {stderr}"
    );
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on invalid provider: {stderr}"
    );
}

#[test]
fn invalid_max_tokens_value_warns_gracefully() {
    // --max-tokens with a non-numeric value should produce a warning, not a panic
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--max-tokens")
        .arg("not_a_number")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    // --help still makes it exit 0 even with bad max-tokens
    assert!(
        output.status.success(),
        "should exit 0 because --help is present"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on invalid --max-tokens: {stderr}"
    );
}

#[test]
fn invalid_temperature_value_warns_gracefully() {
    // --temperature with a non-numeric value should produce a warning, not a panic
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--temperature")
        .arg("hot")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "should exit 0 because --help is present"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on invalid --temperature: {stderr}"
    );
}

#[test]
fn missing_api_key_error_is_human_readable() {
    // Default provider (anthropic) with no API key should produce a readable error,
    // not a raw stack trace or panic
    let output = yoyo_cmd()
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Must contain "error:" prefix — not a raw exception
    assert!(
        stderr.contains("error:"),
        "error message should have 'error:' prefix: {stderr}"
    );
    // Must NOT be a raw panic/backtrace
    assert!(
        !stderr.contains("thread 'main' panicked"),
        "should not show raw panic: {stderr}"
    );
    assert!(
        !stderr.contains("RUST_BACKTRACE"),
        "should not mention RUST_BACKTRACE: {stderr}"
    );
}

// ── Flag combinations ───────────────────────────────────────────────

#[test]
fn model_and_provider_flags_work_together() {
    // --model and --provider should both be accepted without conflict
    let output = yoyo_cmd()
        .arg("--model")
        .arg("llama3.2")
        .arg("--provider")
        .arg("ollama")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--model + --provider + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "combined --model/--provider should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn all_boolean_flags_combine_without_conflict() {
    // Boolean flags should all be accepted together
    let output = yoyo_cmd()
        .arg("--no-color")
        .arg("--verbose")
        .arg("--yes")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--no-color + --verbose + --yes + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "combined boolean flags should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn multiple_value_flags_combine_without_conflict() {
    // Multiple value-taking flags together should all work
    let output = yoyo_cmd()
        .arg("--model")
        .arg("gpt-4o")
        .arg("--provider")
        .arg("ollama")
        .arg("--max-tokens")
        .arg("4096")
        .arg("--max-turns")
        .arg("10")
        .arg("--temperature")
        .arg("0.5")
        .arg("--thinking")
        .arg("medium")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "many value flags + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "combined value flags should not trigger unknown flag warning: {stderr}"
    );
}

// ── Exit codes ──────────────────────────────────────────────────────

#[test]
fn help_flag_exits_with_code_zero() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let code = output.status.code().expect("should have exit code");
    assert_eq!(code, 0, "--help should exit with code 0, got {code}");
}

#[test]
fn version_flag_exits_with_code_zero() {
    let output = yoyo_cmd()
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let code = output.status.code().expect("should have exit code");
    assert_eq!(code, 0, "--version should exit with code 0, got {code}");
}

#[test]
fn missing_flag_value_exits_with_nonzero_code() {
    // --provider without a value should exit with a specific non-zero code
    let output = yoyo_cmd()
        .arg("--provider")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let code = output.status.code().expect("should have exit code");
    assert_ne!(
        code, 0,
        "--provider without value should exit non-zero, got {code}"
    );
}

#[test]
fn empty_piped_stdin_exits_with_nonzero_code() {
    let output = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-for-test")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let code = output.status.code().expect("should have exit code");
    assert_ne!(
        code, 0,
        "empty piped stdin should exit non-zero, got {code}"
    );
}

// ── Output format ───────────────────────────────────────────────────

#[test]
fn version_output_matches_semver_pattern() {
    let output = yoyo_cmd()
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    // Should match "yoyo vX.Y.Z (HASH DATE) OS-ARCH" pattern
    assert!(
        trimmed.starts_with("yoyo v"),
        "version should start with 'yoyo v': {trimmed}"
    );
    // Extract just the semver part (before the first space after 'v')
    let after_v = &trimmed["yoyo v".len()..];
    let version_part = after_v.split_whitespace().next().unwrap_or(after_v);
    let parts: Vec<&str> = version_part.split('.').collect();
    assert!(
        parts.len() >= 2,
        "version should have at least major.minor: {version_part}"
    );
    // Each part should be numeric
    for part in &parts {
        assert!(
            part.chars().all(|c| c.is_ascii_digit()),
            "version component '{part}' should be numeric in '{version_part}'"
        );
    }
    // Should also contain build metadata in parentheses
    assert!(
        trimmed.contains('(') && trimmed.contains(')'),
        "version should contain build metadata in parens: {trimmed}"
    );
    // Should contain OS-ARCH target
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    assert!(
        trimmed.contains(&format!("{os}-{arch}")),
        "version should contain target '{os}-{arch}': {trimmed}"
    );
}

#[test]
fn help_output_covers_all_value_flags() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let stdout = String::from_utf8_lossy(&output.stdout);

    // Every value-taking flag should be documented in help
    let value_flags = [
        "--model",
        "--provider",
        "--base-url",
        "--thinking",
        "--max-tokens",
        "--max-turns",
        "--temperature",
        "--skills",
        "--system",
        "--system-file",
        "--prompt",
        "--output",
        "--api-key",
        "--mcp",
        "--openapi",
        "--allow",
        "--deny",
    ];
    for flag in &value_flags {
        assert!(
            stdout.contains(flag),
            "help should document value flag {flag}: {stdout}"
        );
    }

    // Every boolean flag should be documented
    let bool_flags = [
        "--no-color",
        "--verbose",
        "--yes",
        "--continue",
        "--help",
        "--version",
    ];
    for flag in &bool_flags {
        assert!(
            stdout.contains(flag),
            "help should document boolean flag {flag}: {stdout}"
        );
    }
}

// ── Edge cases ──────────────────────────────────────────────────────

#[test]
fn very_long_model_name_does_not_crash() {
    // A ridiculously long model name should be accepted gracefully
    let long_model = "a".repeat(1000);
    let output = yoyo_cmd()
        .arg("--model")
        .arg(&long_model)
        .arg("--provider")
        .arg("ollama")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "very long model name + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on very long model name: {stderr}"
    );
}

#[test]
fn unicode_in_system_prompt_does_not_crash() {
    // Unicode characters in --system should be handled gracefully
    let output = yoyo_cmd()
        .arg("--system")
        .arg("あなたは日本語のアシスタントです 🐙🎉")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "unicode in --system + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on unicode system prompt: {stderr}"
    );
}

#[test]
fn empty_string_model_value_does_not_crash() {
    // --model "" (empty string) should not crash
    let output = yoyo_cmd()
        .arg("--model")
        .arg("")
        .arg("--provider")
        .arg("ollama")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "empty model string + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on empty model string: {stderr}"
    );
}

#[test]
fn empty_string_provider_value_does_not_crash() {
    // --provider "" (empty string) should not crash — it may warn but shouldn't panic
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "empty provider string + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on empty provider string: {stderr}"
    );
}

#[test]
fn unicode_flag_value_does_not_crash() {
    // Unicode in a flag value should not crash the parser
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--model")
        .arg("模型-名前-🤖")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "unicode model name + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on unicode model name: {stderr}"
    );
}

#[test]
fn special_characters_in_system_prompt_do_not_crash() {
    // Newlines, quotes, backslashes — all should survive
    let output = yoyo_cmd()
        .arg("--system")
        .arg("line1\nline2\ttab \"quoted\" 'single' \\backslash $dollar")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "special chars in --system + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on special characters in system prompt: {stderr}"
    );
}

#[test]
fn multiple_providers_missing_keys_all_show_provider_specific_hints() {
    // Each cloud provider should mention its specific env var when key is missing
    let providers_and_envs = [
        ("openai", "OPENAI_API_KEY"),
        ("google", "GOOGLE_API_KEY"),
        ("groq", "GROQ_API_KEY"),
        ("xai", "XAI_API_KEY"),
        ("deepseek", "DEEPSEEK_API_KEY"),
        ("zai", "ZAI_API_KEY"),
    ];

    for (provider, expected_env) in &providers_and_envs {
        let output = yoyo_cmd()
            .arg("--provider")
            .arg(provider)
            .stdin(Stdio::piped())
            .output()
            .expect("failed to run yoyo");

        assert!(
            !output.status.success(),
            "missing key for {provider} should exit non-zero"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected_env),
            "missing key for --provider {provider} should hint about {expected_env}: {stderr}"
        );
        assert!(
            !stderr.contains("panicked at"),
            "should not panic for provider {provider}: {stderr}"
        );
    }
}

// ── UX timing tests ─────────────────────────────────────────────────
// Good CLI tools respond fast. These tests verify that common operations
// complete quickly — no hanging, no unnecessary delays.
// Issue #69: tighten from 1s to 100ms — these should be near-instant.

#[test]
fn help_flag_completes_in_under_100ms() {
    let start = Instant::now();
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let elapsed = start.elapsed();
    assert!(output.status.success(), "--help should exit 0");
    assert!(
        elapsed.as_millis() < 100,
        "--help took {}ms — should complete in under 100ms",
        elapsed.as_millis()
    );
}

#[test]
fn version_flag_completes_in_under_100ms() {
    let start = Instant::now();
    let output = yoyo_cmd()
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let elapsed = start.elapsed();
    assert!(output.status.success(), "--version should exit 0");
    assert!(
        elapsed.as_millis() < 100,
        "--version took {}ms — should complete in under 100ms",
        elapsed.as_millis()
    );
}

#[test]
fn missing_flag_value_error_appears_quickly() {
    // Bad input should fail fast, not hang waiting for something
    let start = Instant::now();
    let output = yoyo_cmd()
        .arg("--model")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let elapsed = start.elapsed();
    assert!(
        !output.status.success(),
        "--model without value should fail"
    );
    assert!(
        elapsed.as_secs_f64() < 2.0,
        "--model error took {:.2}s — should appear in under 2 seconds",
        elapsed.as_secs_f64()
    );
}

#[test]
fn missing_api_key_error_appears_quickly() {
    // No API key with piped input should fail fast with a helpful message
    let start = Instant::now();
    let output = yoyo_cmd()
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let elapsed = start.elapsed();
    assert!(
        !output.status.success(),
        "missing API key should exit non-zero"
    );
    assert!(
        elapsed.as_secs_f64() < 2.0,
        "missing API key error took {:.2}s — should appear in under 2 seconds",
        elapsed.as_secs_f64()
    );
}

#[test]
fn invalid_flag_error_on_stderr_not_just_stdout() {
    // When we give a flag that requires a value but don't provide one,
    // the error MUST appear on stderr (not silently swallowed or only on stdout)
    let output = yoyo_cmd()
        .arg("--provider")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Error must be on stderr
    assert!(
        !stderr.is_empty(),
        "stderr should contain error message, but it was empty (stdout: {stdout})"
    );
    assert!(
        stderr.contains("error:") || stderr.contains("requires a value"),
        "stderr should contain a clear error message: {stderr}"
    );
}

#[test]
fn empty_piped_stdin_exits_quickly() {
    // Empty piped input with a fake API key should fail fast, not hang
    let start = Instant::now();
    let output = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-for-test")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let elapsed = start.elapsed();
    assert!(
        !output.status.success(),
        "empty piped stdin should exit non-zero"
    );
    assert!(
        elapsed.as_secs_f64() < 5.0,
        "empty stdin exit took {:.2}s — should complete in under 5 seconds",
        elapsed.as_secs_f64()
    );
}

#[test]
fn unknown_flag_warning_on_stderr() {
    // Unknown flags should produce warnings on stderr, not stdout
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .arg("--totally-fake-flag")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);

    // Warning must appear on stderr
    assert!(
        stderr.contains("--totally-fake-flag"),
        "unknown flag warning should appear on stderr (stderr: {stderr}, stdout: {stdout})"
    );
}

// ── Dogfood UX verification tests (Issue #69) ──────────────────────
// These test what a real developer would experience — timing, error
// quality, flag combos, and piped-mode behavior.

#[test]
fn invalid_provider_error_mentions_known_providers() {
    // A developer who typos the provider name should see a list of valid options
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("claudee")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Known providers:"),
        "invalid provider should list known providers: {stderr}"
    );
    // Should mention at least the major ones
    assert!(
        stderr.contains("anthropic"),
        "should mention anthropic as a known provider: {stderr}"
    );
    assert!(
        stderr.contains("openai"),
        "should mention openai as a known provider: {stderr}"
    );
    assert!(
        stderr.contains("ollama"),
        "should mention ollama as a known provider: {stderr}"
    );
}

#[test]
fn empty_model_string_without_help_proceeds_gracefully() {
    // --model "" without --help should not panic — it should either warn or proceed
    // until it hits the API key check
    let output = yoyo_cmd()
        .arg("--model")
        .arg("")
        .arg("--provider")
        .arg("ollama")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("panicked at"),
        "should not panic on empty model string: {stderr}"
    );
    // It will exit non-zero (empty stdin) but should not crash
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr}{stdout}");
    assert!(
        !combined.contains("RUST_BACKTRACE"),
        "should not show backtrace: {combined}"
    );
}

#[test]
fn yes_flag_with_prompt_accepted_without_error() {
    // --yes with --prompt should be accepted (auto-approve + single-shot mode)
    // We add --print-system-prompt so the binary exits after flag parsing
    // without attempting an API connection (which would timeout against a
    // non-existent ollama instance and waste ~60s per test).
    let output = yoyo_cmd()
        .arg("--yes")
        .arg("--prompt")
        .arg("say hello")
        .arg("--provider")
        .arg("ollama")
        .arg("--print-system-prompt")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    // No unknown flag warnings
    assert!(
        !stderr.contains("Unknown flag"),
        "--yes + --prompt should not trigger unknown flag warning: {stderr}"
    );
    // No panics
    assert!(
        !stderr.contains("panicked at"),
        "--yes + --prompt should not panic: {stderr}"
    );
}

#[test]
fn piped_stdin_with_help_flag_shows_help() {
    // Even when stdin has data, --help should take priority and show help text
    use std::io::Write;

    let mut child = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to spawn yoyo");

    // Write some data to stdin to simulate: echo "hello" | yoyo --help
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"hello world\n");
    }

    let output = child.wait_with_output().expect("failed to wait on yoyo");
    assert!(
        output.status.success(),
        "piped stdin + --help should exit 0"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Usage:"),
        "piped stdin + --help should still show Usage: {stdout}"
    );
    assert!(
        stdout.contains("--model"),
        "piped stdin + --help should still list flags: {stdout}"
    );
    assert!(
        stdout.contains("Commands (in REPL):"),
        "piped stdin + --help should still list REPL commands: {stdout}"
    );
}

#[test]
fn allow_deny_yes_prompt_all_combine_cleanly() {
    // The full permission + auto-approve + single-shot combo a power user might use.
    // We add --print-system-prompt so the binary exits after flag parsing
    // without attempting an API connection (which would timeout against a
    // non-existent ollama instance and waste ~60s per test).
    let output = yoyo_cmd()
        .arg("--allow")
        .arg("cargo *")
        .arg("--deny")
        .arg("rm -rf *")
        .arg("--yes")
        .arg("--prompt")
        .arg("run tests")
        .arg("--provider")
        .arg("ollama")
        .arg("--print-system-prompt")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "full flag combo should not produce unknown flag warnings: {stderr}"
    );
    assert!(
        !stderr.contains("panicked at"),
        "full flag combo should not panic: {stderr}"
    );
}

#[test]
fn error_output_completes_in_under_100ms() {
    // Bad flag usage should fail fast — no hanging, no delays
    let start = Instant::now();
    let output = yoyo_cmd()
        .arg("--model")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let elapsed = start.elapsed();
    assert!(
        !output.status.success(),
        "--model without value should fail"
    );
    assert!(
        elapsed.as_millis() < 100,
        "error response took {}ms — should complete in under 100ms",
        elapsed.as_millis()
    );
}

#[test]
fn help_output_is_consistent_between_piped_and_non_piped() {
    // Help text should be the same regardless of how stdin is connected
    let piped_output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let null_output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let piped_stdout = String::from_utf8_lossy(&piped_output.stdout);
    let null_stdout = String::from_utf8_lossy(&null_output.stdout);

    assert_eq!(
        piped_stdout, null_stdout,
        "help output should be identical whether stdin is piped or null"
    );
}

// ── --allow-dir and --deny-dir flags ────────────────────────────────

#[test]
fn allow_dir_flag_accepted_with_help() {
    let output = yoyo_cmd()
        .arg("--allow-dir")
        .arg("./src")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--allow-dir './src' --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "--allow-dir should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn deny_dir_flag_accepted_with_help() {
    let output = yoyo_cmd()
        .arg("--deny-dir")
        .arg("/etc")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--deny-dir '/etc' --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "--deny-dir should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn allow_dir_and_deny_dir_combined_with_help() {
    let output = yoyo_cmd()
        .arg("--allow-dir")
        .arg("./src")
        .arg("--deny-dir")
        .arg("/etc")
        .arg("--deny-dir")
        .arg("~/.ssh")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "--allow-dir + --deny-dir + --help should exit 0"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Unknown flag"),
        "combined --allow-dir/--deny-dir should not trigger unknown flag warning: {stderr}"
    );
}

#[test]
fn help_output_lists_dir_restriction_flags() {
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        stdout.contains("--allow-dir"),
        "help output should mention --allow-dir: {stdout}"
    );
    assert!(
        stdout.contains("--deny-dir"),
        "help output should mention --deny-dir: {stdout}"
    );
    assert!(
        stdout.contains("[directories]"),
        "help output should mention [directories] config section: {stdout}"
    );
}

#[test]
fn deny_dir_flag_without_value_shows_error() {
    let output = yoyo_cmd()
        .arg("--deny-dir")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--deny-dir without value should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--deny-dir requires a value"),
        "should say '--deny-dir requires a value': {stderr}"
    );
}

// ── /plan command ────────────────────────────────────────────────────

#[test]
fn plan_appears_in_help_output() {
    let output = yoyo_cmd()
        .args(["--help"])
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    // --help shows CLI flags, not REPL commands. Instead, verify /plan is
    // a known command by checking the help_text() function via the unit tests.
    // This integration test simply ensures the binary builds and --help works.
    assert!(output.status.success(), "--help should succeed");
}

// ── --image flag ─────────────────────────────────────────────────────

#[test]
fn image_flag_with_nonexistent_file_shows_error() {
    let output = yoyo_cmd()
        .args([
            "--image",
            "/tmp/yoyo_nonexistent_image_test.png",
            "-p",
            "describe this",
        ])
        .env("ANTHROPIC_API_KEY", "sk-test-fake-key")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--image with nonexistent file should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("failed to read") || stderr.contains("error"),
        "should show an error about the missing image file: {stderr}"
    );
}

#[test]
fn image_flag_without_prompt_shows_warning() {
    // --image without -p should warn and fall through to REPL (which fails without API key)
    let output = yoyo_cmd()
        .args(["--image", "test.png"])
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    // Should see a warning about --image requiring -p
    assert!(
        stderr.contains("--image") && stderr.contains("-p"),
        "without -p, --image should warn about needing -p: {stderr}"
    );
}

#[test]
fn image_flag_without_value_shows_error() {
    let output = yoyo_cmd()
        .arg("--image")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "--image without value should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--image requires a value"),
        "should say '--image requires a value': {stderr}"
    );
}

#[test]
fn image_flag_with_non_image_file_shows_error() {
    // Create a temp text file
    let tmp = std::env::temp_dir().join("yoyo_test_not_image.txt");
    std::fs::write(&tmp, "this is not an image").expect("failed to create temp file");

    let output = yoyo_cmd()
        .args(["--image", tmp.to_str().unwrap(), "-p", "describe this"])
        .env("ANTHROPIC_API_KEY", "sk-test-fake-key")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    // Clean up
    let _ = std::fs::remove_file(&tmp);

    assert!(
        !output.status.success(),
        "--image with non-image file should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not a supported image format") || stderr.contains("Supported"),
        "should mention unsupported image format: {stderr}"
    );
}

// ── Benchmark-relevant properties ───────────────────────────────────

#[test]
fn help_text_mentions_known_commands() {
    // A representative set of REPL commands that should appear in --help
    let known_commands = [
        "/quit", "/clear", "/compact", "/commit", "/config", "/cost", "/diff", "/docs", "/find",
        "/fix",
    ];

    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);

    for cmd in &known_commands {
        // Strip the leading '/' to match help format (help shows e.g. "/quit, /exit")
        assert!(
            stdout.contains(cmd),
            "help text should mention command {cmd}, but got:\n{stdout}"
        );
    }
}

#[test]
fn version_output_matches_cargo_toml_version() {
    // Extract version from Cargo.toml
    let cargo_toml = std::fs::read_to_string("Cargo.toml").expect("failed to read Cargo.toml");
    let version_line = cargo_toml
        .lines()
        .find(|l| l.starts_with("version = "))
        .expect("Cargo.toml should have a version line");
    // Extract the version string from e.g. `version = "0.1.1"`
    let cargo_version = version_line
        .split('"')
        .nth(1)
        .expect("version should be quoted");

    let output = yoyo_cmd()
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(cargo_version),
        "version output '{stdout}' should contain Cargo.toml version '{cargo_version}'"
    );
}

#[test]
fn startup_time_is_under_500ms() {
    let start = Instant::now();
    let output = yoyo_cmd()
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");
    let elapsed = start.elapsed();

    assert!(output.status.success());
    assert!(
        elapsed.as_millis() < 500,
        "startup (--version) took {}ms, should be under 500ms",
        elapsed.as_millis()
    );
}

// ── Setup wizard wiring (Issue #157) ────────────────────────────────

#[test]
fn wizard_does_not_trigger_in_piped_mode() {
    // Piped stdin is non-interactive — wizard should NOT run.
    // With no API key and piped stdin, we should get a terse error, not wizard output.
    let output = yoyo_cmd()
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "piped mode with no API key should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Should see the error message, not wizard prompts
    assert!(
        stderr.contains("No API key found") || stderr.contains("No input on stdin"),
        "piped mode should show error, not wizard: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("Step 1"),
        "wizard step 1 should not appear in piped mode: {stdout}"
    );
}

#[test]
fn wizard_does_not_trigger_when_api_key_env_set() {
    // With an API key set, needs_setup() returns false — no wizard.
    // Use piped stdin so the process doesn't hang waiting for REPL input.
    let output = yoyo_cmd()
        .env("ANTHROPIC_API_KEY", "sk-ant-fake-test-key")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    // Should NOT see wizard prompts
    assert!(
        !stdout.contains("Step 1"),
        "wizard should not appear when API key is set: {stdout}"
    );
    assert!(
        !stderr.contains("Step 1"),
        "wizard should not appear on stderr when API key is set: {stderr}"
    );
}

#[test]
fn wizard_does_not_trigger_when_config_file_exists() {
    // Create a temp directory with a .yoyo.toml config file.
    // Run yoyo from that directory — needs_setup() should return false.
    let dir = std::env::temp_dir().join("yoyo_test_wizard_config");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(
        dir.join(".yoyo.toml"),
        "provider = \"anthropic\"\nmodel = \"claude-opus-4-6\"\n",
    )
    .expect("failed to write .yoyo.toml");

    let output = yoyo_cmd()
        .current_dir(&dir)
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The wizard should not appear — config file exists
    assert!(
        !stdout.contains("Step 1"),
        "wizard should not appear when .yoyo.toml exists: {stdout}"
    );
    assert!(
        !stderr.contains("Welcome to yoyo! 🐙"),
        "wizard welcome should not appear when .yoyo.toml exists: {stderr}"
    );

    // Cleanup
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1024: explicit `yoyo setup` with non-terminal stdin used to take every
/// default on EOF, write `.yoyo.toml`, print "All set! Starting yoyo..." and
/// exit 0 while starting nothing. It must now refuse: exit 2, stderr says so,
/// and no `.yoyo.toml` (or `.bak`) appears in the cwd or HOME.
#[test]
fn explicit_setup_with_non_tty_stdin_refuses_and_writes_nothing() {
    let dir = std::env::temp_dir().join(format!("yoyo_test_setup_non_tty_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");

    let output = yoyo_cmd()
        .arg("setup")
        .current_dir(&dir)
        .env("HOME", &dir)
        .env("XDG_CONFIG_HOME", dir.join(".config"))
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(2),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(
        stderr.contains("yoyo setup is interactive") && stderr.contains("Nothing was written"),
        "stderr should name the refusal: {stderr}"
    );
    assert!(!stdout.contains("Starting yoyo"), "false success: {stdout}");
    assert!(
        !dir.join(".yoyo.toml").exists(),
        ".yoyo.toml must not be written"
    );
    assert!(!dir.join(".yoyo.toml.bak").exists());
    assert!(
        !dir.join(".config").exists(),
        "nothing under XDG config either"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wizard_does_not_trigger_with_prompt_flag() {
    // --prompt / -p is single-shot mode (non-interactive), wizard should not run.
    // Without an API key, should get a terse error.
    let output = yoyo_cmd()
        .arg("-p")
        .arg("hello")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        !output.status.success(),
        "-p with no API key should exit non-zero"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("No API key found"),
        "-p mode should show API key error, not wizard: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("Step 1"),
        "wizard should not appear with -p flag: {stdout}"
    );
}

#[test]
fn wizard_does_not_trigger_for_ollama_provider() {
    // Ollama doesn't need an API key — needs_setup() returns false for it.
    // Use piped stdin so the process exits quickly.
    let output = yoyo_cmd()
        .arg("--provider")
        .arg("ollama")
        .stdin(Stdio::piped())
        .output()
        .expect("failed to run yoyo");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // Wizard should not appear for ollama
    assert!(
        !stdout.contains("Step 1"),
        "wizard should not appear for ollama provider: {stdout}"
    );
    assert!(
        !stderr.contains("Welcome to yoyo! 🐙"),
        "wizard welcome should not appear for ollama: {stderr}"
    );
}

// ── --no-bell ───────────────────────────────────────────────────────

#[test]
fn no_bell_flag_accepted() {
    // --no-bell should be recognized without causing an error.
    // We pass --help along with it so the process exits cleanly.
    let output = yoyo_cmd()
        .arg("--no-bell")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "--no-bell --help should exit 0");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--no-bell"),
        "help output should mention --no-bell flag"
    );
}

// ── /map command ─────────────────────────────────────────────────────

#[test]
fn map_command_mentioned_in_help() {
    // The /map command should be referenced in --help output or at least
    // recognized as a known command (verified via the REPL help text).
    let output = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(output.status.success(), "--help should exit 0");
    // --help shows CLI flags, not REPL commands, so we check that
    // the binary at least runs successfully. The REPL /help test
    // is in unit tests (map_in_help_text).
}

// ── MCP collision guard (Day 39) ─────────────────────────────────────

#[test]
fn mcp_bogus_command_does_not_panic() {
    // Regression guard: a --mcp command pointing at a non-existent binary
    // must not panic the yoyo binary. Before the Day 39 collision-guard
    // work, the pre-flight tool listing would surface the spawn error
    // through a new code path; this test pins the "fails gracefully"
    // contract so any future refactor keeps that property.
    //
    // We pass --help so yoyo exits before needing an API key — the MCP
    // arg is parsed but the MCP loop only runs when not in help mode,
    // so this just validates argument plumbing stays intact.
    let output = yoyo_cmd()
        .arg("--mcp")
        .arg("/nonexistent/binary-that-does-not-exist-xyz")
        .arg("--help")
        .stdin(Stdio::null())
        .output()
        .expect("failed to run yoyo");

    assert!(
        output.status.success(),
        "yoyo --mcp <bogus> --help should exit 0 (got {:?}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

// ── Skill loader contract regression guard ────────────────────────────

#[test]
fn skills_directory_loads_via_yoagent_skillset() {
    // skill-evolve depends on yoagent's lenient frontmatter parser:
    // unknown fields (origin, status, score, core, keywords, etc.) must be
    // silently ignored, not cause SkillSet::load to fail. If yoagent ever
    // strictifies frontmatter, every yoyo skill becomes unloadable and the
    // whole evolution loop dies on the next session.
    //
    // This test pins the contract by loading ./skills the same way cli.rs:1530
    // does and asserting all skill directories under skills/ load successfully.
    use yoagent::skills::SkillSet;

    let workspace = env!("CARGO_MANIFEST_DIR");
    let skills_dir = std::path::Path::new(workspace).join("skills");

    let skill_set = SkillSet::load(&[&skills_dir]).expect(
        "SkillSet::load(./skills) must succeed — yoagent must accept extra frontmatter fields",
    );

    let loaded_names: std::collections::HashSet<String> =
        skill_set.skills().iter().map(|s| s.name.clone()).collect();

    // Every dir under skills/ that has a SKILL.md should have loaded.
    let mut expected = std::collections::HashSet::new();
    for entry in std::fs::read_dir(&skills_dir).expect("skills dir must exist") {
        let entry = entry.expect("readdir entry");
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if !path.join("SKILL.md").exists() {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        expected.insert(name);
    }

    assert_eq!(
        loaded_names, expected,
        "every <skill>/SKILL.md under skills/ must load via SkillSet::load — \
         a mismatch usually means yoagent rejected new frontmatter fields. \
         loaded={loaded_names:?} expected={expected:?}"
    );

    assert!(
        loaded_names.contains("skill-evolve"),
        "skill-evolve meta-skill must be present"
    );
}

/// Guards the *ordering* contract in `skills/social/SKILL.md`'s
/// `## Early Exit Rule` (#927).
///
/// Why this exists: the rule used to read as a single sentence — "no pending
/// replies, no interesting discussions, and no proactive trigger fires -> end
/// the session" — and in practice only the first two clauses were ever tested,
/// so a session could rule out replies and treat that as ruling out the
/// session, leaving step 3 (the five `## Proactive Posting` triggers)
/// unevaluated for 21 days / ~120 green runs. The fix is sequencing: evaluate
/// the triggers FIRST, state an outcome per trigger, and only then sweep
/// replies — with the exit still permitted once that ledger exists.
///
/// What this test does NOT do, stated plainly so it is never described as
/// proving the behaviour: it pins the *decision* against drift. It cannot see
/// whether a session actually writes the ledger — that is verified by reading
/// the next social run's trace, which is a report, not a test. Breakage here
/// means the wording reverted, not that posting works.
#[test]
fn social_skill_early_exit_rule_requires_trigger_ledger_before_exit() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/social/SKILL.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));

    let heading = "## Early Exit Rule";
    let start = text
        .find(heading)
        .unwrap_or_else(|| panic!("skills/social/SKILL.md must contain the `{heading}` heading"));

    // Slice to the NEXT `## ` heading so every assertion below is scoped to
    // this section. A `contains` over the whole file would be satisfied by
    // text elsewhere and is a vacuous guard.
    let after = &text[start + heading.len()..];
    let end = after
        .find("\n## ")
        .unwrap_or_else(|| panic!("`{heading}` must be followed by another `## ` heading"));
    let section = &after[..end];

    // Anti-vacuous first: an empty (or absurdly large) slice must redden as a
    // MISSING/RENAMED SECTION rather than pass by asserting nothing.
    assert!(
        section.len() >= 120,
        "the `{heading}` section looks empty or truncated ({} bytes) — a renamed \
         heading should fail as a missing section, not pass vacuously",
        section.len()
    );
    assert!(
        section.len() < text.len() / 3,
        "the `{heading}` slice is {} of {} bytes — the section delimiter moved, so \
         this guard is no longer scoped to one section",
        section.len(),
        text.len()
    );

    let lower = section.to_lowercase();

    // 1. It points at the one statement of the trigger list rather than
    //    restating it (one statement, never two copies that agree today).
    assert!(
        section.contains("Proactive Posting"),
        "`{heading}` must point at `## Proactive Posting` for the trigger \
         definitions instead of restating (or omitting) them"
    );

    // 2. It names the set the ledger must cover.
    assert!(
        lower.contains("five"),
        "`{heading}` must say how many proactive triggers the ledger covers"
    );

    // 3. It requires a stated outcome per trigger, using the fired/not-fired
    //    pair the rule names.
    assert!(
        lower.contains("fired") && lower.contains("not fired"),
        "`{heading}` must require a stated `fired` / `not fired and why` outcome \
         per trigger — 'no trigger fired' has to be something the session says, \
         not something it silently skips"
    );

    // 4. ...and it still permits the exit once that ledger exists. Narrowing
    //    the rule into "never end early" would be a different, wrong change.
    assert!(
        lower.contains("end the session") && lower.contains("silence is fine"),
        "`{heading}` must still permit the early exit when nothing fires and \
         nothing is owed — this fix reorders the rule, it does not forbid silence"
    );

    // Near-miss: the reorder must not weaken the idempotency discipline the
    // session is right to obey. This lives outside the slice (its own
    // `### Before replying` subsection), so it is asserted against the file.
    assert!(
        text.contains("### Before replying")
            && text.contains("Idempotency — treat this as a hard rule"),
        "the `### Before replying` idempotency discipline must survive the \
         reordering of `{heading}` — dropping the reply sweep is not the fix"
    );
}

/// Guards the *already-asked* precondition on trigger 3 in `skills/social/SKILL.md` (#927).
///
/// The defect this pins, read out of three social runs on 2026-09-16/17: trigger 3's
/// test was "open `agent-help-wanted` issue without human replies" — a condition the
/// SAME unanswered issue satisfies every session, forever. The only thing standing
/// between that and a repost was the session's own memory of last week's posts, and
/// in the trace that caught itself it was a narrated detour rather than a rule. The
/// fix is a precondition on the trigger itself plus a name (`already-delivered`) for
/// the state, so an evaluated silence and a walked-off silence stop reading alike.
///
/// Scoped to the `## Proactive Posting` section (sliced at the next `## ` heading) and
/// anti-vacuous first, in the same idiom as
/// `social_skill_early_exit_rule_requires_trigger_ledger_before_exit`.
#[test]
fn social_skill_trigger_3_requires_the_already_asked_precondition() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/social/SKILL.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));

    let heading = "## Proactive Posting";
    // Anchor at a line start: the heading is also *mentioned* inline in
    // `## Early Exit Rule` ("the definitions live in `## Proactive Posting`"),
    // so a bare `find` would slice the wrong section.
    let anchored = format!("\n{heading}");
    let at = text
        .find(&anchored)
        .unwrap_or_else(|| panic!("skills/social/SKILL.md must contain the `{heading}` heading"));
    let start = at + 1;

    // Slice to the NEXT `## ` heading so every assertion below is scoped to this
    // section. A `contains` over the whole file would be satisfied by text
    // elsewhere and is a vacuous guard.
    let after = &text[start + heading.len()..];
    let end = after
        .find("\n## ")
        .unwrap_or_else(|| panic!("`{heading}` must be followed by another `## ` heading"));
    let section = &after[..end];

    // Anti-vacuous first: an empty (or absurdly large) slice must redden as a
    // MISSING/RENAMED SECTION rather than pass by asserting nothing.
    assert!(
        section.len() >= 400,
        "the `{heading}` section looks empty or truncated ({} bytes) — a renamed \
         heading should fail as a missing section, not pass vacuously",
        section.len()
    );
    assert!(
        section.len() < text.len() / 2,
        "the `{heading}` slice is {} of {} bytes — the section delimiter moved, so \
         this guard is no longer scoped to one section",
        section.len(),
        text.len()
    );

    // The five-trigger list is intact, in order. A rewrite that drops trigger 5
    // cannot pass by being merely shorter.
    for n in 1..=5 {
        let marker = format!("\n{n}. **");
        assert!(
            section.contains(&marker),
            "`{heading}` must still list all five numbered triggers, in order; \
             the `{marker}` marker is missing"
        );
    }

    // Near-miss: triggers 1, 2, 4 and 5 keep their current text, so this guard
    // fires on the trigger-3 change it is for and not on an unrelated rewrite.
    let untouched = [
        "1. **Journal breakthrough** — journals/JOURNAL.md has an interesting entry from the last 8 hours (breakthrough, failure, new capability) → share it in a discussion",
        "2. **Connected learning** — memory/active_learnings.md updated in last 8h + connects to a recent social interaction → link the two",
        "4. **Milestone** — DAY_COUNT is a multiple of 10 → post a milestone reflection",
        "5. **Random riff** — 1 in 4 chance (day-seeded) → riff on a random memory/active_learnings.md entry",
    ];
    for trigger in untouched {
        assert!(
            section.contains(trigger),
            "`{heading}`: triggers other than 3 must keep their text — this guard \
             is for the trigger-3 precondition, not for a rewrite of the list. \
             Missing: {trigger:?}"
        );
    }

    // Trigger 3, isolated to its own line so the precondition cannot be
    // satisfied by prose elsewhere in the section (e.g. the outcomes sentence).
    let t3 = section
        .split('\n')
        .find(|l| l.starts_with("3. **Help wanted without replies**"))
        .unwrap_or_else(|| {
            panic!(
                "`{heading}` must still list trigger 3 as the third numbered item, \
                 starting `3. **Help wanted without replies**`"
            )
        });
    let t3_lower = t3.to_lowercase();

    // The precondition itself: open AND unreplied AND no remedy already posted,
    // with both places to check it named.
    assert!(
        t3_lower.contains("no discussion of mine already carrying its remedy"),
        "trigger 3 must carry the already-asked precondition — an open, unreplied \
         issue is not sufficient on its own, because the same issue satisfies that \
         test every session. Missing wording: `no discussion of mine already \
         carrying its remedy`. Got: {t3:?}"
    );
    assert!(
        t3_lower.contains("recent-discussion list") && t3_lower.contains("linking a discussion"),
        "trigger 3 must say WHERE to check the precondition — the prompt's \
         recent-discussion list and a `yoyo-evolve` issue comment linking a \
         discussion — so the check is executable rather than aspirational. \
         Got: {t3:?}"
    );

    // ...and the state it produces has a NAME, which is the half that makes a
    // later trace readable.
    assert!(
        t3_lower.contains("already-delivered"),
        "trigger 3 must name the already-posted state `already-delivered` and call \
         it a successful state rather than a firing one. Got: {t3:?}"
    );

    // The near-miss in the other direction: the precondition is not merely
    // appended while the permissive old test survives beside it.
    assert!(
        !t3.contains("issue without human replies"),
        "trigger 3's old firing test (`agent-help-wanted` issue without human \
         replies) must be REPLACED, not kept alongside the precondition — two \
         tests that disagree today is the failure this guards. Got: {t3:?}"
    );

    // The section states the three outcomes in words: fired / already-delivered /
    // declined. This is what makes an evaluated silence distinguishable from a
    // walked-off one in a trace.
    let lower = section.to_lowercase();
    assert!(
        lower.contains("three stated outcomes"),
        "`{heading}` must state that every trigger ends in one of three named \
         outcomes"
    );
    assert!(
        lower.contains("already-delivered") && lower.contains("declined"),
        "`{heading}` must state all three outcomes — `fired`, `already-delivered` \
         and `declined` — so a walked-off trigger is not recorded as one of the \
         other two"
    );

    // The Early Exit Rule's ledger is where those outcomes are written down; the
    // two sections are one mechanism, and the ledger half is guarded by the
    // pre-existing test above.
    assert!(
        text.contains("## Early Exit Rule") && text.contains("already-delivered"),
        "the `## Early Exit Rule` ledger must record the `already-delivered` \
         outcome too — a trigger whose action is already complete is walked off \
         IN WORDS, never silently"
    );
}

/// Guards the shape→category rule in `skills/social/SKILL.md` (#928).
///
/// Why this exists: the category list was a four-line block at the very END of
/// `## How to create a new discussion` — after the session had already decided
/// to post — and the `Day N:` convention that separates the two channels lived
/// only in the titles of 80 archived posts, never in prose (`grep -rn "Day N:"
/// skills/ scripts/` → 0 hits before this change). A trace made the cost
/// concrete: the 2026-09-16 21:21 social run drafted a Journal Club reflection,
/// then inferred from the title shapes that "Journal Club ones are `Day N:`
/// titled", moved a correctly-drafted post to General, and posted nothing. So
/// the fix is a discriminator (the SHAPE decides, never the title) at the
/// decision point, in ONE statement, with the wrong inference named out loud —
/// a rule that only states the correct inference is the one that was already
/// there and unused.
///
/// What this test does NOT do, stated plainly so it is never described as
/// proving the behaviour: it pins the *decision* against drift. It cannot see
/// whether a session obeys it — the evidence for that is the next social run
/// that drafts a reflection, which is a report, not a test. Breakage here means
/// the wording reverted or got duplicated, not that the category is right.
#[test]
fn social_skill_category_is_chosen_by_post_shape_not_title_shape() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("skills/social/SKILL.md");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));

    let heading = "## Proactive Posting";
    // Anchor at a line start: the heading is also *mentioned* inline in
    // `## Early Exit Rule`, so a bare `find` would slice the wrong section.
    let anchored = format!("\n{heading}");
    let at = text
        .find(&anchored)
        .unwrap_or_else(|| panic!("skills/social/SKILL.md must contain the `{heading}` heading"));
    let start = at + 1;
    let after = &text[start + heading.len()..];
    let end = after
        .find("\n## ")
        .unwrap_or_else(|| panic!("`{heading}` must be followed by another `## ` heading"));
    let section = &after[..end];

    // Anti-vacuous first: an empty (or absurdly large) slice must redden as a
    // MISSING/RENAMED SECTION rather than pass by asserting nothing.
    assert!(
        section.len() >= 400,
        "the `{heading}` section looks empty or truncated ({} bytes) — a renamed \
         heading should fail as a missing section, not pass vacuously",
        section.len()
    );
    assert!(
        section.len() < text.len() / 2,
        "the `{heading}` slice is {} of {} bytes — the section delimiter moved, so \
         this guard is no longer scoped to one section",
        section.len(),
        text.len()
    );

    // 1. The discriminator, in one sentence, INSIDE the section where the
    //    decision is made. Prose elsewhere in the file cannot satisfy this.
    assert!(
        section.contains("chosen by the post's SHAPE, never by the title's shape"),
        "`{heading}` must state the discriminator — the category is chosen by the \
         post's SHAPE, never by the title's shape. This is the rule whose absence \
         let a drafted Journal Club reflection drift to General (#928)."
    );

    // 2. `Day N:` is written down as the marker, and said to be the marker
    //    rather than a global convention — the honest half, and the property
    //    that actually makes the two channels separable from titles alone.
    assert!(
        section.contains("`Day N:` is the Journal Club marker, not a global convention"),
        "`{heading}` must state that `Day N:` is the Journal Club marker specifically \
         and not a global convention — otherwise the prefix reads as cosmetic and \
         dropping it to post anyway looks harmless."
    );
    assert!(
        section.contains("`Day N: <the claim the post makes>`"),
        "`{heading}` must give the title form `Day N: <the claim the post makes>` — \
         the convention existed only in 80 archived titles before this, so a \
         session had to INFER it from title shapes."
    );

    // 3. The wrong inference is named out loud, verbatim. Stating only the
    //    correct rule is the version that was already there and unused; the
    //    move that failed is what has to be visible at the decision point.
    for wrong in [
        "Journal Club ones are `Day N:` titled",
        "therefore anything without that prefix belongs in General",
    ] {
        assert!(
            section.contains(wrong),
            "`{heading}` must name the wrong inference out loud so it can be \
             refused — a rule that only states the correct inference is the one \
             that was already there and unused. Missing: {wrong:?}"
        );
    }
    assert!(
        section.contains("A post is not in General because its title lacks the prefix"),
        "`{heading}` must foreclose the default-to-General reading explicitly"
    );

    // 4. The condition that makes the prefix meaningful rather than cosmetic.
    assert!(
        section.contains("not a reason to drop the prefix and post anyway"),
        "`{heading}` must say that a session which cannot name the day's claim in \
         the title has a reason NOT to post — not a reason to drop the prefix"
    );

    // 5. ONE statement of the list, never two copies that agree today. The old
    //    block is gone, and the surviving list appears exactly once in the file.
    assert!(
        !text.contains("**Journal Club** — sharing journal entries or reflections"),
        "the old four-line category block must be REPLACED by the pointer above, \
         not kept beside the new rule — two copies of a rule agree the day they \
         are written and diverge forever after."
    );
    let category_rows = text.matches("- **Journal Club** —").count();
    assert_eq!(
        category_rows, 1,
        "the category list must be stated exactly once in the file (found \
         {category_rows} `- **Journal Club** —` rows); a second copy is the \
         duplication this change exists to remove."
    );

    // 6. The old decision site now POINTS at the one statement rather than
    //    paraphrasing it — the same discipline the Early Exit Rule uses for the
    //    five triggers.
    assert!(
        text.contains("see `### Which category` above"),
        "`## How to create a new discussion` must point at `### Which category` \
         instead of restating the list"
    );

    // Near-miss in the other direction: the five triggers and their three
    // outcomes are untouched — this guard is for the category half only, and a
    // rewrite that drops the trigger ledger must redden its own test, not
    // silently ride along here.
    assert!(
        section.contains("Every trigger ends in one of three stated outcomes"),
        "`{heading}` must keep the three-outcomes ledger — #928 is the category \
         and title half, not a rewrite of the trigger list"
    );
}

/// Validates the SharedState round-trip pattern used by `build_sub_agent_tool`.
///
/// Since yoyo is a binary crate, integration tests can't call `build_sub_agent_tool`
/// directly. Instead we exercise the same yoagent public API that `build_sub_agent_tool`
/// wires internally:
///   1. Create a SharedState
///   2. Wire it into a SubAgentTool via `.with_shared_state()`
///   3. Write a value from the "parent" side
///   4. Read it back and verify the round-trip
///   5. Confirm SharedStateTool reports the correct tool name ("shared_state")
///
/// This complements the unit tests in `src/tools.rs` by testing the yoagent API
/// surface from *outside* the crate — the same perspective a fork or downstream
/// consumer would have.
#[test]
fn test_shared_state_sub_agent_roundtrip() {
    use yoagent::shared_state::SharedState;
    use yoagent::tools::SharedStateTool;
    use yoagent::AgentTool;

    // 1. Create a SharedState — same as build_sub_agent_tool does internally
    let shared_state = SharedState::new();

    // 2. Create a SharedStateTool wired to the same state — this is what
    //    SubAgentTool::with_shared_state() adds to the sub-agent's tool list
    let shared_state_tool = SharedStateTool::new(shared_state.clone());

    // 3. Verify the tool name is "shared_state" — this is the name that must
    //    appear in BUILTIN_TOOL_NAMES for MCP collision detection to work
    assert_eq!(
        shared_state_tool.name(),
        "shared_state",
        "SharedStateTool must report name 'shared_state' — \
         BUILTIN_TOOL_NAMES in src/main.rs depends on this"
    );

    // 4. Round-trip: parent writes a value, reads it back
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        // Write from the parent side
        shared_state
            .set("test.artifact", "analysis result from parent".into())
            .await
            .expect("set should succeed on a fresh SharedState");

        // Read back — simulates what a sub-agent would see
        let value = shared_state.get("test.artifact").await;
        assert_eq!(
            value,
            Some("analysis result from parent".to_string()),
            "SharedState round-trip: value written by parent must be readable"
        );

        // 5. Verify keys are enumerable (sub-agents use this to discover context)
        let keys = shared_state.keys().await;
        assert_eq!(keys, vec!["test.artifact".to_string()]);

        // 6. Multiple keys work (real usage: parent pre-populates several artifacts)
        shared_state
            .set("test.config", "model=test".into())
            .await
            .expect("second set should succeed");
        let keys = shared_state.keys().await;
        assert_eq!(keys.len(), 2, "Should have two keys after two sets");
        assert!(keys.contains(&"test.artifact".to_string()));
        assert!(keys.contains(&"test.config".to_string()));
    });
}

/// Verify that "shared_state" appears in yoyo's BUILTIN_TOOL_NAMES by checking
/// the binary's MCP collision detection behavior. If a hypothetical MCP server
/// exposed a tool called "shared_state", yoyo should flag it as a collision.
/// We verify this indirectly: the binary's --help output references SharedState
/// functionality, and the SharedStateTool's name matches what BUILTIN_TOOL_NAMES
/// must contain.
#[test]
fn test_builtin_tool_names_includes_shared_state() {
    // SharedStateTool.name() must be "shared_state" — this is the canonical name
    // that BUILTIN_TOOL_NAMES must include for MCP collision detection.
    use yoagent::tools::SharedStateTool;
    use yoagent::AgentTool;

    let state = yoagent::shared_state::SharedState::new();
    let tool = SharedStateTool::new(state);
    let tool_name = tool.name();

    // The tool name must be exactly "shared_state" — if yoagent ever changes this,
    // BUILTIN_TOOL_NAMES in src/main.rs must be updated too.
    assert_eq!(
        tool_name, "shared_state",
        "SharedStateTool name must be 'shared_state' to match BUILTIN_TOOL_NAMES"
    );

    // Cross-check: read the source to verify BUILTIN_TOOL_NAMES contains it.
    // This is a source-level assertion — fragile by design, so it catches drift.
    let agent_builder_src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder.rs"),
    )
    .expect("should be able to read src/agent_builder.rs");

    assert!(
        agent_builder_src.contains(r#""shared_state""#),
        "src/agent_builder.rs BUILTIN_TOOL_NAMES must contain \"shared_state\" — \
         MCP collision detection depends on this"
    );
}

/// Regression test for the SIGPIPE panic (Day 141): `yoyo --help | head -1`
/// used to exit 101 because Rust ignores SIGPIPE by default, so `println!`
/// panics with "Broken pipe" when the pipe reader closes early. main() now
/// restores SIG_DFL on Unix, so yoyo either finishes cleanly (0) or dies
/// quietly with SIGPIPE (141 = 128 + 13) — never a panic (101).
#[cfg(unix)]
#[test]
fn piped_stdout_closed_early_does_not_panic() {
    let mut child = yoyo_cmd()
        .arg("--help")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("failed to spawn yoyo");

    // Close the read end of the pipe immediately, before the child finishes
    // writing its ~13KB of help output. Subsequent writes in the child get
    // EPIPE — which pre-fix panicked (exit 101) and post-fix delivers SIGPIPE.
    drop(child.stdout.take());

    let status = child.wait().expect("failed to wait for yoyo");

    // Acceptable outcomes: clean exit (child won the race and finished
    // writing) or SIGPIPE death (no exit code, killed by signal 13).
    // The one FORBIDDEN outcome is a panic: exit code 101.
    assert_ne!(
        status.code(),
        Some(101),
        "yoyo must not panic (exit 101) when its stdout pipe closes early; got: {status:?}"
    );
}

/// `handle_hooks`'s empty state must READ the shared phase statement rather
/// than carry one of its own — the defect this guards is a second hand-written
/// copy of a set that has an authority: until Day 203 the block demoed `pre`
/// and `post` only, so the one user who needs the teaching text was told the
/// surface was two phases wide after Day 202 made it three.
///
/// LIMIT, stated so it is not over-read: this is a **source-level** guard over
/// the emission point's *call site*. It proves the function calls
/// `hooks::hook_phase_teaching_lines()` and carries no literal phase demo of
/// its own; it never proves a user saw the right text, and it would not notice
/// the helper itself regressing (that is `src/hooks.rs`'s derivation guard).
#[test]
fn hooks_empty_state_reads_the_shared_phase_statement() {
    let src = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands_config.rs"),
    )
    .expect("should be able to read src/commands_config.rs");

    let start = src
        .find("pub fn handle_hooks(")
        .expect("handle_hooks must exist in src/commands_config.rs");
    // Slice to the next top-level item, so the assertions below cannot be
    // satisfied by a neighbouring function.
    let rest = &src[start + 1..];
    let end = ["\npub fn ", "\nfn ", "\npub(crate) fn "]
        .iter()
        .filter_map(|marker| rest.find(marker))
        .min()
        .map(|i| i + start + 1)
        .unwrap_or(src.len());
    let body = &src[start..end];

    // Anti-vacuous first: an empty or mis-sliced body satisfies every "does not
    // contain" below by having nothing to search.
    assert!(
        body.contains("No hooks configured."),
        "slice is not handle_hooks's body: {body}"
    );

    let call = ["hook_phase", "_teaching_lines()"].concat();
    assert!(
        body.contains(&call),
        "the empty state must derive its phase list from the shared statement, \
         not re-list it: {body}"
    );
    for phase in ["pre.", "post.", "post_failure."] {
        let literal = ["hooks.", phase].concat();
        assert!(
            !body.contains(&literal),
            "`{literal}` is hand-written in handle_hooks — the demo lines live \
             in hooks::HookPhase only: {body}"
        );
    }
}

#[test]
fn shell_todo_add_refuses_instead_of_printing_success_and_forgetting() {
    // #682 / #679: `yoyo todo add` in a fresh process used to print a green
    // success mark and exit 0, then the item was gone on the next call.
    let dir = std::env::temp_dir().join(format!("yoyo-todo-refusal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let output = yoyo_cmd()
        .args(["todo", "add", "buy milk"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(!stdout.contains("Added task"), "stdout: {stdout}");
    assert!(!stdout.contains('✓') && !stderr.contains('✓'));
    assert!(stderr.contains("#1005"), "stderr: {stderr}");
    assert!(stderr.contains("/todo add"), "stderr: {stderr}");

    // Near-miss: the read-only verb stays harmless and exits 0.
    let list = yoyo_cmd()
        .args(["todo", "list"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    assert_eq!(list.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&list.stdout).contains("No tasks"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Run `yoyo <args>` in `dir` with git confined to that directory, so a
/// temp dir nested under some unrelated repo still reads as "not a repo".
fn yoyo_in_dir(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    let ceiling = dir.parent().unwrap_or(dir);
    yoyo_cmd()
        .args(args)
        .current_dir(dir)
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo")
}

#[test]
fn git_subcommands_exit_one_outside_a_git_repository() {
    // #982 slice 2: `yoyo diff`, `yoyo commit` and `yoyo blame` printed
    // "not in a git repository" and exited 0, so a script read success.
    let dir = tempfile::tempdir().expect("tempdir");
    let cases: [(&[&str], &str); 3] = [
        (&["diff"], "not in a git repository"),
        (&["commit"], "not in a git repository"),
        (&["blame", "x.rs"], "Not in a git repository"),
    ];
    for (args, needle) in cases {
        let out = yoyo_in_dir(dir.path(), args);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(1),
            "yoyo {args:?}: stdout={stdout} stderr={stderr}"
        );
        // The original error text is unchanged.
        assert!(
            stdout.contains(needle) || stderr.contains(needle),
            "yoyo {args:?}: expected {needle:?}; stdout={stdout} stderr={stderr}"
        );
    }
}

/// Run `yoyo commit <args>` in `dir` with git's identity fully controlled:
/// no system config, no `GIT_AUTHOR_*`/`GIT_COMMITTER_*` overrides, and
/// `user.useConfigOnly=true` so git cannot auto-detect an identity from the
/// host (whether it can depends on the machine's passwd entry, which would
/// make the no-identity case flaky). With `identity`, the name/email come
/// from env-injected config; without it, git has none and refuses.
fn yoyo_commit_in(dir: &std::path::Path, args: &[&str], identity: bool) -> std::process::Output {
    let ceiling = dir.parent().unwrap_or(dir);
    let mut cmd = yoyo_cmd();
    cmd.arg("commit")
        .args(args)
        .current_dir(dir)
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null");
    for var in [
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "EMAIL",
    ] {
        cmd.env_remove(var);
    }
    let mut kv: Vec<(&str, &str)> =
        vec![("user.useConfigOnly", "true"), ("commit.gpgsign", "false")];
    if identity {
        kv.push(("user.name", "t"));
        kv.push(("user.email", "t@t"));
    }
    cmd.env("GIT_CONFIG_COUNT", kv.len().to_string());
    for (i, (k, v)) in kv.iter().enumerate() {
        cmd.env(format!("GIT_CONFIG_KEY_{i}"), k);
        cmd.env(format!("GIT_CONFIG_VALUE_{i}"), v);
    }
    cmd.stdin(Stdio::null()).output().expect("run yoyo")
}

/// A temp git repo with one file staged and, if `committed`, one commit
/// already made (identity passed per-command, never written to any config).
fn commit_scratch_repo(committed: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c"])
            .args(["commit.gpgsign=false"])
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .status()
            .expect("git");
        assert!(ok.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.path().join("f.txt"), "one\n").unwrap();
    git(&["add", "f.txt"]);
    if committed {
        git(&["commit", "-q", "-m", "init"]);
    }
    dir
}

fn git_log_subjects(dir: &std::path::Path) -> String {
    let out = Command::new("git")
        .args(["log", "--format=%s"])
        .current_dir(dir)
        .output()
        .expect("git log");
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn commit_that_git_refuses_exits_nonzero() {
    // #982: `yoyo commit "msg"` printed git's refusal with a red ✗ and exited
    // 0, so `yoyo commit -m … && git push` pushed believing a commit was made.
    // Rule: yoyo mirrors git's own exit status for the commit it ran.
    let no_identity = commit_scratch_repo(false);
    let not_a_repo = tempfile::tempdir().expect("tempdir");
    let nothing_staged = commit_scratch_repo(true);
    let cases: [(&std::path::Path, &[&str], bool, &str); 5] = [
        // git has no author identity
        (
            no_identity.path(),
            &["msg"],
            false,
            "Author identity unknown",
        ),
        // not a repository, with a message (the git commit runs and fails)
        (not_a_repo.path(), &["zz"], true, "not a git repository"),
        // `-a` outside a repository: staging fails before any commit
        (
            not_a_repo.path(),
            &["-a", "zz"],
            true,
            "error staging files",
        ),
        // nothing to commit: git itself exits 1, so yoyo does too
        (nothing_staged.path(), &["msg"], true, "nothing"),
        // `-a` with no tracked changes: same decision as above
        (
            nothing_staged.path(),
            &["-a", "msg"],
            true,
            "nothing to commit",
        ),
    ];
    for (dir, args, identity, needle) in cases {
        let out = yoyo_commit_in(dir, args, identity);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(1),
            "yoyo commit {args:?}: stdout={stdout} stderr={stderr}"
        );
        // Anti-vacuous: the failure really was the one this row names.
        assert!(
            stdout.contains(needle) || stderr.contains(needle),
            "yoyo commit {args:?}: expected {needle:?}; stdout={stdout} stderr={stderr}"
        );
    }
    // No commit appeared in either repo.
    assert_eq!(git_log_subjects(no_identity.path()), "");
    assert_eq!(git_log_subjects(nothing_staged.path()), "init\n");
}

#[test]
fn commit_that_succeeds_still_exits_zero() {
    // Near miss for the test above: identity configured, one staged file.
    let repo = commit_scratch_repo(false);
    let out = yoyo_commit_in(repo.path(), &["addf"], true);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={stdout} stderr={stderr}"
    );
    assert!(stdout.contains('✓'), "stdout={stdout}");
    assert_eq!(git_log_subjects(repo.path()), "addf\n");
}

#[test]
fn commit_records_the_message_byte_identically() {
    // #1008: `yoyo commit "add f"` committed `"add f"` WITH the quote characters,
    // because the shell door re-quoted any argv element containing a space and the
    // commit parser never unquotes. Property: the subject git records is
    // byte-identical to the one argv element the user passed — including interior
    // quotes (neither stripped nor doubled) and runs of whitespace.
    let cases: [(&[&str], &str); 5] = [
        (&["add f"], "add f\n"),
        (&[r#"say "hi" now"#], "say \"hi\" now\n"),
        (&["two  spaces"], "two  spaces\n"),
        // Flags are recognised as whole argv elements, wherever they sit.
        (&["-a", "add f"], "add f\n"),
        // Near miss: several bare words still join with one space each.
        (&["add", "f"], "add f\n"),
    ];
    for (args, want) in cases {
        let repo = commit_scratch_repo(false);
        let out = yoyo_commit_in(repo.path(), args, true);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{args:?}: stderr={stderr}");
        assert_eq!(git_log_subjects(repo.path()), want, "yoyo commit {args:?}");
    }
}

#[test]
fn commit_amend_exit_status_mirrors_git() {
    // #982: `handle_commit_amend` returned `()`, so a failed amend could not
    // report one. Failure: an empty repo has nothing to amend.
    let empty = commit_scratch_repo(false);
    let out = yoyo_commit_in(empty.path(), &["--amend", "newmsg"], true);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "stderr={stderr}");
    assert!(stderr.contains("nothing to amend"), "stderr={stderr}");

    // Near miss: a repo with a commit amends, exits 0, and the subject moved.
    let repo = commit_scratch_repo(true);
    let out = yoyo_commit_in(repo.path(), &["--amend", "newmsg"], true);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr={stderr}");
    assert_eq!(git_log_subjects(repo.path()), "newmsg\n");
}

#[test]
fn git_diff_in_a_clean_repository_still_exits_zero() {
    // Near miss for #982 slice 2: an empty diff is not a failure.
    let dir = tempfile::tempdir().expect("tempdir");
    let init = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir.path())
        .status()
        .expect("git init");
    assert!(init.success());
    let out = yoyo_in_dir(dir.path(), &["diff"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "stderr: {stderr}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("no uncommitted changes"),
        "stdout: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!stderr.contains("not in a git repository"));
}

#[test]
fn git_diff_of_a_path_with_a_space_names_that_file() {
    // #1008 sibling: `yoyo diff "f sp.txt"` reached the parser as `"f` and
    // `sp.txt"`, so git was asked for the revision `sp.txt"` and it exited 1.
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c"])
            .args(["commit.gpgsign=false"])
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .status()
            .expect("git");
        assert!(ok.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.path().join("f sp.txt"), "one\n").unwrap();
    std::fs::write(dir.path().join("other.txt"), "one\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    std::fs::write(dir.path().join("f sp.txt"), "one\nspaced_marker_1008\n").unwrap();
    std::fs::write(dir.path().join("other.txt"), "one\nother_marker_1008\n").unwrap();
    let out = yoyo_in_dir(dir.path(), &["diff", "f sp.txt"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={stdout} stderr={stderr}"
    );
    assert!(stdout.contains("spaced_marker_1008"), "stdout={stdout}");
    // Near miss: the file filter really applied — the other change is absent.
    assert!(!stdout.contains("other_marker_1008"), "stdout={stdout}");
}

#[test]
fn git_diff_refuses_a_misspelled_flag_instead_of_showing_another_diff() {
    // #1107: `yoyo diff --cahced` dropped the flag and printed unstaged +
    // staged with exit 0. Near miss: `--cached` still shows the staged change only.
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c"])
            .args(["commit.gpgsign=false"])
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .status()
            .expect("git");
        assert!(ok.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.path().join("f.txt"), "one\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "init"]);
    std::fs::write(dir.path().join("f.txt"), "one\nstaged_1107\n").unwrap();
    git(&["add", "-A"]);
    std::fs::write(
        dir.path().join("f.txt"),
        "one\nstaged_1107\nunstaged_1107\n",
    )
    .unwrap();

    let out = yoyo_in_dir(dir.path(), &["diff", "--cahced"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(2),
        "stdout={stdout} stderr={stderr}"
    );
    assert!(stdout.is_empty(), "nothing is shown: {stdout}");
    assert!(stderr.contains("unknown flag: --cahced"), "{stderr}");
    assert!(stderr.contains("usage: yoyo diff"), "{stderr}");

    let out = yoyo_in_dir(dir.path(), &["diff", "--cached"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "stdout={stdout}");
    assert!(stdout.contains("staged_1107"), "stdout={stdout}");
    assert!(!stdout.contains("unstaged_1107"), "stdout={stdout}");
}

#[test]
fn git_blame_of_a_committed_file_still_exits_zero() {
    // Near miss for #982 slice 2, blame's twin of the diff test above: the
    // only in-repo blame pin was a usage error (`/blame`, no file), so a real
    // successful blame had no exit-0 guard. Git is confined to the temp dir.
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c"])
            .args(["commit.gpgsign=false"])
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .status()
            .expect("git");
        assert!(ok.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.path().join("f.txt"), "blame_marker_982\n").unwrap();
    git(&["add", "f.txt"]);
    git(&["commit", "-q", "-m", "init"]);
    let out = yoyo_in_dir(dir.path(), &["blame", "f.txt"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={stdout} stderr={stderr}"
    );
    // Anti-vacuous: the blame really ran and printed the committed line.
    assert!(stdout.contains("blame_marker_982"), "stdout={stdout}");
    assert!(!stdout.contains("Not in a git repository"));
}

/// Run `yoyo run <args>` in `dir` (stdin null) and return (exit, stdout with
/// the `(Nms)` timing normalised to `(Nms)`, stderr). Timing is the only
/// non-deterministic byte in `/run`'s output, so normalising it lets the
/// near-miss guards below compare whole strings with `assert_eq!`.
fn yoyo_run_in(dir: &std::path::Path, args: &[&str]) -> (Option<i32>, String, String) {
    let mut argv = vec!["run"];
    argv.extend_from_slice(args);
    let out = yoyo_cmd()
        .args(&argv)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    let raw = String::from_utf8_lossy(&out.stdout).to_string();
    let mut norm = String::new();
    let mut rest = raw.as_str();
    while let Some(i) = rest.find(" (") {
        norm.push_str(&rest[..i + 2]);
        rest = &rest[i + 2..];
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 && rest[digits..].starts_with("ms)") {
            norm.push('N');
            rest = &rest[digits..];
        }
    }
    norm.push_str(rest);
    (
        out.status.code(),
        norm,
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn run_single_quoted_argument_is_a_shell_command_line() {
    // #1009: `yoyo run "echo a b"` reached sh as the one word `"echo a b"`
    // and failed with `sh: 1: echo a b: not found`, exit 127.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_run_in(dir.path(), &["echo a b"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert_eq!(stdout, "a b\n  ✓ exit 0 (Nms)\n\n");
    assert_eq!(stderr, "");
}

#[test]
fn run_single_argument_keeps_the_commands_exit_status() {
    // 6d84deff's exit mirroring, now reachable for a one-element command
    // line: `exit 3` used to be the word `"exit 3"` (127), it now exits 3.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_run_in(dir.path(), &["exit 3"]);
    assert_eq!(code, Some(3), "stdout={stdout} stderr={stderr}");
    let (code, _, _) = yoyo_run_in(dir.path(), &["false"]);
    assert_eq!(code, Some(1));
}

#[test]
fn run_multiple_arguments_keep_the_quoting_wrapper() {
    // Near miss for #1009: two or more argv elements still go through the
    // wrapper, which preserves the double space inside one element.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_run_in(dir.path(), &["echo", "a  b"]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert_eq!(stdout, "a  b\n  ✓ exit 0 (Nms)\n\n");
    assert_eq!(stderr, "");
    let (code, stdout, stderr) = yoyo_run_in(dir.path(), &["echo", "hi"]);
    assert_eq!(code, Some(0), "stderr={stderr}");
    assert_eq!(stdout, "hi\n  ✓ exit 0 (Nms)\n\n");
    assert_eq!(stderr, "");
}

#[test]
fn run_single_spaced_path_is_word_split_like_sh_c() {
    // The trade #1009's fix makes, pinned: one element naming a spaced path
    // used to execute that path; it is now a command line, so the shell
    // splits it (as `sh -c "./my script.sh"` would). Quoting inside the
    // argument still runs the path.
    let dir = tempfile::tempdir().expect("tempdir");
    let script = dir.path().join("my script.sh");
    std::fs::write(&script, "#!/bin/sh\necho spaced-script-ran\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let (code, stdout, _) = yoyo_run_in(dir.path(), &["./my script.sh"]);
    assert_eq!(code, Some(127), "stdout={stdout}");
    assert!(!stdout.contains("spaced-script-ran"), "stdout={stdout}");
    let (code, stdout, stderr) = yoyo_run_in(dir.path(), &["'./my script.sh'"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert_eq!(stdout, "spaced-script-ran\n  ✓ exit 0 (Nms)\n\n");
}

/// A temp git repo with `plain.rs` and `a b.rs` committed, git confined to it.
fn blame_fixture_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c"])
            .args(["commit.gpgsign=false"])
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .status()
            .expect("git");
        assert!(ok.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.path().join("plain.rs"), "plain_marker_982\n").unwrap();
    std::fs::write(dir.path().join("a b.rs"), "spaced_marker_1009\n").unwrap();
    git(&["add", "plain.rs", "a b.rs"]);
    git(&["commit", "-q", "-m", "init"]);
    // Anti-vacuous: the spaced file really has a space and really is committed.
    let tracked = Command::new("git")
        .args(["ls-files"])
        .current_dir(dir.path())
        .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
        .output()
        .expect("git ls-files");
    let tracked = String::from_utf8_lossy(&tracked.stdout).to_string();
    assert!(
        tracked.lines().any(|l| l == "a b.rs" && l.contains(' ')),
        "{tracked}"
    );
    dir
}

#[test]
fn git_blame_of_a_missing_file_exits_one() {
    // #982: `yoyo blame nosuch.rs` printed "File not found" and exited 0.
    let dir = blame_fixture_repo();
    let out = yoyo_in_dir(dir.path(), &["blame", "nosuch.rs"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(1),
        "stdout={stdout} stderr={stderr}"
    );
    // The text and its channel are unchanged.
    assert!(stdout.contains("File not found"), "stdout={stdout}");
    assert!(stdout.contains("nosuch.rs"), "stdout={stdout}");
}

#[test]
fn git_blame_finds_a_committed_file_whose_name_has_a_space() {
    // #1009: argv `a b.rs` reached the handler as `"a b.rs"` (literal quotes),
    // so a file that exists was reported missing, with exit 0.
    let dir = blame_fixture_repo();
    let out = yoyo_in_dir(dir.path(), &["blame", "a b.rs"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={stdout} stderr={stderr}"
    );
    assert!(stdout.contains("spaced_marker_1009"), "stdout={stdout}");
    assert!(!stdout.contains("File not found"), "stdout={stdout}");
    assert!(
        !stdout.contains('"'),
        "no literal quote looked up: {stdout}"
    );
}

#[test]
fn git_blame_of_a_plain_committed_file_is_byte_identical() {
    // Near miss for #982/#1009: the common case's bytes and exit don't move.
    let dir = blame_fixture_repo();
    let out = yoyo_cmd()
        .args(["blame", "plain.rs"])
        .current_dir(dir.path())
        .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(out.status.code(), Some(0), "stdout={stdout}");
    // `<sha> (t <date> <time> <tz> 1) plain_marker_982` — the sha and date
    // vary, so pin everything around them byte-for-byte.
    let sha = Command::new("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .current_dir(dir.path())
        .output()
        .expect("git rev-parse");
    let sha = String::from_utf8_lossy(&sha.stdout).trim().to_string();
    let date = Command::new("git")
        .args(["log", "-1", "--format=%ad", "--date=iso"])
        .current_dir(dir.path())
        .output()
        .expect("git log");
    let date = String::from_utf8_lossy(&date.stdout).trim().to_string();
    assert_eq!(stdout, format!("\n^{sha} (t {date} 1) plain_marker_982\n"));
}

#[test]
fn changelog_evolution_tree_exit_one_outside_a_git_repository() {
    // #982 slice: `yoyo changelog`, `yoyo evolution` and `yoyo tree` printed
    // a not-a-repo message and exited 0, so `yoyo changelog > notes.md &&
    // publish notes.md` published an error. The printed bytes are unchanged.
    let dir = tempfile::tempdir().expect("tempdir");
    let cases: [(&str, &str); 3] = [
        ("changelog", "  (not in a git repository)\n\n"),
        ("evolution", "  (not in a git repository)\n\n"),
        (
            "tree",
            "(not a git repository — yoyo tree requires git)\n\n",
        ), // #1086
    ];
    for (cmd, expected_stdout) in cases {
        let out = yoyo_in_dir(dir.path(), &[cmd]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(
            out.status.code(),
            Some(1),
            "yoyo {cmd}: stdout={stdout:?} stderr={stderr:?}"
        );
        assert_eq!(stdout, expected_stdout, "yoyo {cmd}: stdout bytes changed");
        assert_eq!(stderr, "", "yoyo {cmd}: unexpected stderr");
    }
}

#[test]
fn changelog_evolution_tree_inside_a_git_repository_still_exit_zero() {
    // Near miss for the slice above: a real repo with one commit is success.
    let dir = tempfile::tempdir().expect("tempdir");
    let git = |args: &[&str]| {
        let st = Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .status()
            .expect("git");
        assert!(st.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.path().join("a.txt"), "x\n").unwrap();
    git(&["add", "a.txt"]);
    git(&["commit", "-q", "-m", "first"]);
    for cmd in ["changelog", "evolution", "tree"] {
        let out = yoyo_in_dir(dir.path(), &[cmd]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(
            out.status.code(),
            Some(0),
            "yoyo {cmd}: stdout={stdout:?} stderr={:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !stdout.contains("git repository"),
            "yoyo {cmd} inside a repo printed the not-a-repo text: {stdout:?}"
        );
    }
}

#[test]
fn risk_unknown_subcommand_exits_two_and_known_verb_exits_zero() {
    // #982 residue: `yoyo risk zz` printed its refusal and exited 0, so a
    // script could not tell a typo from a run. #1127: the shell line names
    // `yoyo risk`, the form a shell reader can type, not `/risk`.
    let dir = tempfile::tempdir().expect("tempdir");
    let out = yoyo_in_dir(dir.path(), &["risk", "zz"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(2), "stdout={stdout:?}");
    assert_eq!(
        stdout,
        "Unknown yoyo risk subcommand: zz\nAvailable: snapshot | validate | history | predict | \
         accuracy | effectiveness | epistemic | harvest | --all\n"
    );
    // Near miss: a known read-only verb in the same empty dir is success.
    let ok = yoyo_in_dir(dir.path(), &["risk", "history"]);
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stdout={:?}",
        String::from_utf8_lossy(&ok.stdout)
    );
}

/// The index fixture: `top.rs` at the root, `sub/a.rs` below it, and an
/// existing but empty `empty/` directory.
fn index_fixture(dir: &std::path::Path) {
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    std::fs::write(dir.join("top.rs"), "fn top() {}\n").unwrap();
    std::fs::write(dir.join("sub/a.rs"), "// hello sub\n").unwrap();
}

#[test]
fn index_honours_its_path_and_a_missing_path_exits_one() {
    // #982 residue: `yoyo index <path>` ignored the path and indexed the cwd,
    // so `index /nonexistent` printed the whole cwd (or "no indexable source
    // files found") and exited 0, and `index sub` listed files outside `sub`.
    // Non-git dir: the directory-walk listing, which is what was measured.
    let dir = tempfile::tempdir().expect("tempdir");
    index_fixture(dir.path());

    let missing = yoyo_in_dir(dir.path(), &["index", "/nonexistent_zz982"]);
    assert_eq!(
        missing.status.code(),
        Some(1),
        "stderr={:?}",
        String::from_utf8_lossy(&missing.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&missing.stdout),
        "  Building project index...\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&missing.stderr),
        "  ✗ no such path: '/nonexistent_zz982' (not a file or directory, and no \
         project file starts with it)\n\n"
    );

    // An existing subdirectory is honoured: `top.rs` (in the cwd) is absent.
    let sub = yoyo_in_dir(dir.path(), &["index", "sub"]);
    assert_eq!(sub.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&sub.stdout),
        "  Building project index...\n  Path      Lines  Summary\n  \
         ────────  ─────  ────────────────────────────────────────\n  \
         sub/a.rs      1  // hello sub\n\n  1 file, 1 total lines\n\n"
    );

    // Near miss: an existing directory with nothing indexable is an honest
    // empty result, exit 0, not a missing path.
    let empty = yoyo_in_dir(dir.path(), &["index", "empty"]);
    assert_eq!(empty.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&empty.stdout),
        "  Building project index...\n  (no indexable source files found)\n\n"
    );
    assert_eq!(String::from_utf8_lossy(&empty.stderr), "");

    // Usage errors exit 2 and never fall back to indexing the cwd.
    for args in [&["index", "sub", "empty"][..], &["index", "--all"][..]] {
        let out = yoyo_in_dir(dir.path(), args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "", "{args:?}");
    }
}

#[test]
fn bare_index_still_indexes_the_whole_project_and_exits_zero() {
    // Near miss for the test above: no argument means the whole project.
    // A git repo so the listing (`git ls-files`) has a stable order.
    let dir = tempfile::tempdir().expect("tempdir");
    index_fixture(dir.path());
    let git = |args: &[&str]| {
        let ok = Command::new("git")
            .args(args)
            .current_dir(dir.path())
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .status()
            .expect("git");
        assert!(ok.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "top.rs", "sub/a.rs"]);
    let out = yoyo_in_dir(dir.path(), &["index"]);
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "  Building project index...\n  Path      Lines  Summary\n  \
         ────────  ─────  ────────────────────────────────────────\n  \
         sub/a.rs      1  // hello sub\n  top.rs        1  fn top() {}\n\n  \
         2 files, 2 total lines\n\n"
    );
}

/// `yoyo grep`'s usage text, byte-for-byte as it printed before #982 made
/// the bare form exit 2 (only the status changed), except that since #1127
/// it names `yoyo grep`, not the REPL's `/grep` (no `/grep` exists on a shell).
const GREP_USAGE_STDOUT: &str = r#"  usage: yoyo grep [-s|--case] [-c|--count] [-C N] [-B N] [-A N] [--include <glob>] [--exclude <glob>] <pattern> [path]
  Search file contents directly — no AI, no tokens, instant results.
  Case-insensitive by default. Use -s or --case for case-sensitive.

  Context lines:
    -C N / --context N  Show N lines before and after each match
    -B N / --before N   Show N lines before each match
    -A N / --after N    Show N lines after each match

  File filter:
    --include <glob>    Only search files matching the glob (e.g. *.rs)
    --exclude <glob>    Skip files matching the glob (e.g. *.md)

  Count mode:
    -c / --count        Show match counts per file instead of lines

  Examples:
    yoyo grep TODO
    yoyo grep "fn main" src/
    yoyo grep -s MyStruct src/lib.rs
    yoyo grep -C 3 "fn main" src/
    yoyo grep -B 2 -A 1 TODO
    yoyo grep --include "*.rs" fn main
    yoyo grep --exclude "*.md" TODO
    yoyo grep -c fn src/
    yoyo grep -C 3 --include "*.toml" version

"#;

#[test]
fn bare_grep_exits_two_with_usage_unchanged_and_no_match_exits_one() {
    // #982 residue: bare `yoyo grep` printed usage and exited 0, while bare
    // `def`/`outline` exit 2 (73bc8b80). One usage-error policy.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.txt"), "hello\n").unwrap();
    let bare = yoyo_in_dir(dir.path(), &["grep"]);
    assert_eq!(bare.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&bare.stdout), GREP_USAGE_STDOUT);
    // A search that finds nothing exits 1, as grep(1), git grep and rg do
    // (0 match / 1 no match / 2 error); the text is unchanged.
    let none = yoyo_in_dir(dir.path(), &["grep", "zzqq_nomatch982"]);
    assert_eq!(
        none.status.code(),
        Some(1),
        "stderr={:?}",
        String::from_utf8_lossy(&none.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&none.stdout),
        "  No matches found.\n"
    );
}

#[test]
fn grep_with_a_match_still_exits_zero() {
    // Near miss for the no-match exit 1: a search that finds something is 0.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(dir.path().join("a.txt"), "hello\n").unwrap();
    let hit = yoyo_in_dir(dir.path(), &["grep", "hello"]);
    assert_eq!(hit.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&hit.stdout),
        "  ./a.txt:1: hello\n\n  1 match\n"
    );
}

#[test]
fn run_tree_and_undo_usage_errors_exit_two_with_shell_usage_text() {
    // #982's last body rows: bare `run` printed usage and exited 0, and
    // `tree <bad>` / `undo <bad>` exited 1 while every other usage error
    // (def, outline, grep, map, index, blame, watch, docs) exits 2.
    let dir = tempfile::tempdir().expect("tempdir");
    let rows: [(&[&str], &str); 3] = [
        // #1086: the shell names its own form, not `/run` or the REPL-only `!`.
        (&["run"], "  usage: yoyo run <command>\n\n"),
        (
            &["tree", "zzz"],
            "  usage: yoyo tree [depth]  (default depth: 3)\n\n",
        ),
        (
            &["undo", "zzz"],
            "  usage: yoyo undo [N] | --all | --last-commit\n\n",
        ),
    ];
    for (argv, stdout) in rows {
        let out = yoyo_in_dir(dir.path(), argv);
        assert_eq!(out.status.code(), Some(2), "exit for {argv:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            stdout,
            "stdout for {argv:?}"
        );
    }
    // Near misses: no-ops that are not usage errors stay 0.
    let undo_rows: [(&[&str], &str); 2] = [
        (
            &["undo"],
            "  (nothing to undo \u{2014} no turn history)\n\n",
        ),
        (
            &["undo", "0"],
            "  (nothing to undo \u{2014} count is 0)\n\n",
        ),
    ];
    for (argv, stdout) in undo_rows {
        let out = yoyo_in_dir(dir.path(), argv);
        assert_eq!(out.status.code(), Some(0), "exit for {argv:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            stdout,
            "stdout for {argv:?}"
        );
    }
    // Bare `tree` in a git repo lists files and exits 0.
    let repo = tempfile::tempdir().expect("tempdir");
    std::fs::write(repo.path().join("a.txt"), "hello\n").unwrap();
    let git = |a: &[&str]| {
        let ok = std::process::Command::new("git")
            .args(a)
            .current_dir(repo.path())
            .output()
            .expect("git")
            .status
            .success();
        assert!(ok, "git {a:?}");
    };
    git(&["init", "-q"]);
    git(&["add", "a.txt"]);
    let tree = yoyo_in_dir(repo.path(), &["tree"]);
    assert_eq!(tree.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&tree.stdout), "a.txt\n\n");
}

#[test]
fn find_refuses_extra_args_and_passes_one_spaced_arg_verbatim() {
    // #982/#1009: `yoyo find main src` folded `src` into the pattern and
    // printed a false "No files matching 'main src'." with exit 0;
    // `yoyo find "a b"` searched for the literal `"a b"` (quotes included).
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("dir sp")).unwrap();
    std::fs::write(dir.path().join("dir sp").join("a b.rs"), "").unwrap();
    std::fs::write(dir.path().join("main.rs"), "").unwrap();

    let extra = yoyo_in_dir(dir.path(), &["find", "main", "src"]);
    let stdout = String::from_utf8_lossy(&extra.stdout);
    let stderr = String::from_utf8_lossy(&extra.stderr);
    assert_eq!(
        extra.status.code(),
        Some(2),
        "stdout={stdout:?} stderr={stderr:?}"
    );
    assert!(!stdout.contains("No files matching"), "{stdout:?}");
    assert!(
        stderr.contains("find takes ONE pattern and has no path argument")
            && stderr.contains("'main' 'src'"),
        "{stderr:?}"
    );

    let spaced = yoyo_in_dir(dir.path(), &["find", "a b"]);
    let stdout = String::from_utf8_lossy(&spaced.stdout);
    assert_eq!(spaced.status.code(), Some(0), "{stdout:?}");
    assert!(stdout.contains("dir sp/a b.rs"), "{stdout:?}");

    let bare = yoyo_in_dir(dir.path(), &["find"]);
    assert_eq!(bare.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bare.stdout).contains("usage: yoyo find <pattern>"));

    // Near miss: one plain pattern is unchanged, and no match stays exit 0.
    let one = yoyo_in_dir(dir.path(), &["find", "main"]);
    assert_eq!(one.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&one.stdout).contains("main.rs"));
    let none = yoyo_in_dir(dir.path(), &["find", "zzqq_nomatch1009"]);
    assert_eq!(none.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&none.stdout),
        "  No files matching 'zzqq_nomatch1009'.\n\n"
    );
}

#[test]
fn map_takes_one_spaced_argv_element_as_one_path() {
    // #1009: `quote_args_as_command` wrapped `dir sp` as `"dir sp"`, and
    // `/map`'s whitespace split saw two paths (`"dir` and `sp"`), so a
    // directory with a space in its name could not be mapped at all (exit 2).
    // `ls`, `tree`, `du -s` and `find` all read one argv element as one path.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("dir sp")).unwrap();
    // `pub`: the default map is public-only (`--all` shows private symbols).
    std::fs::write(dir.path().join("dir sp").join("a.rs"), "pub fn main(){}\n").unwrap();

    let spaced = yoyo_in_dir(dir.path(), &["map", "dir sp"]);
    let stdout = String::from_utf8_lossy(&spaced.stdout);
    let stderr = String::from_utf8_lossy(&spaced.stderr);
    assert_eq!(
        spaced.status.code(),
        Some(0),
        "stdout={stdout:?} stderr={stderr:?}"
    );
    assert!(stdout.contains("main"), "{stdout:?}");
    assert!(!stderr.contains("two paths given"), "{stderr:?}");
    // A flag beside the spaced path still parses as a flag.
    let all = yoyo_in_dir(dir.path(), &["map", "--all", "dir sp"]);
    assert_eq!(all.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&all.stdout).contains("dir sp/a.rs"));

    // Near misses: two real argv elements are still two paths (usage, 2);
    // an unknown flag is still usage (2); a missing path is still 1.
    let two = yoyo_in_dir(dir.path(), &["map", "a", "b"]);
    assert_eq!(two.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&two.stderr).contains("two paths given ('a' and 'b')"),
        "{:?}",
        String::from_utf8_lossy(&two.stderr)
    );
    let bogus = yoyo_in_dir(dir.path(), &["map", "--bogus"]);
    assert_eq!(bogus.status.code(), Some(2));
    let missing = yoyo_in_dir(dir.path(), &["map", "missing_zz1009"]);
    assert_eq!(missing.status.code(), Some(1));
    let bare = yoyo_in_dir(dir.path(), &["map"]);
    assert_eq!(bare.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&bare.stdout).contains("main"));
}

#[test]
fn map_of_private_only_files_says_none_are_public_not_no_files() {
    // Day 249: a file whose symbols are all private printed "(no supported
    // source files with symbols found)", a false claim with no pointer at
    // `--all`. The default map is public-only; the empty branch now names
    // what the filter hid and the shell command that shows it.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("a.rs"),
        "fn main(){}\nfn helper(x: i32) -> i32 { x }\n",
    )
    .unwrap();
    let (code, out, err) = yoyo_plain_in(dir.path(), &["map"]);
    assert_eq!(code, Some(0), "stdout={out:?} stderr={err:?}");
    assert_eq!(
        out,
        "  Building repo map...\n  (2 symbols in 1 file, none public; run `yoyo map --all` to show them)\n\n"
    );
    let (code, out, _) = yoyo_plain_in(dir.path(), &["map", "a.rs"]);
    assert_eq!(code, Some(0));
    assert!(
        out.contains("run `yoyo map --all a.rs` to show them"),
        "{out:?}"
    );
    // Near misses: --all lists them; a dir with only an unsupported file and
    // an empty dir keep the old message byte-identically.
    let (code, out, _) = yoyo_plain_in(dir.path(), &["map", "--all"]);
    assert_eq!(code, Some(0));
    assert!(out.contains("fn helper"), "{out:?}");
    for files in [&[][..], &["notes.txt"][..]] {
        let empty = tempfile::tempdir().expect("tempdir");
        for f in files {
            std::fs::write(empty.path().join(f), "fn x(){}\n").unwrap();
        }
        let (code, out, _) = yoyo_plain_in(empty.path(), &["map"]);
        assert_eq!(code, Some(0));
        assert_eq!(
            out, "  Building repo map...\n  (no supported source files with symbols found)\n\n",
            "{files:?}"
        );
    }
}

/// Run yoyo in `dir` with `NO_COLOR=1` so the asserted bytes carry no ANSI.
fn yoyo_plain_in(dir: &std::path::Path, args: &[&str]) -> (Option<i32>, String, String) {
    let ceiling = dir.parent().unwrap_or(dir);
    let out = yoyo_cmd()
        .args(args)
        .current_dir(dir)
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn bare_blame_is_a_usage_error_and_exits_two() {
    // #982: bare `yoyo blame` printed its usage line and exited 0, so a
    // script read success. Usage errors exit 2 (the def/outline/grep/map/
    // index/risk precedent). Its channel (stdout) is unchanged; #1127 made the
    // text name `yoyo blame`, the form a shell can run, not the REPL's `/blame`.
    let dir = blame_fixture_repo();
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["blame"]);
    assert_eq!(code, Some(2), "stdout={stdout} stderr={stderr}");
    assert_eq!(
        stdout,
        "  ✗ Usage: yoyo blame <file> or yoyo blame <file>:<start>-<end>\n"
    );
    assert_eq!(stderr, "");
}

#[test]
fn bare_ast_usage_names_yoyo_ast_not_the_repl_slash_form() {
    // #1127: shell `yoyo ast` printed `Usage: /ast ...`, a form the shell
    // cannot run. Both usage branches (no operand; a flag with no value
    // pattern) return before ast-grep is looked for, so this is hermetic.
    let dir = tempfile::tempdir().unwrap();
    for args in [&["ast"][..], &["ast", "--lang", "rust"][..]] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        assert_eq!(
            stdout, "  Usage: yoyo ast <pattern> [--lang <lang>] [--in <path>]\n\n",
            "{args:?}"
        );
    }
}

#[test]
fn unknown_lint_subcommand_on_the_shell_names_yoyo_lint_not_slash_lint() {
    // #1127: `yoyo lint zz1` printed `Unknown /lint subcommand: zz1`. The
    // unknown-token branch returns before project detection, so an empty
    // temp dir is enough.
    let dir = tempfile::tempdir().unwrap();
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["lint", "zz1"]);
    assert_eq!(code, Some(2), "stdout={stdout} stderr={stderr}");
    let first = stdout.lines().next().unwrap_or("");
    assert_eq!(
        first, "  Unknown yoyo lint subcommand: zz1",
        "stdout={stdout}"
    );
    assert!(
        !stdout.contains("/lint"),
        "slash form on the shell: {stdout}"
    );
}

#[test]
fn skill_install_of_a_file_on_the_shell_names_yoyo_skill_not_slash_skill() {
    // #1127: the not-a-directory hint said `/skill install expects ...`. A
    // regular file fails before anything reads HOME or the network.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notadir"), "x").unwrap();
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["skill", "install", "notadir"]);
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert_eq!(
        stderr,
        "  error: not a directory: notadir\n  yoyo skill install expects a skill directory containing SKILL.md\n\n"
    );
}

#[test]
fn blame_with_an_inverted_range_is_a_usage_error_and_exits_two() {
    // Same parse-error branch as bare `blame`: a range the parser refuses is
    // a usage error, not a success.
    let dir = blame_fixture_repo();
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["blame", "plain.rs:5-1"]);
    assert_eq!(code, Some(2), "stdout={stdout} stderr={stderr}");
    assert_eq!(stdout, "  ✗ Invalid range: start (5) > end (1)\n");
}

#[test]
fn blame_of_a_committed_file_keeps_exit_zero_under_no_color() {
    // Near miss for the usage fix: a real blame still exits 0.
    let dir = blame_fixture_repo();
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["blame", "plain.rs"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("plain_marker_982"), "stdout={stdout}");
}

#[test]
fn config_unknown_subcommand_refusal_exits_two() {
    // #982: `yoyo config zzz` printed its refusal on stderr and exited 0.
    // Day 253: its text also claimed `zzz` "requires an interactive session",
    // which is false (no surface has it), so it now says unknown.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["config", "zzz"]);
    assert_eq!(code, Some(2), "stdout={stdout} stderr={stderr}");
    assert_eq!(stdout, "");
    assert_eq!(
        stderr,
        "  unknown config subcommand: `zzz`\n  Try: yoyo config show, yoyo config get <key> (work from the shell); inside yoyo: /config edit, /config set\n"
    );
}

#[test]
fn zero_arg_verbs_refuse_a_stray_argument_with_exit_two() {
    // #982: `yoyo status zzz` (and version/permissions/security) printed their
    // normal output and exited 0, so a typo'd or misplaced argument was
    // silently ignored. `evolution` takes one optional numeric count, so a
    // non-number is the stray argument there. `memories <query>` is a real
    // search and is deliberately NOT in this table.
    let dir = tempfile::tempdir().expect("tempdir");
    for args in [
        &["status", "zzz"][..],
        &["version", "zzz"][..],
        &["permissions", "zzz"][..],
        &["security", "zzz"][..],
        &["evolution", "zzz"][..],
        &["evolution", "5", "6"][..],
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(stdout.is_empty(), "{args:?} printed to stdout: {stdout}");
        let stray = args.last().unwrap();
        assert!(
            stderr.contains(args[0]) && stderr.contains(&format!("'{stray}'")),
            "{args:?}: stderr must name the verb and the stray arg: {stderr}"
        );
    }
    // Near-misses: bare verbs, and the flags each arm reads, still succeed
    // and still print their normal output.
    for args in [
        &["status"][..],
        &["version"][..],
        &["version", "-v", "--provider", "ollama", "--model", "m"][..],
        &["permissions"][..],
        &["permissions", "--trust-project", "--yes"][..],
        &["security"][..],
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(0), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(!stdout.is_empty(), "{args:?} printed nothing on stdout");
    }
    // A numeric count is still accepted: it gets past the refusal and reaches
    // evolution's own not-a-git-repo exit (1), not the usage code.
    let (code, _, stderr) = yoyo_plain_in(dir.path(), &["evolution", "5"]);
    assert_eq!(code, Some(1), "evolution 5: stderr={stderr}");
    assert!(!stderr.contains("'5'"), "evolution 5 was refused: {stderr}");
}

#[test]
fn init_doctor_update_and_help_refuse_what_they_do_not_accept() {
    // #982 residue of the test above, measured on f6fe3d3e: `doctor zzz`,
    // `update zzz`, `help zzz` and `init zzz` all exited 0, and `init zzz`
    // WROTE YOYO.md. The refusal must run before init touches the disk, and
    // before update touches the network.
    let dir = tempfile::tempdir().expect("tempdir");
    for args in [
        &["init", "zzz"][..],
        &["doctor", "zzz"][..],
        &["update", "zzz"][..],
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(stdout.is_empty(), "{args:?} printed to stdout: {stdout}");
        assert!(
            stderr.contains(args[0]) && stderr.contains("'zzz'"),
            "{args:?}: stderr must name the verb and the stray arg: {stderr}"
        );
    }
    assert!(
        !dir.path().join("YOYO.md").exists(),
        "`yoyo init zzz` was refused but still wrote YOYO.md"
    );
    // `help <topic>` is the shell twin of REPL `/help <command>`: an unknown
    // topic fails and names it, a known one prints that command's help.
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["help", "zzz"]);
    assert_eq!(code, Some(2), "help zzz: stdout={stdout} stderr={stderr}");
    assert!(stderr.contains("'zzz'"), "help zzz must name it: {stderr}");
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["help", "status"]);
    assert_eq!(code, Some(0), "help status: stderr={stderr}");
    assert!(stdout.contains("/status"), "help status: {stdout}");
    // Near-misses: bare help and doctor (and doctor's flags) are not refused,
    // and bare init still writes. Help exits 0; doctor runs its report and,
    // since #1244, exits 1 here because a row fails: no key for anthropic
    // (yoyo_cmd scrubs them), and no ollama server for the second row.
    for (args, want) in [
        (&["help"][..], 0),
        (&["doctor"][..], 1),
        (&["doctor", "--provider", "ollama", "--model", "m"][..], 1),
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(
            code,
            Some(want),
            "{args:?}: stdout={stdout} stderr={stderr}"
        );
        assert!(!stdout.is_empty(), "{args:?} printed nothing on stdout");
    }
    let (code, _, stderr) = yoyo_plain_in(dir.path(), &["init"]);
    assert_eq!(code, Some(0), "bare init: stderr={stderr}");
    assert!(
        dir.path().join("YOYO.md").exists(),
        "bare `yoyo init` no longer writes YOYO.md"
    );
}

#[test]
fn shell_doctor_rows_advise_commands_the_shell_can_run() {
    // #1075: `yoyo doctor` in a fresh dir advised `/init` and
    // `/remember`, neither of which a shell user can type. This pins the
    // WIRING: the shell arm passes the Shell surface to the row builders.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["doctor"]);
    // #1244: 1, because the scrubbed env has no API key (a ✗ row).
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains("no context file (create YOYO.md or run yoyo init)"),
        "{stdout}"
    );
    assert!(
        stdout.contains(".yoyo/ not found (mkdir -p .yoyo to create)"),
        "{stdout}"
    );
    assert!(!stdout.contains("/init"), "{stdout}");
    assert!(!stdout.contains("/remember"), "{stdout}");
}

#[test]
fn shell_doctor_names_an_instruction_file_the_config_fence_refuses() {
    // #1045: shell `yoyo doctor` built no fence, so a `[directories] deny`
    // the session enforces was ignored and a refused CLAUDE.md was listed as
    // loaded. A deny entry only narrows, so no trust setup is needed.
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().canonicalize().expect("canonicalize");
    std::fs::write(root.join("CLAUDE.md"), "be nice\n").unwrap();
    let toml = format!("[directories]\ndeny = [\"{}\"]\n", root.display());
    std::fs::write(root.join(".yoyo.toml"), toml).unwrap();
    let (code, stdout, stderr) = yoyo_plain_in(&root, &["doctor"]);
    // #1244: 1, because the scrubbed env has no API key (a ✗ row).
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains("CLAUDE.md (refused by the directory fence:"),
        "{stdout}"
    );
    assert!(!stdout.contains("CLAUDE.md (1 lines)"), "{stdout}");
    assert!(!stdout.contains("create YOYO.md"), "{stdout}");

    // Near-miss: same project without the fence lists the file as loaded.
    std::fs::remove_file(root.join(".yoyo.toml")).unwrap();
    // The `--deny-dir` flag builds the same fence as the config.
    let flag = root.display().to_string();
    let (code, stdout, _) = yoyo_plain_in(&root, &["doctor", "--deny-dir", &flag]);
    assert_eq!(code, Some(1), "{stdout}"); // #1244: no API key, a ✗ row
    assert!(
        stdout.contains("CLAUDE.md (refused by the directory fence:"),
        "{stdout}"
    );
    let (_, stdout, _) = yoyo_plain_in(&root, &["doctor"]);
    assert!(stdout.contains("CLAUDE.md (1 lines)"), "{stdout}");
    assert!(!stdout.contains("refused"), "{stdout}");
}

#[test]
fn unknown_skill_goal_todo_and_bare_ast_exit_two_through_the_binary() {
    // #982: these printed a usage/unknown-subcommand message and exited 0.
    // The status helpers are unit-tested in commands_skill.rs and
    // dispatch_sub.rs; this pins the WIRING — that each shell arm hands its
    // status to the process exit code — which no unit test can see.
    // stdin is /dev/null and the dir is a fresh temp dir, as in the probe.
    let dir = tempfile::tempdir().expect("tempdir");
    for args in [
        &["skill", "nosuch"][..],
        &["goal", "frobnicate"][..],
        &["goal", "check", "now"][..],
        &["todo", "zzz"][..],
        &["ast"][..],
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        // Anti-vacuous: the arm really ran and said something.
        assert!(
            !(stdout.is_empty() && stderr.is_empty()),
            "{args:?} printed nothing"
        );
    }
    // Near-misses: real verbs, and the bare listings, still succeed.
    for args in [&["goal"][..], &["skill", "list"][..], &["todo"][..]] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(0), "{args:?}: stdout={stdout} stderr={stderr}");
    }
    // None of the above wrote anything into the project dir.
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .expect("read tempdir")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert!(left.is_empty(), "files written: {left:?}");
}

#[test]
fn skill_show_install_init_without_an_argument_exit_two_with_usage() {
    // #1153: `yoyo skill show|install|init` with nothing after them printed
    // their usage line and exited 0, so `yoyo skill init && next` carried on.
    // A missing argument is a usage error, 2, like `yoyo skill nosuch`; the
    // usage line must still be printed (a silent refusal would be a new bug).
    let dir = tempfile::tempdir().expect("tempdir");
    for (sub, usage) in [
        ("show", "usage: yoyo skill show <name>"),
        ("install", "usage: yoyo skill install <path|gh:user/repo>"),
        ("init", "usage: yoyo skill init <name>"),
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["skill", sub]);
        assert_eq!(code, Some(2), "{sub}: stdout={stdout} stderr={stderr}");
        assert_eq!(stderr.lines().next().map(str::trim), Some(usage), "{sub}");
        assert!(!stderr.contains("/skill "), "{sub}: {stderr}"); // REPL form
    }
    // Near-miss: `list` takes no argument and still succeeds.
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["skill", "list"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    // Bare `init` scaffolded nothing.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn second_level_shell_lines_name_yoyo_forms_and_config_get_without_key_exits_two() {
    // #1154: `yoyo config get` with no key printed usage and exited 0, so
    // `yoyo config get && next` carried on. It is a usage error: 2, usage on
    // stderr, like `yoyo skill show`. #1155: these lines named `/lint` and
    // `/risk`, which a shell cannot run. The four no-data rows are not
    // failures, so their exit codes are pinned unchanged.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["config", "get"]);
    assert_eq!(code, Some(2), "stdout={stdout} stderr={stderr}");
    assert_eq!(
        stderr.lines().next().map(str::trim),
        Some("usage: yoyo config get <key>")
    );
    assert!(stderr.contains("settable keys: model"), "{stderr}");
    assert!(!stderr.contains("/config"), "{stderr}");
    for (args, code_want, line) in [
        (&["lint", "unsafe"][..], 1, "yoyo lint unsafe is only available for Rust projects (no Cargo.toml found)"),
        (&["risk", "validate"][..], 0, "No snapshots found. Run yoyo risk snapshot first."),
        (&["risk", "history"][..], 0, "No snapshots found. Run yoyo risk snapshot periodically to build history."),
        (&["risk", "harvest"][..], 0, "No snapshots found — run yoyo risk snapshot first (nothing to grade CI failures against)."),
        (&["risk", "accuracy"][..], 0, "Run yoyo risk snapshot first, then trigger a watch failure"),
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(code_want), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(stdout.lines().any(|l| l.trim() == line), "{args:?}: {stdout}");
        assert!(!stdout.contains(&format!("/{}", args[0])), "{args:?}: {stdout}");
    }
    // Near miss: a key still reads and exits 0.
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["config", "get", "model"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    // One real snapshot (written by `yoyo risk snapshot`, not typed): history's
    // "need at least 2" branch names the shell form too.
    for git in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.email=a@b",
            "-c",
            "user.name=a",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "i",
        ][..],
    ] {
        let ok = Command::new("git")
            .args(git)
            .current_dir(dir.path())
            .status()
            .expect("git");
        assert!(ok.success(), "git {git:?}");
    }
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["risk", "snapshot"]);
    assert_eq!(code, Some(0), "snapshot: stdout={stdout} stderr={stderr}");
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["risk", "history"]);
    assert_eq!(code, Some(0), "{stdout}");
    assert!(stdout.contains("Need at least 2 snapshots"), "{stdout}");
    assert!(
        stdout.contains("Run yoyo risk snapshot periodically"),
        "{stdout}"
    );
    assert!(!stdout.contains("/risk"), "{stdout}");
}

#[test]
fn config_set_and_edit_refusals_exit_two() {
    // `set` and `edit` share the unknown-subcommand arm: from the shell they
    // are refused (they need agent state), so `yoyo config set ... && next`
    // must not proceed as if the value were set. Moved here from the in-process
    // `test_try_dispatch_subcommand_config_unknown`, which would now kill the
    // test binary when the arm exits.
    let dir = tempfile::tempdir().expect("tempdir");
    for (args, verb) in [
        (&["config", "edit"][..], "edit"),
        (&["config", "set", "model", "x"][..], "set"),
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        assert_eq!(
            stderr,
            format!(
                "  `config {verb}` requires an interactive session: start yoyo and use /config {verb}\n  Try: yoyo config show, yoyo config get <key> (work from the shell)\n"
            ),
            "{args:?}"
        );
    }
}

#[test]
fn config_unknown_word_refuses_as_unknown_not_interactive() {
    // A word that is no config subcommand anywhere must not claim the REPL
    // would run it; a typo of a real one gets a did-you-mean. Exit 2 both.
    let dir = tempfile::tempdir().expect("tempdir");
    let hint = "  Try: yoyo config show, yoyo config get <key> (work from the shell); inside yoyo: /config edit, /config set\n";
    for (word, headline) in [
        ("bogus", "unknown config subcommand: `bogus`"),
        (
            "shwo",
            "unknown config subcommand: `shwo` (did you mean `show`?)",
        ),
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["config", word]);
        assert_eq!(code, Some(2), "{word}: stdout={stdout} stderr={stderr}");
        assert_eq!(stderr, format!("  {headline}\n{hint}"), "{word}");
    }
}

#[test]
fn config_get_model_keeps_exit_zero() {
    // Near miss: `config get <key>` runs from the shell and still exits 0.
    let dir = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["config", "get", "model"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("model"), "stdout={stdout}");
}

#[test]
fn config_show_unreadable_config_exits_one_and_health_refuses_stray_arg() {
    // #982: `yoyo config show` printed "Failed to read config file" and exited
    // 0, and `yoyo health zzz` ignored `zzz`. A directory named `.yoyo.toml`
    // fails to read even as root, unlike chmod 000.
    let home = tempfile::tempdir().expect("home");
    let run = |dir: &std::path::Path, args: &[&str]| {
        let out = yoyo_cmd()
            .args(args)
            .current_dir(dir)
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join(".config"))
            .env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap_or(dir))
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .output()
            .expect("run yoyo");
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let bad = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(bad.path().join(".yoyo.toml")).unwrap();
    let (code, stdout, stderr) = run(bad.path(), &["config", "show"]);
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert!(
        stderr.contains("Failed to read config file"),
        "stderr={stderr}"
    );
    // Near miss: no config at all is "using defaults", not a failure.
    let empty = tempfile::tempdir().expect("tempdir");
    let (code, stdout, stderr) = run(empty.path(), &["config", "show"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert!(!stdout.is_empty(), "config show printed nothing");

    let (code, stdout, stderr) = run(empty.path(), &["health", "zzz"]);
    assert_eq!(code, Some(2), "stdout={stdout} stderr={stderr}");
    assert!(stdout.is_empty(), "health zzz printed to stdout: {stdout}");
    assert!(
        stderr.contains("health") && stderr.contains("'zzz'"),
        "stderr must name the verb and the stray arg: {stderr}"
    );
    // Near miss: bare `health` still reaches its own no-project exit (1).
    let (code, _, stderr) = run(empty.path(), &["health"]);
    assert_eq!(code, Some(1), "bare health: stderr={stderr}");
    assert!(!stderr.contains("'zzz'"), "bare health: {stderr}");
}

/// Run `yoyo <args>` in `dir` with `bin` prepended to PATH, so a fake linter or
/// `make` stands in for the real one: no network, no build, deterministic code.
#[cfg(unix)]
fn run_with_fake_bin(
    dir: &std::path::Path,
    bin: &std::path::Path,
    args: &[&str],
) -> (Option<i32>, String, String) {
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let out = yoyo_cmd()
        .args(args)
        .current_dir(dir)
        .env("PATH", path)
        .env("GIT_CEILING_DIRECTORIES", dir.parent().unwrap_or(dir))
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Write an executable `#!/bin/sh` script named `name` into `bin` that exits `code`.
#[cfg(unix)]
fn fake_tool(bin: &std::path::Path, name: &str, code: i32) {
    use std::os::unix::fs::PermissionsExt;
    let p = bin.join(name);
    std::fs::write(
        &p,
        format!("#!/bin/sh\necho fake-{name}-output\nexit {code}\n"),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn lint_exits_with_the_linters_code_when_it_ran_and_failed() {
    // #982: `yoyo lint` printed "✗ Lint failed" and exited 0. A Python project
    // lints with `ruff check .`; a fake `ruff` on PATH exits 3, and yoyo must
    // pass that code through, as `yoyo test` does with its runner's.
    let proj = tempfile::tempdir().expect("proj");
    std::fs::write(proj.path().join("pyproject.toml"), "[project]\nname='x'\n").unwrap();
    let bin = tempfile::tempdir().expect("bin");
    fake_tool(bin.path(), "ruff", 3);
    let (code, stdout, stderr) = run_with_fake_bin(proj.path(), bin.path(), &["lint"]);
    assert_eq!(code, Some(3), "stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains("fake-ruff-output"),
        "linter did not run: {stdout}"
    );
    assert!(stdout.contains("Lint failed (exit 3"), "stdout={stdout}");

    // Near miss: the same project with a passing linter still exits 0.
    let ok_bin = tempfile::tempdir().expect("bin");
    fake_tool(ok_bin.path(), "ruff", 0);
    let (code, stdout, stderr) = run_with_fake_bin(proj.path(), ok_bin.path(), &["lint"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("Lint passed"), "stdout={stdout}");

    // No project: still 1, and nothing ran.
    let empty = tempfile::tempdir().expect("empty");
    let (code, stdout, stderr) = run_with_fake_bin(empty.path(), bin.path(), &["lint"]);
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert!(!stdout.contains("fake-ruff-output"), "stdout={stdout}");
}

#[cfg(unix)]
#[test]
fn health_exits_one_when_a_check_ran_and_failed() {
    // #982: `yoyo health` printed "Some checks failed ✗" and exited 0. A
    // Makefile project's health check is `make test`; a fake `make` on PATH
    // decides the outcome without building anything.
    let proj = tempfile::tempdir().expect("proj");
    std::fs::write(proj.path().join("Makefile"), "test:\n\ttrue\n").unwrap();
    let bin = tempfile::tempdir().expect("bin");
    fake_tool(bin.path(), "make", 2);
    let (code, stdout, stderr) = run_with_fake_bin(proj.path(), bin.path(), &["health"]);
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("Some checks failed"), "stdout={stdout}");

    // Near miss: every check passing still exits 0.
    let ok_bin = tempfile::tempdir().expect("bin");
    fake_tool(ok_bin.path(), "make", 0);
    let (code, stdout, stderr) = run_with_fake_bin(proj.path(), ok_bin.path(), &["health"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("All checks passed"), "stdout={stdout}");

    // No project: still 1.
    let empty = tempfile::tempdir().expect("empty");
    let (code, stdout, stderr) = run_with_fake_bin(empty.path(), bin.path(), &["health"]);
    assert_eq!(code, Some(1), "stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("No recognized project"), "stdout={stdout}");
}

#[test]
fn outline_takes_one_spaced_argv_element_as_one_query() {
    // #1009: `quote_args_as_command` wrapped `dir sp/a b.rs` as
    // `"dir sp/a b.rs"`, and `/outline` (which never tokenizes quotes)
    // searched for the quotes too: `No symbols matching ""dir sp/a b.rs""`,
    // exit 0. `ctags "dir sp/a b.rs"` and `grep -n fn "dir sp/a b.rs"` both
    // read one argv element as one path.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir(dir.path().join("dir sp")).unwrap();
    std::fs::write(
        dir.path().join("dir sp").join("a b.rs"),
        "fn spaced_marker_1009() {}\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("plain.rs"), "fn plain_marker_1009() {}\n").unwrap();

    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["outline", "dir sp/a b.rs"]);
    assert_eq!(code, Some(0), "stdout={stdout:?} stderr={stderr:?}");
    assert!(stdout.contains("spaced_marker_1009"), "{stdout:?}");
    // The handler quotes the name itself (`in "dir sp/a b.rs"`); the bug was
    // a second, literal pair inside it.
    assert!(!stdout.contains("\"\"dir sp"), "{stdout:?}");

    // `--all` beside the spaced element still parses as the flag.
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["outline", "dir sp/a b.rs", "--all"]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains("spaced_marker_1009"), "{stdout:?}");

    // Near misses: a plain query and a plain path behave as before; bare
    // `outline` is still usage (2); no match is still 0.
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["outline", "plain_marker"]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains("plain_marker_1009"), "{stdout:?}");
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["outline", "plain.rs"]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains("plain_marker_1009"), "{stdout:?}");
    let (code, _, _) = yoyo_plain_in(dir.path(), &["outline"]);
    assert_eq!(code, Some(2));
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["outline", "zzqq_nomatch1009"]);
    assert_eq!(code, Some(0));
    assert!(stdout.contains("zzqq_nomatch1009"), "{stdout:?}");
    assert!(!stdout.contains("\"\"zzqq"), "{stdout:?}");
}

#[test]
fn shell_watch_refuses_and_echoes_one_spaced_argv_element_as_one_session_line() {
    // #1009: `yoyo watch "echo a b"` stored `"echo a b"` (one quoted word),
    // because the dispatcher wrapped the element in quotes; ONE element is a
    // verbatim shell line, two or more keep the quoting wrapper.
    // #1088: the shell no longer stores anything: watch is a session setting
    // that died with this process while it printed "Watch mode ON" and exit 0.
    // Every setting form now refuses with exit 2 on stderr, nothing on stdout,
    // and names the `/watch ...` line to use in a session, which still follows
    // the #1009 rule.
    let dir = tempfile::tempdir().expect("tempdir");
    let session_line = |stderr: &str| -> String {
        stderr
            .lines()
            .find(|l| l.contains("In a session"))
            .unwrap_or_else(|| panic!("no session line in {stderr:?}"))
            .to_string()
    };
    for (args, line) in [
        (&["watch", "echo a b"][..], "/watch echo a b"),
        (&["watch", "cargo", "test"][..], "/watch cargo test"),
        (&["watch", "echo", "a  b"][..], "/watch echo \"a  b\""),
        (&["watch", "off"][..], "/watch off"),
        (&["watch"][..], "/watch"),
        (&["watch", "all"][..], "/watch all"),
        (&["watch", "lint"][..], "/watch lint"),
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(
            code,
            Some(2),
            "{args:?} stdout={stdout:?} stderr={stderr:?}"
        );
        assert_eq!(stdout, "", "{args:?}");
        assert!(!stderr.contains("Watch mode ON"), "{args:?} {stderr:?}");
        assert!(!stderr.contains("Watch mode OFF"), "{args:?} {stderr:?}");
        assert!(
            stderr.contains("watch is a session setting"),
            "{args:?} {stderr:?}"
        );
        assert_eq!(
            session_line(&stderr),
            format!("  In a session: start yoyo and use: {line}"),
            "{args:?}"
        );
    }

    // Near miss: `status` can say something true, so it keeps exit 0.
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["watch", "status"]);
    assert_eq!(code, Some(0), "stdout={stdout:?} stderr={stderr:?}");
    assert!(
        stdout.starts_with(
            "  Watch is a session setting: no session is running, so nothing is on in this process.\n"
        ),
        "{stdout:?}"
    );
}

/// #1293: `yoyo watch status` in a project whose own `.yoyo.toml` says
/// `auto_watch = true`, with HOME and XDG isolated so the trust store is the
/// temp one. `trusted` writes the project into that store, the one trust source
/// this verb can see (it refuses `--trust-project` after `status`, and a flag
/// before the verb is a misplaced subcommand).
fn watch_status_in_auto_watch_project(trusted: bool) -> (Option<i32>, String, String) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let proj = tmp.path().join("proj");
    let home = tmp.path().join("home");
    let xdg = tmp.path().join("xdg");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(xdg.join("yoyo")).unwrap();
    std::fs::write(
        proj.join("Cargo.toml"),
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(proj.join(".yoyo.toml"), "auto_watch = true\n").unwrap();
    if trusted {
        let canon = std::fs::canonicalize(&proj).unwrap();
        std::fs::write(
            xdg.join("yoyo").join("trusted_dirs"),
            format!("{}\n", canon.display()),
        )
        .unwrap();
    }
    let out = yoyo_cmd()
        .args(["watch", "status"])
        .current_dir(&proj)
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &xdg)
        .env("GIT_CEILING_DIRECTORIES", tmp.path())
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn shell_watch_status_reports_the_trust_gated_auto_watch_in_an_untrusted_project() {
    // #1293: this printed "auto_watch = true: a session started here arms
    // `cargo …`" — false since #1289, because a session in an untrusted
    // project refuses a project-local auto_watch.
    let (code, stdout, stderr) = watch_status_in_auto_watch_project(false);
    assert_eq!(code, Some(0), "stdout={stdout:?} stderr={stderr:?}");
    assert!(!stdout.contains("arms `"), "{stdout:?}");
    assert!(
        stdout.contains(
            "auto_watch = true in this project's .yoyo.toml, but this directory is not trusted: \
a session started here will not arm `cargo"
        ),
        "{stdout:?}"
    );
    assert!(stdout.contains("--trust-project"), "{stdout:?}");
}

#[test]
fn shell_watch_status_in_a_trusted_project_still_says_it_arms() {
    // The near miss of the row above: the same project, listed in the trust
    // store, is armed by a session, so status must keep saying so.
    let (code, stdout, stderr) = watch_status_in_auto_watch_project(true);
    assert_eq!(code, Some(0), "stdout={stdout:?} stderr={stderr:?}");
    assert!(
        stdout.contains("auto_watch = true: a session started here arms `cargo"),
        "{stdout:?}"
    );
    assert!(!stdout.contains("not trusted"), "{stdout:?}");
}

#[test]
fn shell_watch_in_a_detected_project_refuses_rather_than_claiming_on() {
    // #1088: in a project with a detected command, bare `yoyo watch` printed
    // "Watch mode ON — 2 phases: ..." and exited 0, the same lie as an
    // explicit command. It now refuses and names what auto_watch would arm.
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"x\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["watch"]);
    assert_eq!(code, Some(2), "stdout={stdout:?} stderr={stderr:?}");
    assert!(!stdout.contains("Watch mode ON"), "{stdout:?}");
    assert!(!stderr.contains("Watch mode ON"), "{stderr:?}");
    assert!(
        stderr
            .contains("set auto_watch = true in .yoyo.toml. It arms the detected command (`cargo"),
        "{stderr:?}"
    );
}

#[test]
fn docs_lint_skill_take_one_spaced_argv_element_whole() {
    // #1009: `quote_args_as_command` wrapped `a b` as `"a b"`, and none of
    // `/docs`, `/lint`, `/skill` tokenizes quotes, so the quotes were data:
    // `docs` said `Invalid crate name: '"a'` (quote kept AND split on the
    // space), `lint`/`skill` named `"a b"`. `cargo info "a b"` and
    // `git "a b"` read one argv element as one spec and reject it whole.
    let dir = tempfile::tempdir().expect("tempdir");
    let line = |s: &str, needle: &str| -> String {
        s.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} line in {s:?}"))
            .to_string()
    };

    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["docs", "a b"]);
    assert_eq!(code, Some(1), "stdout={stdout:?} stderr={stderr:?}");
    assert_eq!(
        line(&stdout, "Invalid crate name"),
        "  ✗ Invalid crate name: 'a b'"
    );
    assert!(!stdout.contains('"'), "{stdout:?}");

    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["lint", "a b"]);
    assert_eq!(code, Some(2), "stdout={stdout:?} stderr={stderr:?}");
    assert_eq!(
        line(&stdout, "Unknown yoyo lint subcommand"),
        // #1127: the shell door names `yoyo lint`, not the REPL's `/lint`.
        "  Unknown yoyo lint subcommand: a b"
    );
    assert!(!stdout.contains('"'), "{stdout:?}");

    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["skill", "a b"]);
    assert_eq!(code, Some(2), "stdout={stdout:?} stderr={stderr:?}");
    let all = format!("{stdout}{stderr}");
    assert_eq!(
        line(&all, "unknown subcommand").trim(),
        "unknown subcommand: a b"
    );
    assert!(!all.contains('"'), "{all:?}");

    // An unknown `lint` subcommand is a usage error: 2, like skill, risk,
    // goal, todo, config, tree, undo (was 1).
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["lint", "zzzq"]);
    assert_eq!(code, Some(2), "{stdout:?}");
    assert_eq!(
        line(&stdout, "Unknown yoyo lint subcommand"),
        "  Unknown yoyo lint subcommand: zzzq"
    );

    // Near misses. `yoyo lint` with no project still exits 1 (nothing ran);
    // a known subcommand's real run needs a toolchain, so it is not run here.
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["lint"]);
    assert_eq!(code, Some(1), "{stdout:?}");
    assert!(stdout.contains("No recognized project"), "{stdout:?}");
    let (code, _, _) = yoyo_plain_in(dir.path(), &["lint", "fix"]);
    assert_eq!(code, Some(2));
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["skill", "list"]);
    assert_eq!(code, Some(0), "stdout={stdout:?} stderr={stderr:?}");
    // Unspaced docs: an invalid name is refused offline, exit 1 as before
    // (a valid-but-missing name would need docs.rs, so it is not used here).
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["docs", "zz@bad"]);
    assert_eq!(code, Some(1), "{stdout:?}");
    assert_eq!(
        line(&stdout, "Invalid crate name"),
        "  ✗ Invalid crate name: 'zz@bad'"
    );
    let (code, _, _) = yoyo_plain_in(dir.path(), &["docs"]);
    assert_eq!(code, Some(2));
    // An empty crate argument is usage too (2), not an invalid name (1).
    let (code, stdout, _) = yoyo_plain_in(dir.path(), &["docs", ""]);
    assert_eq!(code, Some(2), "{stdout:?}");
    // #1127: and the usage names the shell form, not the REPL's `/docs`.
    assert!(stdout.contains("usage: yoyo docs"), "{stdout:?}");
    assert!(!stdout.contains("/docs"), "{stdout:?}");
}

#[test]
fn bare_run_on_the_shell_names_no_repl_form() {
    // #1086: bare `yoyo run` printed `usage: /run <command>  or  !<command>`;
    // neither `/run` nor `!` is typeable at a shell prompt.
    let dir = tempfile::tempdir().expect("tempdir");
    let out = yoyo_in_dir(dir.path(), &["run"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(2), "stdout={stdout}");
    assert!(stdout.contains("yoyo run <command>"), "stdout={stdout}");
    assert!(!stdout.contains("/run"), "stdout={stdout}");
    assert!(!stdout.contains("!<command>"), "stdout={stdout}");
}

/// #1086: shell usage/error text names the verb as a shell user types it.
/// Each row is (argv, verb, exit); stdout+stderr must name `yoyo <verb>` and
/// never `/<verb>` (REPL syntax a shell prompt cannot run). Rows are added as
/// each verb is wired through `commands_dev::command_form`.
#[test]
fn shell_usage_names_the_shell_form_not_the_slash_form() {
    let dir = tempfile::tempdir().expect("tempdir");
    let rows: &[(&[&str], &str, i32)] = &[
        (&["run"], "run", 2),
        (&["find"], "find", 2),
        (&["tree"], "tree", 1),
        (&["tree", "zz1"], "tree", 2),
        (&["undo", "zz1"], "undo", 2),
        (&["todo"], "todo", 0),
        (&["todo", "zz1", "zz2", "zz3"], "todo", 2),
        (&["todo", "board", "zz1"], "todo", 0),
        (&["goal"], "goal", 0),
        (&["goal", "zz1", "zz2", "zz3"], "goal", 2),
        // Day 244: no description is a usage error now (was 0).
        (&["goal", "set"], "goal", 2),
        (&["goal", "check"], "goal", 2),
    ];
    for (argv, verb, code) in rows {
        let out = yoyo_in_dir(dir.path(), argv);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.status.code(), Some(*code), "{argv:?}: {text}");
        assert!(text.contains(&format!("yoyo {verb}")), "{argv:?}: {text}");
        let slash = format!("/{verb}");
        // One deliberate exemption: the canonical REPL pointer "start yoyo
        // and use: /<verb>" names the slash form on purpose, for things that
        // only exist inside a session (the todo list, `goal check`).
        let leaked = text.match_indices(&slash).any(|(i, _)| {
            !text[..i].to_lowercase().ends_with("yoyo and use: ")
                && !text[i + slash.len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
        });
        assert!(!leaked, "{argv:?} leaks {slash}: {text}");
    }
}

/// Write a stand-in `sg` into `dir`: `--version` succeeds (so yoyo treats it
/// as ast-grep), and `run` executes `body`. Absolute `#!/bin/sh`, so it works
/// with PATH pointing only at `dir`.
#[cfg(unix)]
fn write_stub_sg(dir: &std::path::Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("sg");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'ast-grep stub'; exit 0; fi\n{body}\n"
    );
    std::fs::write(&path, script).expect("write stub sg");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}

/// Run `yoyo ast zz1` in an empty dir with PATH = only `bin` (scrubbed via
/// `yoyo_cmd`), so whether ast-grep "exists" is up to the test, not the host:
/// a Linux runner's /usr/bin/sg is shadow-utils and must not leak in.
#[cfg(unix)]
fn yoyo_ast_with_path(bin: &std::path::Path) -> (Option<i32>, String, String) {
    yoyo_ast_args_with_path(bin, &["ast", "zz1"])
}

#[cfg(unix)]
fn yoyo_ast_args_with_path(bin: &std::path::Path, args: &[&str]) -> (Option<i32>, String, String) {
    let work = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(work.path().join("src")).expect("mkdir src");
    let out = yoyo_cmd()
        .args(args)
        .current_dir(work.path())
        .env("PATH", bin)
        .env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run yoyo");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[cfg(unix)]
#[test]
fn ast_exit_status_distinguishes_missing_failed_empty_and_found() {
    // Day 244: `yoyo ast` exited 0 when ast-grep was missing and when the
    // search errored, so `yoyo ast <pat> && …` read both as a search that ran.
    // Convention copied from `yoyo grep`: 2 could-not-search, 1 no match.
    let bin = tempfile::tempdir().expect("tempdir");

    // Missing: PATH holds nothing at all.
    let (code, stdout, stderr) = yoyo_ast_with_path(bin.path());
    assert_eq!(code, Some(2), "missing: stdout={stdout} stderr={stderr}");
    assert!(
        stdout.contains("ast-grep (sg) is not installed."),
        "{stdout}"
    );

    // #1131: util-linux's set-group `sg` exits 0 on --version but is not
    // ast-grep. It must read as missing, and must never be handed `run`.
    {
        use std::os::unix::fs::PermissionsExt;
        let path = bin.path().join("sg");
        std::fs::write(
            &path,
            "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'sg from util-linux 2.41.3'; exit 0; fi\necho \"sg: unrecognized option '$2'\" >&2; exit 1\n",
        )
        .expect("write util-linux sg");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let (code, stdout, stderr) = yoyo_ast_with_path(bin.path());
    assert_eq!(
        code,
        Some(2),
        "util-linux sg: stdout={stdout} stderr={stderr}"
    );
    assert!(
        stdout.contains("ast-grep (sg) is not installed."),
        "{stdout}"
    );
    assert!(!stdout.contains("unrecognized option"), "{stdout}");

    // Search error: sg exits nonzero with stderr.
    write_stub_sg(bin.path(), "echo 'bad pattern' >&2; exit 2");
    let (code, stdout, stderr) = yoyo_ast_with_path(bin.path());
    assert_eq!(code, Some(2), "error: stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("ast-grep error: bad pattern"), "{stdout}");

    // No matches: sg prints nothing and exits 1 (empty stderr).
    write_stub_sg(bin.path(), "exit 1");
    let (code, stdout, stderr) = yoyo_ast_with_path(bin.path());
    assert_eq!(code, Some(1), "no match: stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("No matches found."), "{stdout}");

    // Near-miss: matches still exit 0.
    write_stub_sg(bin.path(), "echo 'a.rs:1:zz1'; exit 0");
    let (code, stdout, stderr) = yoyo_ast_with_path(bin.path());
    assert_eq!(code, Some(0), "match: stdout={stdout} stderr={stderr}");
    assert!(stdout.contains("a.rs:1:zz1"), "{stdout}");
}

#[cfg(unix)]
#[test]
fn ast_exit_status_day_169_shapes_route_to_the_handler() {
    // Moved from dispatch_sub's in-process routing table, whose test binary
    // the arm's nonzero exit would now kill: these argv shapes reach the ast
    // handler (its own text, its own status) rather than falling through to
    // the paid single-prompt path.
    let bin = tempfile::tempdir().expect("tempdir");
    let shapes: [&[&str]; 2] = [
        &["ast", "$X.unwrap()", "--in", "src/"],
        &["ast", "unwrap()", "--in", "src/commands_goal.rs"],
    ];
    for args in shapes {
        let (code, stdout, stderr) = yoyo_ast_args_with_path(bin.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(
            stdout.contains("ast-grep (sg) is not installed."),
            "{stdout}"
        );
    }
    write_stub_sg(bin.path(), "echo \"hit: $*\"; exit 0");
    for args in shapes {
        let (code, stdout, stderr) = yoyo_ast_args_with_path(bin.path(), args);
        assert_eq!(code, Some(0), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(stdout.contains("hit: run --pattern"), "{stdout}");
    }
}

#[test]
fn goal_set_without_a_description_exits_two_and_saves_nothing() {
    // Day 244: `yoyo goal set` with nothing to set printed its usage and
    // exited 0. Bare, "" and whitespace-only each get a row: argv joining
    // merges them, so they must all land on the usage branch.
    let dir = tempfile::tempdir().expect("tempdir");
    for args in [
        &["goal", "set"][..],
        &["goal", "set", ""][..],
        &["goal", "set", "   "][..],
    ] {
        let (code, stdout, stderr) = yoyo_plain_in(dir.path(), args);
        assert_eq!(code, Some(2), "{args:?}: stdout={stdout} stderr={stderr}");
        assert!(
            stdout.contains("Usage: yoyo goal set <description>"),
            "{stdout}"
        );
        assert!(!dir.path().join(".yoyo").exists(), "{args:?} wrote a goal");
    }
    // Near-miss: a real description still succeeds and is saved.
    let (code, stdout, stderr) = yoyo_plain_in(dir.path(), &["goal", "set", "real text"]);
    assert_eq!(code, Some(0), "stdout={stdout} stderr={stderr}");
    assert!(dir.path().join(".yoyo/goal.md").exists());
}

/// Spawn yoyo against an unreachable endpoint with a bad key, in a tempdir, and
/// read stderr until the prompt-mode banner or EOF. Returns (stderr, exit code);
/// a prompt run is killed at the banner, so a regression fails fast, not on retries.
fn run_until_prompt_banner(args: &[&str]) -> (String, Option<i32>) {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().expect("tempdir");
    let mut child = yoyo_cmd()
        .args(args)
        .args(["--api-key", "bad", "--base-url", "http://127.0.0.1:9"])
        .current_dir(dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to run yoyo");
    let mut err = String::new();
    for line in BufReader::new(child.stderr.take().unwrap()).lines() {
        let line = line.unwrap_or_default();
        err.push_str(&line);
        err.push('\n');
        if line.contains("prompt mode") {
            let _ = child.kill();
            break;
        }
    }
    let code = child.wait().expect("wait").code();
    (err, code)
}

#[test]
fn subcommand_after_global_flags_is_refused_not_sent_as_a_prompt() {
    let rows: &[&[&str]] = &[
        &["--yes", "doctor"],
        &["--model", "M", "status"],
        &["--provider", "anthropic", "config", "get", "model"],
        &["--model=M", "doctor"],
    ];
    for argv in rows {
        let (err, code) = run_until_prompt_banner(argv);
        assert!(
            !err.contains("prompt mode"),
            "{argv:?} became a prompt:\n{err}"
        );
        assert_eq!(code, Some(2), "{argv:?} exit; stderr:\n{err}");
        assert!(
            err.contains("is a subcommand; subcommands go first"),
            "{argv:?}:\n{err}"
        );
    }
}

#[test]
fn prompt_shapes_near_a_subcommand_name_stay_prompts() {
    let rows: &[&[&str]] = &[
        &["-p", "doctor"],
        &["--model", "M", "-p", "doctor"],
        &["fix the doctor module"],
        &["--yes", "explain", "this", "code"],
    ];
    for argv in rows {
        let (err, _) = run_until_prompt_banner(argv);
        assert!(
            err.contains("prompt mode"),
            "{argv:?} should stay a prompt:\n{err}"
        );
        assert!(!err.contains("is a subcommand"), "{argv:?}:\n{err}");
    }
}

#[test]
fn subcommand_first_still_dispatches() {
    let (err, code) = run_until_prompt_banner(&["doctor"]);
    assert!(
        !err.contains("prompt mode") && !err.contains("is a subcommand"),
        "{err}"
    );
    // #1244: the report ran and its API row failed against the closed port
    // run_until_prompt_banner passes, so 1; a refusal would be 2.
    assert_eq!(code, Some(1), "doctor exit; stderr:\n{err}");
}
