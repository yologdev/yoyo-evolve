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

from yoyo_stats import agent_end_stats

KEY_VARS = {"anthropic": "ANTHROPIC_API_KEY", "deepseek": "DEEPSEEK_API_KEY", "openrouter": "OPENROUTER_API_KEY",
            "openai": "OPENAI_API_KEY", "google": "GOOGLE_API_KEY"}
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
        var = KEY_VARS.get(provider, provider.upper() + "_API_KEY")
        ca = ""
        if os.environ.get("YOYO_CA_BUNDLE"):
            ca = ("if ! ls /etc/ssl/certs/*.pem /etc/ssl/certs/ca-certificates.crt /etc/pki/tls/certs/ca-bundle.crt "
                  f">/dev/null 2>&1; then export SSL_CERT_FILE={CA_IN_IMAGE}; "
                  "echo 'bench: no system CA store in this image; using the bundled one' >> /logs/agent/yoyo.err; fi; ")
        await self.exec_as_agent(
            environment,
            env={var: os.environ.get(var, ""), "YOYO_NO_UPDATE_CHECK": "1", "YOYO_NO_NOTIFY": "1", "YOYO_NO_BELL": "1", "NO_COLOR": "1"},
            command=(
                "mkdir -p /logs/agent; : > /logs/agent/yoyo.err; " + ca +
                f"/usr/local/bin/yoyo --provider {shlex.quote(provider)} --model {shlex.quote(model)} "
                f"--thinking {shlex.quote(os.environ.get('YOYO_THINKING', 'off'))} --yes "
                f"--max-turns {int(os.environ.get('YOYO_MAX_TURNS', '150'))} --disallowed-tools web_search "
                f"--output-format stream-json --no-update-check -p {shlex.quote(instruction)} "
                "> /logs/agent/yoyo.jsonl 2>> /logs/agent/yoyo.err < /dev/null; "
                "echo \"yoyo exit $?\" >> /logs/agent/yoyo.err"
            ),
        )

    def populate_context_post_run(self, context: AgentContext) -> None:
        stats = agent_end_stats(self.logs_dir / "yoyo.jsonl")
        if not stats:
            return
        u = stats.get("usage") or {}
        context.n_input_tokens = (u.get("input") or 0) + (u.get("cacheRead") or 0)
        context.n_cache_tokens = u.get("cacheRead") or 0
        context.n_output_tokens = u.get("output") or 0
        context.cost_usd = stats.get("costUsd")
        context.metadata = {**(context.metadata or {}), "turns": stats.get("turns")}

