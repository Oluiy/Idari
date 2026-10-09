//! Which `.csproj` owns each file, and which projects it can reference.
//!
//! A repo with several services often defines the same type name in each
//! (`IEntity`, `PaymentAccountService`). Name matching across the whole
//! repo then links a service to types it can't even compile against. A
//! file can only use types from its own project and the projects it lists
//! as `<ProjectReference>` (and theirs, transitively), so candidates
//! outside that set are dropped.
//!
//! A file belongs to the project whose directory is its closest ancestor
//! (SDK-style projects include every `.cs` file under their folder). Files
//! outside every project (scripts, a repo without `.csproj`) see, and are
//! seen by, everything, as before.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use ignore::WalkBuilder;

/// The repo's `.csproj` projects and which others each references: what a C# file can see.
#[derive(Debug, Default)]
pub struct Projects {
    /// Project directory (repo-relative, `/`-terminated; `""` for the root).
    dirs: Vec<String>,
    /// Per project (index into `dirs`), every project it can use: itself
    /// plus its references, transitively.
    reach: Vec<HashSet<usize>>,
}

impl Projects {
    /// Reads every `.csproj` under `root` (respecting `.gitignore`).
    pub fn load(root: &Path) -> Self {
        let mut files: Vec<String> = WalkBuilder::new(root)
            .build()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "csproj"))
            .filter_map(|e| {
                let rel = e.path().strip_prefix(root).ok()?.to_str()?;
                Some(rel.replace('\\', "/"))
            })
            .collect();
        files.sort();
        let index: HashMap<&str, usize> = files
            .iter()
            .enumerate()
            .map(|(i, f)| (f.as_str(), i))
            .collect();
        let direct: Vec<Vec<usize>> = files
            .iter()
            .map(|f| {
                let xml = std::fs::read_to_string(root.join(f)).unwrap_or_default();
                references(&xml)
                    .iter()
                    .filter_map(|r| index.get(join(parent(f), r).as_str()).copied())
                    .collect()
            })
            .collect();
        let reach = (0..files.len()).map(|p| closure(p, &direct)).collect();
        Projects {
            dirs: files.iter().map(|f| parent(f).to_string()).collect(),
            reach,
        }
    }

    /// Can code in `from` use a type defined in `to`? (Repo-relative paths.)
    pub fn can_see(&self, from: &str, to: &str) -> bool {
        match (self.project_of(from), self.project_of(to)) {
            (Some(a), Some(b)) => self.reach[a].contains(&b),
            _ => true,
        }
    }

    /// The project whose directory is `file`'s closest ancestor.
    fn project_of(&self, file: &str) -> Option<usize> {
        self.dirs
            .iter()
            .enumerate()
            .filter(|(_, d)| file.starts_with(d.as_str()))
            .max_by_key(|(_, d)| d.len())
            .map(|(i, _)| i)
    }
}

/// `Include="..."` of every `<ProjectReference>` in a `.csproj`.
fn references(xml: &str) -> Vec<String> {
    xml.split("<ProjectReference")
        .skip(1)
        .filter_map(|tag| {
            let start = tag.find("Include=\"")? + "Include=\"".len();
            let len = tag[start..].find('"')?;
            Some(tag[start..start + len].replace('\\', "/"))
        })
        .collect()
}

/// Directory of a repo-relative path, `/`-terminated (`""` at the root).
fn parent(path: &str) -> &str {
    path.rfind('/').map_or("", |i| &path[..=i])
}

/// `dir` + a relative path, with `.` and `..` segments applied.
fn join(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// Every project reachable from `start` through references, `start` included.
fn closure(start: usize, direct: &[Vec<usize>]) -> HashSet<usize> {
    let mut seen = HashSet::from([start]);
    let mut stack = vec![start];
    while let Some(p) = stack.pop() {
        for &r in &direct[p] {
            if seen.insert(r) {
                stack.push(r);
            }
        }
    }
    seen
}

#[cfg(test)]
#[path = "projects_tests.rs"]
mod tests;
