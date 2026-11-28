//! `seto.toml`: the package manifest.

use crate::semver::{Req, Version};
use crate::toml::{self, Table, Value};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum GitRef {
    Default,
    Tag(String),
    Branch(String),
    Rev(String),
}

impl GitRef {
    /// The git name to resolve (`None` means the remote's default branch).
    pub fn name(&self) -> Option<&str> {
        match self {
            GitRef::Default => None,
            GitRef::Tag(s) | GitRef::Branch(s) | GitRef::Rev(s) => Some(s),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DepSpec {
    Registry(Req),
    /// An absolute, canonical directory.
    Path(PathBuf),
    Git { url: String, reference: GitRef },
}

impl DepSpec {
    pub fn describe(&self) -> String {
        match self {
            DepSpec::Registry(r) => format!("`{r}`"),
            DepSpec::Path(p) => format!("path `{}`", p.display()),
            DepSpec::Git { url, reference } => match reference {
                GitRef::Default => format!("git `{url}`"),
                GitRef::Tag(t) => format!("git `{url}` tag `{t}`"),
                GitRef::Branch(t) => format!("git `{url}` branch `{t}`"),
                GitRef::Rev(t) => format!("git `{url}` rev `{t}`"),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dep {
    pub name: String,
    pub spec: DepSpec,
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub dir: PathBuf,
    pub name: String,
    pub version: Version,
    pub description: Option<String>,
    pub deps: Vec<Dep>,
    pub dev_deps: Vec<Dep>,
}

pub const FILE: &str = "seto.toml";

pub fn valid_name(name: &str) -> bool {
    let mut cs = name.chars();
    matches!(cs.next(), Some(c) if c.is_ascii_lowercase()) && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The nearest directory at or above `start` that holds a manifest.
pub fn find_root(start: &Path) -> Result<PathBuf, String> {
    let mut dir = start.to_path_buf();
    loop {
        if dir.join(FILE).is_file() {
            return Ok(dir);
        }
        if !dir.pop() {
            return Err(format!("could not find `{FILE}` in `{}` or any parent directory", start.display()));
        }
    }
}

impl Manifest {
    pub fn load(dir: &Path) -> Result<Manifest, String> {
        let path = dir.join(FILE);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Manifest::parse(&text, dir).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn parse(text: &str, dir: &Path) -> Result<Manifest, String> {
        let root = toml::parse(text)?;
        let pkg = root.table("package").ok_or("missing the [package] table")?;
        let name = pkg.str("name").ok_or("[package] needs a `name`")?;
        if !valid_name(name) {
            return Err(format!("invalid package name `{name}`: use lowercase letters, digits and `_`, starting with a letter"));
        }
        let version = Version::parse(pkg.str("version").ok_or("[package] needs a `version`")?)?;
        let deps = parse_deps(root.table("dependencies"), dir, "dependencies")?;
        let dev_deps = parse_deps(root.table("dev-dependencies"), dir, "dev-dependencies")?;
        for d in &dev_deps {
            if deps.iter().any(|x| x.name == d.name) {
                return Err(format!("`{}` is listed in both [dependencies] and [dev-dependencies]", d.name));
            }
        }
        Ok(Manifest {
            dir: dir.to_path_buf(),
            name: name.to_string(),
            version,
            description: pkg.str("description").map(String::from),
            deps,
            dev_deps,
        })
    }

    pub fn all_deps(&self) -> Vec<Dep> {
        self.deps.iter().chain(&self.dev_deps).cloned().collect()
    }

    pub fn has_lib(&self) -> bool {
        self.dir.join("src/lib.seto").is_file()
    }
    pub fn has_bin(&self) -> bool {
        self.dir.join("src/main.seto").is_file()
    }
}

fn parse_deps(table: Option<&Table>, dir: &Path, section: &str) -> Result<Vec<Dep>, String> {
    let Some(table) = table else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for (name, v) in &table.entries {
        if !valid_name(name) {
            return Err(format!("[{section}] `{name}` is not a valid package name"));
        }
        let spec = match v {
            Value::Str(s) => DepSpec::Registry(Req::parse(s).map_err(|e| format!("[{section}] {name}: {e}"))?),
            Value::Table(t) => parse_table_dep(name, t, dir, section)?,
            _ => return Err(format!("[{section}] `{name}` must be a version string or a table")),
        };
        out.push(Dep { name: name.clone(), spec });
    }
    Ok(out)
}

fn parse_table_dep(name: &str, t: &Table, dir: &Path, section: &str) -> Result<DepSpec, String> {
    for (k, _) in &t.entries {
        if !["path", "git", "tag", "branch", "rev", "version"].contains(&k.as_str()) {
            return Err(format!("[{section}] {name}: unknown key `{k}`"));
        }
    }
    let get = |k: &str| -> Result<Option<String>, String> {
        match t.get(k) {
            None => Ok(None),
            Some(Value::Str(s)) => Ok(Some(s.clone())),
            Some(_) => Err(format!("[{section}] {name}: `{k}` must be a string")),
        }
    };
    if let Some(p) = get("path")? {
        if t.get("git").is_some() {
            return Err(format!("[{section}] {name}: use either `path` or `git`, not both"));
        }
        let full = dir.join(&p);
        let full = full.canonicalize().map_err(|_| format!("[{section}] {name}: path `{p}` does not exist (looked in {})", full.display()))?;
        return Ok(DepSpec::Path(full));
    }
    if let Some(url) = get("git")? {
        let mut refs = Vec::new();
        if let Some(s) = get("tag")? {
            refs.push(GitRef::Tag(s));
        }
        if let Some(s) = get("branch")? {
            refs.push(GitRef::Branch(s));
        }
        if let Some(s) = get("rev")? {
            refs.push(GitRef::Rev(s));
        }
        if refs.len() > 1 {
            return Err(format!("[{section}] {name}: use only one of `tag`, `branch` and `rev`"));
        }
        return Ok(DepSpec::Git { url, reference: refs.into_iter().next().unwrap_or(GitRef::Default) });
    }
    match get("version")? {
        Some(v) => Ok(DepSpec::Registry(Req::parse(&v).map_err(|e| format!("[{section}] {name}: {e}"))?)),
        None => Err(format!("[{section}] {name}: needs `path`, `git` or `version`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_manifest() {
        let dir = std::env::temp_dir();
        let text = format!(
            "[package]\nname = \"geo\"\nversion = \"0.1.0\"\ndescription = \"d\"\n\n[dependencies]\nmathx = \"1.2\"\nfmt = {{ git = \"https://x/y.git\", tag = \"v1\" }}\nutils = {{ path = \"{}\" }}\nrange = {{ version = \">=1, <3\" }}\n\n[dev-dependencies]\ncheck = \"*\"\n",
            dir.display()
        );
        let m = Manifest::parse(&text, &dir).unwrap();
        assert_eq!(m.name, "geo");
        assert_eq!(m.version.to_string(), "0.1.0");
        assert_eq!(m.deps.len(), 4);
        assert_eq!(m.dev_deps.len(), 1);
        assert!(matches!(&m.deps[1].spec, DepSpec::Git { reference: GitRef::Tag(t), .. } if t == "v1"));
        assert!(matches!(&m.deps[2].spec, DepSpec::Path(_)));
        assert_eq!(m.all_deps().len(), 5);
    }

    #[test]
    fn rejects_bad_manifests() {
        let d = std::env::temp_dir();
        let p = |s: &str| Manifest::parse(s, &d).map(|_| ()).unwrap_err();
        assert!(p("").contains("[package]"));
        assert!(p("[package]\nname = \"Bad-Name\"\nversion = \"1.0.0\"\n").contains("invalid package name"));
        assert!(p("[package]\nname = \"a\"\n").contains("version"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0\"\n").contains("not a version"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nb = { oops = 1 }\n").contains("unknown key"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nb = { git = \"u\", tag = \"t\", rev = \"r\" }\n").contains("only one"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nb = { path = \"/does/not/exist\" }\n").contains("does not exist"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nb = \"1\"\n[dev-dependencies]\nb = \"1\"\n").contains("both"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nb = \"nope\"\n").contains("version requirement"));
        assert!(p("[package]\nname = \"a\"\nversion = \"1.0.0\"\n[dependencies]\nb = {}\n").contains("needs"));
    }

    #[test]
    fn names() {
        assert!(valid_name("geometry") && valid_name("a1_b"));
        assert!(!valid_name("") && !valid_name("1a") && !valid_name("A") && !valid_name("a-b"));
    }
}
