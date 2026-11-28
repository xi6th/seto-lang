//! Getting packages onto disk: registries (local directory, git repository or static HTTP
//! server), git dependencies, checksum verification and extraction into the cache.

use crate::manifest::GitRef;
use crate::semver::Version;
use crate::sha256;
use crate::toml::{self, Table, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

/// `$SETO_HOME`, or `~/.seto`.
pub fn seto_home() -> Result<PathBuf, String> {
    if let Some(h) = std::env::var_os("SETO_HOME").filter(|h| !h.is_empty()) {
        return Ok(PathBuf::from(h));
    }
    match std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        Some(h) => Ok(PathBuf::from(h).join(".seto")),
        None => Err("cannot find a home directory: set SETO_HOME".to_string()),
    }
}

/// Run a program and return its standard output; a failure reports its standard error.
pub fn run(cmd: &mut Command) -> Result<String, String> {
    let prog = cmd.get_program().to_string_lossy().to_string();
    let out = cmd.output().map_err(|e| format!("could not run `{prog}`: {e} (is it installed?)"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("`{prog}` failed: {}", err.trim()))
    }
}

pub fn url_hash(s: &str) -> String {
    sha256::hex(s.as_bytes())[..16].to_string()
}

fn mkdirs(p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p).map_err(|e| format!("cannot create {}: {e}", p.display()))
}

// ---- registry index ----

#[derive(Debug, Clone, PartialEq)]
pub struct IndexEntry {
    pub vers: Version,
    pub deps: Vec<(String, String)>,
    pub checksum: String,
    pub yanked: bool,
    pub description: Option<String>,
}

pub fn parse_index(text: &str) -> Result<Vec<IndexEntry>, String> {
    let t = toml::parse(text)?;
    let mut out = Vec::new();
    for v in t.array("version").unwrap_or(&[]) {
        let Value::Table(e) = v else { return Err("bad [[version]] entry".to_string()) };
        let vers = Version::parse(e.str("vers").ok_or("a [[version]] has no `vers`")?)?;
        let checksum = e.str("checksum").ok_or_else(|| format!("version {vers} has no `checksum`"))?.to_string();
        let mut deps = Vec::new();
        for d in e.array("deps").unwrap_or(&[]) {
            let Value::Table(d) = d else { return Err(format!("version {vers}: bad dependency entry")) };
            let name = d.str("name").ok_or_else(|| format!("version {vers}: a dependency has no `name`"))?;
            let req = d.str("req").unwrap_or("*");
            deps.push((name.to_string(), req.to_string()));
        }
        out.push(IndexEntry { vers, deps, checksum, yanked: e.bool("yanked").unwrap_or(false), description: e.str("description").map(String::from) });
    }
    Ok(out)
}

/// The text of one `[[version]]` table, to append to an index file.
pub fn index_entry_text(e: &IndexEntry) -> String {
    let mut t = Table::default();
    t.set("vers", Value::Str(e.vers.to_string()));
    t.set("checksum", Value::Str(e.checksum.clone()));
    t.set("yanked", Value::Bool(e.yanked));
    if let Some(d) = &e.description {
        t.set("description", Value::Str(d.clone()));
    }
    let deps: Vec<Value> = e
        .deps
        .iter()
        .map(|(n, r)| {
            let mut d = Table::default();
            d.set("name", Value::Str(n.clone()));
            d.set("req", Value::Str(r.clone()));
            Value::Table(d)
        })
        .collect();
    // inline tables keep one version entry self-contained
    t.set("deps", Value::Array(deps));
    let mut root = Table::default();
    root.set("version", Value::Array(vec![Value::Table(t)]));
    toml::to_string(&root)
}

// ---- registries ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Local,
    Git,
    Http,
}

pub struct Registry {
    pub url: String,
    pub kind: Kind,
    dir: PathBuf,
    sync: bool,
}

/// The canonical text of a registry location: an absolute directory, `git+URL` or `http(s)://URL`.
pub fn normalize_registry(spec: &str) -> Result<String, String> {
    let spec = spec.trim();
    if spec.starts_with("git+") || spec.starts_with("http://") || spec.starts_with("https://") {
        return Ok(spec.trim_end_matches('/').to_string());
    }
    let path = spec.strip_prefix("file://").unwrap_or(spec);
    Path::new(path)
        .canonicalize()
        .map(|p| p.to_string_lossy().to_string())
        .map_err(|_| format!("the registry directory `{path}` does not exist"))
}

impl Registry {
    /// Open a registry. `sync` refreshes remote registries (a git pull, fresh index downloads).
    pub fn open(spec: &str, home: &Path, sync: bool) -> Result<Registry, String> {
        let url = normalize_registry(spec)?;
        let cache = home.join("registry").join(url_hash(&url));
        if let Some(remote) = url.strip_prefix("git+") {
            if !cache.join(".git").exists() {
                mkdirs(home.join("registry").as_path())?;
                run(Command::new("git").arg("clone").arg("--quiet").arg(remote).arg(&cache))?;
            } else if sync {
                if let Err(e) = run(Command::new("git").arg("-C").arg(&cache).args(["pull", "--quiet", "--ff-only"])) {
                    eprintln!("seto: warning: could not update the registry {url}: {e}");
                }
            }
            return Ok(Registry { url, kind: Kind::Git, dir: cache, sync });
        }
        if url.starts_with("http://") || url.starts_with("https://") {
            mkdirs(&cache.join("index"))?;
            mkdirs(&cache.join("packages"))?;
            return Ok(Registry { url, kind: Kind::Http, dir: cache, sync });
        }
        let dir = PathBuf::from(&url);
        Ok(Registry { url, kind: Kind::Local, dir, sync })
    }

    /// The directory a local or git registry lives in.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Download `url` to `dest`; `Ok(false)` means the server answered "not found".
    fn download(&self, rel: &str, dest: &Path) -> Result<bool, String> {
        let url = format!("{}/{rel}", self.url);
        let tmp = dest.with_extension("part");
        let out = Command::new("curl")
            .args(["--fail", "--silent", "--show-error", "--location", "--output"])
            .arg(&tmp)
            .arg(&url)
            .output()
            .map_err(|e| format!("could not run `curl`: {e} (is it installed?)"))?;
        if out.status.success() {
            std::fs::rename(&tmp, dest).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
            Ok(true)
        } else {
            let _ = std::fs::remove_file(&tmp);
            if out.status.code() == Some(22) {
                Ok(false)
            } else {
                Err(format!("cannot download {url}: {}", String::from_utf8_lossy(&out.stderr).trim()))
            }
        }
    }

    /// All releases of a package, or `None` when the registry does not know it.
    pub fn index(&self, name: &str) -> Result<Option<Vec<IndexEntry>>, String> {
        let path = self.dir.join("index").join(name);
        if self.kind == Kind::Http {
            let cached = path.is_file();
            if self.sync || !cached {
                match self.download(&format!("index/{name}"), &path) {
                    Ok(true) => {}
                    Ok(false) => return Ok(None),
                    Err(e) if cached => eprintln!("seto: warning: {e}; using the cached index"),
                    Err(e) => return Err(e),
                }
            }
        }
        if !path.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        parse_index(&text).map(Some).map_err(|e| format!("bad registry index for `{name}`: {e}"))
    }

    /// The names of all packages (local and git registries).
    pub fn names(&self) -> Result<Vec<String>, String> {
        if self.kind == Kind::Http {
            return Err("searching needs a local or git registry (an HTTP registry has no listing)".to_string());
        }
        let dir = self.dir.join("index");
        let mut names = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if e.path().is_file() {
                    names.push(e.file_name().to_string_lossy().to_string());
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn tarball(&self, name: &str, vers: &Version) -> Result<PathBuf, String> {
        let file = format!("{name}-{vers}.tar.gz");
        let path = self.dir.join("packages").join(&file);
        if self.kind == Kind::Http && !path.is_file() && !self.download(&format!("packages/{file}"), &path)? {
            return Err(format!("{name} v{vers} is in the index but {}/packages/{file} does not exist", self.url));
        }
        if !path.is_file() {
            return Err(format!("the registry {} has no package file for {name} v{vers}", self.url));
        }
        Ok(path)
    }

    /// Download (if needed), verify and unpack a release into the cache; returns its directory.
    pub fn fetch_package(&self, home: &Path, name: &str, vers: &Version, checksum: &str) -> Result<PathBuf, String> {
        let dest = home.join("pkg").join(format!("{name}-{vers}"));
        let marker = dest.join(".seto-checksum");
        if std::fs::read_to_string(&marker).map(|s| s.trim() == checksum).unwrap_or(false) {
            return Ok(dest);
        }
        let tar = self.tarball(name, vers)?;
        let bytes = std::fs::read(&tar).map_err(|e| format!("cannot read {}: {e}", tar.display()))?;
        let got = sha256::hex(&bytes);
        if got != checksum {
            if self.kind == Kind::Http {
                let _ = std::fs::remove_file(&tar);
            }
            return Err(format!("checksum mismatch for {name} v{vers}: the registry says {checksum} but the package file has {got}"));
        }
        mkdirs(&home.join("pkg"))?;
        let tmp = home.join("pkg").join(format!(".tmp-{name}-{vers}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        mkdirs(&tmp)?;
        let res = run(Command::new("tar").arg("-xzf").arg(&tar).arg("-C").arg(&tmp).arg("--strip-components=1"));
        if let Err(e) = res {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(format!("cannot unpack {name} v{vers}: {e}"));
        }
        std::fs::write(tmp.join(".seto-checksum"), checksum).map_err(|e| format!("cannot write the checksum marker: {e}"))?;
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&tmp, &dest).map_err(|e| format!("cannot install {}: {e}", dest.display()))?;
        Ok(dest)
    }
}

// ---- git dependencies ----

pub struct GitCheckout {
    pub dir: PathBuf,
    pub commit: String,
}

fn git_db(db: &Path) -> Command {
    let mut c = Command::new("git");
    c.arg("--git-dir").arg(db);
    c
}

/// Check out `url` at `reference` (or at the `pinned` commit from a lock file) into the cache.
pub fn git_checkout(home: &Path, url: &str, reference: &GitRef, pinned: Option<&str>) -> Result<GitCheckout, String> {
    let id = url_hash(url);
    let db = home.join("git").join("db").join(&id);
    let fetch = |db: &Path| {
        run(git_db(db).args(["fetch", "--quiet", "--tags", "--force", "origin", "+refs/heads/*:refs/heads/*"]))
            .map(|_| ())
            .map_err(|e| format!("cannot fetch {url}: {e}"))
    };
    if !db.exists() {
        mkdirs(&home.join("git").join("db"))?;
        run(Command::new("git").args(["clone", "--bare", "--quiet"]).arg(url).arg(&db)).map_err(|e| format!("cannot clone {url}: {e}"))?;
    } else if pinned.is_none() {
        fetch(&db)?;
    }
    let commit = match pinned {
        Some(c) => {
            let have = |db: &Path| run(git_db(db).args(["cat-file", "-e"]).arg(format!("{c}^{{commit}}"))).is_ok();
            if !have(&db) {
                fetch(&db)?;
                if !have(&db) {
                    return Err(format!("the commit {c} is no longer in {url}; run `seto update`"));
                }
            }
            c.to_string()
        }
        None => {
            let rev = match reference {
                GitRef::Default => "HEAD".to_string(),
                GitRef::Tag(t) => format!("refs/tags/{t}^{{commit}}"),
                GitRef::Branch(b) => format!("refs/heads/{b}^{{commit}}"),
                GitRef::Rev(r) => format!("{r}^{{commit}}"),
            };
            let out = run(git_db(&db).args(["rev-parse", "--verify", "--quiet"]).arg(&rev))
                .map_err(|_| format!("cannot find {} in {url}", reference.name().map_or("the default branch".to_string(), |n| format!("`{n}`"))))?;
            out.trim().to_string()
        }
    };
    let dir = home.join("git").join("checkouts").join(format!("{id}-{}", &commit[..commit.len().min(12)]));
    if !dir.join(".seto-ok").exists() {
        mkdirs(&home.join("git").join("checkouts"))?;
        let _ = std::fs::remove_dir_all(&dir);
        mkdirs(&dir)?;
        let tar = dir.with_extension("tar");
        let res = run(git_db(&db).args(["archive", "--format=tar", "-o"]).arg(&tar).arg(&commit))
            .and_then(|_| run(Command::new("tar").arg("-xf").arg(&tar).arg("-C").arg(&dir)));
        let _ = std::fs::remove_file(&tar);
        res.map_err(|e| format!("cannot check out {url}: {e}"))?;
        std::fs::write(dir.join(".seto-ok"), &commit).map_err(|e| format!("cannot write the checkout marker: {e}"))?;
    }
    Ok(GitCheckout { dir, commit })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_parsing() {
        let text = "[[version]]\nvers = \"1.0.0\"\nchecksum = \"aa\"\n\n[[version]]\nvers = \"1.1.0\"\nchecksum = \"bb\"\nyanked = true\ndescription = \"x\"\ndeps = [{ name = \"utils\", req = \"^1\" }, { name = \"m\" }]\n";
        let e = parse_index(text).unwrap();
        assert_eq!(e.len(), 2);
        assert!(!e[0].yanked && e[0].deps.is_empty());
        assert!(e[1].yanked);
        assert_eq!(e[1].deps, vec![("utils".to_string(), "^1".to_string()), ("m".to_string(), "*".to_string())]);
        assert_eq!(e[1].description.as_deref(), Some("x"));
        assert!(parse_index("[[version]]\nvers = \"1.0.0\"\n").unwrap_err().contains("checksum"));
        assert!(parse_index("[[version]]\nchecksum = \"x\"\n").is_err());
        assert!(parse_index("").unwrap().is_empty());
    }

    #[test]
    fn index_entries_round_trip() {
        let e = IndexEntry {
            vers: Version::new(2, 0, 1),
            deps: vec![("a".into(), "^1.2".into()), ("b".into(), ">=1, <3".into())],
            checksum: "ab12".into(),
            yanked: false,
            description: Some("d".into()),
        };
        let text = index_entry_text(&e);
        assert_eq!(parse_index(&text).unwrap(), vec![e.clone()]);
        // appending a second release keeps the file parseable
        let two = format!("{text}\n{}", index_entry_text(&IndexEntry { vers: Version::new(2, 1, 0), ..e }));
        assert_eq!(parse_index(&two).unwrap().len(), 2);
    }

    #[test]
    fn registry_locations() {
        assert_eq!(normalize_registry("https://x.org/reg/").unwrap(), "https://x.org/reg");
        assert_eq!(normalize_registry("git+https://x/r.git").unwrap(), "git+https://x/r.git");
        let tmp = std::env::temp_dir().canonicalize().unwrap();
        assert_eq!(normalize_registry(tmp.to_str().unwrap()).unwrap(), tmp.to_string_lossy());
        assert_eq!(normalize_registry(&format!("file://{}", tmp.display())).unwrap(), tmp.to_string_lossy());
        assert!(normalize_registry("/no/such/registry/dir").is_err());
    }

    #[test]
    fn local_registry_index_and_checksum() {
        let base = std::env::temp_dir().join(format!("seto-fetch-test-{}", std::process::id()));
        let reg = base.join("reg");
        std::fs::create_dir_all(reg.join("index")).unwrap();
        std::fs::create_dir_all(reg.join("packages")).unwrap();
        std::fs::write(reg.join("index/a"), "[[version]]\nvers = \"1.0.0\"\nchecksum = \"00\"\n").unwrap();
        std::fs::write(reg.join("packages/a-1.0.0.tar.gz"), b"not a tarball").unwrap();
        let r = Registry::open(reg.to_str().unwrap(), &base.join("home"), false).unwrap();
        assert_eq!(r.index("a").unwrap().unwrap().len(), 1);
        assert!(r.index("missing").unwrap().is_none());
        assert_eq!(r.names().unwrap(), vec!["a".to_string()]);
        let err = r.fetch_package(&base.join("home"), "a", &Version::new(1, 0, 0), "00").unwrap_err();
        assert!(err.contains("checksum mismatch"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
