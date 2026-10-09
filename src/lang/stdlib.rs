//! "Is this import part of the language itself?" `changes` reports new
//! *external dependencies*, and `node:url` or Python's `json` isn't one:
//! nothing gets installed, nothing new is trusted. Listing them buried
//! the real additions.
//!
//! The rules:
//! - Go: no dot in the first path segment (`fmt`, `net/http`); third-party
//!   paths start with a domain (`github.com/...`).
//! - Rust: `std`, `core`, `alloc`.
//! - Java / C#: `java.`/`javax.`, `System.`/`Microsoft.`.
//! - Node and Python: a list of their built-in modules (Node's `node:`
//!   prefix always means built-in).

use super::Lang;

/// Node's built-in modules (`fs`, `http`, …): imports of these are external, never project code.
const NODE_BUILTINS: &[&str] = &[
    "assert",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "domain",
    "events",
    "fs",
    "http",
    "http2",
    "https",
    "inspector",
    "module",
    "net",
    "os",
    "path",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "repl",
    "stream",
    "string_decoder",
    "sys",
    "test",
    "timers",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];

/// Python's standard library modules: imports of these are external, never project code.
const PYTHON_STDLIB: &[&str] = &[
    "__future__",
    "abc",
    "argparse",
    "array",
    "ast",
    "asyncio",
    "base64",
    "bisect",
    "builtins",
    "calendar",
    "collections",
    "concurrent",
    "configparser",
    "contextlib",
    "contextvars",
    "copy",
    "csv",
    "ctypes",
    "dataclasses",
    "datetime",
    "decimal",
    "difflib",
    "email",
    "enum",
    "errno",
    "fnmatch",
    "fractions",
    "functools",
    "gc",
    "getpass",
    "glob",
    "gzip",
    "hashlib",
    "heapq",
    "hmac",
    "html",
    "http",
    "importlib",
    "inspect",
    "io",
    "ipaddress",
    "itertools",
    "json",
    "keyword",
    "locale",
    "logging",
    "lzma",
    "math",
    "mimetypes",
    "multiprocessing",
    "numbers",
    "operator",
    "os",
    "pathlib",
    "pickle",
    "platform",
    "pprint",
    "queue",
    "random",
    "re",
    "secrets",
    "select",
    "shlex",
    "shutil",
    "signal",
    "smtplib",
    "socket",
    "sqlite3",
    "ssl",
    "stat",
    "statistics",
    "string",
    "struct",
    "subprocess",
    "sys",
    "tarfile",
    "tempfile",
    "textwrap",
    "threading",
    "time",
    "timeit",
    "tomllib",
    "traceback",
    "types",
    "typing",
    "unicodedata",
    "unittest",
    "urllib",
    "uuid",
    "warnings",
    "weakref",
    "xml",
    "zipfile",
    "zoneinfo",
];

/// True if `module` (as written in an import) ships with the language.
pub fn is_standard_library(lang: Lang, module: &str) -> bool {
    match lang {
        Lang::JavaScript | Lang::TypeScript => {
            if module.starts_with("node:") {
                return true;
            }
            let top = module.split('/').next().unwrap_or(module);
            NODE_BUILTINS.contains(&top)
        }
        Lang::Python => {
            let top = module.split('.').next().unwrap_or(module);
            PYTHON_STDLIB.contains(&top)
        }
        Lang::Go => !module.split('/').next().unwrap_or(module).contains('.'),
        Lang::Rust => matches!(
            module.split("::").next().unwrap_or(module),
            "std" | "core" | "alloc"
        ),
        Lang::Java => module.starts_with("java.") || module.starts_with("javax."),
        Lang::CSharp => {
            module == "System" || module.starts_with("System.") || module.starts_with("Microsoft.")
        }
    }
}

#[cfg(test)]
#[path = "stdlib_tests.rs"]
mod tests;
