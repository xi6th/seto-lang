//! Turning a manifest into a lock file and the package directories a build needs.

use crate::fetch::{self, Registry};
use crate::lockfile::{Lock, LockPkg};
use crate::manifest::{Dep, DepSpec, GitRef, Manifest};
use crate::resolve::{self, Candidate, Provider, Root, SourceId};
use crate::sched;
use crate::semver::Version;
use crate::status;
use crate::toml;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub struct Ctx {
    pub home: PathBuf,
    registry_spec: Option<String>,
    registries: HashMap<String, Registry>,
    prefs: HashMap<String, Version>,
    pinned: Vec<(String, GitRef, String)>,
    /// Refresh remote registries and git dependencies (set while resolving).
    sync: bool,
}

pub enum Mode {
    /// Use the lock file when it still fits the manifest, otherwise re-resolve (keeping locked versions).
    Normal,
    /// Like `Normal`, but fail instead of changing the lock file.
    Locked,
    /// Re-resolve, optionally only for one package.
    Update(Option<String>),
}

impl Ctx {
    /// `registry` is the `--registry` flag; the environment and `$SETO_HOME/config.toml` are the fallbacks.
    pub fn new(registry: Option<String>) -> Result<Ctx, String> {
        let home = fetch::seto_home()?;
        let spec = match registry.or_else(|| std::env::var("SETO_REGISTRY").ok().filter(|s| !s.is_empty())) {
            Some(r) => Some(r),
            None => match std::fs::read_to_string(home.join("config.toml")) {
                Ok(text) => {
                    let t = toml::parse(&text).map_err(|e| format!("{}: {e}", home.join("config.toml").display()))?;
                    t.str("registry").map(String::from)
                }
                Err(_) => None,
            },
        };
        Ok(Ctx { home, registry_spec: spec, registries: HashMap::new(), prefs: HashMap::new(), pinned: Vec::new(), sync: false })
    }

    pub fn default_registry(&self) -> Result<String, String> {
        match &self.registry_spec {
            Some(s) => fetch::normalize_registry(s),
            None => Err("no registry is configured: pass --registry, set SETO_REGISTRY, or put `registry = \"...\"` in $SETO_HOME/config.toml".to_string()),
        }
    }

    pub fn registry(&mut self, url: &str) -> Result<&Registry, String> {
        if !self.registries.contains_key(url) {
            let r = Registry::open(url, &self.home, self.sync)?;
            self.registries.insert(url.to_string(), r);
        }
        Ok(&self.registries[url])
    }

    pub fn set_sync(&mut self, sync: bool) {
        self.sync = sync;
    }

    /// The newest release that is not yanked.
    pub fn latest_version(&mut self, name: &str) -> Result<Version, String> {
        let url = self.default_registry()?;
        let entries = self.registry(&url)?.index(name)?.ok_or_else(|| format!("package `{name}` not found in the registry {url}"))?;
        entries.into_iter().filter(|e| !e.yanked).map(|e| e.vers).max().ok_or_else(|| format!("every release of `{name}` has been yanked"))
    }

    /// The directory holding a locked package's sources, downloading it when needed. Every registry the package
    /// needs must already be open (so this only needs `&self`).
    fn locate_open(&self, p: &LockPkg) -> Result<PathBuf, String> {
        match &p.source {
            SourceId::Path(d) => {
                if d.join(crate::manifest::FILE).is_file() {
                    Ok(d.clone())
                } else {
                    Err(format!("the path package `{}` is missing: {}", p.name, d.display()))
                }
            }
            SourceId::Registry(url) => {
                let sum = p.checksum.clone().ok_or_else(|| format!("the lock file has no checksum for `{}`", p.name))?;
                let reg = self.registries.get(url).ok_or_else(|| format!("the registry {url} is not open"))?;
                reg.fetch_package(&self.home, &p.name, &p.version, &sum)
            }
            SourceId::Git { url, commit, .. } => Ok(fetch::git_checkout(&self.home, url, &GitRef::Default, Some(commit))?.dir),
        }
    }

    /// The directories of several locked packages, fetched (downloaded, verified, unpacked) on up to `jobs` threads.
    /// The result is in the order of `pkgs`; when fetching fails, the error is the one of the first package that did.
    pub fn locate_all(&mut self, pkgs: &[LockPkg], jobs: usize) -> Result<Vec<PathBuf>, String> {
        // opening a registry may sync it, so it happens here, one at a time
        for p in pkgs {
            if let SourceId::Registry(url) = &p.source {
                self.registry(url)?;
            }
        }
        // packages from one git repository share a checkout directory: they are fetched one after another
        let mut deps: Vec<Vec<usize>> = vec![Vec::new(); pkgs.len()];
        let mut last_of_repo: HashMap<&str, usize> = HashMap::new();
        for (i, p) in pkgs.iter().enumerate() {
            if let SourceId::Git { url, .. } = &p.source {
                if let Some(&prev) = last_of_repo.get(url.as_str()) {
                    deps[i].push(prev);
                }
                last_of_repo.insert(url.as_str(), i);
            }
        }
        let this = &*self;
        let outcome = sched::run(&deps, jobs, |i| this.locate_open(&pkgs[i]));
        if let Some((_, e)) = outcome.first_failure() {
            return Err(e.clone());
        }
        Ok(outcome.results.into_iter().map(|r| r.expect("every package was fetched").expect("no failure")).collect())
    }
}

impl Provider for Ctx {
    fn candidates(&mut self, dep: &Dep) -> Result<Vec<Candidate>, String> {
        match &dep.spec {
            DepSpec::Registry(_) => {
                let url = self.default_registry()?;
                let pref = self.prefs.get(&dep.name).cloned();
                let entries = self.registry(&url)?.index(&dep.name)?.ok_or_else(|| format!("package `{}` not found in the registry {url}", dep.name))?;
                let mut out = Vec::new();
                for e in entries {
                    if e.yanked && pref.as_ref() != Some(&e.vers) {
                        continue;
                    }
                    let mut deps = Vec::new();
                    for (n, r) in &e.deps {
                        let req = crate::semver::Req::parse(r).map_err(|er| format!("registry entry {} v{}: dependency `{n}`: {er}", dep.name, e.vers))?;
                        deps.push(Dep { name: n.clone(), spec: DepSpec::Registry(req) });
                    }
                    out.push(Candidate { version: e.vers, source: SourceId::Registry(url.clone()), checksum: Some(e.checksum), deps });
                }
                out.sort_by(|a, b| b.version.cmp(&a.version));
                Ok(out)
            }
            DepSpec::Path(dir) => {
                let m = Manifest::load(dir)?;
                check_name(&dep.name, &m)?;
                Ok(vec![Candidate { version: m.version.clone(), source: SourceId::Path(dir.clone()), checksum: None, deps: m.deps.clone() }])
            }
            DepSpec::Git { url, reference } => {
                let pinned = self.pinned.iter().find(|(u, r, _)| u == url && r == reference).map(|(_, _, c)| c.clone());
                let co = fetch::git_checkout(&self.home, url, reference, pinned.as_deref())?;
                let m = Manifest::load(&co.dir)?;
                check_name(&dep.name, &m)?;
                Ok(vec![Candidate {
                    version: m.version.clone(),
                    source: SourceId::Git { url: url.clone(), reference: reference.clone(), commit: co.commit },
                    checksum: None,
                    deps: m.deps.clone(),
                }])
            }
        }
    }
}

fn check_name(want: &str, m: &Manifest) -> Result<(), String> {
    if m.name == want {
        Ok(())
    } else {
        Err(format!("the package in {} is named `{}`, not `{want}`", m.dir.display(), m.name))
    }
}

/// Does the lock file still describe the manifest? (Needs no network.)
pub fn lock_satisfies(m: &Manifest, lock: &Lock) -> bool {
    for d in m.all_deps() {
        let Some(p) = lock.get(&d.name) else { return false };
        let ok = match &d.spec {
            DepSpec::Registry(req) => req.matches(&p.version),
            DepSpec::Path(dir) => matches!(&p.source, SourceId::Path(q) if q == dir),
            DepSpec::Git { url, reference } => matches!(&p.source, SourceId::Git { url: u, reference: r, .. } if u == url && r == reference),
        };
        if !ok {
            return false;
        }
    }
    let roots: Vec<String> = m.all_deps().into_iter().map(|d| d.name).collect();
    let reach = reachable(lock, &roots);
    if reach.len() != lock.packages.len() {
        return false;
    }
    for p in &lock.packages {
        if p.deps.iter().any(|d| lock.get(d).is_none()) {
            return false;
        }
        if let SourceId::Path(dir) = &p.source {
            let Ok(pm) = Manifest::load(dir) else { return false };
            let mut names: Vec<String> = pm.deps.iter().map(|d| d.name.clone()).collect();
            names.sort();
            names.dedup();
            if pm.version != p.version || names != p.deps {
                return false;
            }
        }
    }
    true
}

/// Package names reachable from `roots` through the lock file, in depth-first order.
pub fn reachable(lock: &Lock, roots: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    fn go(lock: &Lock, name: &str, seen: &mut HashSet<String>, out: &mut Vec<String>) {
        if !seen.insert(name.to_string()) {
            return;
        }
        if let Some(p) = lock.get(name) {
            out.push(name.to_string());
            for d in &p.deps {
                go(lock, d, seen, out);
            }
        }
    }
    for r in roots {
        go(lock, r, &mut seen, &mut out);
    }
    out
}

/// Make sure `seto.lock` is up to date for the manifest, and return it.
pub fn ensure_lock(ctx: &mut Ctx, m: &Manifest, mode: Mode) -> Result<Lock, String> {
    let old = Lock::read(&m.dir)?;
    let update_all = matches!(mode, Mode::Update(None));
    if !update_all && !matches!(mode, Mode::Update(_)) {
        if let Some(l) = &old {
            if lock_satisfies(m, l) {
                return Ok(l.clone());
            }
        }
    }
    if matches!(mode, Mode::Locked) {
        return Err("the lock file needs to be updated but --locked was given".to_string());
    }
    if let Mode::Update(Some(name)) = &mode {
        if old.as_ref().is_none_or(|l| l.get(name).is_none()) {
            return Err(format!("the package `{name}` is not in the lock file"));
        }
    }
    ctx.prefs.clear();
    ctx.pinned.clear();
    if let Some(l) = &old {
        for p in &l.packages {
            if let Mode::Update(Some(n)) = &mode {
                if &p.name == n {
                    continue;
                }
            }
            if !update_all {
                ctx.prefs.insert(p.name.clone(), p.version.clone());
                if let SourceId::Git { url, reference, commit } = &p.source {
                    ctx.pinned.push((url.clone(), reference.clone(), commit.clone()));
                }
            }
        }
    }
    ctx.set_sync(true);
    let deps = m.all_deps();
    let root = Root { name: &m.name, version: &m.version, deps: &deps };
    let prefs = ctx.prefs.clone();
    let result = resolve::resolve(&root, ctx, &prefs);
    ctx.set_sync(false);
    let lock = Lock::from_resolved(&result?);
    if old.as_ref() != Some(&lock) {
        report_changes(old.as_ref(), &lock);
        lock.write(&m.dir)?;
    }
    Ok(lock)
}

fn report_changes(old: Option<&Lock>, new: &Lock) {
    let old = old.cloned().unwrap_or_default();
    for p in &new.packages {
        match old.get(&p.name) {
            None => status("Adding", &format!("{} v{}", p.name, p.version)),
            Some(o) if o.version != p.version => status("Updating", &format!("{} v{} -> v{}", p.name, o.version, p.version)),
            Some(o) if o.source != p.source => status("Updating", &format!("{} v{} (source changed)", p.name, p.version)),
            _ => {}
        }
    }
    for o in &old.packages {
        if new.get(&o.name).is_none() {
            status("Removing", &format!("{} v{}", o.name, o.version));
        }
    }
}

/// `(name, directory)` of every package the build needs (dev-dependencies only when asked for).
pub fn package_dirs(ctx: &mut Ctx, lock: &Lock, m: &Manifest, dev: bool, jobs: usize) -> Result<Vec<(String, PathBuf)>, String> {
    let mut roots: Vec<String> = m.deps.iter().map(|d| d.name.clone()).collect();
    if dev {
        roots.extend(m.dev_deps.iter().map(|d| d.name.clone()));
    }
    let names = reachable(lock, &roots);
    let mut pkgs = Vec::new();
    for name in &names {
        pkgs.push(lock.get(name).ok_or_else(|| format!("`{name}` is missing from the lock file"))?.clone());
    }
    let dirs = ctx.locate_all(&pkgs, jobs)?;
    Ok(names.into_iter().zip(dirs).collect())
}
