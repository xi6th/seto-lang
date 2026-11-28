//! Semantic versions and version requirements.

use std::cmp::Ordering;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Version {
    pub fn new(major: u64, minor: u64, patch: u64) -> Version {
        Version { major, minor, patch, pre: None }
    }

    pub fn parse(s: &str) -> Result<Version, String> {
        let s = s.trim();
        let (core, pre) = split_pre(s)?;
        let parts: Vec<&str> = core.split('.').collect();
        if parts.len() != 3 {
            return Err(format!("`{s}` is not a version (expected MAJOR.MINOR.PATCH)"));
        }
        let num = |p: &str| -> Result<u64, String> {
            if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) || (p.len() > 1 && p.starts_with('0')) {
                Err(format!("`{s}` is not a version: bad number `{p}`"))
            } else {
                p.parse::<u64>().map_err(|_| format!("`{s}` is not a version: `{p}` is too large"))
            }
        };
        Ok(Version { major: num(parts[0])?, minor: num(parts[1])?, patch: num(parts[2])?, pre })
    }
}

fn split_pre(s: &str) -> Result<(&str, Option<String>), String> {
    match s.split_once('-') {
        Some((core, pre)) => {
            if pre.is_empty() || !pre.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
                return Err(format!("`{s}` has an invalid pre-release part"));
            }
            Ok((core, Some(pre.to_string())))
        }
        None => Ok((s, None)),
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(p) = &self.pre {
            write!(f, "-{p}")?;
        }
        Ok(())
    }
}

impl Ord for Version {
    fn cmp(&self, o: &Version) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(o.major, o.minor, o.patch)).then_with(|| match (&self.pre, &o.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => cmp_pre(a, b),
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, o: &Version) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

fn cmp_pre(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.split('.'), b.split('.'));
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Debug, Clone, PartialEq)]
struct Comp {
    op: Op,
    v: Version,
}

/// A version requirement such as `^1.2`, `~1.2.3`, `>=1.0, <2.0`, `1.*` or `*`.
#[derive(Debug, Clone, PartialEq)]
pub struct Req {
    text: String,
    comps: Vec<Comp>,
}

struct Partial {
    major: u64,
    minor: Option<u64>,
    patch: Option<u64>,
    pre: Option<String>,
}

fn parse_partial(s: &str, whole: &str) -> Result<Option<Partial>, String> {
    let bad = || format!("`{whole}` is not a valid version requirement");
    let (core, pre) = split_pre(s).map_err(|_| bad())?;
    let mut nums: Vec<Option<u64>> = Vec::new();
    let mut wild = false;
    for p in core.split('.') {
        if matches!(p, "*" | "x" | "X") {
            wild = true;
            nums.push(None);
        } else {
            if wild || p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
                return Err(bad());
            }
            nums.push(Some(p.parse::<u64>().map_err(|_| bad())?));
        }
    }
    if nums.is_empty() || nums.len() > 3 {
        return Err(bad());
    }
    match nums[0] {
        None => {
            if nums.len() > 1 || pre.is_some() {
                return Err(bad());
            }
            Ok(None)
        }
        Some(major) => {
            if pre.is_some() && nums.len() != 3 {
                return Err(bad());
            }
            Ok(Some(Partial { major, minor: nums.get(1).copied().flatten(), patch: nums.get(2).copied().flatten(), pre }))
        }
    }
}

fn v(major: u64, minor: u64, patch: u64) -> Version {
    Version::new(major, minor, patch)
}

impl Req {
    pub fn parse(s: &str) -> Result<Req, String> {
        let text = s.trim().to_string();
        if text.is_empty() {
            return Err("empty version requirement".to_string());
        }
        let mut comps = Vec::new();
        for piece in text.split(',') {
            let piece = piece.trim();
            let (op, rest) = ["^", "~", ">=", "<=", ">", "<", "="]
                .iter()
                .find_map(|p| piece.strip_prefix(p).map(|r| (*p, r.trim())))
                .unwrap_or(("", piece));
            let Some(p) = parse_partial(rest, &text)? else {
                if op.is_empty() || op == "=" || op == "^" || op == "~" || op == ">=" {
                    continue; // `*` matches everything
                }
                return Err(format!("`{text}` is not a valid version requirement"));
            };
            let full = |pre: &Option<String>| Version { major: p.major, minor: p.minor.unwrap_or(0), patch: p.patch.unwrap_or(0), pre: pre.clone() };
            let mut push = |op: Op, v: Version| comps.push(Comp { op, v });
            let wildcard = rest.contains(['*', 'x', 'X']);
            match op {
                "^" | "" if !wildcard => {
                    push(Op::Ge, full(&p.pre));
                    let hi = match (p.major, p.minor, p.patch) {
                        (m, _, _) if m > 0 => v(m + 1, 0, 0),
                        (0, None, _) => v(1, 0, 0),
                        (0, Some(mi), None) => v(0, mi + 1, 0),
                        (0, Some(mi), Some(_)) if mi > 0 => v(0, mi + 1, 0),
                        (0, Some(_), Some(pa)) => v(0, 0, pa + 1),
                        _ => unreachable!(),
                    };
                    push(Op::Lt, hi);
                }
                "~" => {
                    push(Op::Ge, full(&p.pre));
                    push(Op::Lt, match p.minor {
                        None => v(p.major + 1, 0, 0),
                        Some(mi) => v(p.major, mi + 1, 0),
                    });
                }
                "=" | "" | "^" => match (p.minor, p.patch) {
                    (Some(_), Some(_)) => push(Op::Eq, full(&p.pre)),
                    (Some(mi), None) => {
                        push(Op::Ge, v(p.major, mi, 0));
                        push(Op::Lt, v(p.major, mi + 1, 0));
                    }
                    _ => {
                        push(Op::Ge, v(p.major, 0, 0));
                        push(Op::Lt, v(p.major + 1, 0, 0));
                    }
                },
                ">=" => push(Op::Ge, full(&p.pre)),
                "<" => push(Op::Lt, full(&p.pre)),
                ">" => match (p.minor, p.patch) {
                    (Some(_), Some(_)) => push(Op::Gt, full(&p.pre)),
                    (Some(mi), None) => push(Op::Ge, v(p.major, mi + 1, 0)),
                    _ => push(Op::Ge, v(p.major + 1, 0, 0)),
                },
                "<=" => match (p.minor, p.patch) {
                    (Some(_), Some(_)) => push(Op::Le, full(&p.pre)),
                    (Some(mi), None) => push(Op::Lt, v(p.major, mi + 1, 0)),
                    _ => push(Op::Lt, v(p.major + 1, 0, 0)),
                },
                _ => unreachable!(),
            }
        }
        Ok(Req { text, comps })
    }

    pub fn matches(&self, ver: &Version) -> bool {
        if ver.pre.is_some() && !self.comps.iter().any(|c| c.v.pre.is_some() && (c.v.major, c.v.minor, c.v.patch) == (ver.major, ver.minor, ver.patch)) {
            return false;
        }
        self.comps.iter().all(|c| match c.op {
            Op::Eq => ver == &c.v,
            Op::Gt => ver > &c.v,
            Op::Ge => ver >= &c.v,
            Op::Lt => ver < &c.v,
            Op::Le => ver <= &c.v,
        })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// The caret requirement that allows a version and its compatible upgrades: `^1.2`, `^0.3`.
    pub fn caret_for(ver: &Version) -> String {
        format!("^{}.{}", ver.major, ver.minor)
    }
}

impl fmt::Display for Req {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ver(s: &str) -> Version {
        Version::parse(s).unwrap()
    }
    fn ok(req: &str, v: &str) -> bool {
        Req::parse(req).unwrap().matches(&ver(v))
    }

    #[test]
    fn parse_and_display() {
        assert_eq!(ver("1.2.3").to_string(), "1.2.3");
        assert_eq!(ver("1.2.3-beta.1").to_string(), "1.2.3-beta.1");
        assert!(Version::parse("1.2").is_err());
        assert!(Version::parse("01.2.3").is_err());
        assert!(Version::parse("a.b.c").is_err());
        assert!(Version::parse("1.2.3-").is_err());
    }

    #[test]
    fn ordering() {
        assert!(ver("1.2.3") < ver("1.10.0"));
        assert!(ver("1.0.0-alpha") < ver("1.0.0"));
        assert!(ver("1.0.0-alpha") < ver("1.0.0-alpha.1"));
        assert!(ver("1.0.0-alpha.2") < ver("1.0.0-alpha.10"));
        assert!(ver("1.0.0-1") < ver("1.0.0-alpha"));
        assert!(ver("1.0.0-alpha") < ver("1.0.0-beta"));
    }

    #[test]
    fn caret() {
        assert!(ok("1.2", "1.2.0") && ok("1.2", "1.9.9") && !ok("1.2", "2.0.0") && !ok("1.2", "1.1.9"));
        assert!(ok("^1.2.3", "1.2.3") && !ok("^1.2.3", "1.2.2"));
        assert!(ok("^0.3.1", "0.3.9") && !ok("^0.3.1", "0.4.0"));
        assert!(ok("^0.0.3", "0.0.3") && !ok("^0.0.3", "0.0.4"));
        assert!(ok("^0", "0.9.0") && !ok("^0", "1.0.0"));
        assert!(ok("^0.0", "0.0.5") && !ok("^0.0", "0.1.0"));
        assert!(ok("1", "1.99.0"));
    }

    #[test]
    fn tilde_exact_ranges_wildcards() {
        assert!(ok("~1.2.3", "1.2.9") && !ok("~1.2.3", "1.3.0") && !ok("~1.2.3", "1.2.2"));
        assert!(ok("~1", "1.9.0") && !ok("~1", "2.0.0"));
        assert!(ok("=1.2.3", "1.2.3") && !ok("=1.2.3", "1.2.4"));
        assert!(ok("=1.2", "1.2.7") && !ok("=1.2", "1.3.0"));
        assert!(ok(">=1.0, <2.0", "1.5.0") && !ok(">=1.0, <2.0", "2.0.0") && !ok(">=1.0, <2.0", "0.9.0"));
        assert!(ok(">1.2.3", "1.2.4") && !ok(">1.2.3", "1.2.3"));
        assert!(ok("<=1.2.3", "1.2.3") && !ok("<=1.2.3", "1.2.4"));
        assert!(ok("1.*", "1.7.0") && !ok("1.*", "2.0.0"));
        assert!(ok("1.2.*", "1.2.9") && !ok("1.2.*", "1.3.0"));
        assert!(ok("*", "0.0.1") && ok("*", "99.0.0"));
    }

    #[test]
    fn prereleases_need_an_explicit_request() {
        assert!(!ok("^1.0", "1.1.0-beta"));
        assert!(!ok("*", "1.0.0-beta"));
        assert!(ok("^1.1.0-alpha", "1.1.0-beta"));
        assert!(!ok("^1.1.0-alpha", "1.2.0-beta"));
        assert!(ok("=1.1.0-beta", "1.1.0-beta"));
    }

    #[test]
    fn bad_requirements() {
        for bad in ["", "abc", "1.2.3.4", "^", ">=", "1.*.3", ">*", "1.2-beta"] {
            assert!(Req::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn caret_text() {
        assert_eq!(Req::caret_for(&ver("1.4.2")), "^1.4");
    }
}
