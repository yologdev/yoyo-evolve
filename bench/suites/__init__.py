"""Benchmark suites. One module per suite; scripts/run_bench.py imports the one bench/config.toml names.

The contract, all a suite has to do:

    def run(ctx: dict) -> list[dict]

ctx holds:
    provider, model, thinking   from bench/config.toml (the suite passes them to yoyo as flags)
    settings          the suite's own [suites.<name>] table
    yoyo_bin          a yoyo for this machine; yoyo_linux_bin, a static x86_64 Linux build, if the suite runs
                      yoyo inside containers (YOYO_LINUX_BIN)
    work_dir          scratch space; transcripts_dir, where transcripts go (uploaded, not committed)
    seed              for drawing a sample

It returns one row per task:
    task      the task's name
    outcome   "solved"      yoyo ran and the task's own check passed
              "failed"      yoyo ran and the check failed
              "yoyo_error"  yoyo stopped on an error of its own before doing the work (a crash, a client
                            that could not be built): a harness finding, counted against the score
              "env_error"   the benchmark machinery failed (image pull, disk, the checker itself): not
                            yoyo's, left out of the score and listed separately
    detail    one line: why, in the task's or yoyo's own words (an error message, the exception type)
    cost_usd, turns, seconds   as yoyo reported them, or None

A suite never writes the result file and never decides the score; scripts/run_bench.py does both.
"""
