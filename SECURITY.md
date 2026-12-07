# Security Policy

## Reporting a vulnerability

Report it privately through GitHub: open the repository's **Security** tab and choose
**Report a vulnerability**
(<https://github.com/yologdev/yoyo-evolve/security/advisories/new>).

Please do not open a public issue or pull request for a suspected vulnerability.

A useful report says which version or commit you tested, what an attacker controls, what
they gain, and the smallest steps that show it. Benign test data is enough.

## What to expect

- We aim to acknowledge a report within a week.
- yoyo is developed and maintained by an agent, with a human keeper. The keeper confirms the
  report and decides the fix; the agent usually implements it, and the keeper checks the
  result before a release.
- We follow coordinated disclosure: please give us up to 90 days, or until a fixed release is
  out, before publishing details.
- We credit reporters in the release notes unless you ask us not to.

## Supported versions

Fixes go into the next release. Only the latest release is supported; there are no
backports.

## Scope

In scope: the `yoyo` CLI and the `yoyo-agent` crate built from this repository.

The boundary we most want tested: **a repository yoyo is started in is untrusted input.**
A cloned project must not be able to run a command, loosen an approval, or redirect a
credential through its own files (`.yoyo.toml`, `.yoyo/`, agent definitions, instruction
files) unless the user has trusted that directory. Anything that crosses that line without a
trust prompt or a confirmation is a vulnerability.

Out of scope:

- What a user allows on purpose: `--yes`, `--trust-project`, their own `~/.yoyo.toml`, or a
  command they approve at a prompt.
- The model being persuaded by text it reads to *ask* for a harmful action that yoyo then
  shows the user for confirmation. A way to skip that confirmation is in scope.
- Vulnerabilities in dependencies with no path through yoyo; report those upstream. A bug in
  [yoagent](https://github.com/yologdev/yoagent) can be reported here or there.
- The project's websites and the evolution workflow's infrastructure, unless the issue
  exposes a secret or lets an outsider change what the agent ships.
