//! A small TOML subset: tables, arrays of tables, strings, integers, booleans, arrays,
//! inline tables and comments. Enough for manifests, lock files and registry indexes.

use std::fmt::Write;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
    Bool(bool),
    Array(Vec<Value>),
    Table(Table),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    pub entries: Vec<(String, Value)>,
}

impl Table {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn set(&mut self, key: &str, value: Value) {
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = value,
            None => self.entries.push((key.to_string(), value)),
        }
    }
    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Value::Str(s)) => Some(s),
            _ => None,
        }
    }
    pub fn bool(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        }
    }
    pub fn table(&self, key: &str) -> Option<&Table> {
        match self.get(key) {
            Some(Value::Table(t)) => Some(t),
            _ => None,
        }
    }
    pub fn array(&self, key: &str) -> Option<&[Value]> {
        match self.get(key) {
            Some(Value::Array(a)) => Some(a),
            _ => None,
        }
    }
}

struct Parser {
    s: Vec<char>,
    i: usize,
}

pub fn parse(text: &str) -> Result<Table, String> {
    let mut p = Parser { s: text.chars().collect(), i: 0 };
    let mut root = Table::default();
    let mut cur: Vec<String> = Vec::new();
    loop {
        p.skip_all();
        if p.eof() {
            break;
        }
        if p.peek() == Some('[') {
            p.i += 1;
            let array = p.peek() == Some('[');
            if array {
                p.i += 1;
            }
            let path = p.header_path()?;
            p.expect(']')?;
            if array {
                p.expect(']')?;
            }
            p.end_of_line()?;
            if array {
                let (last, parent) = path.split_last().ok_or_else(|| p.err("empty table name"))?;
                let t = walk(&mut root, parent).map_err(|e| p.err(&e))?;
                match t.entries.iter().position(|(k, _)| k == last) {
                    None => t.entries.push((last.clone(), Value::Array(vec![Value::Table(Table::default())]))),
                    Some(idx) => match &mut t.entries[idx].1 {
                        Value::Array(a) => a.push(Value::Table(Table::default())),
                        _ => return Err(p.err(&format!("`{last}` is not an array of tables"))),
                    },
                }
            } else {
                walk(&mut root, &path).map_err(|e| p.err(&e))?;
            }
            cur = path;
        } else {
            let key = p.key()?;
            p.skip_spaces();
            p.expect('=')?;
            p.skip_spaces();
            let v = p.value()?;
            p.end_of_line()?;
            let t = walk(&mut root, &cur).map_err(|e| p.err(&e))?;
            if t.get(&key).is_some() {
                return Err(p.err(&format!("duplicate key `{key}`")));
            }
            t.entries.push((key, v));
        }
    }
    Ok(root)
}

fn walk<'t>(mut t: &'t mut Table, path: &[String]) -> Result<&'t mut Table, String> {
    for seg in path {
        let idx = match t.entries.iter().position(|(k, _)| k == seg) {
            Some(i) => i,
            None => {
                t.entries.push((seg.clone(), Value::Table(Table::default())));
                t.entries.len() - 1
            }
        };
        t = match &mut t.entries[idx].1 {
            Value::Table(x) => x,
            Value::Array(a) => match a.last_mut() {
                Some(Value::Table(x)) => x,
                _ => return Err(format!("`{seg}` is not a table")),
            },
            _ => return Err(format!("`{seg}` is not a table")),
        };
    }
    Ok(t)
}

impl Parser {
    fn eof(&self) -> bool {
        self.i >= self.s.len()
    }
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn line(&self) -> usize {
        self.s[..self.i.min(self.s.len())].iter().filter(|&&c| c == '\n').count() + 1
    }
    fn err(&self, msg: &str) -> String {
        format!("line {}: {msg}", self.line())
    }
    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(self.err(&format!("expected `{c}`")))
        }
    }
    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(' ') | Some('\t')) {
            self.i += 1;
        }
    }
    fn skip_comment(&mut self) {
        if self.peek() == Some('#') {
            while !matches!(self.peek(), None | Some('\n')) {
                self.i += 1;
            }
        }
    }
    /// Whitespace, newlines and comments.
    fn skip_all(&mut self) {
        loop {
            self.skip_spaces();
            self.skip_comment();
            match self.peek() {
                Some('\n') | Some('\r') => self.i += 1,
                _ => break,
            }
        }
    }
    fn end_of_line(&mut self) -> Result<(), String> {
        self.skip_spaces();
        self.skip_comment();
        match self.peek() {
            None | Some('\n') | Some('\r') => Ok(()),
            Some(c) => Err(self.err(&format!("unexpected `{c}`"))),
        }
    }
    fn header_path(&mut self) -> Result<Vec<String>, String> {
        let mut path = Vec::new();
        loop {
            self.skip_spaces();
            path.push(self.key()?);
            self.skip_spaces();
            if self.peek() == Some('.') {
                self.i += 1;
            } else {
                return Ok(path);
            }
        }
    }
    fn key(&mut self) -> Result<String, String> {
        match self.peek() {
            Some('"') => self.string(),
            Some('\'') => self.literal(),
            _ => {
                let start = self.i;
                while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                    self.i += 1;
                }
                if start == self.i {
                    return Err(self.err("expected a key"));
                }
                Ok(self.s[start..self.i].iter().collect())
            }
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.peek() {
                None | Some('\n') => return Err(self.err("unterminated string")),
                Some('"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some('\\') => {
                    self.i += 1;
                    let c = self.peek().ok_or_else(|| self.err("unterminated string"))?;
                    out.push(match c {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        '\\' => '\\',
                        '"' => '"',
                        _ => return Err(self.err(&format!("unknown escape `\\{c}`"))),
                    });
                    self.i += 1;
                }
                Some(c) => {
                    out.push(c);
                    self.i += 1;
                }
            }
        }
    }
    fn literal(&mut self) -> Result<String, String> {
        self.expect('\'')?;
        let start = self.i;
        while !matches!(self.peek(), None | Some('\n') | Some('\'')) {
            self.i += 1;
        }
        if self.peek() != Some('\'') {
            return Err(self.err("unterminated string"));
        }
        let s = self.s[start..self.i].iter().collect();
        self.i += 1;
        Ok(s)
    }
    fn value(&mut self) -> Result<Value, String> {
        match self.peek() {
            Some('"') => Ok(Value::Str(self.string()?)),
            Some('\'') => Ok(Value::Str(self.literal()?)),
            Some('[') => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_all();
                    if self.peek() == Some(']') {
                        self.i += 1;
                        return Ok(Value::Array(items));
                    }
                    items.push(self.value()?);
                    self.skip_all();
                    match self.peek() {
                        Some(',') => self.i += 1,
                        Some(']') => {}
                        _ => return Err(self.err("expected `,` or `]` in array")),
                    }
                }
            }
            Some('{') => {
                self.i += 1;
                let mut t = Table::default();
                loop {
                    self.skip_spaces();
                    if self.peek() == Some('}') {
                        self.i += 1;
                        return Ok(Value::Table(t));
                    }
                    let k = self.key()?;
                    self.skip_spaces();
                    self.expect('=')?;
                    self.skip_spaces();
                    let v = self.value()?;
                    if t.get(&k).is_some() {
                        return Err(self.err(&format!("duplicate key `{k}`")));
                    }
                    t.entries.push((k, v));
                    self.skip_spaces();
                    match self.peek() {
                        Some(',') => self.i += 1,
                        Some('}') => {}
                        _ => return Err(self.err("expected `,` or `}` in inline table")),
                    }
                }
            }
            Some(_) => {
                let start = self.i;
                while matches!(self.peek(), Some(c) if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '+' || c == '.') {
                    self.i += 1;
                }
                let word: String = self.s[start..self.i].iter().collect();
                match word.as_str() {
                    "true" => Ok(Value::Bool(true)),
                    "false" => Ok(Value::Bool(false)),
                    "" => Err(self.err("expected a value")),
                    _ => word
                        .replace('_', "")
                        .parse::<i64>()
                        .map(Value::Int)
                        .map_err(|_| self.err(&format!("unsupported value `{word}`"))),
                }
            }
            None => Err(self.err("expected a value")),
        }
    }
}

fn bare(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn key_text(key: &str) -> String {
    if bare(key) {
        key.to_string()
    } else {
        quote(key)
    }
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn inline(v: &Value) -> String {
    match v {
        Value::Str(s) => quote(s),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Array(a) => format!("[{}]", a.iter().map(inline).collect::<Vec<_>>().join(", ")),
        Value::Table(t) => {
            if t.entries.is_empty() {
                "{}".to_string()
            } else {
                let parts: Vec<String> = t.entries.iter().map(|(k, v)| format!("{} = {}", key_text(k), inline(v))).collect();
                format!("{{ {} }}", parts.join(", "))
            }
        }
    }
}

fn is_table_array(v: &Value) -> bool {
    matches!(v, Value::Array(a) if !a.is_empty() && a.iter().all(|x| matches!(x, Value::Table(_))))
}

pub fn to_string(t: &Table) -> String {
    let mut out = String::new();
    write_table(&mut out, t, &[]);
    out
}

fn write_table(out: &mut String, t: &Table, path: &[String]) {
    for (k, v) in &t.entries {
        if !matches!(v, Value::Table(_)) && !is_table_array(v) {
            let _ = writeln!(out, "{} = {}", key_text(k), inline(v));
        }
    }
    for (k, v) in &t.entries {
        let mut p = path.to_vec();
        p.push(key_text(k));
        match v {
            Value::Table(sub) => {
                if !out.is_empty() {
                    out.push('\n');
                }
                let _ = writeln!(out, "[{}]", p.join("."));
                write_table(out, sub, &p);
            }
            Value::Array(items) if is_table_array(v) => {
                for item in items {
                    if let Value::Table(sub) = item {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        let _ = writeln!(out, "[[{}]]", p.join("."));
                        write_table(out, sub, &p);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest() {
        let t = parse(
            "# top\n[package]\nname = \"geo\" # trailing\nversion = '0.1.0'\n\n[dependencies]\nmathx = \"1.2\"\nutils = { path = \"../utils\" }\nfmt = { git = \"u\", tag = \"v1\" }\n",
        )
        .unwrap();
        assert_eq!(t.table("package").unwrap().str("name"), Some("geo"));
        assert_eq!(t.table("package").unwrap().str("version"), Some("0.1.0"));
        let d = t.table("dependencies").unwrap();
        assert_eq!(d.str("mathx"), Some("1.2"));
        assert_eq!(d.table("utils").unwrap().str("path"), Some("../utils"));
        assert_eq!(d.table("fmt").unwrap().str("tag"), Some("v1"));
    }

    #[test]
    fn parses_arrays_and_tables_of_tables() {
        let t = parse(
            "[[version]]\nvers = \"1.0.0\"\nyanked = false\ndeps = [\n  { name = \"a\", req = \"^1\" },\n  { name = \"b\", req = \"*\" },\n]\n[[version]]\nvers = \"1.1.0\"\nn = -5\n[[version.deps]]\nname = \"c\"\n",
        )
        .unwrap();
        let v = t.array("version").unwrap();
        assert_eq!(v.len(), 2);
        let Value::Table(first) = &v[0] else { panic!() };
        assert_eq!(first.bool("yanked"), Some(false));
        assert_eq!(first.array("deps").unwrap().len(), 2);
        let Value::Table(second) = &v[1] else { panic!() };
        assert_eq!(second.get("n"), Some(&Value::Int(-5)));
        assert_eq!(second.array("deps").unwrap().len(), 1);
    }

    #[test]
    fn string_escapes() {
        let t = parse("a = \"x\\n\\\"y\\\\\"\n").unwrap();
        assert_eq!(t.str("a"), Some("x\n\"y\\"));
    }

    #[test]
    fn errors_have_lines() {
        assert!(parse("a = \n").unwrap_err().contains("line 1"));
        assert!(parse("a = 1\na = 2\n").unwrap_err().contains("duplicate"));
        assert!(parse("[a\n").is_err());
        assert!(parse("a = 1.5\n").is_err());
        assert!(parse("a = \"x\n").is_err());
    }

    #[test]
    fn round_trip() {
        let src = "version = 1\n\n[[package]]\nname = \"a\"\ndependencies = [\"b\", \"c\"]\n\n[[package]]\nname = \"b\"\nok = true\n\n[meta]\nx = \"q\\\"r\"\n";
        let t = parse(src).unwrap();
        let text = to_string(&t);
        assert_eq!(parse(&text).unwrap(), t);
        assert_eq!(text, src);
    }
}
