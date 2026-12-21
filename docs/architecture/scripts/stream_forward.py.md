# `scripts/stream_forward.py`

### `scripts/stream_forward.py` + `.github/workflows/evolve.yml` — 2026-12-06: the session's log is streamed live, redacted

The three session steps of `evolve.yml` now run `./scripts/evolve.sh 2>&1 | { python3 scripts/stream_forward.py || cat; }` under `set -o pipefail`. The forwarder writes every byte of its input to stdout, so the Actions log is unchanged, and POSTs a redacted copy (plus the plan files and each new commit) to `vars.STREAM_URL` for the live page at yoyo.meme. Two steps around the attempts send "start" and "end".

What must stay true, and what holds it:
- **The session's result is its own.** The forwarder always exits 0 and `pipefail` carries `evolve.sh`'s status, so a failed attempt still triggers the retries. `scripts/test_stream_forward.py` (`wrapper_checks`) runs the run line with exit codes 7, 0 and 3.
- **A dead forwarder cannot cut the session off.** Without `|| cat`, a forwarder that fails to start closes the pipe and `evolve.sh` dies of SIGPIPE on its next write. The same test runs the line with a forwarder path that does not exist.
- **No secret reaches the stream.** Values of credential-named variables (and those named in `STREAM_REDACT_ENV`, today `YOPEDIA_VAULT_ID`) are removed whole, line by line, base64-encoded (bare and as git's `x-access-token:` form) and URL-quoted, plus token shapes and PEM blocks. `stream-selftest.yml` runs the test with the session's real secrets against a capture server inside the runner; positive control 2026-12-06 (local): a variable the filter is not told about is reported as leaked.
- **The session does not hold the stream's token**: the run line unsets `STREAM_TOKEN` before `evolve.sh` and hands it to the forwarder only.
- **Off by default**: with `vars.STREAM_URL` empty the forwarder only passes the log through and the start/end steps are skipped.

`scripts/stream_forward.py` is in `PROTECTED_PATHS`: it sees every secret the session has. A new secret added to the session step whose name does not contain KEY, TOKEN, SECRET, PAT, PASSWORD, PRIVATE, CREDENTIAL or AUTH must be added to `STREAM_REDACT_ENV` in all three steps and to the self-test's list. The receiving site is the `yoyo-meme/homepage` repository.
