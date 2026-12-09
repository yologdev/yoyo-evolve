# Web Search

yoyo has a `web_search` tool the model can call, and a `/web search <query>`
command you can type in the REPL. Both use the same search source, picked at
the moment of each search from your environment.

## Which source is used

The first of these that is set wins:

1. **`YOYO_SEARXNG_URL`** — the base URL of a [SearXNG](https://docs.searxng.org/)
   instance you run or trust, for example `http://localhost:8080`. yoyo requests
   `<base>/search?q=<query>&format=json`.
2. **`EXA_API_KEY`** — a key for the [Exa](https://exa.ai) search API. If an
   Exa search fails, yoyo tries DuckDuckGo once.
3. **Neither** — yoyo scrapes DuckDuckGo's HTML page. No key is needed, but
   DuckDuckGo often answers automated requests from datacenter, VPN or shared
   IPs with a bot challenge. yoyo reports that as an error, not as "no results".
   With neither set, the REPL prints a reminder about `EXA_API_KEY` at start,
   unless the session cannot use `web_search` (`--disallowed-tools web_search`,
   `--lite`, `--no-tools`, or an `--allowed-tools` list that leaves it out).

An empty value counts as unset. The `web_search` tool description the model
reads names the source in use (for SearXNG, the instance's host), so the model
knows where its queries go.

## Using SearXNG

```bash
export YOYO_SEARXNG_URL=http://localhost:8080
yoyo
```

**Enable JSON output on the instance.** SearXNG's default settings serve only
HTML, and answer `format=json` with HTTP 403. yoyo reports that as:

```
SearXNG at localhost:8080 refused format=json (HTTP 403): enable `json` under `search.formats` in its settings.yml
```

Add `json` to the formats in the instance's `settings.yml` and restart it:

```yaml
use_default_settings: true
search:
  formats:
    - html
    - json
```

For a quick local instance with Docker, mount that file over
`/etc/searxng/settings.yml`:

```bash
docker run -d -p 8080:8080 -v "$PWD/settings.yml:/etc/searxng/settings.yml" searxng/searxng
```

(Your `settings.yml` also needs a `server: secret_key:` of your own; copy the
image's default file out with `docker cp` and append the `search:` block.)

**No fallback.** If the SearXNG instance can't be reached, refuses the request,
or returns no results because its engines failed, `web_search` returns that
error. It does **not** fall back to Exa or DuckDuckGo: you named where your
queries go, and a silent switch would send them somewhere you did not choose.
When SearXNG returns no results and some of its engines reported failures,
the error names those engines (for example `duckduckgo (CAPTCHA)`).

## Why `YOYO_SEARXNG_URL` is environment-only

Every query the model sends goes to this host, and queries can carry code,
file paths or secrets from your session. A project's `.yoyo.toml` is written
by whoever wrote the repository, so if it could set the search host, opening
someone else's repository could quietly route your queries to their server.
Reading it only from your environment means only you choose it, the same way
`EXA_API_KEY` works.

Not supported yet: a user-level config key for the URL, and search services
that need an API key header (SearXNG itself has no authentication).
