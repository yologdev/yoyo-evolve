"""Benchmark suites. One module per suite; scripts/run_bench.py imports the one bench/config.toml names.

The contract, all a suite has to do:

    def run(ctx: dict) -> list[dict]

ctx holds:
    provider, model, thinking   from bench/config.toml (the suite passes them to yoyo as flags)
    settings          the suite's own [suites.<name>] table
    yoyo_bin          a yoyo for this machine (--yoyo-bin), or None; yoyo_linux_bin, a static x86_64 Linux build
                      (--yoyo-linux-bin), or None, for a suite that runs yoyo inside containers
    work_dir          scratch space; transcripts_dir, where transcripts go (uploaded, not committed)
    seed              for drawing a sample

It returns one row per task:
    task      the task's name
    outcome   "solved"      yoyo ran and the task's own check passed
              "failed"      yoyo ran and the check failed
              "yoyo_error"  yoyo stopped on an error of its own before doing the work (a crash, a client
                            that could not be built), or a failure no suite knows to be the machinery's:
                            counted against the score
              "env_error"   the benchmark machinery failed (image pull, disk, the checker itself): not
                            yoyo's, left out of the score and listed separately
    detail    one line: why, in the task's or yoyo's own words (an error message, the exception type)
    cost_usd, turns   as yoyo reported them, or None
    seconds           as the suite measured it, or None

A suite never writes the result file and never decides the score; scripts/run_bench.py does both. It also
refuses a run without the provider's key, and a run the machinery failed on more than half of.
"""
