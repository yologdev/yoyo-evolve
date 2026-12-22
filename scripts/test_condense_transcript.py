#!/usr/bin/env python3
"""Tests for condense_transcript.py.

The fixture lines were copied from a real yoyo --output-format stream-json
recording (the real producer), then trimmed: long strings shortened, the
task-specific prompt, paths and the model id replaced. Field names and nesting
are untouched, because they are what the condenser reads.
"""

import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import condense_transcript as ct  # noqa: E402

FIXTURE_LINES = [
    '{"type":"agentStart"}',
    '{"type":"turnStart"}',
    '{"type":"messageStart","message":{"role":"user","content":[{"type":"text","text":"Read input.txt and write the answer to out.txt."}],"timestamp":1797894340000}}',
    '{"type":"messageEnd","message":{"role":"user","content":[{"type":"text","text":"Read input.txt and write the answer to out.txt."}],"timestamp":1797894340000}}',
    '{"type":"messageStart","message":{"role":"assistant","content":[],"stopReason":"stop","model":"MODEL-ID","provider":"","usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0},"timestamp":1797894340512}}',
    '{"type":"messageUpdate","message":{"role":"assistant","content":[],"stopReason":"stop","model":"MODEL-ID","provider":"","usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0},"timestamp":1797894340512},"delta":{"type":"thinking","delta":"DELTA-SHOULD-NOT-APPEAR"}}',
    '{"type":"messageEnd","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Let me inspect the files."},{"type":"text","text":""},{"type":"toolCall","id":"call_00_JkD85UzKmQX4tzys2l9N4800","name":"bash","arguments":{"command":"ls -la /app; cat /app/input.txt"}}],"stopReason":"toolUse","model":"MODEL-ID","provider":"PROVIDER","usage":{"input":193,"output":68,"cacheRead":2816,"cacheWrite":0,"totalTokens":3077},"timestamp":1797894341249}}',
    '{"type":"toolExecutionStart","toolCallId":"call_00_JkD85UzKmQX4tzys2l9N4800","toolName":"bash","args":{"command":"ls -la /app; cat /app/input.txt"}}',
    '{"type":"toolExecutionUpdate","toolCallId":"call_00_JkD85UzKmQX4tzys2l9N4800","toolName":"bash","partialResult":{"content":[{"type":"text","text":"PARTIAL-SHOULD-NOT-APPEAR"}]}}',
    '{"type":"toolExecutionEnd","toolCallId":"call_00_JkD85UzKmQX4tzys2l9N4800","toolName":"bash","result":{"content":[{"type":"text","text":"Exit code: 0\\ntotal 16\\n-rw-r--r-- 1 root root 7238 Oct 24  2025 input.txt"}],"details":null},"isError":false}',
    '{"type":"turnEnd","message":{"role":"assistant","content":[],"stopReason":"toolUse"},"toolResults":[]}',
    "{this line is not json",
    '{"type":"turnStart"}',
    '{"type":"messageEnd","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Edit the file."},{"type":"text","text":""},{"type":"toolCall","id":"call_00_08xxsmO5NuKT8SxxD39P2825","name":"edit_file","arguments":{"path":"/app/main.c","old_text":"x","new_text":"y"}}],"stopReason":"toolUse","model":"MODEL-ID","provider":"PROVIDER","usage":{"input":1,"output":1,"cacheRead":0,"cacheWrite":0,"totalTokens":2},"timestamp":1797894342000}}',
    '{"type":"toolExecutionStart","toolCallId":"call_00_08xxsmO5NuKT8SxxD39P2825","toolName":"edit_file","args":{"path":"/app/main.c","old_text":"x","new_text":"y"}}',
    '{"type":"toolExecutionEnd","toolCallId":"call_00_08xxsmO5NuKT8SxxD39P2825","toolName":"edit_file","result":{"content":[{"type":"text","text":"old_text matches 2 locations in /app/main.c. Include more surrounding context to make the match unique.\\n\\n\U0001f4a1 Recovery hint: The edit failed (likely old_text mismatch). Use read_file to see current contents, then retry with the exact text."}],"details":null},"isError":true}',
    '{"type":"turnEnd","message":{"role":"assistant","content":[],"stopReason":"toolUse"},"toolResults":[]}',
    '{"type":"turnStart"}',
    '{"type":"messageEnd","message":{"role":"assistant","content":[{"type":"thinking","thinking":"Check pair difference = 4.04 <=5. Good."},{"type":"text","text":"Wrote `/app/out.txt` and verified it."}],"stopReason":"stop","model":"MODEL-ID","provider":"PROVIDER","usage":{"input":271,"output":370,"cacheRead":32128,"cacheWrite":0,"totalTokens":32769},"timestamp":1797894431659}}',
    '{"type":"turnEnd","message":{"role":"assistant","content":[],"stopReason":"stop"},"toolResults":[]}',
    '{"type":"agentEnd","messages":[{"role":"user","content":[{"type":"text","text":"Read input.txt"}]},{"role":"assistant","content":[{"type":"text","text":"Wrote it."}],"stopReason":"stop"}],"stats":{"usage":{"input":12145,"output":20411,"cacheRead":277888,"cacheWrite":0,"totalTokens":0},"turns":3,"costUsd":0.029804028,"compactions":0}}',
]


def run_condense(lines, max_result=1500):
    with tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False, encoding="utf-8") as f:
        f.write("\n".join(lines) + "\n")
        path = f.name
    try:
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = ct.main([path, "--max-result", str(max_result)])
        return rc, buf.getvalue()
    finally:
        os.unlink(path)


class CondenseTest(unittest.TestCase):
    def setUp(self):
        self.rc, self.out = run_condense(FIXTURE_LINES)

    def test_exit_zero(self):
        self.assertEqual(self.rc, 0)

    def test_deltas_and_partials_are_dropped(self):
        self.assertNotIn("DELTA-SHOULD-NOT-APPEAR", self.out)
        self.assertNotIn("PARTIAL-SHOULD-NOT-APPEAR", self.out)

    def test_turn_headers(self):
        for k in (1, 2, 3):
            self.assertIn(f"== turn {k} ==", self.out)
        self.assertNotIn("== turn 4 ==", self.out)

    def test_final_text_and_thinking_from_message_end(self):
        self.assertIn("[thinking] Let me inspect the files.", self.out)
        self.assertIn("[text] Wrote `/app/out.txt` and verified it.", self.out)

    def test_tool_call_and_args(self):
        self.assertIn('[call] bash {"command": "ls -la /app; cat /app/input.txt"}', self.out)
        self.assertIn("[call] edit_file", self.out)

    def test_results_and_error_flag(self):
        self.assertIn("[result] bash ok", self.out)
        self.assertIn("[result] edit_file ERROR", self.out)
        self.assertEqual(self.out.count(" ERROR"), 1)

    def test_summary_line(self):
        last = self.out.strip().splitlines()[-1]
        self.assertEqual(
            last,
            "== summary == turns: 3, tool calls: 2, errored calls: 1, "
            "final stop reason: stop, bad lines: 1",
        )


class CutTest(unittest.TestCase):
    def test_short_text_untouched(self):
        self.assertEqual(ct.head_tail("abc", 10), "abc")

    def test_cut_marker_and_counts(self):
        text = "a" * 10 + "b" * 100 + "c" * 10
        out = ct.head_tail(text, 10)
        self.assertEqual(out, "a" * 10 + "\n[... 100 chars cut ...]\n" + "c" * 10)

    def test_multibyte_never_split(self):
        # A result made of 3-byte characters, cut at a limit: every kept piece
        # must still encode and decode as whole characters.
        text = "\u2713" * 50 + "\U0001f4a1" * 50
        out = ct.head_tail(text, 7)
        self.assertTrue(out.startswith("\u2713" * 7))
        self.assertTrue(out.endswith("\U0001f4a1" * 7))
        self.assertIn("[... 86 chars cut ...]", out)
        self.assertEqual(out.encode("utf-8").decode("utf-8"), out)

    def test_args_truncated_on_char_boundary(self):
        args = {"command": "\u2713" * 1000}
        s = ct.format_args(args, 20)
        self.assertLessEqual(len(s), 20 + len(" [... args cut]"))
        self.assertTrue(s.endswith("[... args cut]"))
        s.encode("utf-8")  # raises if a surrogate was split

    def test_multibyte_result_through_main(self):
        lines = [
            '{"type":"turnStart"}',
            json.dumps({"type": "toolExecutionEnd", "toolCallId": "c1", "toolName": "bash",
                        "result": {"content": [{"type": "text", "text": "\u2713" * 40}]},
                        "isError": False}),
        ]
        rc, out = run_condense(lines, max_result=5)
        self.assertEqual(rc, 0)
        self.assertIn("\u2713" * 5 + "\n[... 30 chars cut ...]\n" + "\u2713" * 5, out)
        self.assertIn("final stop reason: unknown", out)


class BadInputTest(unittest.TestCase):
    def test_only_bad_lines(self):
        rc, out = run_condense(["not json", "[1, 2", "", "42"])
        self.assertEqual(rc, 0)
        # "" is skipped as blank; "42" is valid JSON but not an event object.
        self.assertIn("bad lines: 3", out)
        self.assertIn("turns: 0, tool calls: 0", out)

    def test_missing_file(self):
        buf = io.StringIO()
        with redirect_stdout(buf):
            rc = ct.main(["/nonexistent/yoyo.jsonl"])
        self.assertEqual(rc, 2)


if __name__ == "__main__":
    unittest.main()
