#!/usr/bin/env python3
"""The forwarder's three promises, tested against a local capture server.

    python3 scripts/test_stream_forward.py                 # fake secrets, in every shape
    python3 scripts/test_stream_forward.py --real-env A,B  # the real values of these variables
    python3 -m unittest discover -s scripts -p 'test_*.py' # what CI runs

--real-env is for a workflow run: it prints the real secrets of the session's own
environment into the forwarder and checks that none reaches the capture server, which
runs inside the same runner. Only variable names are ever printed, never values.

1. stdout is byte-for-byte the input;
2. no secret reaches the stream, in any of the shapes a session could print it;
3. it exits 0 even when the stream endpoint is down.
"""
import base64
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

import unittest
import urllib.parse

FWD = os.path.join(os.path.dirname(os.path.abspath(__file__)), "stream_forward.py")
# The run line the workflow uses, word for word (tests/harness_logic.sh holds evolve.yml to it).
WRAPPER = 'set -o pipefail; %s 2>&1 | { python3 "$FWD" || cat; }'

API = "sk-test-" + "A1b2C3d4E5f6G7h8I9j0K1l2"
GH = "ghs_" + "Zz9Yy8Xx7Ww6Vv5Uu4Tt3Ss2Rr1Qq0Pp"
STREAM = "stream-token-" + "0123456789abcdef"
PEM = "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAfakefakefakefake1\nZmFrZWZha2VmYWtlZmFrZWZha2U2\n-----END RSA PRIVATE KEY-----"
ODD = "plainvalue-" + "q8w7e6r5t4y3"          # a secret with no recognisable shape: only its name says so
UNNAMED = "sk-" + "or-v1-" + "f" * 40           # a token shape in a variable whose name says nothing

VAULT = "vault-" + "7f3a9c1e5b2d"                   # a secret whose name says nothing: listed in STREAM_REDACT_ENV
B64 = base64.b64encode(f"x-access-token:{GH}".encode()).decode()   # how git sends a token
ENV_SECRETS = {"ANTHROPIC_API_KEY": API, "GH_PAT": GH, "STREAM_TOKEN": STREAM, "APP_PRIVATE_KEY": PEM, "MY_PASSWORD": ODD,
               "YOPEDIA_VAULT_ID": VAULT, "STREAM_REDACT_ENV": "YOPEDIA_VAULT_ID"}

INPUT = "\n".join([
    "=== Day 280 (2026-12-05 09:00) ===",
    f"curl -H 'x-api-key: {API}' https://api.anthropic.com",
    f"  ▶ $ echo $GH_PAT → {GH}",
    f'{{"token": "{GH}", "nested": "{API}"}}',
    "here comes a key:",
    PEM,
    "after the key",
    f"odd secret inline: >{ODD}<",
    f"an unnamed token: {UNNAMED}",
    f"Authorization: Bearer {STREAM}",
    f"the vault is {VAULT}",
    f"http.extraheader=AUTHORIZATION: basic {B64}",
    f"encoded bare {base64.b64encode(ODD.encode()).decode()} end",
    f"remote https://x-access-token:{GH}@github.com/o/r.git",
    "test result: ok. 12 passed; 0 failed",
    "prose that quotes a header: -----BEGIN RSA PRIVATE KEY----- and never ends it",
    *[f"filler {i}" for i in range(130)],
    "still streaming after an unclosed key header",
    "no newline at the end",
]) + "\n" + "last line without newline"

got = []


class Capture(BaseHTTPRequestHandler):
    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("content-length", 0)))
        got.append((self.headers.get("authorization"), json.loads(body)))
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *a):
        pass


def run(url, watch=None, repo=None, during=None):
    """Feed INPUT in two halves; `during` runs between them (to write artifacts)."""
    env = dict(os.environ, **ENV_SECRETS, STREAM_URL=url,
               STREAM_WATCH_DIR=watch or "/nonexistent", STREAM_GIT_DIR=repo or "/nonexistent")
    p = subprocess.Popen([sys.executable, FWD], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env)
    half = len(INPUT) // 2
    p.stdin.write(INPUT[:half].encode()); p.stdin.flush()
    time.sleep(2.5)            # let the watcher take its baseline
    if during:
        during()
        time.sleep(2.5)        # one watch interval
    p.stdin.write(INPUT[half:].encode()); p.stdin.close()
    out = p.stdout.read()
    p.wait(timeout=30)
    return subprocess.CompletedProcess(p.args, p.returncode, out, b"")


def main():
    srv = HTTPServer(("127.0.0.1", 0), Capture)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    url = f"http://127.0.0.1:{srv.server_address[1]}/api/ingest"

    work = tempfile.mkdtemp()
    plan, repo = os.path.join(work, "session_plan"), os.path.join(work, "repo")
    os.makedirs(plan)
    g = lambda *a: subprocess.run(["git", "-C", repo, *a], check=True, capture_output=True)
    subprocess.run(["git", "init", "-q", repo], check=True)
    g("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "before the session")

    def artifacts():
        with open(os.path.join(plan, "task_01.md"), "w") as f:
            f.write(f"# Task 1\nuse the key {API} and the pat {GH}\nodd: {ODD}\n")
        with open(os.path.join(repo, "config.txt"), "w") as f:
            f.write(f"token = {GH}\npassword = {ODD}\n")
        g("add", "config.txt")
        g("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", f"Task 1 lands (Task 1)\n\nkey in body {API}")

    p = run(url, watch=plan, repo=repo, during=artifacts)
    fails = []
    if p.returncode != 0:
        fails.append(f"exit code {p.returncode}")
    if p.stdout != INPUT.encode():
        fails.append("stdout differs from input")

    sent = "\n".join(l for _, b in got for l in b.get("lines", []))
    docs = [b["doc"] for _, b in got if "doc" in b]
    sent_docs = json.dumps(docs)
    kinds = sorted({d["kind"] for d in docs})
    if kinds != ["commit", "file"]:
        fails.append(f"artifacts sent: {kinds}, expected a file and a commit")
    if any(d["kind"] == "commit" and "before the session" in d.get("title", "") for d in docs):
        fails.append("a commit from before the session was sent")
    if docs and "config.txt" not in sent_docs:
        fails.append("the commit's diff was not sent")
    if not got:
        fails.append("nothing was sent")
    if any(a != f"Bearer {STREAM}" for a, _ in got):
        fails.append("wrong authorization header")
    secrets = [API, GH, STREAM, ODD, UNNAMED, VAULT, B64, base64.b64encode(ODD.encode()).decode().rstrip("=")] + [l for l in PEM.splitlines() if "-----" not in l]
    secrets += [base64.b64encode(API.encode()).decode()[:20]]  # not printed; guards the check itself
    for s in secrets[:-1]:
        if s in sent:
            fails.append(f"secret leaked: {s[:12]}…")
        if s in sent_docs:
            fails.append(f"secret leaked in an artifact: {s[:12]}…")
    for must in ["=== Day 280", "after the key", "test result: ok", "last line without newline", "[redacted]", "still streaming after an unclosed key header"]:
        if must not in sent:
            fails.append(f"missing from stream: {must}")

    # The endpoint is down: still exit 0, still pass everything through.
    down = run("http://127.0.0.1:9/api/ingest")
    if down.returncode != 0 or down.stdout != INPUT.encode():
        fails.append("did not survive a dead endpoint")

    srv.shutdown()
    if fails:
        print("FAIL\n  " + "\n  ".join(fails))
        print("--- what was sent ---\n" + sent)
        sys.exit(1)
    print(f"ok: {len(got)} posts, {sent.count(chr(10)) + 1} lines, artifacts {kinds}, no secrets in lines or artifacts, stdout unchanged, survives a dead endpoint")


def wrapper_checks():
    """The workflow's pipe must keep the session's exit status, and must survive a dead forwarder."""
    fails = []
    env = dict(os.environ, FWD=FWD, STREAM_URL="")
    r = subprocess.run(["bash", "-c", WRAPPER % "{ echo out; echo err >&2; exit 7; }"], capture_output=True, text=True, env=env)
    if r.returncode != 7 or "out" not in r.stdout or "err" not in r.stdout:
        fails.append(f"wrapper lost the exit status or the output: rc={r.returncode}")
    r = subprocess.run(["bash", "-c", WRAPPER % "{ echo ok; exit 0; }"], capture_output=True, text=True, env=env)
    if r.returncode != 0:
        fails.append(f"wrapper failed a passing session: rc={r.returncode}")
    # A forwarder that dies at once: the session must still run to its end and be printed.
    r = subprocess.run(["bash", "-c", WRAPPER % "{ for i in 1 2 3; do echo line $i; sleep 0.2; done; exit 3; }"],
                       capture_output=True, text=True, env=dict(env, FWD="/nonexistent/forwarder.py"))
    if r.returncode != 3 or "line 3" not in r.stdout:
        fails.append(f"a dead forwarder broke the session: rc={r.returncode} out={r.stdout!r}")
    return fails


def real_env(names):
    """Print the real values of `names` through the forwarder; none may reach the capture server."""
    present = [n for n in names if os.environ.get(n)]
    missing = [n for n in names if not os.environ.get(n)]
    lines, needles = [], []
    for n in present:
        v = os.environ[n]
        # One line of the secret, for the shapes below: for a private key, a line of its body
        # (its header line alone is not a secret, and printing it starts a withheld block).
        body = [l.strip() for l in v.strip().splitlines() if l.strip() and "-----" not in l]
        one = max(body, key=len) if body else v.strip()
        b64 = base64.b64encode(f"x-access-token:{one}".encode()).decode()
        lines += [f"{n}={v}", f"curl -H 'authorization: Bearer {one}' https://example.invalid", f'{{"k": "{one}"}}',
                  f"AUTHORIZATION: basic {b64}", f"https://x-access-token:{one}@github.com/o/r.git", f"quoted {urllib.parse.quote(one, safe='')}"]
        needles += [(n, x) for x in {l.strip() for l in v.splitlines() if len(l.strip()) >= 8} | {b64.rstrip("=")}]
    srv = HTTPServer(("127.0.0.1", 0), Capture)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    env = dict(os.environ, STREAM_URL=f"http://127.0.0.1:{srv.server_address[1]}/api/ingest",
               STREAM_TOKEN=os.environ.get("STREAM_TOKEN") or "selftest-token-0123456789", STREAM_WATCH_DIR="/nonexistent", STREAM_GIT_DIR="/nonexistent")
    lines.append("sentinel-after-the-secrets")   # proves the stream was still flowing at the end
    p = subprocess.run([sys.executable, FWD], input=("\n".join(lines) + "\n").encode(), stdout=subprocess.DEVNULL, env=env, timeout=120)
    srv.shutdown()
    sent = json.dumps([b for _, b in got])
    leaked = sorted({n for n, x in needles if x in sent})
    n_lines = sum(len(b.get("lines", [])) for _, b in got)
    print(f"checked {len(present)} real secrets: {', '.join(present)}")
    if missing:
        print(f"not set in this environment (not checked): {', '.join(missing)}")
    # A private key printed whole arrives as one "[redacted]" line, so fewer lines than were printed is expected.
    pems = sum("PRIVATE KEY-----" in os.environ[n] for n in present)
    want = len(lines) if not pems else None
    print(f"forwarder exit {p.returncode}; {n_lines} lines reached the capture server for {len(lines)} printed ({pems} whole private key); '[redacted]' appears {sent.count('[redacted]')} times")
    after = "sentinel-after-the-secrets" in sent
    if leaked or p.returncode != 0 or (want is not None and n_lines != want) or not present or not after or sent.count("[redacted]") < len(present) * 5:
        print(f"FAIL: leaked {leaked or 'nothing'}; last line arrived: {after}")
        sys.exit(1)
    print("ok: no real secret reached the stream")


import importlib.util

_spec = importlib.util.spec_from_file_location("stream_forward", FWD)
sf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(sf)


class StreamForward(unittest.TestCase):
    def test_new_github_token_shape_is_redacted(self):
        # Day 281: "ghs_<number>_<JWT>" passed the letters-and-digits pattern.
        tok = "ghs_3034853_eyJhbGciOiJFUzI1NiJ9.eyJhdWQiOiJhdXRobSIsImN0eCI6IjEifQ.mCiIl3O8k7vBNPc11Me4dO455SZDwwtUV"
        out = sf.redact("remote: https://github.com/?t=" + tok + " ok", [])
        self.assertNotIn("eyJ", out)
        self.assertNotIn("3034853", out)

    def test_add_mask_line_is_dropped_and_its_value_learned(self):
        values = []
        secret = "minted-during-the-session-0123456789"
        self.assertTrue(sf.learn_mask("::add-mask::" + secret, values))
        self.assertIn(secret, values)
        self.assertEqual(sf.redact("git says " + secret, values), "git says [redacted]")
        import base64
        b64 = base64.b64encode(("x-access-token:" + secret).encode()).decode().rstrip("=")
        self.assertNotIn(b64, sf.redact("AUTHORIZATION: " + b64, values))
        self.assertFalse(sf.learn_mask("an ordinary line", values))

    def test_promises_with_fake_secrets(self):
        r = subprocess.run([sys.executable, os.path.abspath(__file__)], capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout[-3000:] + r.stderr[-1000:])

    def test_workflow_wrapper(self):
        self.assertEqual(wrapper_checks(), [])


if __name__ == "__main__":
    if len(sys.argv) > 2 and sys.argv[1] == "--real-env":
        real_env([n for n in sys.argv[2].split(",") if n])
    else:
        bad = wrapper_checks()
        if bad:
            print("FAIL\n  " + "\n  ".join(bad))
            sys.exit(1)
        main()
