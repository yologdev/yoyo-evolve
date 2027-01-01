# `src/shell_resolve.rs`

### Day 307 (#1456): born

Decides what the bash tool does after `bash` fails to spawn with NotFound: keep the old error (bash is on PATH), run under `sh` with a per-result note (`ShFallback`, pipefail probed once per path), or the deterministic no-shell error (`NO_SHELL_STEM`, listed in `tool_wrappers::BASH_REFUSAL_STEMS`). `resolve_shell(path_var, sh_fallback)` takes both PATH and the fallback path as arguments so tests reach every outcome without touching process env. Wiring and history: `docs/architecture/src/tools.rs.md`, Day 307. Residue (other doors that spawn fixed helpers): #1457.
