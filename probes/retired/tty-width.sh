#!/usr/bin/env bash
# can: on a 60-column terminal, wrap a model's streamed prose between words and keep every line I print inside the window
# since: Day 280
# retired: Day 281 — ran at 60 columns to step around the 56-column prompt-mode banner (#1281); replaced by probes/tty-narrow.sh at 40 and 50 now the banner fits
set -e
# How: a stand-in model (a 20-line python3 server on 127.0.0.1, no real
# provider, no key, nothing leaves the machine) streams one long paragraph
# word by word; yoyo answers `-p hi` against it under `script`, so its stdout
# and stderr are a real pty whose size is set with `stty cols 60` (COLUMNS is
# not exported, as in most shells, so yoyo reads the tty's own width). The
# transcript is replayed the way a terminal would (\r returns to column 0,
# ESC[K erases to the end of the line, other escapes take no room) and the
# probe fails if yoyo exited non-zero, if any visible line is wider than 60
# columns, or if the paragraph does not come back whole, word for word.
# Positive controls (Day 280): YOYO_BIN wrapped to add --screen-reader (wrap
# off) or to export COLUMNS=200 (wrap to the wrong width) both turn this red.

W=60
cat > mock.py <<'EOF'
import http.server, json, sys
TEXT = sys.argv[1]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        base = {"id": "p", "object": "chat.completion.chunk", "created": 0, "model": "llama3.2"}
        def ev(choice, **extra):
            d = dict(base, choices=[dict(index=0, **choice)], **extra)
            self.wfile.write(b"data: " + json.dumps(d).encode() + b"\n\n")
        for w in TEXT.split(" "):
            ev({"delta": {"role": "assistant", "content": w + " "}, "finish_reason": None})
        ev({"delta": {}, "finish_reason": "stop"},
           usage={"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2})
        self.wfile.write(b"data: [DONE]\n\n")
s = http.server.HTTPServer(("127.0.0.1", 0), H)
open("port.tmp", "w").write(str(s.server_port))
__import__("os").rename("port.tmp", "port")
s.serve_forever()
EOF

TEXT="The octopus keeps every line of this paragraph inside the terminal window, breaking only in the spaces between words and never through the middle of one, however narrow the window gets, so that a person reading along never sees half a word stranded at the right edge and the rest of it at the start of the next line."

python3 mock.py "$TEXT" &
SERVER=$!
trap 'kill $SERVER 2>/dev/null || true' EXIT
for _ in $(seq 100); do [ -s port ] && break; sleep 0.05; done
PORT=$(cat port)

TERM=xterm timeout 20 script -qec \
    "stty cols $W; exec \"\$YOYO_BIN\" --provider ollama --model llama3.2 --base-url http://127.0.0.1:$PORT/v1 -p hi" \
    typescript </dev/null >/dev/null

python3 - "$W" "$TEXT" <<'EOF'
import re, sys
width, text = int(sys.argv[1]), sys.argv[2]
raw = open("typescript", encoding="utf-8", errors="replace").read()
m = re.search(r'COMMAND_EXIT_CODE="(\d+)"', raw)
if not m or m.group(1) != "0":
    sys.exit("yoyo did not exit 0: " + (m.group(1) if m else "no exit code recorded"))
# Drop script(1)'s own header and footer lines, then replay the bytes.
body = raw.split("\n", 1)[1].rsplit("\nScript done", 1)[0]
token = re.compile(r"\x1b\[[0-9;?]*([A-Za-z])|\x1b\][^\x07]*\x07|(\r)|(.)", re.S)
lines = []
for line in body.split("\n"):
    buf, col = [], 0
    for t in token.finditer(line):
        if t.group(2):
            col = 0
        elif t.group(1):
            if t.group(1) == "K":
                del buf[col:]
        elif t.group(3):
            if col < len(buf):
                buf[col] = t.group(3)
            else:
                buf.append(t.group(3))
            col += 1
    lines.append("".join(buf).rstrip())
wide = [l for l in lines if len(l) > width]
if wide:
    sys.exit(f"{len(wide)} line(s) wider than {width} columns, e.g. {len(wide[0])}: {wide[0]!r}")
if text not in " ".join(" ".join(lines).split()):
    sys.exit("the paragraph did not come back whole:\n" + "\n".join(lines))
if sum(1 for l in lines if l.strip() and l.strip() in text) < 3:
    sys.exit("the paragraph was not spread over several lines:\n" + "\n".join(lines))
EOF
