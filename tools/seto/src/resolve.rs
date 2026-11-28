//! Dependency resolution: one version per package name across the whole graph (all modules
//! share one namespace), highest version first, with backtracking.

use crate::manifest::{Dep, DepSpec, GitRef};
use crate::semver::Version;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub enum SourceId {
    Registry(String),
    Path(PathBuf),
    Git { url: String, reference: GitRef, commit: String },
}

/// One concrete release of a package that the resolver may pick.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub version: Version,
    pub source: SourceId,
    pub checksum: Option<String>,
    pub deps: Vec<Dep>,
}

impl Candidate {
    pub fn dep_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.deps.iter().map(|d| d.name.clone()).collect();
        v.sort();
        v.dedup();
        v
    }
}

pub trait Provider {
    /// Every release that could satisfy `dep` (a registry package lists all its releases, highest
    /// first; a path or git package has the single release found at that location).
    fn candidates(&mut self, dep: &Dep) -> Result<Vec<Candidate>, String>;
}

pub fn accepts(spec: &DepSpec, c: &Candidate) -> bool {
    match spec {
        DepSpec::Registry(req) => req.matches(&c.version),
        DepSpec::Path(p) => matches!(&c.source, SourceId::Path(q) if q == p),
        DepSpec::Git { url, reference } => {
            matches!(&c.source, SourceId::Git { url: u, reference: r, .. } if u == url && r == reference)
        }
    }
}

#[derive(Clone)]
struct Requirement {
    dep: Dep,
    by: String,
}

#[derive(Clone)]
struct Chosen {
    cand: Candidate,
    by: String,
}

struct Solver<'a, P: Provider> {
    provider: &'a mut P,
    prefs: &'a HashMap<String, Version>,
    root: String,
    best: Option<(usize, String)>,
    fatal: Option<String>,
}

impl<P: Provider> Solver<'_, P> {
    fn note(&mut self, depth: usize, msg: String) {
        if self.best.as_ref().is_none_or(|(d, _)| depth > *d) {
            self.best = Some((depth, msg));
        }
    }

    fn solve(&mut self, mut pending: VecDeque<Requirement>, chosen: BTreeMap<String, Chosen>, depth: usize) -> Option<BTreeMap<String, Chosen>> {
        let Some(req) = pending.pop_front() else { return Some(chosen) };
        let name = req.dep.name.clone();
        if name == self.root {
            self.note(depth, format!("cyclic dependency: `{}` depends on `{name}`, the package being built", req.by));
            return None;
        }
        if let Some(c) = chosen.get(&name) {
            if accepts(&req.dep.spec, &c.cand) {
                return self.solve(pending, chosen, depth + 1);
            }
            let msg = format!(
                "conflicting requirements for `{name}`: v{} was selected because {}, but {} requires {}",
                c.cand.version,
                c.by,
                req.by,
                req.dep.spec.describe()
            );
            self.note(depth, msg);
            return None;
        }
        let cands = match self.provider.candidates(&req.dep) {
            Ok(c) => c,
            Err(e) => {
                self.fatal = Some(format!("{e} (required by {})", req.by));
                return None;
            }
        };
        let mut ok: Vec<&Candidate> = cands.iter().filter(|c| accepts(&req.dep.spec, c)).collect();
        if ok.is_empty() {
            let have: Vec<String> = cands.iter().map(|c| c.version.to_string()).collect();
            let avail = if have.is_empty() { "none".to_string() } else { have.join(", ") };
            self.note(depth, format!("no version of `{name}` satisfies {} (required by {}); available versions: {avail}", req.dep.spec.describe(), req.by));
            return None;
        }
        if let Some(pref) = self.prefs.get(&name) {
            if let Some(i) = ok.iter().position(|c| &c.version == pref) {
                let c = ok.remove(i);
                ok.insert(0, c);
            }
        }
        for c in ok {
            let by = format!("{} v{}", name, c.version);
            let mut p2 = pending.clone();
            for d in &c.deps {
                p2.push_back(Requirement { dep: d.clone(), by: by.clone() });
            }
            let mut ch2 = chosen.clone();
            ch2.insert(name.clone(), Chosen { cand: c.clone(), by: format!("{} requires {}", req.by, req.dep.spec.describe()) });
            if let Some(r) = self.solve(p2, ch2, depth + 1) {
                return Some(r);
            }
            if self.fatal.is_some() {
                return None;
            }
        }
        None
    }
}

pub struct Root<'a> {
    pub name: &'a str,
    pub version: &'a Version,
    pub deps: &'a [Dep],
}

/// Pick a release for every package the root needs. `prefs` are versions to try first (from a lock file).
pub fn resolve<P: Provider>(root: &Root, provider: &mut P, prefs: &HashMap<String, Version>) -> Result<BTreeMap<String, Candidate>, String> {
    let by = format!("{} v{}", root.name, root.version);
    // path and git requirements first: they pin a location, so a registry requirement can follow them
    let mut deps: Vec<&Dep> = root.deps.iter().collect();
    deps.sort_by_key(|d| matches!(d.spec, DepSpec::Registry(_)));
    let pending: VecDeque<Requirement> = deps.into_iter().map(|d| Requirement { dep: d.clone(), by: by.clone() }).collect();
    let mut solver = Solver { provider, prefs, root: root.name.to_string(), best: None, fatal: None };
    match solver.solve(pending, BTreeMap::new(), 0) {
        Some(chosen) => {
            let map: BTreeMap<String, Candidate> = chosen.into_iter().map(|(k, c)| (k, c.cand)).collect();
            if let Some(cycle) = find_cycle(root, &map) {
                return Err(format!("cyclic dependency: {}", cycle.join(" -> ")));
            }
            Ok(map)
        }
        None => Err(solver.fatal.or(solver.best.map(|(_, m)| m)).unwrap_or_else(|| "could not resolve the dependencies".to_string())),
    }
}

/// A dependency cycle through the resolved graph, if there is one.
pub fn find_cycle(root: &Root, map: &BTreeMap<String, Candidate>) -> Option<Vec<String>> {
    fn visit(name: &str, map: &BTreeMap<String, Candidate>, stack: &mut Vec<String>, done: &mut HashSet<String>) -> Option<Vec<String>> {
        if let Some(i) = stack.iter().position(|s| s == name) {
            let mut cyc = stack[i..].to_vec();
            cyc.push(name.to_string());
            return Some(cyc);
        }
        if done.contains(name) {
            return None;
        }
        stack.push(name.to_string());
        if let Some(c) = map.get(name) {
            for d in c.dep_names() {
                if let Some(cyc) = visit(&d, map, stack, done) {
                    return Some(cyc);
                }
            }
        }
        stack.pop();
        done.insert(name.to_string());
        None
    }
    let mut done = HashSet::new();
    for d in root.deps {
        if let Some(c) = visit(&d.name, map, &mut vec![root.name.to_string()], &mut done) {
            return Some(c);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semver::Req;

    type Release = (Version, Vec<(String, String)>);

    #[derive(Default)]
    struct Mock {
        pkgs: HashMap<String, Vec<Release>>,
        calls: usize,
    }

    impl Mock {
        fn add(&mut self, name: &str, ver: &str, deps: &[(&str, &str)]) {
            let e = self.pkgs.entry(name.to_string()).or_default();
            e.push((Version::parse(ver).unwrap(), deps.iter().map(|(n, r)| (n.to_string(), r.to_string())).collect()));
            e.sort_by(|a, b| b.0.cmp(&a.0));
        }
    }

    fn dep(name: &str, req: &str) -> Dep {
        Dep { name: name.to_string(), spec: DepSpec::Registry(Req::parse(req).unwrap()) }
    }

    impl Provider for Mock {
        fn candidates(&mut self, d: &Dep) -> Result<Vec<Candidate>, String> {
            self.calls += 1;
            let list = self.pkgs.get(&d.name).ok_or_else(|| format!("package `{}` not found in the registry", d.name))?;
            Ok(list
                .iter()
                .map(|(v, deps)| Candidate {
                    version: v.clone(),
                    source: SourceId::Registry("mock".to_string()),
                    checksum: None,
                    deps: deps.iter().map(|(n, r)| dep(n, r)).collect(),
                })
                .collect())
        }
    }

    fn run(m: &mut Mock, deps: &[(&str, &str)]) -> Result<BTreeMap<String, String>, String> {
        let v = Version::new(0, 1, 0);
        let ds: Vec<Dep> = deps.iter().map(|(n, r)| dep(n, r)).collect();
        let root = Root { name: "app", version: &v, deps: &ds };
        resolve(&root, m, &HashMap::new()).map(|r| r.into_iter().map(|(k, c)| (k, c.version.to_string())).collect())
    }

    #[test]
    fn picks_highest_matching() {
        let mut m = Mock::default();
        for v in ["1.0.0", "1.2.0", "1.9.0", "2.0.0"] {
            m.add("a", v, &[]);
        }
        let r = run(&mut m, &[("a", "^1.1")]).unwrap();
        assert_eq!(r["a"], "1.9.0");
    }

    #[test]
    fn transitive_and_shared() {
        let mut m = Mock::default();
        m.add("a", "1.0.0", &[("c", "^1")]);
        m.add("b", "1.0.0", &[("c", "^1.2")]);
        m.add("c", "1.1.0", &[]);
        m.add("c", "1.3.0", &[]);
        let r = run(&mut m, &[("a", "1"), ("b", "1")]).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r["c"], "1.3.0");
    }

    #[test]
    fn backtracks_to_an_older_release() {
        let mut m = Mock::default();
        // a 2.0 needs c ^2, a 1.0 needs c ^1; b needs c ^1, so a must fall back to 1.0
        m.add("a", "2.0.0", &[("c", "^2")]);
        m.add("a", "1.0.0", &[("c", "^1")]);
        m.add("b", "1.0.0", &[("c", "^1")]);
        m.add("c", "2.0.0", &[]);
        m.add("c", "1.4.0", &[]);
        let r = run(&mut m, &[("a", "*"), ("b", "*")]).unwrap();
        assert_eq!(r["a"], "1.0.0");
        assert_eq!(r["c"], "1.4.0");
    }

    #[test]
    fn backtracks_over_a_pinned_dependency_release() {
        let mut m = Mock::default();
        // the newest b needs c ^2 but a pinned c ^1 first
        m.add("a", "1.0.0", &[("c", "^1")]);
        m.add("b", "2.0.0", &[("c", "^2")]);
        m.add("b", "1.0.0", &[("c", "^1")]);
        m.add("c", "2.0.0", &[]);
        m.add("c", "1.0.0", &[]);
        let r = run(&mut m, &[("a", "*"), ("b", "*")]).unwrap();
        assert_eq!((r["b"].as_str(), r["c"].as_str()), ("1.0.0", "1.0.0"));
    }

    #[test]
    fn reports_conflicts() {
        let mut m = Mock::default();
        m.add("a", "1.0.0", &[("c", "^1")]);
        m.add("b", "1.0.0", &[("c", "^2")]);
        m.add("c", "1.0.0", &[]);
        m.add("c", "2.0.0", &[]);
        let e = run(&mut m, &[("a", "1"), ("b", "1")]).unwrap_err();
        assert!(e.contains("`c`"), "{e}");
        assert!(e.contains("a v1.0.0") && e.contains("b v1.0.0"), "{e}");
    }

    #[test]
    fn reports_missing_versions() {
        let mut m = Mock::default();
        m.add("a", "1.0.0", &[]);
        let e = run(&mut m, &[("a", "^3")]).unwrap_err();
        assert!(e.contains("no version of `a` satisfies `^3`") && e.contains("app v0.1.0") && e.contains("1.0.0"), "{e}");
        let e = run(&mut m, &[("zzz", "1")]).unwrap_err();
        assert!(e.contains("not found") && e.contains("app v0.1.0"), "{e}");
    }

    #[test]
    fn detects_cycles() {
        let mut m = Mock::default();
        m.add("a", "1.0.0", &[("b", "1")]);
        m.add("b", "1.0.0", &[("a", "1")]);
        let e = run(&mut m, &[("a", "1")]).unwrap_err();
        assert!(e.contains("cyclic") && e.contains("a -> b -> a"), "{e}");
        let mut m = Mock::default();
        m.add("a", "1.0.0", &[("app", "1")]);
        let e = run(&mut m, &[("a", "1")]).unwrap_err();
        assert!(e.contains("cyclic"), "{e}");
    }

    #[test]
    fn prefers_locked_versions() {
        let mut m = Mock::default();
        m.add("a", "1.0.0", &[]);
        m.add("a", "1.5.0", &[]);
        let v = Version::new(0, 1, 0);
        let ds = vec![dep("a", "1")];
        let root = Root { name: "app", version: &v, deps: &ds };
        let prefs: HashMap<String, Version> = [("a".to_string(), Version::new(1, 0, 0))].into();
        let r = resolve(&root, &mut m, &prefs).unwrap();
        assert_eq!(r["a"].version.to_string(), "1.0.0");
        // a preference that no longer fits is ignored
        let ds = vec![dep("a", "^1.2")];
        let root = Root { name: "app", version: &v, deps: &ds };
        assert_eq!(resolve(&root, &mut m, &prefs).unwrap()["a"].version.to_string(), "1.5.0");
    }

    #[test]
    fn path_requirements() {
        struct P;
        impl Provider for P {
            fn candidates(&mut self, d: &Dep) -> Result<Vec<Candidate>, String> {
                match &d.spec {
                    DepSpec::Path(p) => Ok(vec![Candidate { version: Version::new(0, 2, 0), source: SourceId::Path(p.clone()), checksum: None, deps: vec![] }]),
                    _ => Err("no registry".into()),
                }
            }
        }
        let v = Version::new(0, 1, 0);
        let ds = vec![Dep { name: "u".into(), spec: DepSpec::Path(PathBuf::from("/x/u")) }, dep("u", "^0.2")];
        let root = Root { name: "app", version: &v, deps: &ds };
        // a registry requirement that the path package satisfies is accepted
        let r = resolve(&root, &mut P, &HashMap::new()).unwrap();
        assert_eq!(r["u"].version.to_string(), "0.2.0");
        // two different locations for one name conflict
        let ds = vec![
            Dep { name: "u".into(), spec: DepSpec::Path(PathBuf::from("/x/u")) },
            Dep { name: "u".into(), spec: DepSpec::Path(PathBuf::from("/y/u")) },
        ];
        let root = Root { name: "app", version: &v, deps: &ds };
        assert!(resolve(&root, &mut P, &HashMap::new()).unwrap_err().contains("conflicting"));
    }
}
