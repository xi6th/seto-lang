//! Generics by monomorphization.
//!
//! `class Box[T]` and `def first[T]` are templates. Using them with concrete types (`Box[i64]`,
//! `first(xs)` with a `list[str]`) compiles a specialized copy with `T` replaced, named
//! `Box[i64]` / `first[str]`, so generic code has no boxing and no run-time cost. Type arguments
//! come from the call (unified against the argument types), from the expected type of the
//! context, or from explicit `Name[T](...)`. Generic bodies are checked when instantiated, like
//! C++ templates.

use super::*;
use crate::parser::{Arm, FPiece, Pattern, TypeKind};

/// A name safe to use inside an assembler symbol.
pub(super) fn mangle(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        match c {
            c if c.is_ascii_alphanumeric() || c == '_' => out.push(c),
            '.' => out.push_str("__"),
            '[' => out.push_str("_L"),
            ']' => out.push_str("_R"),
            ',' => out.push_str("_C"),
            ' ' => {}
            c => out.push_str(&format!("_x{:02x}", c as u32)),
        }
    }
    out
}

/// `Box[i64]`, `Result[i64, str]`: the canonical name of an instance.
pub(super) fn inst_name(base: &str, args: &[Ty]) -> String {
    Ty::App(base.to_string(), args.to_vec()).to_string()
}

/// Parse a type written as text (`list[Box[i64]]`). Names in `params` become type parameters.
pub(super) fn parse_ty(s: &str, params: &HashSet<&str>) -> Option<Ty> {
    fn go(b: &[u8], i: &mut usize, params: &HashSet<&str>) -> Option<Ty> {
        let start = *i;
        while *i < b.len() && (b[*i].is_ascii_alphanumeric() || b[*i] == b'_') {
            *i += 1;
        }
        let name = std::str::from_utf8(&b[start..*i]).ok()?.to_string();
        if name.is_empty() {
            return None;
        }
        if name == "Callable" && b.get(*i) == Some(&b'[') && b.get(*i + 1) == Some(&b'[') {
            *i += 2;
            let mut ps = Vec::new();
            while b.get(*i) != Some(&b']') {
                ps.push(go(b, i, params)?);
                if b.get(*i) == Some(&b',') {
                    *i += 1;
                    while b.get(*i) == Some(&b' ') {
                        *i += 1;
                    }
                }
            }
            *i += 1; // ]
            if b.get(*i) != Some(&b',') {
                return None;
            }
            *i += 1;
            while b.get(*i) == Some(&b' ') {
                *i += 1;
            }
            let ret = go(b, i, params)?;
            if b.get(*i) != Some(&b']') {
                return None;
            }
            *i += 1;
            let ret = if ret == Ty::Named("None".to_string()) { None } else { Some(Box::new(ret)) };
            return Some(Ty::Fn(ps, ret));
        }
        let mut args = Vec::new();
        if *i < b.len() && b[*i] == b'[' {
            *i += 1;
            loop {
                args.push(go(b, i, params)?);
                match b.get(*i) {
                    Some(b',') => {
                        *i += 1;
                        while b.get(*i) == Some(&b' ') {
                            *i += 1;
                        }
                    }
                    Some(b']') => {
                        *i += 1;
                        break;
                    }
                    _ => return None,
                }
            }
        }
        Some(match (name.as_str(), args.len()) {
            ("list", 1) => Ty::List(Box::new(args.remove(0))),
            ("dict", 2) => {
                let v = args.pop().unwrap();
                Ty::Dict(Box::new(args.remove(0)), Box::new(v))
            }
            ("tuple", n) if n >= 1 => Ty::Tuple(std::mem::take(&mut args)),
            ("ref", 1) => Ty::Ref(Box::new(args.remove(0))),
            ("mut", 1) => Ty::MutRef(Box::new(args.remove(0))),
            (n, 0) if params.contains(n) => Ty::Param(n.to_string()),
            (n, 0) => match n {
                "f64" | "float" => Ty::Float,
                "str" => Ty::Str,
                "bool" => Ty::Bool,
                _ => match IntTy::from_name(n) {
                    Some(t) => Ty::Int(t),
                    None => Ty::Named(n.to_string()),
                },
            },
            (n, _) => Ty::App(n.to_string(), args),
        })
    }
    let b = s.as_bytes();
    let mut i = 0;
    let t = go(b, &mut i, params)?;
    (i == b.len()).then_some(t)
}

pub(super) fn subst_ty(t: &Ty, map: &HashMap<String, Ty>) -> Ty {
    match t {
        Ty::Param(p) => map.get(p).cloned().unwrap_or_else(|| t.clone()),
        Ty::List(e) => Ty::List(Box::new(subst_ty(e, map))),
        Ty::Dict(k, v) => Ty::Dict(Box::new(subst_ty(k, map)), Box::new(subst_ty(v, map))),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| subst_ty(t, map)).collect()),
        Ty::Ref(e) => Ty::Ref(Box::new(subst_ty(e, map))),
        Ty::MutRef(e) => Ty::MutRef(Box::new(subst_ty(e, map))),
        Ty::App(b, args) => Ty::App(b.clone(), args.iter().map(|a| subst_ty(a, map)).collect()),
        Ty::Fn(ps, r) => Ty::Fn(ps.iter().map(|p| subst_ty(p, map)).collect(), r.as_ref().map(|r| Box::new(subst_ty(r, map)))),
        other => other.clone(),
    }
}

/// Replace the owner's bare name (`Box`, as the parser wrote it for `self`) with the instance.
fn rename_owner(t: &Ty, base: &str, inst: &str) -> Ty {
    match t {
        Ty::Named(n) if n == base => Ty::Named(inst.to_string()),
        Ty::List(e) => Ty::List(Box::new(rename_owner(e, base, inst))),
        Ty::Dict(k, v) => Ty::Dict(Box::new(rename_owner(k, base, inst)), Box::new(rename_owner(v, base, inst))),
        Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| rename_owner(t, base, inst)).collect()),
        Ty::Ref(e) => Ty::Ref(Box::new(rename_owner(e, base, inst))),
        Ty::MutRef(e) => Ty::MutRef(Box::new(rename_owner(e, base, inst))),
        Ty::App(b, args) => Ty::App(b.clone(), args.iter().map(|a| rename_owner(a, base, inst)).collect()),
        Ty::Fn(ps, r) => Ty::Fn(
            ps.iter().map(|p| rename_owner(p, base, inst)).collect(),
            r.as_ref().map(|r| Box::new(rename_owner(r, base, inst))),
        ),
        other => other.clone(),
    }
}

/// The function type inside `ref[Callable[...]]` / `mut[...]` / plain.
fn split_fn(t: &Ty) -> Ty {
    match t {
        Ty::Ref(i) | Ty::MutRef(i) => (**i).clone(),
        other => other.clone(),
    }
}

/// A name that spells a type application (`Box[T]`) with the parameters substituted.
fn subst_name(name: &str, map: &HashMap<String, Ty>) -> String {
    if !name.contains('[') {
        return name.to_string();
    }
    let params: HashSet<&str> = map.keys().map(|s| s.as_str()).collect();
    match parse_ty(name, &params) {
        Some(t) => subst_ty(&t, map).to_string(),
        None => name.to_string(),
    }
}

/// Apply `f` to every type written inside a function and `g` to every type name spelled in an
/// expression.
struct Mapper<'a> {
    ty: &'a dyn Fn(&Ty) -> Ty,
    name: &'a dyn Fn(&str) -> String,
}

impl Mapper<'_> {
    fn pat(&self, p: &mut Pattern) {
        match p {
            Pattern::Variant { ty, subs, .. } => {
                *ty = (self.name)(ty);
                subs.iter_mut().for_each(|s| self.pat(s));
            }
            Pattern::Or(alts) => alts.iter_mut().for_each(|a| self.pat(a)),
            _ => {}
        }
    }

    fn expr(&self, e: &mut Expr) {
        match e {
            Expr::Var(n, _) => *n = (self.name)(n),
            Expr::Call(n, args, _) => {
                *n = (self.name)(n);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            Expr::Not(x, _) | Expr::Neg(x, _) | Expr::Compl(x, _) | Expr::Kw(_, x, _) | Expr::Field(x, _, _) => self.expr(x),
            Expr::Logic(_, a, b, _) | Expr::Bin(_, a, b, _) | Expr::Index(a, b, _) => {
                self.expr(a);
                self.expr(b);
            }
            Expr::Slice(a, lo, hi, _) => {
                self.expr(a);
                lo.iter_mut().for_each(|x| self.expr(x));
                hi.iter_mut().for_each(|x| self.expr(x));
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
            Expr::Lambda(_, body, _) => self.expr(body),
            Expr::CallValue(f, args, _) => {
                self.expr(f);
                args.iter_mut().for_each(|a| self.expr(a));
            }
            Expr::Int(_) | Expr::Float(_) | Expr::Str(_) | Expr::Bool(_) => {}
        }
    }

    fn block(&self, b: &mut [Stmt]) {
        b.iter_mut().for_each(|s| self.stmt(s));
    }

    fn func(&self, f: &mut Func) {
        for p in f.params.iter_mut() {
            p.1 = (self.ty)(&p.1);
        }
        f.ret = f.ret.as_ref().map(|r| (self.ty)(r));
        self.block(&mut f.body);
    }

    fn arm(&self, a: &mut Arm) {
        self.pat(&mut a.pat);
        a.guard.iter_mut().for_each(|g| self.expr(g));
        self.block(&mut a.body);
    }

    fn stmt(&self, s: &mut Stmt) {
        match s {
            Stmt::Assign(_, e, _) | Stmt::Expr(e) | Stmt::Unpack(_, e, _, _) => self.expr(e),
            Stmt::AnnAssign(_, t, e, _) | Stmt::FieldInit(_, t, e, _) => {
                *t = (self.ty)(t);
                self.expr(e);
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
            Stmt::Return(e, _) => e.iter_mut().for_each(|x| self.expr(x)),
            Stmt::ForRange(_, a, b, _, body, _) => {
                self.expr(a);
                self.expr(b);
                self.block(body);
            }
            Stmt::ForIn(_, e, body, _) => {
                self.expr(e);
                self.block(body);
            }
            Stmt::IndexAssign(a, b, c, _) => {
                self.expr(a);
                self.expr(b);
                self.expr(c);
            }
            Stmt::FieldAssign(a, _, b, _) => {
                self.expr(a);
                self.expr(b);
            }
            Stmt::Match(e, arms, _) => {
                self.expr(e);
                arms.iter_mut().for_each(|a| self.arm(a));
            }
            Stmt::With(e, _, body, _) => {
                self.expr(e);
                self.block(body);
            }
            Stmt::NestedDef(f, _) => self.func(f),
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Global(..) | Stmt::Nonlocal(..) | Stmt::Pass => {}
        }
    }
}

/// Does the function's body mention `name` (as a variable or a called name)?
pub(super) fn body_mentions(f: &Func, name: &str) -> bool {
    let found = std::cell::Cell::new(false);
    let ty = |t: &Ty| t.clone();
    let nm = |n: &str| {
        if n == name {
            found.set(true);
        }
        n.to_string()
    };
    let mut body = f.body.clone();
    Mapper { ty: &ty, name: &nm }.block(&mut body);
    found.get()
}

/// Substitute the type parameters in a function's signature and body.
fn map_func(f: &mut Func, map: &HashMap<String, Ty>, owner: Option<(&str, &str)>) {
    let ty = |t: &Ty| {
        let t = subst_ty(t, map);
        match owner {
            Some((base, inst)) => rename_owner(&t, base, inst),
            None => t,
        }
    };
    let name = |n: &str| subst_name(n, map);
    for p in f.params.iter_mut() {
        p.1 = ty(&p.1);
    }
    f.ret = f.ret.as_ref().map(&ty);
    Mapper { ty: &ty, name: &name }.block(&mut f.body);
}

impl Gen {
    /// Turn applications such as `Box[i64]` into the instance type, creating it on first use.
    pub(super) fn resolve_ty(&mut self, t: &Ty, line: usize) -> R<Ty> {
        Ok(match t {
            Ty::Named(n) if n == "ptr" && self.runtime => Ty::Int(IntTy::U64), // a raw address
            Ty::App(base, args) => {
                let mut resolved = Vec::new();
                for a in args {
                    resolved.push(self.resolve_ty(a, line)?);
                }
                Ty::Named(self.instantiate_type(base, &resolved, line)?)
            }
            Ty::List(e) => Ty::List(Box::new(self.resolve_ty(e, line)?)),
            Ty::Dict(k, v) => Ty::Dict(Box::new(self.resolve_ty(k, line)?), Box::new(self.resolve_ty(v, line)?)),
            Ty::Tuple(ts) => {
                let mut out = Vec::new();
                for t in ts {
                    out.push(self.resolve_ty(t, line)?);
                }
                Ty::Tuple(out)
            }
            Ty::Ref(e) => Ty::Ref(Box::new(self.resolve_ty(e, line)?)),
            Ty::MutRef(e) => Ty::MutRef(Box::new(self.resolve_ty(e, line)?)),
            Ty::Fn(ps, r) => {
                let mut rps = Vec::new();
                for p in ps {
                    rps.push(self.resolve_ty(p, line)?);
                }
                let rr = match r {
                    Some(r) => Some(Box::new(self.resolve_ty(r, line)?)),
                    None => None,
                };
                Ty::Fn(rps, rr)
            }
            Ty::Named(n) if self.generic_types.contains_key(n) => {
                return Err(format!("line {line}: '{n}' is generic and needs type arguments, e.g. {n}[i64]"))
            }
            Ty::Param(p) => return Err(format!("line {line}: the type parameter '{p}' is not bound here")),
            other => other.clone(),
        })
    }

    /// Create `base[args]` (a class or enum) if it does not exist yet; returns its name.
    pub(super) fn instantiate_type(&mut self, base: &str, args: &[Ty], line: usize) -> R<String> {
        let mut args2 = Vec::new();
        for a in args {
            args2.push(self.resolve_ty(a, line)?);
        }
        let name = inst_name(base, &args2);
        if self.types.contains_key(&name) {
            return Ok(name);
        }
        let Some(gd) = self.generic_types.get(base).cloned() else {
            return Err(format!("line {line}: '{base}' is not a generic type"));
        };
        if gd.generics.len() != args2.len() {
            return Err(format!("line {line}: {base} takes {} type argument(s), got {}", gd.generics.len(), args2.len()));
        }
        if matches!(gd.kind, TypeKind::Protocol(_)) {
            return Err(format!("line {line}: a protocol cannot be generic"));
        }
        self.check_bounds(&gd.bounds, &gd.generics, &args2, base, line)?;
        let map: HashMap<String, Ty> = gd.generics.iter().cloned().zip(args2.iter().cloned()).collect();
        // The bases may mention the type parameters (Base[T]): instantiate them first.
        let mut parent: Option<String> = None;
        let mut traits: Vec<String> = Vec::new();
        for b in &gd.bases {
            let spelled = subst_name(b, &map);
            let resolved = match parse_ty(&spelled, &HashSet::new()) {
                Some(Ty::App(bb, aa)) => self.instantiate_type(&bb, &aa, line)?,
                _ => spelled,
            };
            match self.types.get(&resolved).map(|t| (&t.kind, t.origin.is_some())) {
                Some((TypeKind::Protocol(_), _)) => traits.push(resolved),
                Some((TypeKind::Struct(_), is_instance)) if parent.is_none() => {
                    if !is_instance && !self.prepared.contains(&resolved) {
                        return Err(format!(
                            "line {line}: {name} inherits from {resolved}, which is not set up yet; use {name} after {resolved}'s definition is complete"
                        ));
                    }
                    parent = Some(resolved);
                }
                Some((TypeKind::Struct(_), _)) => return Err(format!("line {line}: a class can have only one base class")),
                Some((TypeKind::Enum(_), _)) => return Err(format!("line {line}: {name} cannot inherit from the enum {resolved}")),
                None => return Err(format!("line {line}: the base '{resolved}' of {name} is not defined")),
            }
        }
        let mut td = gd.clone();
        td.name = name.clone();
        td.generics.clear();
        td.origin = Some((base.to_string(), args2.clone()));
        td.parent = parent.clone();
        td.traits = traits;
        if self.generic_parents.contains(base) {
            self.has_children.insert(name.clone());
        }
        if let Some(p) = &parent {
            self.has_children.insert(p.clone());
        }
        let sub = |t: &Ty| rename_owner(&subst_ty(t, &map), base, &name);
        td.kind = match &gd.kind {
            TypeKind::Struct(f) => TypeKind::Struct(f.iter().map(|(n, t)| (n.clone(), sub(t))).collect()),
            TypeKind::Enum(vs) => TypeKind::Enum(vs.iter().map(|(n, ts)| (n.clone(), ts.iter().map(sub).collect())).collect()),
            TypeKind::Protocol(_) => unreachable!("rejected above"),
        };
        // Register first, so a field that mentions this very instance (a recursive type) finds it.
        self.types.insert(name.clone(), td.clone());
        self.topo.push(name.clone());
        self.vt_layout.insert(name.clone(), Vec::new());
        let resolved_kind = match &td.kind {
            TypeKind::Struct(f) => {
                let mut out = Vec::new();
                for (n, t) in f {
                    out.push((n.clone(), self.resolve_ty(t, line)?));
                }
                TypeKind::Struct(out)
            }
            TypeKind::Enum(vs) => {
                let mut out = Vec::new();
                for (n, ts) in vs {
                    let mut payload = Vec::new();
                    for t in ts {
                        payload.push(self.resolve_ty(t, line)?);
                    }
                    out.push((n.clone(), payload));
                }
                TypeKind::Enum(out)
            }
            TypeKind::Protocol(_) => unreachable!("rejected above"),
        };
        self.types.get_mut(&name).unwrap().kind = resolved_kind;
        // A subclass lays out its parent's fields first.
        if let Some(p) = &parent {
            let (pfields, pdefs) = match &self.types[p].kind {
                TypeKind::Struct(f) => (f.clone(), self.types[p].defaults.clone()),
                _ => unreachable!("a parent is a class"),
            };
            let td = self.types.get_mut(&name).unwrap();
            let TypeKind::Struct(own) = &td.kind else { unreachable!("a class with a base is a class") };
            if let Some((n, _)) = own.iter().find(|(n, _)| pfields.iter().any(|f| f.0 == *n)) {
                return Err(format!("line {line}: field '{n}' is already defined in {p}"));
            }
            let mut own_defs = td.defaults.clone();
            own_defs.resize(own.len(), None);
            let mut full = pfields.clone();
            full.extend(own.iter().cloned());
            let mut defs = pdefs;
            defs.resize(pfields.len(), None);
            defs.extend(own_defs);
            td.kind = TypeKind::Struct(full);
            td.defaults = defs;
        }

        let mut funcs = Vec::new();
        for m in self.generic_methods.get(base).cloned().unwrap_or_default() {
            let short = m.name.split_once('.').map(|x| x.1.to_string()).unwrap_or_default();
            let mut f = m.clone();
            f.name = format!("{name}.{short}");
            f.generics.clear();
            map_func(&mut f, &map, Some((base, &name)));
            if !m.method_generics.is_empty() {
                // The method has type parameters of its own: keep it as a template until a call
                // fixes them (generic_call finds it as "Class[args].method").
                f.generics = m.method_generics.clone();
                self.generic_funcs.insert(f.name.clone(), f);
                continue;
            }
            for p in f.params.iter_mut() {
                p.1 = self.resolve_ty(&p.1, line)?;
            }
            if let Some(r) = f.ret.take() {
                f.ret = Some(self.resolve_ty(&r, line)?);
            }
            funcs.push(types::normalize_special(&f));
        }
        self.register_methods(&funcs)?;
        for f in &funcs {
            self.register_sig(f)?;
        }
        self.build_vtable_for(&name, &funcs)?;
        if let Some(f) = funcs.iter().find(|f| f.name.ends_with(".__init__")) {
            self.infer_init(&name, f)?;
        }
        let declared = self.types[&name].traits.clone();
        for tr in declared {
            let missing = self.missing_methods(&name, &tr);
            if !missing.is_empty() {
                return Err(format!("line {line}: {name} does not implement {tr}: missing {}", missing.join(", ")));
            }
        }
        self.prepared.insert(name.clone());
        self.pending.extend(funcs);
        Ok(name)
    }

    /// Create `base[args]` (a function) if it does not exist yet; returns its name.
    pub(super) fn instantiate_func(&mut self, base: &str, args: &[Ty], line: usize) -> R<String> {
        let mut args2 = Vec::new();
        for a in args {
            args2.push(self.resolve_ty(a, line)?);
        }
        let name = inst_name(base, &args2);
        if self.sigs.contains_key(&name) {
            return Ok(name);
        }
        let mut f = self.generic_funcs[base].clone();
        if f.generics.len() != args2.len() {
            return Err(format!("line {line}: {base} takes {} type argument(s), got {}", f.generics.len(), args2.len()));
        }
        self.check_bounds(&f.bounds, &f.generics, &args2, base, line)?;
        let map: HashMap<String, Ty> = f.generics.iter().cloned().zip(args2.iter().cloned()).collect();
        f.name = name.clone();
        f.generics.clear();
        map_func(&mut f, &map, None);
        for p in f.params.iter_mut() {
            p.1 = self.resolve_ty(&p.1, line)?;
        }
        if let Some(r) = f.ret.take() {
            f.ret = Some(self.resolve_ty(&r, line)?);
        }
        self.register_sig(&f)?;
        self.pending.push(f);
        Ok(name)
    }

    /// Record a function's signature (and check it).
    pub(super) fn register_sig(&mut self, f: &Func) -> R<()> {
        if self.sigs.contains_key(&f.name) {
            return Err(format!("line {}: function '{}' is already defined", f.line, f.name));
        }
        if f.params.len() > ARG_REGS.len() {
            return Err(format!("line {}: '{}' has more than {} parameters", f.line, f.name, ARG_REGS.len()));
        }
        for t in f.params.iter().map(|p| &p.1).chain(f.ret.iter()) {
            self.check_type(t, f.line)?;
        }
        for (p, d) in f.params.iter().zip(&f.defaults) {
            if d.as_ref().is_some_and(|d| !self.is_const_default(d)) {
                return Err(format!("line {}: the default of '{}' must be a constant", f.line, p.0));
            }
        }
        let mut params: Vec<Ty> = f.params.iter().map(|p| p.1.clone()).collect();
        let mut names: Vec<String> = f.params.iter().map(|p| p.0.clone()).collect();
        let mut defaults = f.defaults.clone();
        if f.decorators.iter().any(|d| d == "classmethod") {
            // The class the method was called on arrives as a hidden first argument.
            params.insert(0, Ty::INT);
            names.insert(0, "$cls".to_string());
            defaults.insert(0, None);
        }
        self.sigs.insert(
            f.name.clone(),
            Sig {
                sym: format!("seto_{}", mangle(&f.name)),
                params,
                names,
                defaults,
                ret: f.ret.clone(),
                vslot: None,
                islot: None,
                init_call: false,
            },
        );
        Ok(())
    }

    /// Find the type parameters by matching a parameter type (with `Param`s) against a real type.
    pub(super) fn unify(&self, pat: &Ty, got: &Ty, map: &mut HashMap<String, Ty>, line: usize) -> R<()> {
        match (pat, got) {
            (Ty::Param(p), g) => match map.get(p) {
                Some(prev) if prev != g => Err(format!("line {line}: conflicting types for {p}: {prev} and {g}")),
                Some(_) => Ok(()),
                None => {
                    map.insert(p.clone(), g.clone());
                    Ok(())
                }
            },
            (Ty::List(a), Ty::List(b)) => self.unify(a, b, map, line),
            (Ty::Dict(ka, va), Ty::Dict(kb, vb)) => {
                self.unify(ka, kb, map, line)?;
                self.unify(va, vb, map, line)
            }
            (Ty::Tuple(a), Ty::Tuple(b)) if a.len() == b.len() => {
                for (x, y) in a.iter().zip(b) {
                    self.unify(x, y, map, line)?;
                }
                Ok(())
            }
            (Ty::Fn(pp, pr), Ty::Fn(gp, gr)) => {
                for (p, g) in pp.iter().zip(gp) {
                    self.unify(p, g, map, line)?;
                }
                if let (Some(p), Some(g)) = (pr, gr) {
                    self.unify(p, g, map, line)?;
                }
                Ok(())
            }
            (Ty::Ref(a) | Ty::MutRef(a), g) => self.unify(a, g, map, line),
            (Ty::App(base, pargs), Ty::Named(n)) => {
                if let Some((ob, oargs)) = self.types.get(n).and_then(|t| t.origin.clone()) {
                    if ob == *base && oargs.len() == pargs.len() {
                        for (p, g) in pargs.iter().zip(&oargs) {
                            self.unify(p, g, map, line)?;
                        }
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn mentions_param(t: &Ty) -> bool {
        match t {
            Ty::Param(_) => true,
            Ty::List(e) | Ty::Ref(e) | Ty::MutRef(e) => Self::mentions_param(e),
            Ty::Tuple(ts) => ts.iter().any(Self::mentions_param),
            Ty::App(_, args) => args.iter().any(Self::mentions_param),
            Ty::Dict(k, v) => Self::mentions_param(k) || Self::mentions_param(v),
            Ty::Fn(ps, r) => ps.iter().any(Self::mentions_param) || r.as_deref().is_some_and(Self::mentions_param),
            _ => false,
        }
    }

    /// Seed the type arguments from the type the context expects (`b: Box[i64] = Box(...)`).
    fn unify_hint(&self, base: &str, params: &[String], hint: Option<&Ty>, map: &mut HashMap<String, Ty>) {
        if let Some(Ty::Named(hn)) = hint {
            if let Some((ob, oargs)) = self.types.get(hn).and_then(|t| t.origin.clone()) {
                if ob == base && oargs.len() == params.len() {
                    for (p, a) in params.iter().zip(oargs) {
                        map.entry(p.clone()).or_insert(a);
                    }
                }
            }
        }
    }

    /// `first(xs)` where `first` is generic: infer the type arguments, instantiate, and return the
    /// instance's name. `Ok(None)` when `name` is not a generic function.
    pub(super) fn generic_call(&mut self, name: &str, args: &[&Expr], hint: Option<&Ty>, line: usize) -> R<Option<String>> {
        // Explicit: first[i64](xs)
        if name.contains('[') && !self.generic_funcs.contains_key(name) {
            if let Some(Ty::App(base, targs)) = parse_ty(name, &HashSet::new()) {
                if self.generic_funcs.contains_key(&base) {
                    return self.instantiate_func(&base, &targs, line).map(Some);
                }
            }
            return Ok(None);
        }
        let Some(gf) = self.generic_funcs.get(name).cloned() else { return Ok(None) };
        let names: Vec<String> = gf.params.iter().map(|p| p.0.clone()).collect();
        let bound = self.bind_args(name, &names, &gf.defaults, args, line)?;
        let mut map = HashMap::new();
        // Ordinary arguments first (a lambda has no type of its own, it is typed afterwards).
        for (a, (_, pty)) in bound.iter().zip(&gf.params) {
            if Self::mentions_param(pty) && !matches!(a, Expr::Lambda(..)) {
                if let Ok(at) = self.type_of(a) {
                    self.unify(pty, &at, &mut map, line)?;
                }
            }
        }
        if let (Some(h), Some(r)) = (hint, &gf.ret) {
            let _ = self.unify(r, h, &mut map, line);
        }
        // Then lambdas: their parameter types follow from what is known, and their result type
        // (found by typing the body) fixes the remaining type parameters.
        for (a, (_, pty)) in bound.iter().zip(&gf.params) {
            let (Expr::Lambda(ps, body, _), Ty::Fn(pp, Some(pr))) = (a, split_fn(pty)) else { continue };
            if !Self::mentions_param(&pr) {
                continue;
            }
            let known: Vec<Ty> = pp.iter().map(|p| subst_ty(p, &map)).collect();
            if known.iter().any(Self::mentions_param) || known.len() != ps.len() {
                return Err(format!("line {line}: cannot infer the parameter types of this lambda for {name}; annotate the other arguments"));
            }
            let ret = self.lambda_ret_type(ps, body, &known)?;
            self.unify(&pr, &ret, &mut map, line)?;
        }
        let mut targs = Vec::new();
        for g in &gf.generics {
            match map.get(g) {
                Some(t) => targs.push(t.clone()),
                None => return Err(format!("line {line}: cannot infer the type parameter {g} of {name}; write {name}[...](...)")),
            }
        }
        self.instantiate_func(name, &targs, line).map(Some)
    }

    /// The instance a generic class head refers to, creating it: `Box[i64]` (explicit) or a bare
    /// `Box` / `Option` whose arguments follow from `member(args)` or the expected type.
    /// `Ok(None)` when `head` is not a generic type name.
    pub(super) fn generic_type_head(
        &mut self,
        head: &str,
        member: &str,
        args: Option<&[Expr]>,
        hint: Option<&Ty>,
        line: usize,
    ) -> R<Option<String>> {
        if head.contains('[') {
            if let Some(Ty::App(base, targs)) = parse_ty(head, &HashSet::new()) {
                if self.generic_types.contains_key(&base) {
                    return self.instantiate_type(&base, &targs, line).map(Some);
                }
            }
            return Ok(None);
        }
        if !self.generic_types.contains_key(head) || self.vars.contains_key(head) {
            return Ok(None);
        }
        let gd = self.generic_types[head].clone();
        let mut map = HashMap::new();
        self.unify_hint(head, &gd.generics, hint, &mut map);
        // The constructor's parameter types: a variant's payload, or a method's parameters.
        let params: Vec<Ty> = match &gd.kind {
            TypeKind::Enum(vs) => vs.iter().find(|v| v.0 == member).map(|v| v.1.clone()).unwrap_or_default(),
            _ => Vec::new(),
        };
        let static_fn = self
            .generic_methods
            .get(head)
            .and_then(|ms| ms.iter().find(|m| m.name.split_once('.').is_some_and(|x| x.1 == member)))
            .cloned();
        let ptys: Vec<Ty> = match &static_fn {
            Some(f) => f.params.iter().map(|p| p.1.clone()).collect(),
            None => params,
        };
        if let Some(a) = args {
            for (e, pty) in a.iter().zip(&ptys) {
                let e = match e {
                    Expr::Kw(_, v, _) => &**v,
                    e => e,
                };
                if Self::mentions_param(pty) {
                    if let Ok(at) = self.type_of(e) {
                        self.unify(pty, &at, &mut map, line)?;
                    }
                }
            }
        }
        let mut targs = Vec::new();
        for g in &gd.generics {
            match map.get(g) {
                Some(t) => targs.push(t.clone()),
                None => {
                    return Err(format!(
                        "line {line}: cannot infer the type parameter {g} of {head}; write {head}[...] or give the value a type"
                    ))
                }
            }
        }
        self.instantiate_type(head, &targs, line).map(Some)
    }

    /// `Box(5)` where `Box` is a generic class: infer the arguments from the constructor's
    /// parameters (or fields) and the expected type, then build the instance.
    pub(super) fn generic_construct(&mut self, name: &str, args: &[Expr], hint: Option<&Ty>, line: usize) -> R<Option<Ty>> {
        if !self.generic_types.contains_key(name) || self.vars.contains_key(name) {
            return Ok(None);
        }
        let gd = self.generic_types[name].clone();
        let init = self
            .generic_methods
            .get(name)
            .and_then(|ms| ms.iter().find(|m| m.name.ends_with(".__init__")))
            .cloned();
        let (names, defaults, ptys): (Vec<String>, Vec<Option<Expr>>, Vec<Ty>) = match (&init, &gd.kind) {
            (Some(f), _) => (
                f.params.iter().skip(1).map(|p| p.0.clone()).collect(),
                f.defaults.iter().skip(1).cloned().collect(),
                f.params.iter().skip(1).map(|p| p.1.clone()).collect(),
            ),
            (None, TypeKind::Struct(fields)) => {
                let mut d = gd.defaults.clone();
                d.resize(fields.len(), None);
                (fields.iter().map(|f| f.0.clone()).collect(), d, fields.iter().map(|f| f.1.clone()).collect())
            }
            (None, _) => return Ok(None),
        };
        let mut map = HashMap::new();
        self.unify_hint(name, &gd.generics, hint, &mut map);
        let refs: Vec<&Expr> = args.iter().collect();
        let bound = self.bind_args(name, &names, &defaults, &refs, line)?;
        for (a, pty) in bound.iter().zip(&ptys) {
            if Self::mentions_param(pty) {
                if let Ok(at) = self.type_of(a) {
                    self.unify(pty, &at, &mut map, line)?;
                }
            }
        }
        let mut targs = Vec::new();
        for g in &gd.generics {
            match map.get(g) {
                Some(t) => targs.push(t.clone()),
                None => {
                    return Err(format!("line {line}: cannot infer the type parameter {g} of {name}; write {name}[...](...)"))
                }
            }
        }
        let inst = self.instantiate_type(name, &targs, line)?;
        self.construct_struct(&inst, args, line).map(Some)
    }
}
