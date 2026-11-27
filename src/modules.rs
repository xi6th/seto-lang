//! Modules: `import m`, `import m as a`, `from m import x, y as z`.
//!
//! Imports are resolved before code generation by merging every module into one program:
//! * Modules are found next to the importing file (`m.seto`), then in the directories of `SETO_PATH`.
//!   Each module is loaded once; a cycle is an error.
//! * Every top-level name of a module other than the entry file is renamed `m__name`, and every
//!   reference to it (in that module, or through `m.name` / `from m import name` elsewhere) is
//!   rewritten. Names starting with `_` are private to their module.
//! * A module's top-level statements run once, in import order, before the importer's own.
//!   Its variables are its own (a top-level variable is a global of the merged program, renamed).
//! * `if __name__ == "__main__":` runs its body only in the entry file.
//!
//! Source positions: line numbers are offset by `FILE_STRIDE * file id` inside the AST, so every
//! later error message can be traced back to the file it came from (see `locate`).

use crate::lexer::{self, Tok, Token};
use crate::parser::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Each file's line numbers are shifted by this times its id (entry = 0, prelude = 1).
/// Generic names that may be applied to types in expressions (`Channel[i64](4)`, `__from_word[T](w)`).
/// Some are compiler intrinsics the prelude uses without declaring them.
pub const KNOWN_GENERICS: &[&str] = &["Option", "Result", "Channel", "Mutex", "__from_word", "__is_heap"];

pub const FILE_STRIDE: usize = 1_000_000;

pub struct SourceFile {
    pub path: String,
    pub text: String,
}

/// A compile error plus the files it may refer to (index = file id).
pub struct Fail {
    pub msg: String,
    pub files: Vec<SourceFile>,
}

pub struct Loaded {
    pub program: Program,
    pub files: Vec<SourceFile>,
}

/// `line 5` -> `line 2000005` for every occurrence (used for errors that lack an offset).
fn offset_lines(msg: &str, id: usize) -> String {
    let mut out = String::new();
    let mut rest = msg;
    while let Some(i) = rest.find("line ") {
        out.push_str(&rest[..i + 5]);
        rest = &rest[i + 5..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<usize>() {
            out.push_str(&(n + id * FILE_STRIDE).to_string());
            rest = &rest[digits.len()..];
        }
    }
    out.push_str(rest);
    out
}

/// Shorten compiler-made names (`utils__Point` -> `Point`) for messages and printing.
pub fn display_name(s: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        if !run.starts_with('_') {
            if let Some(i) = run.rfind("__") {
                if i + 2 < run.len() {
                    *run = run[i + 2..].to_string();
                }
            }
        }
        out.push_str(run);
        run.clear();
    };
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// Turn the first `line N` of an error into (file id, local line), for the report header.
pub fn locate(msg: &str) -> Option<(usize, usize)> {
    let i = msg.find("line ")?;
    let digits: String = msg[i + 5..].chars().take_while(|c| c.is_ascii_digit()).collect();
    let n: usize = digits.parse().ok()?;
    Some((n / FILE_STRIDE, n % FILE_STRIDE))
}

/// Replace every `line N` in a message by the local line number.
pub fn strip_offsets(msg: &str) -> String {
    let mut out = String::new();
    let mut rest = msg;
    while let Some(i) = rest.find("line ") {
        out.push_str(&rest[..i + 5]);
        rest = &rest[i + 5..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<usize>() {
            out.push_str(&(n % FILE_STRIDE).to_string());
            rest = &rest[digits.len()..];
        }
    }
    out.push_str(rest);
    out
}

struct Module {
    name: String,
    path: PathBuf,
    tokens: Vec<Token>,
    /// (module name, line with offset, id of the module it names)
    deps: Vec<(String, usize, usize)>,
    program: Option<Program>,
}

/// The module names imported by a token stream (statement-start `import` / `from ... import`).
fn scan_imports(toks: &[Token]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        let at_start = i == 0 || matches!(toks[i - 1].tok, Tok::Newline | Tok::Indent | Tok::Dedent);
        if at_start {
            if let Tok::Ident(kw) = &toks[i].tok {
                let line = toks[i].line;
                if kw == "import" {
                    let mut j = i + 1;
                    while let Some(Tok::Ident(m)) = toks.get(j).map(|t| &t.tok) {
                        out.push((m.clone(), line));
                        j += 1;
                        if matches!(toks.get(j).map(|t| &t.tok), Some(Tok::As)) {
                            j += 2;
                        }
                        if matches!(toks.get(j).map(|t| &t.tok), Some(Tok::Comma)) {
                            j += 1;
                        } else {
                            break;
                        }
                    }
                } else if kw == "from" {
                    if let (Some(Tok::Ident(m)), Some(Tok::Ident(imp))) =
                        (toks.get(i + 1).map(|t| &t.tok), toks.get(i + 2).map(|t| &t.tok))
                    {
                        if imp == "import" {
                            out.push((m.clone(), line));
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

fn search_dirs(importer: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![importer.parent().map(|p| p.to_path_buf()).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| PathBuf::from("."))];
    if let Ok(v) = std::env::var("SETO_PATH") {
        dirs.extend(std::env::split_paths(&v));
    }
    dirs
}

/// Load the entry file and everything it imports, and merge them into one program.
pub fn load(entry: &Path, entry_src: String, prelude: &str, prelude_name: &str) -> Result<Loaded, Fail> {
    let mut files = vec![
        SourceFile { path: entry.display().to_string(), text: entry_src.clone() },
        SourceFile { path: prelude_name.to_string(), text: prelude.to_string() },
    ];
    let mut modules: Vec<Module> = Vec::new();
    let mut by_path: HashMap<PathBuf, usize> = HashMap::new();
    let mut by_name: HashMap<String, usize> = HashMap::new();

    // Entry file: module 0 of the table, file id 0.
    let toks = lexer::lex(&entry_src).map_err(|e| Fail { msg: offset_lines(&e, 0), files: clone_files(&files) })?;
    let canon = entry.canonicalize().unwrap_or_else(|_| entry.to_path_buf());
    by_path.insert(canon, 0);
    let entry_name = entry.file_stem().and_then(|s| s.to_str()).unwrap_or("main").to_string();
    modules.push(Module { name: entry_name.clone(), path: entry.to_path_buf(), tokens: toks, deps: Vec::new(), program: None });
    by_name.insert(entry_name, 0);

    // Discover imports breadth first. File ids: 0 entry, 1 prelude, then modules in discovery order.
    let mut next = 0;
    while next < modules.len() {
        let importer = modules[next].path.clone();
        let imports = scan_imports(&modules[next].tokens);
        let mut deps = Vec::new();
        for (name, line) in imports {
            let dirs = search_dirs(&importer);
            let found = dirs.iter().map(|d| d.join(format!("{name}.seto"))).find(|p| p.is_file());
            let Some(path) = found else {
                let looked: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
                return Err(Fail {
                    msg: format!("line {line}: cannot find the module '{name}' (looked for {name}.seto in: {})", looked.join(", ")),
                    files: clone_files(&files),
                });
            };
            let canon = path.canonicalize().unwrap_or_else(|_| path.clone());
            let id = match by_path.get(&canon) {
                Some(&id) => id,
                None => {
                    if by_name.contains_key(&name) {
                        return Err(Fail {
                            msg: format!("line {line}: two different files are both called the module '{name}'"),
                            files: clone_files(&files),
                        });
                    }
                    let text = std::fs::read_to_string(&path).map_err(|e| Fail {
                        msg: format!("line {line}: cannot read {}: {e}", path.display()),
                        files: clone_files(&files),
                    })?;
                    let id = modules.len() + 1; // file id: +1 skips the prelude's id
                    files.push(SourceFile { path: path.display().to_string(), text: text.clone() });
                    let mut toks = lexer::lex(&text).map_err(|e| Fail { msg: offset_lines(&e, id), files: clone_files(&files) })?;
                    for t in toks.iter_mut() {
                        t.line += id * FILE_STRIDE;
                    }
                    by_path.insert(canon, modules.len());
                    by_name.insert(name.clone(), modules.len());
                    modules.push(Module { name: name.clone(), path, tokens: toks, deps: Vec::new(), program: None });
                    modules.len() - 1
                }
            };
            deps.push((name, line, id));
        }
        modules[next].deps = deps;
        next += 1;
    }
    // Generic names from every file, so `Box[i64](...)` is a type application in all of them.
    let mut known: Vec<String> = KNOWN_GENERICS.iter().map(|s| s.to_string()).collect();
    for m in &modules {
        for w in m.tokens.windows(3) {
            if let (Tok::Class | Tok::Def, Tok::Ident(n), Tok::LBracket) = (&w[0].tok, &w[1].tok, &w[2].tok) {
                known.push(n.clone());
            }
        }
    }
    let known_refs: Vec<&str> = known.iter().map(|s| s.as_str()).collect();
    for m in modules.iter_mut() {
        let toks = std::mem::take(&mut m.tokens);
        let prog = Parser::new(toks, &known_refs).program().map_err(|e| Fail { msg: e, files: clone_files(&files) })?;
        m.program = Some(prog);
    }

    // Import order (dependencies first) and cycle detection.
    let mut order: Vec<usize> = Vec::new();
    let mut state: Vec<u8> = vec![0; modules.len()]; // 0 new, 1 on the stack, 2 done
    let mut stack: Vec<usize> = Vec::new();
    fn visit(i: usize, modules: &[Module], state: &mut Vec<u8>, stack: &mut Vec<usize>, order: &mut Vec<usize>) -> Result<(), String> {
        state[i] = 1;
        stack.push(i);
        for (_, line, d) in &modules[i].deps {
            let d = *d;
            if state[d] == 1 {
                let start = stack.iter().position(|&x| x == d).unwrap();
                let mut names: Vec<String> = stack[start..].iter().map(|&x| modules[x].name.clone()).collect();
                names.push(modules[d].name.clone());
                return Err(format!("line {line}: import cycle: {}", names.join(" -> ")));
            }
            if state[d] == 0 {
                visit(d, modules, state, stack, order)?;
            }
        }
        stack.pop();
        state[i] = 2;
        order.push(i);
        Ok(())
    }
    visit(0, &modules, &mut state, &mut stack, &mut order).map_err(|msg| Fail { msg, files: clone_files(&files) })?;

    // Rename and merge.
    let infos: Vec<ModInfo> = modules.iter().map(ModInfo::of).collect();
    let mut merged = Program { imports: Vec::new(), types: Vec::new(), funcs: Vec::new(), main: Vec::new() };
    for &i in &order {
        let is_entry = i == 0;
        let mut prog = modules[i].program.take().unwrap();
        prog.main = guard_main(std::mem::take(&mut prog.main), is_entry);
        if let Err(msg) = rewrite_module(i, &mut prog, &modules, &infos, is_entry) {
            return Err(Fail { msg, files: clone_files(&files) });
        }
        merged.types.extend(prog.types);
        merged.funcs.extend(prog.funcs);
        merged.main.extend(prog.main);
    }
    Ok(Loaded { program: merged, files })
}

fn clone_files(f: &[SourceFile]) -> Vec<SourceFile> {
    f.iter().map(|x| SourceFile { path: x.path.clone(), text: x.text.clone() }).collect()
}

/// The names a module defines at its top level.
struct ModInfo {
    name: String,
    prefix: String,
    exports: HashSet<String>,
}

impl ModInfo {
    fn of(m: &Module) -> ModInfo {
        let p = m.program.as_ref().unwrap();
        let mut exports: HashSet<String> = HashSet::new();
        for t in &p.types {
            exports.insert(t.name.clone());
        }
        for f in &p.funcs {
            if !f.name.contains('.') {
                exports.insert(f.name.clone());
            }
        }
        for s in &p.main {
            match s {
                Stmt::Assign(n, _, _) | Stmt::AnnAssign(n, _, _, _) => {
                    exports.insert(n.clone());
                }
                _ => {}
            }
        }
        ModInfo { name: m.name.clone(), prefix: format!("{}__", m.name), exports }
    }
}

/// `if __name__ == "__main__":` runs in the entry file only; its body replaces the `if`.
fn guard_main(stmts: Vec<Stmt>, is_entry: bool) -> Vec<Stmt> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::If(Expr::Bin(Op::Eq, l, r, _), then, els, _)
                if matches!(&*l, Expr::Var(n, _) if n == "__name__") && matches!(&*r, Expr::Str(s) if s == "__main__") =>
            {
                out.extend(if is_entry { then } else { els });
            }
            other => out.push(other),
        }
    }
    out
}

/// Rename a module's own top-level names, resolve its imports, and rewrite every reference.
fn rewrite_module(idx: usize, prog: &mut Program, modules: &[Module], infos: &[ModInfo], is_entry: bool) -> Result<(), String> {
    let me = &infos[idx];
    let mut ren: HashMap<String, String> = HashMap::new();
    if !is_entry {
        for n in &me.exports {
            ren.insert(n.clone(), format!("{}{n}", me.prefix));
        }
    }
    // The module's own top-level names, for clash detection.
    let own: HashSet<String> = me.exports.clone();
    let mut bound: HashMap<String, usize> = HashMap::new(); // import binding -> line
    let mut aliases: HashMap<String, usize> = HashMap::new();
    for imp in &prog.imports {
        let Some((_, _, target)) = modules[idx].deps.iter().find(|d| d.0 == imp.module && d.1 == imp.line) else {
            continue;
        };
        let t = &infos[module_index(modules, *target)];
        let clash = |name: &str, bound: &HashMap<String, usize>| -> Option<String> {
            if own.contains(name) {
                return Some(format!("line {}: '{name}' is imported here but also defined in this file", imp.line));
            }
            if bound.contains_key(name) {
                return Some(format!("line {}: the name '{name}' is already imported", imp.line));
            }
            None
        };
        if imp.is_from {
            for (n, a) in &imp.names {
                if n.starts_with('_') {
                    return Err(format!("line {}: '{n}' is private to the module '{}'", imp.line, t.name));
                }
                if !t.exports.contains(n) {
                    return Err(format!("line {}: the module '{}' has no name '{n}'", imp.line, t.name));
                }
                let local = a.clone().unwrap_or_else(|| n.clone());
                if let Some(e) = clash(&local, &bound) {
                    return Err(e);
                }
                bound.insert(local.clone(), imp.line);
                ren.insert(local, format!("{}{n}", t.prefix));
            }
        } else {
            let local = imp.alias.clone().unwrap_or_else(|| imp.module.clone());
            if let Some(e) = clash(&local, &bound) {
                return Err(e);
            }
            bound.insert(local.clone(), imp.line);
            aliases.insert(local, module_index(modules, *target));
        }
    }

    let mut rn = Rn { ren: &ren, aliases: &aliases, infos, locals: HashSet::new(), err: None };
    for t in prog.types.iter_mut() {
        rn.typedef(t);
    }
    for f in prog.funcs.iter_mut() {
        rn.func(f);
    }
    rn.locals.clear();
    rn.block(&mut prog.main);
    match rn.err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// `deps` store table indices already; this keeps the intent explicit.
fn module_index(_modules: &[Module], i: usize) -> usize {
    i
}

struct Rn<'a> {
    ren: &'a HashMap<String, String>,
    aliases: &'a HashMap<String, usize>,
    infos: &'a [ModInfo],
    locals: HashSet<String>,
    err: Option<String>,
}

impl Rn<'_> {
    fn fail(&mut self, line: usize, msg: String) {
        if self.err.is_none() {
            self.err = Some(format!("line {line}: {msg}"));
        }
    }

    /// A value name: a local keeps its name; a module-level or imported name is renamed.
    fn name(&self, n: &str) -> String {
        if self.locals.contains(n) {
            return n.to_string();
        }
        self.ren.get(n).cloned().unwrap_or_else(|| n.to_string())
    }

    fn alias_of(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Var(a, _) if !self.locals.contains(a) && self.aliases.contains_key(a) => Some(a.clone()),
            _ => None,
        }
    }

    /// `alias.member` -> the member's merged name, checking it exists and is public.
    fn qualified(&mut self, alias: &str, member: &str, line: usize) -> Option<String> {
        let m = &self.infos[self.aliases[alias]];
        if member.starts_with('_') {
            let msg = format!("'{member}' is private to the module '{}'", m.name);
            self.fail(line, msg);
            return None;
        }
        if !m.exports.contains(member) {
            let msg = format!("the module '{}' has no name '{member}'", m.name);
            self.fail(line, msg);
            return None;
        }
        Some(format!("{}{member}", m.prefix))
    }

    /// A type or head name, possibly qualified (`alias.Point`).
    fn type_name(&mut self, n: &str, line: usize) -> String {
        if let Some((a, m)) = n.split_once('.') {
            if self.aliases.contains_key(a) {
                return self.qualified(a, m, line).unwrap_or_else(|| n.to_string());
            }
            return n.to_string();
        }
        self.ren.get(n).cloned().unwrap_or_else(|| n.to_string())
    }

    /// Rename every identifier in text such as `Box[Item]` or `u.Box[i64]`.
    fn text(&mut self, s: &str, line: usize) -> String {
        let mut out = String::new();
        let mut run = String::new();
        for c in s.chars().chain(std::iter::once('\0')) {
            if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
                run.push(c);
            } else {
                if !run.is_empty() {
                    let r = self.type_name(&run, line);
                    out.push_str(&r);
                    run.clear();
                }
                if c != '\0' {
                    out.push(c);
                }
            }
        }
        out
    }

    fn ty(&mut self, t: &Ty, line: usize) -> Ty {
        match t {
            Ty::Named(n) => Ty::Named(self.type_name(n, line)),
            Ty::App(b, args) => {
                let b = self.type_name(b, line);
                Ty::App(b, args.iter().map(|a| self.ty(a, line)).collect())
            }
            Ty::List(e) => Ty::List(Box::new(self.ty(e, line))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.ty(t, line)).collect()),
            Ty::Ref(e) => Ty::Ref(Box::new(self.ty(e, line))),
            Ty::MutRef(e) => Ty::MutRef(Box::new(self.ty(e, line))),
            other => other.clone(),
        }
    }

    fn typedef(&mut self, t: &mut TypeDef) {
        let line = t.line;
        t.name = self.type_name(&t.name, line);
        t.bases = t.bases.clone().iter().map(|b| self.type_name(b, line)).collect();
        for (_, traits) in t.bounds.iter_mut() {
            for tr in traits.iter_mut() {
                *tr = self.type_name(tr, line);
            }
        }
        match &mut t.kind {
            TypeKind::Struct(fields) => {
                for f in fields.iter_mut() {
                    f.1 = self.ty(&f.1.clone(), line);
                }
            }
            TypeKind::Enum(vs) => {
                for v in vs.iter_mut() {
                    v.1 = v.1.clone().iter().map(|x| self.ty(x, line)).collect();
                }
            }
            TypeKind::Protocol(_) => {}
        }
        for d in t.defaults.iter_mut().flatten() {
            self.expr(d);
        }
    }

    fn func(&mut self, f: &mut Func) {
        let line = f.line;
        f.name = match f.name.split_once('.') {
            Some((o, m)) => format!("{}.{m}", self.type_name(o, line)),
            None => self.type_name(&f.name, line),
        };
        for p in f.params.iter_mut() {
            p.1 = self.ty(&p.1.clone(), line);
        }
        f.ret = f.ret.clone().map(|r| self.ty(&r, line));
        for (_, traits) in f.bounds.iter_mut() {
            for tr in traits.iter_mut() {
                *tr = self.type_name(tr, line);
            }
        }
        // Locals: parameters and everything assigned in the body, except `global` names.
        let mut locals: HashSet<String> = f.params.iter().map(|p| p.0.clone()).collect();
        let mut globals: HashSet<String> = HashSet::new();
        assigned(&f.body, &mut locals, &mut globals);
        for g in &globals {
            locals.remove(g);
        }
        self.locals = locals;
        for d in f.defaults.iter_mut().flatten() {
            let saved = std::mem::take(&mut self.locals);
            self.expr(d);
            self.locals = saved;
        }
        self.block(&mut f.body);
        self.locals.clear();
    }

    fn block(&mut self, b: &mut [Stmt]) {
        for s in b.iter_mut() {
            self.stmt(s);
        }
    }

    fn target(&self, n: &mut String) {
        if !self.locals.contains(n.as_str()) {
            if let Some(r) = self.ren.get(n.as_str()) {
                *n = r.clone();
            }
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Assign(n, e, _) => {
                self.target(n);
                self.expr(e);
            }
            Stmt::AnnAssign(n, t, e, line) => {
                self.target(n);
                *t = self.ty(&t.clone(), *line);
                self.expr(e);
            }
            Stmt::FieldInit(_, t, e, line) => {
                *t = self.ty(&t.clone(), *line);
                self.expr(e);
            }
            Stmt::Expr(e) => self.expr(e),
            Stmt::Unpack(names, e, _, _) => {
                self.expr(e);
                for n in names.iter_mut() {
                    self.target(n);
                }
            }
            Stmt::Return(e, _) => {
                if let Some(e) = e {
                    self.expr(e);
                }
            }
            Stmt::If(c, a, b, _) => {
                self.expr(c);
                self.block(a);
                self.block(b);
            }
            Stmt::While(c, b, _) => {
                self.expr(c);
                self.block(b);
            }
            Stmt::ForRange(v, a, b, _, body, _) => {
                self.target(v);
                self.expr(a);
                self.expr(b);
                self.block(body);
            }
            Stmt::ForIn(v, e, body, _) => {
                self.target(v);
                self.expr(e);
                self.block(body);
            }
            Stmt::With(e, name, body, _) => {
                self.expr(e);
                if let Some(n) = name {
                    self.target(n);
                }
                self.block(body);
            }
            Stmt::IndexAssign(a, b, c, _) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            Stmt::FieldAssign(obj, name, v, line) => {
                if let Some(a) = self.alias_of(obj) {
                    let m = self.infos[self.aliases[&a]].name.clone();
                    self.fail(*line, format!("cannot assign to the module attribute '{a}.{name}' ({m} owns it)"));
                    return;
                }
                self.expr(obj);
                self.expr(v);
            }
            Stmt::Global(names, _) => {
                for n in names.iter_mut() {
                    if let Some(r) = self.ren.get(n.as_str()) {
                        *n = r.clone();
                    }
                }
            }
            Stmt::Match(e, arms, _) => {
                self.expr(e);
                for a in arms.iter_mut() {
                    let mut caps = HashSet::new();
                    captures(&a.pat, &mut caps);
                    let saved = self.locals.clone();
                    self.locals.extend(caps);
                    self.pattern(&mut a.pat, a.line);
                    if let Some(g) = &mut a.guard {
                        self.expr(g);
                    }
                    self.block(&mut a.body);
                    self.locals = saved;
                }
            }
            Stmt::NestedDef(f, _) => {
                let line = f.line;
                for p in f.params.iter_mut() {
                    p.1 = self.ty(&p.1.clone(), line);
                }
                f.ret = f.ret.clone().map(|r| self.ty(&r, line));
                let saved = self.locals.clone();
                let mut own: HashSet<String> = f.params.iter().map(|p| p.0.clone()).collect();
                let mut globals = HashSet::new();
                assigned(&f.body, &mut own, &mut globals);
                for g in &globals {
                    own.remove(g);
                    self.locals.remove(g);
                }
                self.locals.extend(own);
                self.block(&mut f.body);
                self.locals = saved;
            }
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Nonlocal(..) | Stmt::Pass => {}
        }
    }

    fn pattern(&mut self, p: &mut Pattern, line: usize) {
        match p {
            Pattern::Variant { ty, variant, subs } => {
                // `alias.Point(x, y)` parses as the variant `Point` of a type named `alias`.
                if self.aliases.contains_key(ty.as_str()) {
                    if let Some(v) = variant.take() {
                        if let Some(q) = self.qualified(&ty.clone(), &v, line) {
                            *ty = q;
                        }
                    }
                } else {
                    *ty = self.type_name(&ty.clone(), line);
                }
                for s in subs.iter_mut() {
                    self.pattern(s, line);
                }
            }
            Pattern::Or(alts) => alts.iter_mut().for_each(|a| self.pattern(a, line)),
            _ => {}
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        // alias.member and alias.function(args) become plain merged names.
        match e {
            Expr::Field(obj, name, line) if self.alias_of(obj).is_some() => {
                let (a, name, line) = (self.alias_of(obj).unwrap(), name.clone(), *line);
                if let Some(q) = self.qualified(&a, &name, line) {
                    *e = Expr::Var(q, line);
                }
                return;
            }
            Expr::Method(recv, name, args, line) if self.alias_of(recv).is_some() => {
                let (a, name, line) = (self.alias_of(recv).unwrap(), name.clone(), *line);
                let mut args = std::mem::take(args);
                for x in args.iter_mut() {
                    self.expr(x);
                }
                if let Some(q) = self.qualified(&a, &name, line) {
                    *e = Expr::Call(q, args, line);
                }
                return;
            }
            _ => {}
        }
        match e {
            Expr::Var(n, _) => *n = self.name(n),
            Expr::Call(n, args, line) => {
                let line = *line;
                *n = self.text(n, line);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            Expr::Not(x, _) | Expr::Neg(x, _) | Expr::Compl(x, _) | Expr::Kw(_, x, _) | Expr::Field(x, _, _) => self.expr(x),
            Expr::Logic(_, a, b, _) | Expr::Bin(_, a, b, _) | Expr::Index(a, b, _) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::Slice(a, lo, hi, _) => {
                self.expr(a);
                if let Some(x) = lo {
                    self.expr(x);
                }
                if let Some(x) = hi {
                    self.expr(x);
                }
            }
            Expr::List(v, _) | Expr::Tuple(v, _) => v.iter_mut().for_each(|x| self.expr(x)),
            Expr::Dict(items, _) => items.iter_mut().for_each(|(k, v)| {
                self.expr(k);
                self.expr(v);
            }),
            Expr::FString(pieces, _) => {
                for p in pieces.iter_mut() {
                    if let FPiece::Val(e, _) = p {
                        self.expr(e);
                    }
                }
            }
            Expr::Method(r, _, args, _) => {
                self.expr(r);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            Expr::CallValue(f, args, _) => {
                self.expr(f);
                for a in args.iter_mut() {
                    self.expr(a);
                }
            }
            Expr::Lambda(params, body, _) => {
                let saved = self.locals.clone();
                self.locals.extend(params.iter().cloned());
                self.expr(body);
                self.locals = saved;
            }
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }
}

fn captures(p: &Pattern, out: &mut HashSet<String>) {
    match p {
        Pattern::Capture(n) => {
            out.insert(n.clone());
        }
        Pattern::Variant { subs, .. } => subs.iter().for_each(|s| captures(s, out)),
        Pattern::Or(alts) => alts.iter().for_each(|a| captures(a, out)),
        _ => {}
    }
}

/// Collect the names assigned in a body (and the names declared `global`).
fn assigned(body: &[Stmt], locals: &mut HashSet<String>, globals: &mut HashSet<String>) {
    for s in body {
        match s {
            Stmt::Assign(n, _, _) | Stmt::AnnAssign(n, _, _, _) => {
                locals.insert(n.clone());
            }
            Stmt::ForRange(v, _, _, _, b, _) | Stmt::ForIn(v, _, b, _) => {
                locals.insert(v.clone());
                assigned(b, locals, globals);
            }
            Stmt::If(_, a, b, _) => {
                assigned(a, locals, globals);
                assigned(b, locals, globals);
            }
            Stmt::While(_, b, _) => assigned(b, locals, globals),
            Stmt::Match(_, arms, _) => {
                for a in arms {
                    captures(&a.pat, locals);
                    assigned(&a.body, locals, globals);
                }
            }
            Stmt::With(_, name, b, _) => {
                if let Some(n) = name {
                    locals.insert(n.clone());
                }
                assigned(b, locals, globals);
            }
            Stmt::NestedDef(f, _) => {
                // The def binds its name here; its own body's locals are its own.
                locals.insert(f.name.clone());
            }
            Stmt::Global(names, _) => globals.extend(names.iter().cloned()),
            _ => {}
        }
    }
}
