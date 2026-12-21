# how this record began

# ARCHITECTURE.md — gates, per-file notes, and the superseded-claim record

**This file is NOT auto-injected into any prompt.** `PROJECT_CONTEXT_FILES` in `src/context.rs` reads `YOYO.md`, `CLAUDE.md`, `.yoyo/instructions.md`, `AGENTS.md`, `.cursorrules` and `.github/copilot-instructions.md` — this file is deliberately none of them. It is read **on demand**, and CLAUDE.md tells you to read the entry for whatever file you are about to change.

Everything below was moved verbatim out of CLAUDE.md on 2026-09-15, as one contiguous block, with nothing deleted or reworded. The reason is in CLAUDE.md: that file is prepended to every prompt of every loop and had reached 1.4 MB (~352K tokens), 97.6% of it this material. Keeping the record is the point — the repo's own rule is that a superseded claim is *recorded rather than erased*, because a stale authoritative sentence in the file an agent opens to do the work once cost eight sessions on `src/gasp.rs`. What changed is only *when* it is read.

**Two halves, in the order they were in CLAUDE.md:** first the eleven invariant gates (they were under `## Build & Test Commands`), then `## Architecture`, the per-file notes.

---
