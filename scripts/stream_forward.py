#!/usr/bin/env python3
"""Pass an evolution session's output through unchanged, and stream a redacted copy live.

    ./scripts/evolve.sh 2>&1 | python3 scripts/stream_forward.py

stdout gets every byte of stdin, as it arrives: the Actions log is unchanged.
A copy, with secrets removed, is POSTed in small batches to STREAM_URL with
STREAM_TOKEN. Three rules:

1. Never change the outcome: always exit 0, so with `pipefail` the step's
   result is the session's own.
2. Never slow the session: sending happens on a background thread with a
   bounded queue; when it is full, lines are dropped, never waited for.
3. Never send a secret: every environment value whose name looks like a
   credential is removed, plus known token shapes. If the filter cannot be
   built, nothing is sent at all.

It also sends the session's artifacts, redacted the same way:
- every .md file in the plan directory (STREAM_WATCH_DIR, default session_plan/)
  when it appears or changes: the assessment, the task files, the evaluator's
  verdicts. They are gitignored and gone when the runner ends;
- every new commit in the repository (STREAM_GIT_DIR, default .): message,
  files changed and diff; and a "revert" when HEAD moves back.

Only the Python standard library is used.
"""
import base64
import json
import os
import queue
import re
import sys
import threading
import time
import urllib.parse
import urllib.request

SECRET_NAME = re.compile(r"(KEY|TOKEN|SECRET|PAT|PASSWORD|PASSWD|PRIVATE|CREDENTIAL|AUTH)", re.I)
# Values that look like credentials even when their variable name does not.
PATTERNS = [
    re.compile(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----", re.S),
    re.compile(r"\bsk-[A-Za-z0-9_\-]{16,}"),            # Anthropic, OpenAI, OpenRouter, DeepSeek
    # GitHub tokens. The class includes "_", "." and "-": since 2026 an installation token is
    # "ghs_<number>_<JWT>", and the earlier letters-and-digits pattern stopped at the second "_"
    # (Day 281: a token minted mid-session reached the stream that way).
    re.compile(r"\bgh[pousr]_[A-Za-z0-9_.\-]{16,}"),
    re.compile(r"\beyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}"),   # any JWT
    re.compile(r"\bgithub_pat_[A-Za-z0-9_]{20,}"),
    re.compile(r"\bxox[abposr]-[A-Za-z0-9\-]{10,}"),      # Slack
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),                 # AWS access key id
    re.compile(r"(?i)\b(bearer|authorization:)\s+[A-Za-z0-9._\-~+/]{16,}=*"),
    re.compile(r"(?i)\b(basic|token)\s+[A-Za-z0-9._\-~+/]{16,}=*"),   # git's extraheader: "AUTHORIZATION: basic <base64>"
    re.compile(r"://[^/\s:@]+:[^/\s@]{8,}@"),                          # user:password@host in a URL
]
MIN_SECRET = 8
PEM_MAX_LINES = 120
BATCH_SECONDS = 0.25
BATCH_BYTES = 8192
MAX_LINE = 8192
MAX_DOC = 64 * 1024
WATCH_SECONDS = 2.0
QUEUE_LINES = 4000


def secret_values(env):
    """Every value worth hiding: credential-named variables, whole and line by line, and the
    encoded forms a tool might print them in. STREAM_REDACT_ENV names more variables to hide
    (comma-separated), for secrets whose names do not say so."""
    vals = set()
    extra = {n.strip() for n in env.get("STREAM_REDACT_ENV", "").split(",") if n.strip()}
    for name, value in env.items():
        if name in ("STREAM_URL", "STREAM_REDACT_ENV") or not value or not (SECRET_NAME.search(name) or name in extra):
            continue
        if len(value) >= MIN_SECRET:
            vals.add(value)
            if "\n" not in value.strip():
                vals |= variants(value)
        for line in value.splitlines():
            line = line.strip()
            if len(line) >= MIN_SECRET:
                vals.add(line)
    # Longest first, so a secret that contains another is removed whole.
    return sorted(vals, key=len, reverse=True)


def variants(value):
    """A single-line secret and the encoded forms a tool might print it in."""
    out = {value}
    raw = value.strip().encode()
    for plain in (raw, b"x-access-token:" + raw, b"git:" + raw):   # git and curl send these base64-encoded
        for enc in (base64.b64encode(plain).decode(), base64.b64encode(plain + b"\n").decode()):
            out.add(enc.rstrip("="))
    quoted = urllib.parse.quote(value.strip(), safe="")
    if quoted != value.strip():
        out.add(quoted)
    return out


MASK = "::add-mask::"


def learn_mask(text, values):
    """A runner's "::add-mask::<value>" line names a secret created during the session (evolve.sh
    prints one for each GitHub App token it mints). Add the value to `values`, in place, so the
    lines after it and the watcher's documents are redacted too. True if the line is such a line:
    the caller then sends nothing for it."""
    at = text.find(MASK)
    if at < 0:
        return False
    value = text[at + len(MASK):].strip()
    if len(value) >= MIN_SECRET:
        values.extend(v for v in variants(value) if v not in values)
        values.sort(key=len, reverse=True)
    return True


def redact(text, values):
    for v in list(values):
        if v in text:
            text = text.replace(v, "[redacted]")
    for p in PATTERNS:
        text = p.sub("[redacted]", text)
    return text


class Sender(threading.Thread):
    def __init__(self, url, token, meta):
        super().__init__(daemon=True)
        self.url, self.token, self.meta = url, token, meta
        self.q = queue.Queue(maxsize=QUEUE_LINES)
        self.seq = 0
        self.dropped = 0
        self.done = threading.Event()

    def offer(self, line):
        try:
            self.q.put_nowait(line)
        except queue.Full:
            self.dropped += 1

    def run(self):
        while not (self.done.is_set() and self.q.empty()):
            batch, size, start = [], 0, time.monotonic()
            while size < BATCH_BYTES and time.monotonic() - start < BATCH_SECONDS:
                try:
                    line = self.q.get(timeout=0.05)
                except queue.Empty:
                    if self.done.is_set():
                        break
                    continue
                batch.append(line)
                size += len(line)
            if batch:
                self.post(lines=batch)

    def post(self, lines=None, doc=None):
        self.seq += 1
        body = dict(self.meta, seq=self.seq, t=time.time(), dropped=self.dropped)
        if lines is not None:
            body["lines"] = lines
        if doc is not None:
            body["doc"] = doc
        req = urllib.request.Request(
            self.url,
            data=json.dumps(body).encode(),
            headers={"content-type": "application/json", "user-agent": "yoyo-live-forwarder/1", "authorization": f"Bearer {self.token}"},
            method="POST",
        )
        try:
            urllib.request.urlopen(req, timeout=3).read()
        except Exception:
            pass  # the stream is best effort; the Actions log is the record


def git(repo, *args):
    import subprocess
    r = subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, timeout=20,
                       errors="replace", env=dict(os.environ, GIT_OPTIONAL_LOCKS="0", GIT_PAGER="cat"))
    if r.returncode != 0:
        raise RuntimeError(r.stderr.strip()[:200])
    return r.stdout


class Watcher(threading.Thread):
    """Send the session's artifacts: plan files as they change, commits as they land."""

    def __init__(self, sender, directory, repo, values):
        super().__init__(daemon=True)
        self.sender, self.dir, self.repo, self.values = sender, directory, repo, values
        self.seen = {}
        self.head = None  # set on the first scan that finds a repository: what was there before is not news
        self.done = threading.Event()

    def send(self, kind, name, title="", text="", diff=None, **extra):
        art = {"kind": kind, "name": name, "title": title[:300], "text": redact(text[:MAX_DOC], self.values)}
        if diff is not None:
            art["diff"] = redact(diff[:MAX_DOC], self.values)
            art["clipped"] = len(diff) > MAX_DOC
        for v in list(art.values()):
            if isinstance(v, str) and "PRIVATE KEY-----" in v:
                art["text"], art["diff"] = "[redacted: contained a private key]", None
        art.update(extra)
        self.sender.post(doc=art)

    def scan_files(self):
        try:
            names = sorted(n for n in os.listdir(self.dir) if n.endswith(".md"))
        except OSError:
            return
        for name in names:
            path = os.path.join(self.dir, name)
            try:
                st = os.stat(path)
                key = (st.st_mtime_ns, st.st_size)
                if self.seen.get(name) == key:
                    continue
                with open(path, encoding="utf-8", errors="replace") as f:
                    text = f.read(MAX_DOC + 1)
                self.seen[name] = key
                first = next((l.strip("# ").strip() for l in text.splitlines() if l.strip()), name)
                self.send("file", name, title=first, text=text, clipped=len(text) > MAX_DOC)
            except Exception:
                pass

    def scan_git(self):
        if not self.repo:
            return
        try:
            head = git(self.repo, "rev-parse", "HEAD").strip()
            if self.head is None:
                self.head = head
                return
            if head == self.head:
                return
            old, self.head = self.head, head
            forward = bool(old) and subprocess_ok(self.repo, "merge-base", "--is-ancestor", old, head)
            if old and not forward:
                self.send("revert", head[:8], title=f"HEAD moved back from {old[:8]} to {head[:8]}",
                          text=git(self.repo, "log", "-1", "--format=%h %s", head))
                return
            for c in git(self.repo, "rev-list", "--reverse", "--max-count=20", f"{old}..{head}").split():
                subject = git(self.repo, "log", "-1", "--format=%s", c).strip()
                body = git(self.repo, "log", "-1", "--format=%b", c)
                stat = git(self.repo, "show", "--stat", "--format=", c)
                diff = git(self.repo, "show", "--format=", "--patch", c)
                self.send("commit", c[:8], title=subject, text=(body.strip() + "\n\n" + stat.strip()).strip(), diff=diff)
        except Exception:
            pass

    def run(self):
        while not self.done.wait(WATCH_SECONDS):
            self.scan_files()
            self.scan_git()
        self.scan_files()  # one last look, for what was written at the very end
        self.scan_git()


def subprocess_ok(repo, *args):
    try:
        git(repo, *args)
        return True
    except Exception:
        return False


def main():
    url = os.environ.get("STREAM_URL", "")
    token = os.environ.get("STREAM_TOKEN", "")
    sender = watcher = None
    try:
        values = secret_values(os.environ)
        if url and token:
            # The stream token itself is a secret too (its name already matches).
            meta = {
                "run_id": os.environ.get("GITHUB_RUN_ID", "local"),
                "attempt": os.environ.get("STREAM_ATTEMPT", "1"),
            }
            sender = Sender(url, token, meta)
            sender.start()
            watcher = Watcher(sender, os.environ.get("STREAM_WATCH_DIR", "session_plan"),
                              os.environ.get("STREAM_GIT_DIR", "."), values)
            watcher.start()
    except Exception:
        sender = None  # cannot redact → send nothing

    out = sys.stdout.buffer
    # Inside a printed private key every line is withheld until its END line. A header with no END
    # (a key cut short, or the header quoted in prose) must not silence the rest of the session,
    # so the hold ends after PEM_MAX_LINES; a real key is far shorter, and what follows is still
    # redacted by value and by shape.
    in_pem = 0
    # readline returns whole lines, so redaction always sees a complete line and a
    # secret is never split across two sends.
    for raw in iter(sys.stdin.buffer.readline, b""):
        try:
            out.write(raw)
            out.flush()
        except Exception:
            pass
        if sender is None:
            continue
        try:
            text = raw.decode("utf-8", "replace").rstrip("\n")
            if "PRIVATE KEY-----" in text and "-----BEGIN" in text:
                in_pem = 0 if "-----END" in text else PEM_MAX_LINES
                sender.offer("[redacted]")
                continue
            if in_pem:
                in_pem = 0 if "-----END" in text else in_pem - 1
                continue
            if learn_mask(text, values):
                continue
            line = redact(text, values)
            sender.offer(line[:MAX_LINE] + (" …" if len(line) > MAX_LINE else ""))
        except Exception:
            pass

    if watcher is not None:
        watcher.done.set()
        watcher.join(timeout=5)
    if sender is not None:
        sender.done.set()
        sender.join(timeout=5)
    sys.exit(0)


if __name__ == "__main__":
    try:
        main()
    except Exception:
        sys.exit(0)
