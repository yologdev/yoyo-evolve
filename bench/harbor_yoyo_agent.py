"""yoyo as a Harbor installed agent, for Terminal-Bench (bench/suites/terminal_bench.py).

The static Linux build named by YOYO_LINUX_BIN is copied into each task container and run once,
non-interactively, on the task's instruction. The provider's key comes from the host environment and is
passed to that one command only. Web search is off: Terminal-Bench counts looking a task's solution up
online as reward hacking.

Some task images have no CA certificates, and yoyo then cannot make its API calls at all (found 2026-12-14:
"No CA certificates were loaded from the system"). That is yoyo's to fix, so the bench reports it as
yoyo_error when YOYO_CA_BUNDLE is unset. When it is set, a bundle is copied in beside yoyo and used only
for images without a system store, so the rest of the task can still be measured.
"""
import os
import shlex

from harbor.agents.installed.base import BaseInstalledAgent, with_prompt_template
from harbor.environments.base import BaseEnvironment
from harbor.models.agent.context import AgentContext

from yoyo_stats import agent_end_stats, key_var, work_rules

CA_IN_IMAGE = "/usr/local/share/yoyo-cacert.pem"


class Yoyo(BaseInstalledAgent):
    @staticmethod
    def name() -> str:
        return "yoyo"

    def get_version_command(self) -> str | None:
        return "/usr/local/bin/yoyo --version"

    async def install(self, environment: BaseEnvironment) -> None:
        await environment.upload_file(os.environ["YOYO_LINUX_BIN"], "/usr/local/bin/yoyo")
        cmd = "chmod 755 /usr/local/bin/yoyo"
        if os.environ.get("YOYO_CA_BUNDLE"):
            await environment.upload_file(os.environ["YOYO_CA_BUNDLE"], CA_IN_IMAGE)
            cmd += f" && chmod 644 {CA_IN_IMAGE}"
        await self.exec_as_root(environment, command=cmd + " && /usr/local/bin/yoyo --version")

    @with_prompt_template
    async def run(self, instruction: str, environment: BaseEnvironment, context: AgentContext) -> None:
        provider, _, model = (self.model_name or "").partition("/")
        if not provider or not model:
            raise ValueError("pass the model as provider/model")
        var = key_var(provider)
        if not os.environ.get(var):
            raise ValueError(f"{var} is not set: yoyo would stop on its first turn and the task would read as failed")
        # Exactly "1" or "0": an unset or misspelled switch must not read as "no rules" (a run without them is
        # scored against runs with them). The suite sets it and has already read the text once, before any
        # container started (bench/suites/terminal_bench.py), so this cannot be the first place it fails.
        asked = os.environ.get("YOYO_WORK_RULES")
        if asked not in ("0", "1"):
            raise ValueError(f"YOYO_WORK_RULES must be 0 or 1, got {asked!r}")
        rules = work_rules() if asked == "1" else ""
        ca = ""
        if os.environ.get("YOYO_CA_BUNDLE"):
            # A store counts if any one of these exists (`ls A B C` fails when any one is missing).
            ca = ("if ! { [ -s /etc/ssl/certs/ca-certificates.crt ] || [ -s /etc/pki/tls/certs/ca-bundle.crt ] || "
                  "ls /etc/ssl/certs/*.pem >/dev/null 2>&1; }; "
                  f"then export SSL_CERT_FILE={CA_IN_IMAGE}; "
                  "echo 'bench: no system CA store in this image; using the bundled one' >> /logs/agent/yoyo.err; fi; ")
        # yoyo refuses a -p prompt that begins with "/" as a slash command (bench/runta/run.sh has the same line).
        prompt = "Task:\n" + instruction if instruction.lstrip().startswith("/") else instruction
        await self.exec_as_agent(
            environment,
            env={var: os.environ.get(var, ""), "YOYO_NO_UPDATE_CHECK": "1", "YOYO_NO_NOTIFY": "1", "YOYO_NO_BELL": "1", "NO_COLOR": "1"},
            command=(
                "mkdir -p /logs/agent; : > /logs/agent/yoyo.err; " + ca +
                f"echo 'arena rules: {'on' if rules else 'off'}' >> /logs/agent/yoyo.err; "
                f"/usr/local/bin/yoyo --provider {shlex.quote(provider)} --model {shlex.quote(model)} "
                f"--thinking {shlex.quote(os.environ.get('YOYO_THINKING', 'off'))} --yes "
                f"--max-turns {int(os.environ.get('YOYO_MAX_TURNS', '150'))} --disallowed-tools web_search "
                f"--output-format stream-json --no-update-check {'--append-system-prompt ' + shlex.quote(rules) + ' ' if rules else ''}-p {shlex.quote(prompt)} "
                "> /logs/agent/yoyo.jsonl 2>> /logs/agent/yoyo.err < /dev/null; "
                "echo \"yoyo exit $?\" >> /logs/agent/yoyo.err"
            ),
        )

    def populate_context_post_run(self, context: AgentContext) -> None:
        stats = agent_end_stats(self.logs_dir / "yoyo.jsonl")
        if not stats:
            return
        u = stats.get("usage") or {}
        context.n_input_tokens = (u.get("input") or 0) + (u.get("cacheRead") or 0) + (u.get("cacheWrite") or 0)
        context.n_cache_tokens = u.get("cacheRead") or 0
        context.n_output_tokens = u.get("output") or 0
        context.cost_usd = stats.get("costUsd")
        context.metadata = {**(context.metadata or {}), "turns": stats.get("turns")}

