//! `ImportResolver` for JS/TS: relative-path resolution, `tsconfig.json`
//! `paths`/`baseUrl` aliasing, and the `SELF` sentinel for same-file
//! re-exports. See the parent module's doc comment for the edge cases this
//! covers and the ones it deliberately doesn't (monorepo workspaces).

use std::path::Path;

use crate::graph::Confidence;
use crate::lang::{ImportResolver, PathAlias, ProjectContext, RawImport, Resolved};

use super::SELF;

#[derive(Default)]
pub struct JsResolver {
    base_url: String, // relative to project root; "" if unset
    aliases: Vec<PathAlias>,
}

impl ImportResolver for JsResolver {
    fn load_project(&mut self, root: &Path, _ctx: &ProjectContext) -> anyhow::Result<()> {
        let Ok(raw) = std::fs::read_to_string(root.join("tsconfig.json")) else {
            return Ok(());
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&strip_jsonc(&raw)) else {
            return Ok(());
        };
        let opts = value.get("compilerOptions");
        self.base_url = opts
            .and_then(|o| o.get("baseUrl"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim_start_matches("./")
            .to_string();
        if let Some(paths) = opts
            .and_then(|o| o.get("paths"))
            .and_then(|p| p.as_object())
        {
            for (pattern, targets) in paths {
                let Some(targets) = targets.as_array() else {
                    continue;
                };
                let targets: Vec<String> = targets
                    .iter()
                    .filter_map(|t| t.as_str())
                    .map(|s| s.trim_start_matches("./").to_string())
                    .collect();
                let (prefix, suffix) = match pattern.split_once('*') {
                    Some((p, s)) => (p.to_string(), s.to_string()),
                    None => (pattern.clone(), String::new()), // exact, wildcard-free mapping
                };
                self.aliases.push(PathAlias {
                    prefix,
                    suffix,
                    targets,
                });
            }
        }
        Ok(())
    }

    fn resolve_module(
        &self,
        raw: &RawImport,
        from_module: &str,
        ctx: &ProjectContext,
    ) -> (Resolved, Confidence) {
        if raw.module == SELF {
            return (Resolved::Module(from_module.to_string()), Confidence::Exact);
        }
        if raw.module.starts_with('.') {
            let base = join_relative(from_module, &raw.module);
            if ctx.modules.contains_key(&base) {
                return (Resolved::Module(base), Confidence::Exact);
            }
            let with_index = format!("{base}/index");
            if ctx.modules.contains_key(&with_index) {
                return (Resolved::Module(with_index), Confidence::Exact);
            }
            // A relative import that resolves to nothing indexed is more
            // likely a real target we can't see (a `.json`/`.css` asset,
            // or a file whose language isn't indexed) than a mistake —
            // Guess, not a confident external classification.
            return (Resolved::Unresolved, Confidence::Guess);
        }

        for alias in &self.aliases {
            if let Some(middle) = raw
                .module
                .strip_prefix(&alias.prefix)
                .and_then(|s| s.strip_suffix(&alias.suffix))
            {
                for target in &alias.targets {
                    let candidate =
                        normalize_path(&join(&self.base_url, &target.replace('*', middle)));
                    if ctx.modules.contains_key(&candidate) {
                        return (Resolved::Module(candidate), Confidence::Exact);
                    }
                    let with_index = format!("{candidate}/index");
                    if ctx.modules.contains_key(&with_index) {
                        return (Resolved::Module(with_index), Confidence::Exact);
                    }
                }
                // Alias pattern matched but nothing indexed at the target:
                // still more informative than "external" would be, but we
                // have no file to point at.
                return (Resolved::Unresolved, Confidence::Guess);
            }
        }

        // Bare specifier, no alias match: assume third-party (node_modules).
        // Workspace-package resolution is a documented v1 gap (module doc).
        (Resolved::External(raw.module.clone()), Confidence::Exact)
    }
}

fn join(base: &str, rel: &str) -> String {
    if base.is_empty() {
        rel.to_string()
    } else {
        format!("{base}/{rel}")
    }
}

/// Resolves `./x`/`../x` against the importing file's *own* module path
/// (its directory), normalizing `.`/`..` segments.
fn join_relative(from_module: &str, rel: &str) -> String {
    let dir: Vec<&str> = from_module
        .rsplit_once('/')
        .map(|(d, _)| d)
        .unwrap_or("")
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let mut stack: Vec<&str> = dir;
    for seg in rel.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                stack.pop();
            }
            s => stack.push(s),
        }
    }
    stack.join("/")
}

fn normalize_path(p: &str) -> String {
    let mut stack: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                stack.pop();
            }
            s => stack.push(s),
        }
    }
    stack.join("/")
}

/// Strips `//` and `/* */` comments and trailing commas so a real-world
/// `tsconfig.json` (which is JSONC, not strict JSON) parses. Respects
/// string literals so a URL like `"https://x"` inside a string isn't
/// mistaken for a comment.
fn strip_jsonc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                out.push('\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = ' ';
                for c in chars.by_ref() {
                    if prev == '*' && c == '/' {
                        break;
                    }
                    prev = c;
                }
            }
            ',' => {
                // Trailing comma: look ahead (skipping whitespace) for a
                // closing bracket; if found, drop the comma.
                let rest = chars.clone().collect::<String>();
                let trimmed = rest.trim_start();
                if trimmed.starts_with('}') || trimmed.starts_with(']') {
                    // drop
                } else {
                    out.push(c);
                }
            }
            _ => out.push(c),
        }
    }
    out
}
