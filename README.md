# Idari

**Idari** (Yoruba: *to guide/direct*) explains a codebase to the person who
owns it — especially after an AI coding agent has been through it.

Pure static analysis. **No AI, no model calls, no network.** A single binary
that parses your source, builds a symbol graph, and answers two questions in
plain terms:

- *"What is this thing, and what does it touch?"* — for the class/function you
  didn't write yourself and now have to understand.
- *"What actually changed in my codebase?"* — structurally, not as a wall of
  line diffs, after a session where an agent touched dozens of files.

## Why

Coding with an AI agent is fast, but it comes with a real cost: the agent can
restructure your project, add dependencies, or introduce a network call in a
function that used to be pure — and a line-by-line diff doesn't say any of
that in the terms you'd use yourself. Idari reads the code the same way a
compiler's front end does (via [tree-sitter](https://tree-sitter.github.io/))
and reports facts, not summaries an LLM invented. If it isn't sure a call
resolves to a specific place, it says so — it never guesses silently.

## Install

```sh
npm install -g idari
```

This installs a small router package that hands off to a prebuilt native
binary for your OS/CPU (macOS Intel/Apple Silicon, Linux, Windows) — see
[`PUBLISHING.md`](PUBLISHING.md) for exactly how that's put together and how
releases are published.

Or build from source:

```sh
git clone https://github.com/<you>/idari
cd idari
cargo build --release
# binary at target/release/idari
```

Prebuilt binaries for macOS, Linux, and Windows are also attached directly to
each [release](../../releases) once a `v*` tag is pushed (see
`.github/workflows/release.yml`).

## Quick start

```sh
idari index .          # build the local index (incremental; safe to re-run)
idari explain Foo       # what is `Foo`, what does it call, what calls it
idari changes --since HEAD~5   # what structurally changed since a commit
idari map               # hotspots, possibly-dead code, import cycles
idari serve              # a local web UI over the same index
```

### `idari explain` — trace a symbol you didn't write

```
$ idari explain PaymentProcessor
## class `pkg.processor.PaymentProcessor`
  at pkg/processor.py:8
  signature: class PaymentProcessor
  doc: Handles payments.
  callees (0):
    (none resolved)
  callers (1):
    calls main.run (function) at main.py:3
```

Ambiguous names show every match — Idari never picks one for you:

```
$ idari explain speak
2 symbols named `speak` — showing all, none picked for you:

## method `app.Dog.speak`
  at app.py:11
## method `base.Animal.speak`
  at base.py:2
```

Three audiences, one set of facts — `--level novice|dev|architect`:

```
$ idari explain used --level novice
`used` is a function defined in `pkg/a.py`.
One other part of the codebase uses it.
It makes network calls.
```

### `idari changes` — the drift detector

Diffs the symbol graph between a git ref and your working tree, and reports
structural facts: symbols added, removed, or **moved** (not delete+add), new
side effects on existing code, and new dependencies.

```
$ idari changes --since a645ef5
Structural changes since a645ef5:

new top-level directories: newdir

moved (1):
  function `pkg.utils.helper.helper`: pkg/a.py -> pkg/utils/helper.py

added (1):
  function `newdir.extra.new_thing` in newdir/extra.py

new side effects on existing code:
  `pkg.a.used` now network

new external dependencies: requests
```

That's an agent session that moved a function to a new file, added a
function, and quietly gave an existing one a network call — named in exactly
those terms.

### `idari map` — the architecture overview

```
$ idari map
4 files, hotspots and possibly-dead code below.

hotspots (highest fan-in, top 2):
     1 callers  function `pkg.utils.helper.helper`
     1 callers  function `pkg.a.used`

possibly dead code (2, no detected callers — entry points and
dynamically-invoked code will show up here too):
  function `main.run` at main.py:3

import cycles (0):
  (none found)
```

### `idari serve` — a local web UI

Starts a server on `127.0.0.1` (never the LAN) over the same index: an
overview sidebar, a dependency graph, and a search box that opens the same
`explain` view in the browser.

## Supported languages

| Language | Status |
|---|---|
| Python | ✅ |
| JavaScript / TypeScript (incl. JSX/TSX) | ✅ |
| Java | ✅ |
| C# | ✅ |

Each has its own page under [`docs/language-notes/`](docs/language-notes/)
listing exactly which edge cases are handled and which are documented, known
gaps (the corresponding `src/lang/<lang>/mod.rs` module doc comment tracks the
same list against the actual code) — Idari would rather tell you it isn't
sure than guess.

## How it works

Every language plugs into two traits — `SyntaxExtractor` (pure, per-file) and
`ImportResolver` (project-aware) — feeding one language-agnostic graph, query,
and render pipeline. Adding a language never touches those layers. Full
design, the SOLID rules the codebase is held to, and the resolution pipeline
are in [`ARCHITECTURE.md`](ARCHITECTURE.md); explicit non-goals (no type
inference, no cross-language edges, no runtime tracing) are in
[`NON-GOALS.md`](NON-GOALS.md). New to the codebase? Start with
[`CONTRIBUTING.md`](CONTRIBUTING.md) instead — it gives a reading order and a
glossary rather than dropping you at `main.rs`.

## Development

```sh
cargo build --all-targets
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

CI (`.github/workflows/ci.yml`) runs all four on every push and PR.

## License

MIT — see [`LICENSE`](LICENSE).
