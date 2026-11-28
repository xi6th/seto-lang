//! Text edits of `seto.toml` for `seto add` and `seto remove`, which keep comments and layout.

fn header_of(line: &str) -> Option<String> {
    let t = line.split('#').next().unwrap_or("").trim();
    (t.starts_with('[') && t.ends_with(']')).then(|| t.to_string())
}

fn key_of(line: &str) -> Option<String> {
    let t = line.trim();
    if t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    t.split_once('=').map(|(k, _)| k.trim().trim_matches('"').to_string())
}

/// Set `name = value` in `[section]`, replacing an existing entry or adding one at the end of the section.
pub fn set_dep(text: &str, section: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header = format!("[{section}]");
    let entry = format!("{name} = {value}");
    let start = lines.iter().position(|l| header_of(l).as_deref() == Some(header.as_str()));
    match start {
        Some(s) => {
            let end = lines[s + 1..].iter().position(|l| header_of(l).is_some()).map_or(lines.len(), |i| s + 1 + i);
            if let Some(i) = (s + 1..end).find(|&i| key_of(&lines[i]).as_deref() == Some(name)) {
                lines[i] = entry;
            } else {
                let last = (s + 1..end).rev().find(|&i| key_of(&lines[i]).is_some()).unwrap_or(s);
                lines.insert(last + 1, entry);
            }
        }
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(header);
            lines.push(entry);
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Remove a dependency from `[dependencies]` or `[dev-dependencies]` (either as a line or as its own table).
pub fn remove_dep(text: &str, name: &str) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    let mut section = String::new();
    let mut skipping = false;
    let mut found = false;
    for line in text.lines() {
        if let Some(h) = header_of(line) {
            skipping = h == format!("[dependencies.{name}]") || h == format!("[dev-dependencies.{name}]");
            section = h;
            if skipping {
                found = true;
                continue;
            }
        }
        if skipping {
            continue;
        }
        if (section == "[dependencies]" || section == "[dev-dependencies]") && key_of(line).as_deref() == Some(name) {
            found = true;
            continue;
        }
        out.push(line);
    }
    found.then(|| {
        let mut s = out.join("\n");
        s.push('\n');
        s
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n# libraries\n[dependencies]\nx = \"1\"\n# trailing comment\n\n[dev-dependencies]\n";

    #[test]
    fn adds_to_an_existing_section() {
        let t = set_dep(BASE, "dependencies", "y", "\"^2.0\"");
        assert_eq!(t, "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n# libraries\n[dependencies]\nx = \"1\"\ny = \"^2.0\"\n# trailing comment\n\n[dev-dependencies]\n");
    }

    #[test]
    fn adds_to_an_empty_section_and_creates_missing_ones() {
        let t = set_dep(BASE, "dev-dependencies", "t", "{ path = \"../t\" }");
        assert!(t.ends_with("[dev-dependencies]\nt = { path = \"../t\" }\n"));
        let t = set_dep("[package]\nname = \"a\"\nversion = \"0.1.0\"\n", "dependencies", "z", "\"1\"");
        assert_eq!(t, "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nz = \"1\"\n");
    }

    #[test]
    fn replaces_an_existing_entry() {
        let t = set_dep(BASE, "dependencies", "x", "\"3\"");
        assert!(t.contains("[dependencies]\nx = \"3\"\n# trailing"));
        assert_eq!(t.matches("x =").count(), 1);
    }

    #[test]
    fn removes_entries() {
        let t = remove_dep(BASE, "x").unwrap();
        assert!(!t.contains("x = ") && t.contains("# trailing comment"));
        assert!(remove_dep(BASE, "nope").is_none());
        let sub = "[package]\nname = \"a\"\nversion = \"0.1.0\"\n[dependencies.m]\nversion = \"1\"\n[dev-dependencies]\nq = \"1\"\n";
        let t = remove_dep(sub, "m").unwrap();
        assert!(!t.contains("version = \"1\"") && t.contains("q = "));
        // keys of other tables are untouched
        assert!(remove_dep("[package]\nname = \"x\"\nversion = \"0.1.0\"\n", "name").is_none());
    }
}
