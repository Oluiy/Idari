# Idari

**An AI agent just changed dozens of files. Idari tells you what it actually did.**

Not a line diff — a structural one: what **moved**, what changed **shape**, and what now touches your database, your network or your disk.

*Yoruba: to guide, to direct.* One binary. **No AI, no network, no telemetry** — your code never leaves your machine.

```sh
npm install -g idari

idari index .     # build the local index (seconds)
idari changes     # what structurally changed since the last commit
```

```
Structural changes since HEAD~3

changed signatures (1) — check every caller still passes the right arguments:
  function internal/proxy.NewOpenAICompatProvider in internal/proxy/openai.go
    before: NewOpenAICompatProvider(baseURL, apiKey string)
    after:  NewOpenAICompatProvider(baseURL, apiKey, kind string)

moved (6):
  class internal/proxy.openAIChatRequest: internal/proxy/anthropic.go -> internal/proxy/openai_passage.go

added (29):
  internal/proxy/audio.go — NEW FILE (2):
    method internal/proxy.Handler.AudioSpeech
    method internal/proxy.Handler.AudioTranscriptions
```

`git diff` called that 1,331 changed lines across 16 files. Idari names the
8 call sites you actually have to re-check, and reports those 6 symbols as
*moved* rather than as unrelated deletions and additions.

**It also catches what the agent half-finished.** From a real run:

> warning [strategy] `nodeChecker` is a new `Checker` implementation (now 5) — `CHECKERS` doesn't build it yet (src/learn/learnCommand.ts:19), so it never runs (src/learn/checkers/nodeChecker.ts:23)

---

## What else it answers

**"What is this thing, and who calls it?"** — `idari explain Logout`

```
## method `internal/dashboard.Handler.Logout`
  at internal/dashboard/auth_routes.go:51
  callees (1):
    calls internal/auth.ClearSessionCookie (function) at internal/auth/middleware.go:39 [likely]
  callers (1):
    calls internal/dashboard.Handler.Register (method) at internal/dashboard/dashboard.go:68 [likely]
  called over HTTP by (1):
    POST /dashboard/logout internal/dashboard/static/js/dashboard.doLogout at internal/dashboard/static/js/dashboard.js:831 [http] [likely]
```

That last line crosses a language boundary: a **JavaScript** `fetch` matched to the **Go** handler that serves it.

| Command | Answers |
|---|---|
| `idari changes` | What did the agent (or my teammate) actually change? |
| `idari explain <name>` | What is this, what does it call, who calls it? |
| `idari tour` | I'm new here — where does the code start? |
| `idari routes` | Which frontend call hits which backend endpoint? |
| `idari map` | What's load-bearing, what's dead, what's tangled? |
| `idari serve` | All of the above, in a local web UI. |

After the code changes, re-run `idari index` and refresh the browser — no need to restart `idari serve`.

**Languages**: Python · JavaScript/TypeScript · Java · C# · Go · Rust

## Why trust it

- **A real parser.** [tree-sitter](https://tree-sitter.github.io/), in Rust — it reads the code's actual structure, not its text.
- **It tells you when it's guessing.** Every inferred link is tagged: untagged means it followed a real import, `[likely]` means it matched a declared type or interface, `[guess]` means a name match only. Nothing is ever silently upgraded to look certain.
- **It says "possibly unused", not "dead".** Code called by name at runtime is invisible to any static tool, and Idari says so rather than pretending otherwise.
- **Fast enough to leave open.** A 1,000-file C# repo: full index ~15 s, `explain` under 0.3 s.

## Use it with agbar

Idari and [agbar](https://github.com/Oluiy/agbar) are meant to be used together. Idari tells you
*what your code is and what changed*; agbar tells you *whether it's any good, and teaches you
why*. Neither uses AI.

| You need to… | Use |
|---|---|
| Find where a feature goes, and the convention to follow | `idari tour`, `idari map` |
| See what you (or an agent) actually changed, and what you forgot to wire up | `idari changes` |
| Check the code is safe for production: secrets, timeouts, unbounded queries, rate limits | `agbar check` |
| Learn why a finding matters, or learn the concept from scratch | `agbar concepts <word>`, `agbar learn` |

```sh
npm install -g idari @oluiy/agbar
```

## Learn more

[GUIDE.md](docs/GUIDE.md) - every command in depth · [ARCHITECTURE.md](ARCHITECTURE.md) - how it works · [CHANGELOG.md](CHANGELOG.md) · [NON-GOALS.md](docs/NON-GOALS.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · License: [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), your choice
