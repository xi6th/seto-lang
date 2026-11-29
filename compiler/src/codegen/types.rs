//! Classes, enums and `match`.
//!
//! A class instance or enum value is a heap object `{rc, kind, descriptor, variant, field words...}`
//! (variant at +24, fields from +32). It has one owner like every heap value; fields hold owned
//! words. The compiler emits one descriptor per type so the runtime can drop, clone, compare and
//! print values without knowing their types. A unit variant (`Shape.Empty`) is a single immortal
//! static object.

use super::generics::{mangle, parse_ty};
use super::*;
use crate::parser::{Arm, Func, Op, Pattern, TypeKind};
use numeric::is_literal_expr;

/// What a special method must return.
#[derive(Clone, Copy)]
enum Res {
    Any,
    Nothing,
    Str,
    Bool,
    Int,
}

/// The special methods Seto knows: (name, parameters after self, result).
const SPECIAL: &[(&str, usize, Res)] = &[
    ("__str__", 0, Res::Str),
    ("__repr__", 0, Res::Str),
    ("__eq__", 1, Res::Bool),
    ("__ne__", 1, Res::Bool),
    ("__lt__", 1, Res::Bool),
    ("__le__", 1, Res::Bool),
    ("__gt__", 1, Res::Bool),
    ("__ge__", 1, Res::Bool),
    ("__len__", 0, Res::Int),
    ("__contains__", 1, Res::Bool),
    ("__getitem__", 1, Res::Any),
    ("__setitem__", 2, Res::Nothing),
    ("__del__", 0, Res::Nothing),
    ("__copy__", 0, Res::Any),
    ("__exit__", 0, Res::Nothing),
    ("__neg__", 0, Res::Any),
    ("__invert__", 0, Res::Any),
    ("__add__", 1, Res::Any),
    ("__sub__", 1, Res::Any),
    ("__mul__", 1, Res::Any),
    ("__truediv__", 1, Res::Any),
    ("__floordiv__", 1, Res::Any),
    ("__mod__", 1, Res::Any),
    ("__and__", 1, Res::Any),
    ("__or__", 1, Res::Any),
    ("__xor__", 1, Res::Any),
    ("__lshift__", 1, Res::Any),
    ("__rshift__", 1, Res::Any),
    ("__radd__", 1, Res::Any),
    ("__rsub__", 1, Res::Any),
    ("__rmul__", 1, Res::Any),
    ("__rtruediv__", 1, Res::Any),
    ("__rfloordiv__", 1, Res::Any),
    ("__rmod__", 1, Res::Any),
    ("__rand__", 1, Res::Any),
    ("__ror__", 1, Res::Any),
    ("__rxor__", 1, Res::Any),
];

/// The special method for a binary operator, and the reflected one tried when only the right
/// operand is a class (`2.0 * v` calls `v.__rmul__(2.0)`).
fn op_special(op: Op) -> Option<(&'static str, Option<&'static str>)> {
    Some(match op {
        Op::Add => ("__add__", Some("__radd__")),
        Op::Sub => ("__sub__", Some("__rsub__")),
        Op::Mul => ("__mul__", Some("__rmul__")),
        Op::TrueDiv => ("__truediv__", Some("__rtruediv__")),
        Op::Div => ("__floordiv__", Some("__rfloordiv__")),
        Op::Mod => ("__mod__", Some("__rmod__")),
        Op::BitAnd => ("__and__", Some("__rand__")),
        Op::BitOr => ("__or__", Some("__ror__")),
        Op::BitXor => ("__xor__", Some("__rxor__")),
        Op::Shl => ("__lshift__", None),
        Op::Shr => ("__rshift__", None),
        Op::Lt => ("__lt__", Some("__gt__")),
        Op::Gt => ("__gt__", Some("__lt__")),
        Op::Le => ("__le__", Some("__ge__")),
        Op::Ge => ("__ge__", Some("__le__")),
        Op::Ne => ("__ne__", None),
        _ => return None,
    })
}

/// In a special method the operands after `self` are only looked at, so a heap-typed `other`
/// written by value (`def __add__(self, other: Vec)`) is a borrow. (`__setitem__` keeps its value
/// by-value: it moves into the container.)
pub(super) fn normalize_special(f: &Func) -> Func {
    let mut f = f.clone();
    let method = f.name.split_once('.').map(|x| x.1).unwrap_or("");
    if SPECIAL.iter().any(|s| s.0 == method) {
        let borrowed = if method == "__setitem__" { 1 } else { f.params.len() };
        for p in f.params.iter_mut().skip(1).take(borrowed) {
            if p.1.is_heap() {
                p.1 = Ty::Ref(Box::new(p.1.clone()));
            }
        }
    }
    f
}

/// (variant name, field names if it has them, payload types)
type VariantRow = (String, Option<Vec<String>>, Vec<Ty>);

pub(super) const FIELDS: usize = 32; // byte offset of the first field
const VARIANT: usize = 24; // byte offset of the variant index

/// Where a bound value came from, so that a consuming `match` can move it out of the scrutinee.
enum Source {
    /// The scrutinee itself (a capture pattern at the top level).
    Whole(String),
    /// A field of an object: (operand holding the object pointer, byte offset).
    Field(String, usize),
    /// A name bound by every alternative of an or-pattern: which alternative matched (the
    /// selector operand) says which source to move out of.
    Choice(String, Vec<Source>),
}

struct Bind {
    name: String,
    ty: Ty,
    value: String, // operand holding the value word
    source: Source,
}

impl Gen {
    pub(super) fn is_type_name(&self, name: &str) -> bool {
        if name == "cls" && self.cur.cls.is_some() && !self.vars.contains_key(name) {
            return true;
        }
        self.types.contains_key(name) && !self.vars.contains_key(name) && !self.globals.contains_key(name)
    }

    /// The class a type name stands for (`cls` inside a classmethod is its class).
    pub(super) fn type_name_of(&self, name: &str) -> String {
        match (&self.cur.cls, name) {
            (Some(c), "cls") if !self.types.contains_key("cls") => c.clone(),
            _ => name.to_string(),
        }
    }

    /// Check the decorated methods and remember which are properties.
    pub(super) fn register_methods(&mut self, funcs: &[Func]) -> R<()> {
        for f in funcs {
            if let Some((_, m)) = f.name.split_once('.') {
                if m.starts_with("__") && m.ends_with("__") && m != "__init__" {
                    let Some(&(_, n, res)) = SPECIAL.iter().find(|s| s.0 == m) else {
                        return Err(format!("line {}: the special method {m} is not supported", f.line));
                    };
                    if f.params.len() != n + 1 || f.params.first().is_none_or(|p| p.0 != "self") {
                        return Err(format!("line {}: {m} takes self and {n} more parameter(s)", f.line));
                    }
                    let ok = matches!(
                        (res, &f.ret),
                        (Res::Any, Some(_))
                            | (Res::Nothing, None)
                            | (Res::Str, Some(Ty::Str))
                            | (Res::Bool, Some(Ty::Bool))
                            | (Res::Int, Some(Ty::Int(_)))
                    );
                    if !ok {
                        let want = match res {
                            Res::Any => "a value",
                            Res::Nothing => "nothing",
                            Res::Str => "a str",
                            Res::Bool => "a bool",
                            Res::Int => "an integer",
                        };
                        return Err(format!("line {}: {m} must return {want}", f.line));
                    }
                }
            }
            let first_is_self = f.params.first().is_some_and(|p| p.0 == "self");
            let owner = f.name.split('.').next().unwrap_or("").to_string();
            for d in &f.decorators {
                match d.as_str() {
                    "staticmethod" if first_is_self => {
                        return Err(format!("line {}: a @staticmethod has no 'self'", f.line));
                    }
                    "property" => {
                        if f.params.len() != 1 || !first_is_self || f.ret.is_none() {
                            return Err(format!("line {}: a @property takes only self and must return a value", f.line));
                        }
                        self.prop_getters.insert(f.name.clone());
                    }
                    s if s.starts_with("setter:") => {
                        if f.params.len() != 2 || !first_is_self {
                            return Err(format!("line {}: a setter takes self and one value", f.line));
                        }
                        self.prop_setters.insert(format!("{owner}.{}", &s["setter:".len()..]));
                    }
                    _ => {}
                }
            }
        }
        for key in self.prop_setters.iter() {
            if !self.prop_getters.contains(key) {
                return Err(format!("the setter {key} has no @property getter"));
            }
        }
        Ok(())
    }

    // ---- inheritance -----------------------------------------------------------------------

    /// Parents must exist, be classes, and not form a cycle. Fills `topo` (parents first).
    pub(super) fn check_hierarchy(&mut self, types: &[TypeDef]) -> R<()> {
        for td in types {
            if let Some(p) = &td.parent {
                match self.types.get(p).map(|t| &t.kind) {
                    None => return Err(format!("line {}: the base class '{p}' of '{}' is not defined", td.line, td.name)),
                    Some(TypeKind::Enum(_)) => return Err(format!("line {}: '{}' cannot inherit from the enum '{p}'", td.line, td.name)),
                    Some(TypeKind::Protocol(_)) => return Err(format!("line {}: '{p}' is a protocol, not a base class", td.line)),
                    Some(TypeKind::Struct(_)) => {}
                }
                self.has_children.insert(p.clone());
            }
        }
        let mut done: HashSet<String> = HashSet::new();
        let mut order = Vec::new();
        let mut remaining: Vec<&TypeDef> = types.iter().collect();
        while !remaining.is_empty() {
            let before = remaining.len();
            let concrete: HashSet<&str> = types.iter().map(|t| t.name.as_str()).collect();
            remaining.retain(|td| {
                // A parent that is an instance of a generic class is already set up.
                let ready = td.parent.as_ref().is_none_or(|p| done.contains(p) || !concrete.contains(p.as_str()));
                if ready {
                    done.insert(td.name.clone());
                    order.push(td.name.clone());
                }
                !ready
            });
            if remaining.len() == before {
                return Err(format!("line {}: '{}' inherits from itself", remaining[0].line, remaining[0].name));
            }
        }
        self.topo = order;
        Ok(())
    }

    /// The signature key (`Owner.name`) of method `m` as seen from class `tn`: its own or inherited.
    pub(super) fn chain_method(&self, tn: &str, m: &str) -> Option<String> {
        let mut c = tn.to_string();
        loop {
            let key = format!("{c}.{m}");
            if self.sigs.contains_key(&key) {
                return Some(key);
            }
            c = self.types.get(&c)?.parent.clone()?;
        }
    }

    /// Like `chain_method`, then the default methods of the protocols the class declares.
    pub(super) fn find_method(&self, tn: &str, m: &str) -> Option<String> {
        if let Some(k) = self.chain_method(tn, m) {
            return Some(k);
        }
        let mut c = tn.to_string();
        loop {
            for tr in &self.types.get(&c)?.traits {
                let key = format!("{tr}.{m}");
                if self.sigs.contains_key(&key) && !self.required.contains(&key) {
                    return Some(key);
                }
            }
            c = self.types.get(&c)?.parent.clone()?;
        }
    }

    // ---- protocols (traits) ----------------------------------------------------------------

    pub(super) fn is_protocol(&self, name: &str) -> bool {
        matches!(self.types.get(name).map(|t| &t.kind), Some(TypeKind::Protocol(_)))
    }

    pub(super) fn proto_methods(&self, p: &str) -> Vec<String> {
        match self.types.get(p).map(|t| &t.kind) {
            Some(TypeKind::Protocol(m)) => m.clone(),
            _ => Vec::new(),
        }
    }

    fn same_sig(a: &Sig, b: &Sig) -> bool {
        a.params.len() == b.params.len()
            && !a.params.is_empty()
            && split_ref(&a.params[0]).0 == split_ref(&b.params[0]).0
            && a.params[1..] == b.params[1..]
            && a.ret == b.ret
    }

    /// The required methods of `proto` that `class` lacks (or has with another signature).
    pub(super) fn missing_methods(&self, class: &str, proto: &str) -> Vec<String> {
        let mut missing = Vec::new();
        for m in self.proto_methods(proto) {
            let pkey = format!("{proto}.{m}");
            if !self.required.contains(&pkey) {
                continue;
            }
            match self.chain_method(class, &m) {
                Some(ck) if Self::same_sig(&self.sigs[&ck], &self.sigs[&pkey]) => {}
                Some(_) => missing.push(format!("{m} (it has a different signature)")),
                None => missing.push(m),
            }
        }
        missing
    }

    /// Does the class satisfy the protocol? (By having its required methods, as in Go.)
    pub(super) fn implements(&self, class: &str, proto: &str) -> bool {
        self.is_protocol(proto) && !self.is_protocol(class) && self.missing_methods(class, proto).is_empty()
    }

    /// Sort the bases of each class into its parent class and the protocols it declares.
    pub(super) fn resolve_bases(&mut self, concrete: &mut [TypeDef]) -> R<()> {
        for td in concrete.iter_mut() {
            let (mut parent, mut traits) = (None, Vec::new());
            let bases = td.bases.clone();
            for b in &bases {
                // `Base[i64]`: an instance of a generic class.
                let b = &match parse_ty(b, &HashSet::new()) {
                    Some(Ty::App(base, args)) => self.instantiate_type(&base, &args, td.line)?,
                    _ => b.clone(),
                };
                match self.types.get(b).map(|t| &t.kind) {
                    Some(TypeKind::Protocol(_)) => traits.push(b.clone()),
                    Some(TypeKind::Struct(_)) if parent.is_none() => parent = Some(b.clone()),
                    Some(TypeKind::Struct(_)) => {
                        return Err(format!("line {}: a class can have only one base class (the others must be protocols)", td.line))
                    }
                    Some(TypeKind::Enum(_)) => return Err(format!("line {}: '{}' cannot inherit from the enum '{b}'", td.line, td.name)),
                    None => return Err(format!("line {}: the base '{b}' of '{}' is not defined", td.line, td.name)),
                }
            }
            td.parent = parent.clone();
            td.traits = traits.clone();
            let entry = self.types.get_mut(&td.name).unwrap();
            entry.parent = parent;
            entry.traits = traits;
        }
        Ok(())
    }

    /// A class that declares a protocol must really implement it.
    pub(super) fn check_declared_traits(&self) -> R<()> {
        let mut names: Vec<&String> = self.types.keys().collect();
        names.sort();
        for n in names {
            for tr in &self.types[n].traits {
                let missing = self.missing_methods(n, tr);
                if !missing.is_empty() {
                    return Err(format!("line {}: {n} does not implement {tr}: missing {}", self.types[n].line, missing.join(", ")));
                }
            }
        }
        Ok(())
    }

    /// `T: Trait` bounds: every type argument must implement its protocols.
    pub(super) fn check_bounds(&self, bounds: &[(String, Vec<String>)], generics: &[String], args: &[Ty], what: &str, line: usize) -> R<()> {
        for (param, traits) in bounds {
            let Some(i) = generics.iter().position(|g| g == param) else { continue };
            for tr in traits {
                if !self.is_protocol(tr) {
                    return Err(format!("line {line}: the bound '{tr}' on {param} is not a protocol"));
                }
                let ok = matches!(&args[i], Ty::Named(c) if c == tr || self.implements(c, tr));
                if !ok {
                    let why = match &args[i] {
                        Ty::Named(c) if self.types.contains_key(c) => format!(": missing {}", self.missing_methods(c, tr).join(", ")),
                        _ => " (only classes can implement a protocol)".to_string(),
                    };
                    return Err(format!("line {line}: {what}: {param} = {} does not implement {tr}{why}", args[i]));
                }
            }
        }
        Ok(())
    }

    /// The function a class's method table holds for protocol method `m`: the class's own method
    /// if it has one with the right signature, otherwise the protocol's default.
    fn itable_sym(&self, class: &str, proto: &str, m: &str) -> String {
        let pkey = format!("{proto}.{m}");
        if let Some(ck) = self.chain_method(class, m) {
            if Self::same_sig(&self.sigs[&ck], &self.sigs[&pkey]) {
                return self.sigs[&ck].sym.clone();
            }
        }
        self.sigs[&pkey].sym.clone()
    }

    pub(super) fn method_sig(&self, tn: &str, m: &str) -> Option<Sig> {
        self.find_method(tn, m).map(|k| self.sigs[&k].clone())
    }

    /// The `Owner.name` key of a property getter (or setter) visible from class `tn`.
    pub(super) fn find_prop(&self, tn: &str, name: &str, setter: bool) -> Option<String> {
        let mut c = tn.to_string();
        loop {
            let key = format!("{c}.{name}");
            let set = if setter { &self.prop_setters } else { &self.prop_getters };
            if set.contains(&key) {
                return Some(key);
            }
            c = self.types.get(&c)?.parent.clone()?;
        }
    }

    pub(super) fn is_subclass(&self, sub: &str, sup: &str) -> bool {
        let mut c = sub;
        loop {
            if c == sup {
                return true;
            }
            match self.types.get(c).and_then(|t| t.parent.as_deref()) {
                Some(p) => c = p,
                None => return false,
            }
        }
    }

    /// Can a value of type `got` be used where `want` is expected? Same type, or a subclass.
    pub(super) fn compatible(&self, got: &Ty, want: &Ty) -> bool {
        got == want
            || (self.runtime && matches!((got, want), (Ty::Int(_), Ty::Int(_)))) // runtime code: integers and pointers mix
            || matches!((got, want), (Ty::Named(g), Ty::Named(w)) if self.is_subclass(g, w) || self.implements(g, w))
    }

    /// Lay out each class's fields (parent's first, so a subclass object works as its parent),
    /// and settle the fields a class with `__init__` creates.
    pub(super) fn prepare_classes(&mut self, funcs: &[Func]) -> R<()> {
        for cname in self.topo.clone() {
            if let Some(p) = self.types[&cname].parent.clone() {
                let (pfields, pdefs) = match &self.types[&p].kind {
                    TypeKind::Struct(f) => (f.clone(), self.types[&p].defaults.clone()),
                    TypeKind::Enum(_) | TypeKind::Protocol(_) => unreachable!("checked in check_hierarchy"),
                };
                let td = self.types.get_mut(&cname).unwrap();
                let TypeKind::Struct(own) = &td.kind else { continue };
                if let Some((n, _)) = own.iter().find(|(n, _)| pfields.iter().any(|f| f.0 == *n)) {
                    return Err(format!("line {}: field '{n}' is already defined in {p}", td.line));
                }
                let mut own_defs = td.defaults.clone();
                own_defs.resize(own.len(), None);
                let mut full = pfields.clone();
                full.extend(own.iter().cloned());
                let mut defs = pdefs;
                defs.resize(pfields.len(), None);
                defs.extend(own_defs);
                let mut seen_default = false;
                for (i, d) in defs.iter().enumerate() {
                    if d.is_some() {
                        seen_default = true;
                    } else if seen_default {
                        return Err(format!("line {}: field '{}' without a default follows one with a default", td.line, full[i].0));
                    }
                }
                td.kind = TypeKind::Struct(full);
                td.defaults = defs;
            }
            if let Some(f) = funcs.iter().find(|f| f.name == format!("{cname}.__init__")) {
                self.infer_init(&cname, f)?;
            }
            self.prepared.insert(cname.clone());
        }
        for key in self.prop_getters.iter().chain(self.prop_setters.iter()) {
            let (owner, name) = key.split_once('.').unwrap();
            if self.struct_fields(owner).is_some_and(|fs| fs.iter().any(|f| f.0 == name)) {
                return Err(format!("the property {key} has the same name as a field"));
            }
        }
        Ok(())
    }

    /// Fields of a class with an `__init__` come from its annotations and from the `self.x = ...`
    /// assignments at the top level of `__init__` (the type of `self.x = param` is the parameter's;
    /// otherwise write `self.x: T = ...`). Every field must be assigned there, or by a top-level
    /// `super().__init__(...)` for the parent's fields.
    pub(super) fn infer_init(&mut self, owner: &str, f: &Func) -> R<()> {
        if self.struct_fields(owner).is_none() {
            return Err(format!("line {}: an enum cannot have __init__; build values with Enum.Variant(...)", f.line));
        }
        let params: HashMap<String, Ty> = f.params.iter().skip(1).map(|(n, t)| (n.clone(), split_ref(t).1)).collect();
        let mut assigned: HashSet<String> = HashSet::new();
        let calls_super_init = f.body.iter().any(|s| {
            matches!(s, Stmt::Expr(Expr::Method(r, m, _, _))
                if m == "__init__" && matches!(&**r, Expr::Call(n, a, _) if n == "super" && a.is_empty()))
        });
        if let (true, Some(p)) = (calls_super_init, self.types[owner].parent.clone()) {
            assigned.extend(self.struct_fields(&p).unwrap().into_iter().map(|x| x.0));
        }
        for s in &f.body {
            let (field, ty, line) = match s {
                Stmt::FieldAssign(Expr::Var(n, _), field, value, line) if n == "self" => {
                    let known = self.struct_fields(owner).and_then(|fs| fs.into_iter().find(|x| x.0 == *field).map(|x| x.1));
                    let ty = match known.or_else(|| self.infer_field_ty(value, owner, &params)) {
                        Some(t) => t,
                        None => {
                            return Err(format!("line {line}: cannot tell the type of field '{field}'; write self.{field}: T = ..."))
                        }
                    };
                    (field.clone(), ty, *line)
                }
                Stmt::FieldInit(field, ty, _, line) => (field.clone(), self.resolve_ty(ty, *line)?, *line),
                _ => continue,
            };
            self.check_type(&ty, line)?;
            assigned.insert(field.clone());
            let td = self.types.get_mut(owner).unwrap();
            let TypeKind::Struct(fields) = &mut td.kind else { unreachable!() };
            match fields.iter().find(|x| x.0 == field) {
                Some(x) if x.1 != ty => return Err(format!("line {line}: field '{field}' is {}, not {ty}", x.1)),
                Some(_) => {}
                None => {
                    fields.push((field.clone(), ty));
                    td.defaults.resize(fields.len(), None);
                }
            }
        }
        for (name, _) in self.struct_fields(owner).unwrap() {
            if !assigned.contains(&name) {
                return Err(format!("line {}: field '{name}' is not assigned at the top level of {owner}.__init__", f.line));
            }
        }
        Ok(())
    }

    /// Virtual methods: each class's vtable starts with its parent's, an override keeps its slot.
    pub(super) fn build_vtables(&mut self, funcs: &[Func]) -> R<()> {
        for cname in self.topo.clone() {
            // An instance of a generic class built its own table when it was instantiated.
            if self.types[&cname].origin.is_some() && self.vt_layout.contains_key(&cname) {
                continue;
            }
            self.build_vtable_for(&cname, funcs)?;
        }
        Ok(())
    }

    pub(super) fn build_vtable_for(&mut self, cname: &str, funcs: &[Func]) -> R<()> {
        let cname = cname.to_string();
        {
            let parent = self.types[&cname].parent.clone();
            let mut layout = parent.as_ref().map(|p| self.vt_layout[p].clone()).unwrap_or_default();
            for f in funcs {
                let Some(m) = f.name.strip_prefix(&format!("{cname}.")) else { continue };
                let instance = f.params.first().is_some_and(|p| p.0 == "self");
                if m.starts_with("__") || !f.decorators.is_empty() || !instance {
                    continue;
                }
                if let Some(pkey) = parent.as_ref().and_then(|p| self.find_method(p, m)) {
                    let (ps, cs) = (&self.sigs[&pkey], &self.sigs[&format!("{cname}.{m}")]);
                    let same = ps.params.len() == cs.params.len()
                        && split_ref(&ps.params[0]).0 == split_ref(&cs.params[0]).0
                        && ps.params[1..] == cs.params[1..]
                        && ps.ret == cs.ret;
                    if !same {
                        return Err(format!("line {}: {cname}.{m} overrides {pkey} with a different signature", f.line));
                    }
                }
                if !layout.iter().any(|x| x == m) {
                    layout.push(m.to_string());
                }
            }
            self.vt_layout.insert(cname, layout);
        }
        Ok(())
    }

    /// The type of the right-hand side of `self.x = value`, when it is obvious.
    fn infer_field_ty(&self, e: &Expr, owner: &str, params: &HashMap<String, Ty>) -> Option<Ty> {
        let go = |x: &Expr| self.infer_field_ty(x, owner, params);
        match e {
            Expr::Int(_) => Some(Ty::INT),
            Expr::Float(_) => Some(Ty::Float),
            Expr::Bool(_) => Some(Ty::Bool),
            Expr::Str(_) => Some(Ty::Str),
            Expr::Var(n, _) => params.get(n).cloned(),
            Expr::Neg(x, _) | Expr::Compl(x, _) => go(x),
            Expr::Not(..) | Expr::Logic(..) => Some(Ty::Bool),
            Expr::Bin(op, a, b, _) => match op {
                Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::In | Op::NotIn => Some(Ty::Bool),
                _ if is_literal_expr(a) => go(b).or_else(|| go(a)),
                _ => go(a),
            },
            Expr::List(v, _) => v.first().and_then(go).map(|t| Ty::List(Box::new(t))),
            Expr::Tuple(v, _) => v.iter().map(go).collect::<Option<Vec<_>>>().map(Ty::Tuple),
            Expr::FString(..) => Some(Ty::Str),
            Expr::Field(o, f, _) => match &**o {
                Expr::Var(n, _) if n == "self" => {
                    self.struct_fields(owner)?.into_iter().find(|x| x.0 == *f).map(|x| x.1)
                }
                Expr::Var(n, _) if self.types.contains_key(n) => Some(Ty::Named(n.clone())),
                _ => None,
            },
            Expr::Method(o, m, _, _) => match &**o {
                Expr::Var(n, _) if self.types.contains_key(n) => match self.method_sig(n, m) {
                    Some(s) => s.ret,
                    None => Some(Ty::Named(n.clone())),
                },
                _ => None,
            },
            Expr::Call(n, _, _) => {
                if self.types.contains_key(n) {
                    Some(Ty::Named(n.clone()))
                } else if let Some(t) = IntTy::from_name(n) {
                    Some(Ty::Int(t))
                } else {
                    match n.as_str() {
                        "float" | "f64" => Some(Ty::Float),
                        "str" => Some(Ty::Str),
                        "len" => Some(Ty::INT),
                        _ => self.sigs.get(n).and_then(|s| s.ret.clone()),
                    }
                }
            }
            _ => None,
        }
    }

    /// Every type named in `t` must exist.
    pub(super) fn check_type(&self, t: &Ty, line: usize) -> R<()> {
        match t {
            Ty::Named(n) if n == "ptr" => Err(format!("line {line}: the type 'ptr' is only for the runtime's own sources")),
            Ty::Named(n) if !self.types.contains_key(n) => Err(format!("line {line}: unknown type '{n}'")),
            Ty::List(e) | Ty::Ref(e) | Ty::MutRef(e) => self.check_type(e, line),
            Ty::Dict(k, v) => {
                self.check_type(k, line)?;
                self.check_type(v, line)?;
                if !dict::hashable(k) {
                    return Err(format!("line {line}: dict keys must be integers, bools or strings, not {k}"));
                }
                Ok(())
            }
            Ty::Tuple(ts) => ts.iter().try_for_each(|t| self.check_type(t, line)),
            _ => Ok(()),
        }
    }

    pub(super) fn struct_fields(&self, name: &str) -> Option<Vec<(String, Ty)>> {
        match &self.types.get(name)?.kind {
            TypeKind::Struct(f) => Some(f.clone()),
            TypeKind::Enum(_) | TypeKind::Protocol(_) => None,
        }
    }

    /// (index, payload types) of an enum variant.
    fn variant_info(&self, ty: &str, variant: &str) -> Option<(usize, Vec<Ty>)> {
        match &self.types.get(ty)?.kind {
            TypeKind::Enum(vs) => vs.iter().position(|(n, _)| n == variant).map(|i| (i, vs[i].1.clone())),
            TypeKind::Struct(_) | TypeKind::Protocol(_) => None,
        }
    }

    /// The `.rodata`-like data for every type descriptor (and the immortal unit variants).
    pub(super) fn descriptor_text(&mut self) -> String {
        let mut out = String::from(".section .data.rel.ro,\"aw\"\n.balign 8\n");
        let mut names: Vec<String> = self.types.keys().cloned().collect();
        names.sort();
        for tn in names {
            let td = self.types[&tn].clone();
            let tl = mangle(&tn);
            let nm = self.str_lit(&crate::modules::display_name(&tn));
            if matches!(td.kind, TypeKind::Protocol(_)) {
                // A protocol's descriptor is only an identity to look method tables up by.
                let _ = writeln!(out, ".LD_{tl}:\n    .quad .LC{nm}+24, 5, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0");
                continue;
            }
            // (variant name, field names when it has them, payload types)
            let (kind, variants): (i64, Vec<VariantRow>) = match &td.kind {
                TypeKind::Struct(fields) => {
                    (3, vec![(tn.clone(), Some(fields.iter().map(|f| f.0.clone()).collect()), fields.iter().map(|f| f.1.clone()).collect())])
                }
                TypeKind::Enum(vs) => (4, vs.iter().map(|(n, t)| (n.clone(), None, t.clone())).collect()),
                TypeKind::Protocol(_) => unreachable!("handled above"),
            };
            // Special methods the runtime may call (printing, ==, destruction).
            let parent = td.parent.as_ref().map_or("0".to_string(), |p| format!(".LD_{}", mangle(p)));
            let hook = |g: &Self, m: &str| g.method_sig(&tn, m).map_or("0".to_string(), |s| s.sym);
            let (h_str, h_repr, h_eq, h_del) = (hook(self, "__str__"), hook(self, "__repr__"), hook(self, "__eq__"), hook(self, "__del__"));
            let h_copy = hook(self, "__copy__");
            let h_init = hook(self, "__init__");
            let _ = writeln!(
                out,
                ".LD_{tl}:\n    .quad .LC{nm}+24, {kind}, {}, .LV_{tl}, {h_str}, {h_repr}, {h_eq}, {h_del}, {parent}, .LVT_{tl}, .LIL_{tl}, {h_copy}, {h_init}",
                variants.len()
            );
            // The vtable: this class's implementation of each virtual method, by slot.
            let _ = writeln!(out, ".LVT_{tl}:");
            for m in self.vt_layout.get(&tn).cloned().unwrap_or_default() {
                let sym = self.method_sig(&tn, &m).map(|s| s.sym).unwrap_or_default();
                let _ = writeln!(out, "    .quad {sym}");
            }
            // The protocols this class implements, each with its table of method implementations.
            let protos: Vec<String> = {
                let mut v: Vec<String> = self.types.iter().filter(|(_, t)| matches!(t.kind, TypeKind::Protocol(_))).map(|(n, _)| n.clone()).collect();
                v.sort();
                v
            };
            let implemented: Vec<String> = protos.into_iter().filter(|p| self.implements(&tn, p)).collect();
            for p in &implemented {
                let pl = mangle(p);
                let _ = writeln!(out, ".LIT_{tl}_{pl}:");
                for m in self.proto_methods(p) {
                    let _ = writeln!(out, "    .quad {}", self.itable_sym(&tn, p, &m));
                }
            }
            let _ = writeln!(out, ".LIL_{tl}:");
            for p in &implemented {
                let _ = writeln!(out, "    .quad .LD_{}, .LIT_{tl}_{}", mangle(p), mangle(p));
            }
            let _ = writeln!(out, "    .quad 0, 0");
            let _ = writeln!(out, ".LV_{tl}:");
            for (i, (vn, fnames, tys)) in variants.iter().enumerate() {
                let vnm = self.str_lit(vn);
                let fl = if fnames.is_some() { format!(".LFN_{tl}_{i}") } else { "0".to_string() };
                let _ = writeln!(out, "    .quad .LC{vnm}+24, {}, {fl}, .LT_{tl}_{i}", tys.len());
            }
            for (i, (_, fnames, tys)) in variants.iter().enumerate() {
                let _ = writeln!(out, ".LT_{tl}_{i}:");
                for t in tys {
                    let _ = writeln!(out, "    .quad {}", t.tag());
                }
                if let Some(fnames) = fnames {
                    let _ = writeln!(out, ".LFN_{tl}_{i}:");
                    for f in fnames {
                        let fi = self.str_lit(f);
                        let _ = writeln!(out, "    .quad .LC{fi}+24");
                    }
                }
            }
            if kind == 4 {
                for (i, (_, _, tys)) in variants.iter().enumerate() {
                    if tys.is_empty() {
                        let _ = writeln!(out, ".LU_{tl}_{i}:\n    .quad -1, 4, .LD_{tl}, {i}");
                    }
                }
            }
        }
        out.push_str(".text\n");
        out
    }

    /// Build an object from `n` owned words already pushed on the stack (first field pushed first).
    pub(super) fn emit_obj_new(&mut self, tn: &str, variant: usize, n: usize) {
        self.emit(&format!("lea rdi, [rip + .LD_{}]", mangle(tn)));
        self.emit(&format!("mov rsi, {variant}"));
        self.emit(&format!("mov rdx, {n}"));
        self.emit("mov rcx, rsp");
        self.call("rt_obj_from_rev");
        if n > 0 {
            self.emit(&format!("add rsp, {}", 8 * n));
            self.depth -= n;
        }
    }

    /// Lower each argument (it moves into the object) and push it.
    fn push_payload(&mut self, what: &str, args: &[&Expr], tys: &[Ty], line: usize) -> R<Vec<usize>> {
        let mut held = Vec::new();
        if args.len() != tys.len() {
            return Err(format!("line {line}: {what} takes {} value(s), got {}", tys.len(), args.len()));
        }
        for (a, want) in args.iter().zip(tys) {
            let a: &Expr = a;
            let got = self.expr_hint(a, Some(want))?;
            if !self.compatible(&got, want) {
                return Err(format!("line {line}: {what} expects {want}, got {got}"));
            }
            held.extend(self.hold_owned(want));
            self.emit("push rax");
            self.depth += 1;
        }
        Ok(held)
    }

    /// `Point(1.0, 2.0)`
    pub(super) fn construct_struct(&mut self, name: &str, args: &[Expr], line: usize) -> R<Ty> {
        let Some(fields) = self.struct_fields(name) else {
            if self.is_protocol(name) {
                return Err(format!("line {line}: '{name}' is a protocol and cannot be created; make a class that implements it"));
            }
            return Err(format!("line {line}: '{name}' is an enum: build a value with {name}.Variant(...)"));
        };
        if let Some(init_key) = self.find_method(name, "__init__") {
            let sig = self.sigs[&init_key].clone();
            // Allocate the instance with every field empty, then let __init__ fill it in.
            self.emit(&format!("lea rdi, [rip + .LD_{}]", mangle(name)));
            self.emit("mov rsi, 0");
            self.emit(&format!("mov rdx, {}", fields.len()));
            self.call("rt_obj_new");
            let id = self.label();
            let slot_name = format!("$new{id}");
            let slot = self.hidden_ty(slot_name.clone(), Ty::Named(name.to_string()), Kind::Owned);
            self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
            let this = Expr::Var(slot_name, line);
            let mut all: Vec<&Expr> = vec![&this];
            all.extend(args.iter());
            self.call_sig(&sig, &init_key, &all, line)?;
            self.emit(&format!("mov rax, {}", Self::slot_addr(slot)));
            self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(slot)));
            return Ok(Ty::Named(name.to_string()));
        }
        let tys: Vec<Ty> = fields.iter().map(|f| f.1.clone()).collect();
        let names: Vec<String> = fields.iter().map(|f| f.0.clone()).collect();
        let mut defaults = self.types[name].defaults.clone();
        defaults.resize(names.len(), None);
        let refs: Vec<&Expr> = args.iter().collect();
        let bound = self.bind_args(name, &names, &defaults, &refs, line)?;
        let held = self.push_payload(&format!("{name}()"), &bound, &tys, line)?;
        self.emit_obj_new(name, 0, tys.len());
        self.release_held(&held);
        Ok(Ty::Named(name.to_string()))
    }

    /// `Shape.Circle(2.0)` (payload) or `Shape.Empty` (`args` is None).
    pub(super) fn construct_variant(&mut self, tn: &str, variant: &str, args: Option<&[Expr]>, line: usize) -> R<Ty> {
        let Some((idx, tys)) = self.variant_info(tn, variant) else {
            let what = if self.struct_fields(tn).is_some() { "a class, not an enum" } else { "no such variant" };
            return Err(format!("line {line}: {tn}.{variant}: {what}"));
        };
        match args {
            None if tys.is_empty() => {
                self.emit(&format!("lea rax, [rip + .LU_{}_{idx}]", mangle(tn)));
            }
            None => return Err(format!("line {line}: {tn}.{variant} carries {} value(s); write {tn}.{variant}(...)", tys.len())),
            Some(a) => {
                let refs: Vec<&Expr> = a.iter().collect();
                let held = self.push_payload(&format!("{tn}.{variant}"), &refs, &tys, line)?;
                if tys.is_empty() {
                    self.emit(&format!("lea rax, [rip + .LU_{}_{idx}]", mangle(tn)));
                } else {
                    self.emit_obj_new(tn, idx, tys.len());
                }
                self.release_held(&held);
            }
        }
        Ok(Ty::Named(tn.to_string()))
    }

    /// `a + b`, `a < b`, `2.0 * v`, `x in c`, `a != b`: call the class's special method when the
    /// operands call for one. lhs is in rax, rhs in rcx (heap operands are borrowed pointers).
    pub(super) fn try_overload(&mut self, op: Op, lt: &Ty, rt: &Ty) -> Option<Ty> {
        if matches!(op, Op::In | Op::NotIn) {
            let Ty::Named(tn) = rt else { return None };
            let sig = self.method_sig(tn, "__contains__")?;
            if !self.compatible(lt, &split_ref(&sig.params[1]).1) {
                return None;
            }
            self.emit("mov rdi, rcx");
            self.emit("mov rsi, rax");
            self.call(&sig.sym);
            if op == Op::NotIn {
                self.emit("xor rax, 1");
            }
            return Some(Ty::Bool);
        }
        let (fwd, refl) = op_special(op)?;
        if let Ty::Named(tn) = lt {
            if let Some(sig) = self.method_sig(tn, fwd) {
                if self.compatible(rt, &split_ref(&sig.params[1]).1) {
                    self.emit("mov rdi, rax");
                    self.emit("mov rsi, rcx");
                    self.call(&sig.sym);
                    return sig.ret;
                }
            }
        }
        if let (Some(r), Ty::Named(tn)) = (refl, rt) {
            if let Some(sig) = self.method_sig(tn, r) {
                if self.compatible(lt, &split_ref(&sig.params[1]).1) {
                    self.emit("mov rdi, rcx");
                    self.emit("mov rsi, rax");
                    self.call(&sig.sym);
                    return sig.ret;
                }
            }
        }
        None
    }

    /// Does `inner` have a class type that defines `special`?
    pub(super) fn unary_overload_possible(&mut self, inner: &Expr, special: &str) -> bool {
        matches!(self.type_of(inner), Ok(Ty::Named(tn)) if self.find_method(&tn, special).is_some())
    }

    /// The address of a variable, list item or field holding a plain value (an integer, float or
    /// bool), left in rax: what a `mut[i64]`-style parameter receives. Returns the value's type.
    pub(super) fn place_addr(&mut self, e: &Expr, line: usize) -> R<Ty> {
        self.require_mut_place(e, line)?;
        match e {
            Expr::Var(name, vline) => {
                if let Some(v) = self.vars.get(name).cloned() {
                    match v.kind {
                        Kind::Owned => self.emit(&format!("lea rax, {}", Self::slot_addr(v.slot))),
                        Kind::MutRef => self.emit(&format!("mov rax, {}", Self::slot_addr(v.slot))), // forward the address
                        Kind::Ref => unreachable!("rejected by require_mut_place"),
                    }
                    Ok(v.ty)
                } else if let Some(ty) = self.globals.get(name).cloned() {
                    self.emit(&format!("lea rax, [rip + {}]", Self::global_sym(name)));
                    Ok(ty)
                } else {
                    Err(format!("line {vline}: unknown variable '{name}'"))
                }
            }
            Expr::Index(obj, idx, iline) => {
                let ot = self.expr_ref(obj)?;
                let Ty::List(elem) = &ot else {
                    return Err(format!("line {iline}: only a list item can be passed as mut[...], not an item of a {ot}"));
                };
                if elem.is_heap() {
                    return Err(format!("line {iline}: this list holds {elem}, which is passed by pointer already: use a mut[{elem}] on the list itself"));
                }
                self.emit("push rax");
                self.depth += 1;
                self.int_operand(idx, "index", *iline)?;
                self.emit("mov rsi, rax");
                self.emit("pop rdi");
                self.depth -= 1;
                self.emit(&format!("mov rdx, {}", iline % 1_000_000));
                self.call("rt_list_addr");
                Ok((**elem).clone())
            }
            Expr::Field(obj, fname, fline) => {
                let ot = self.expr_ref(obj)?;
                let Ty::Named(tn) = &ot else {
                    return Err(format!("line {fline}: a {ot} has no field '{fname}'"));
                };
                let Some(fields) = self.struct_fields(tn) else {
                    return Err(format!("line {fline}: '{tn}' has no fields"));
                };
                let Some(i) = fields.iter().position(|f| f.0 == *fname) else {
                    return Err(format!("line {fline}: {tn} has no field '{fname}'"));
                };
                self.require_field_access(tn, fname, *fline)?;
                self.emit(&format!("lea rax, [rax + {}]", FIELDS + 8 * i));
                Ok(fields[i].1.clone())
            }
            _ => Err(format!("line {line}: only a variable, a list item or a field can be passed as a mut[...] argument")),
        }
    }

    /// `-x` and `~x` on a class with `__neg__` / `__invert__`.
    pub(super) fn unary_overload(&mut self, inner: &Expr, special: &str) -> R<Option<Ty>> {
        let Ty::Named(tn) = self.type_of(inner)? else { return Ok(None) };
        let Some(sig) = self.method_sig(&tn, special) else { return Ok(None) };
        self.expr_ref(inner)?;
        self.emit("mov rdi, rax");
        self.call(&sig.sym);
        Ok(sig.ret)
    }

    /// `value.try_()`: for a `Result` or `Option` value, give its payload if it is `Ok`/`Some`, and
    /// otherwise return early from the current function with the `Err` (or `Nothing`). The
    /// function must return the same kind of value (with the same error type).
    pub(super) fn try_expr(&mut self, recv: &Expr, line: usize) -> R<(Ty, Own)> {
        let rty = self.type_of(recv)?;
        let origin = |g: &Self, t: &Ty| match t {
            Ty::Named(n) => g.types.get(n).and_then(|d| d.origin.as_ref()).map(|o| o.0.clone()),
            _ => None,
        };
        let base = origin(self, &rty).filter(|b| b == "Result" || b == "Option");
        let (Some(base), Ty::Named(tn)) = (base, &rty) else {
            return Err(format!("line {line}: try_() works on Option and Result values, not on a {rty}"));
        };
        let (ok_name, fail_name) = if base == "Result" { ("Ok", "Err") } else { ("Some", "Nothing") };
        let fret = match self.cur.ret.clone() {
            Some(t) if origin(self, &t).as_deref() == Some(base.as_str()) => t,
            _ => return Err(format!("line {line}: try_() needs the function to return a {base}")),
        };
        let Ty::Named(fret_name) = &fret else { unreachable!() };
        let (ok_idx, ok_tys) = self.variant_info(tn, ok_name).expect("prelude variant");
        let (fail_idx, fail_tys) = self.variant_info(tn, fail_name).expect("prelude variant");
        let _ = ok_idx;
        if base == "Result" {
            let (_, ret_fail) = self.variant_info(fret_name, "Err").expect("prelude variant");
            if ret_fail != fail_tys {
                return Err(format!(
                    "line {line}: try_() passes the error on, so the function must return an error of the same type ({} vs {})",
                    fail_tys[0], ret_fail[0]
                ));
            }
        }
        // The operand becomes a value we own, in a slot that is dropped with the function's locals.
        self.expr_hint(recv, None)?;
        let id = self.label();
        let slot = self.hidden_ty(format!("$try{id}"), rty.clone(), Kind::Owned);
        let at = Self::slot_addr(slot);
        self.emit(&format!("mov {at}, rax"));
        self.emit(&format!("cmp qword ptr [rax + {VARIANT}], {fail_idx}"));
        self.emit(&format!("jne .Ltryok{id}"));
        // The failure path: build this function's own Err(e) / Nothing and leave.
        if base == "Result" {
            self.emit(&format!("mov rax, {at}"));
            self.emit(&format!("mov rcx, [rax + {FIELDS}]"));
            self.emit(&format!("mov qword ptr [rax + {FIELDS}], 0")); // the error moves out
            self.emit("push rcx");
            self.depth += 1;
            let (err_idx, _) = self.variant_info(fret_name, "Err").expect("prelude variant");
            self.emit_obj_new(fret_name, err_idx, 1);
        } else {
            self.construct_variant(fret_name, "Nothing", None, line)?;
        }
        self.flush_temps(true);
        let sym = self.cur.sym.clone();
        self.emit(&format!("jmp .Lret_{sym}"));
        self.place(&format!(".Ltryok{id}"));
        // The success path: the payload moves out of the Ok/Some.
        let [payload] = ok_tys.as_slice() else {
            return Err(format!("line {line}: try_() needs a variant with exactly one value"));
        };
        // The empty Ok/Some shell is freed here, not at the function's exit: the slot is overwritten the
        // next time this code runs (in a loop), so a shell left in it would leak every time but the last.
        self.emit(&format!("mov rax, {at}"));
        self.emit(&format!("mov rcx, [rax + {FIELDS}]"));
        self.emit(&format!("mov qword ptr [rax + {FIELDS}], 0"));
        self.emit("push rcx");
        self.depth += 1;
        self.drop_rax();
        self.emit(&format!("mov qword ptr {at}, 0"));
        self.emit("pop rax");
        self.depth -= 1;
        let own = if payload.is_heap() { Own::Owned } else { Own::Value };
        Ok((payload.clone(), own))
    }

    /// `cls(args)` in a classmethod of `owner`: build an instance of the class the method was called
    /// on (its descriptor is in the hidden `$cls`) and run that class's own `__init__`.
    pub(super) fn construct_dynamic(&mut self, owner: &str, args: &[Expr], line: usize) -> R<Ty> {
        let key = self.find_method(owner, "__init__").expect("checked by the caller");
        let mut sig = self.sigs[&key].clone();
        sig.init_call = true;
        let cls_slot = self.vars["$cls"].slot;
        self.emit(&format!("mov rdi, {}", Self::slot_addr(cls_slot)));
        self.call("rt_obj_new_dyn");
        let id = self.label();
        let slot_name = format!("$new{id}");
        let slot = self.hidden_ty(slot_name.clone(), Ty::Named(owner.to_string()), Kind::Owned);
        self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        let this = Expr::Var(slot_name, line);
        let mut all: Vec<&Expr> = vec![&this];
        all.extend(args.iter());
        self.call_sig(&sig, &key, &all, line)?;
        self.emit(&format!("mov rax, {}", Self::slot_addr(slot)));
        self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(slot)));
        Ok(Ty::Named(owner.to_string()))
    }

    /// `obj.field`: a copy for plain fields, a borrow for heap fields (they cannot be moved out).
    pub(super) fn field_expr(&mut self, obj: &Expr, name: &str, line: usize, hint: Option<&Ty>) -> R<(Ty, Own)> {
        if let Expr::Var(tn, _) = obj {
            let head = match self.generic_type_head(tn, name, None, hint, line)? {
                Some(inst) => Some(inst),
                None if self.is_type_name(tn) => Some(self.type_name_of(tn)),
                None => None,
            };
            if let Some(tn) = head {
                let t = self.construct_variant(&tn, name, None, line)?;
                return Ok((t, Own::Owned)); // immortal
            }
        }
        if let Ty::Named(tn) = self.type_of(obj)? {
            if let Some(key) = self.find_prop(&tn, name, false) {
                // A @property reads like a field but runs its method.
                let sig = self.sigs[&key].clone();
                let t = self.call_sig(&sig, &key, &[obj], line)?.expect("a property returns a value");
                let own = if t.is_heap() { Own::Owned } else { Own::Value };
                return Ok((t, own));
            }
        }
        let ot = self.expr_ref(obj)?;
        let Ty::Named(tn) = &ot else {
            return Err(format!("line {line}: a {ot} has no field '{name}'"));
        };
        let Some(fields) = self.struct_fields(tn) else {
            return Err(format!("line {line}: '{tn}' is an enum and has no fields; look inside it with match"));
        };
        let Some(i) = fields.iter().position(|f| f.0 == name) else {
            return Err(format!("line {line}: {tn} has no field '{name}'"));
        };
        self.require_field_access(tn, name, line)?;
        self.emit(&format!("mov rax, [rax + {}]", FIELDS + 8 * i));
        let ty = fields[i].1.clone();
        if ty.is_heap() && self.cur.sym.ends_with("____init__") {
            // Inside __init__ a field may not have been assigned yet (null).
            let id = self.label();
            self.emit("test rax, rax");
            self.emit(&format!("jnz .Lfinit{id}"));
            self.die(&format!("field '{name}' is read before __init__ assigned it"));
            self.place(&format!(".Lfinit{id}"));
        }
        let own = if ty.is_heap() { Own::Borrowed } else { Own::Value };
        Ok((ty, own))
    }

    /// `obj.field = value`: the old value is dropped, the new one moves in.
    pub(super) fn field_assign(&mut self, obj: &Expr, name: &str, val: &Expr, line: usize) -> R<()> {
        if let Ty::Named(tn) = self.type_of(obj)? {
            if let Some(key) = self.find_prop(&tn, name, true) {
                let skey = format!("{key}__set");
                let sig = self.sigs[&skey].clone();
                self.call_sig(&sig, &skey, &[obj, val], line)?;
                return Ok(());
            }
            if self.find_prop(&tn, name, false).is_some() {
                return Err(format!("line {line}: the property '{name}' is read-only (it has no setter)"));
            }
        }
        self.require_mut_place(obj, line)?;
        let ot = self.expr_ref(obj)?;
        let Ty::Named(tn) = &ot else {
            return Err(format!("line {line}: a {ot} has no field '{name}'"));
        };
        let Some(fields) = self.struct_fields(tn) else {
            return Err(format!("line {line}: '{tn}' is an enum and has no fields"));
        };
        let Some(i) = fields.iter().position(|f| f.0 == name) else {
            return Err(format!("line {line}: {tn} has no field '{name}'"));
        };
        self.require_field_access(tn, name, line)?;
        let fty = fields[i].1.clone();
        self.emit("push rax");
        self.depth += 1;
        let got = self.expr_hint(val, Some(&fty))?;
        if !self.compatible(&got, &fty) {
            return Err(format!("line {line}: field '{name}' is {fty}, cannot assign {got}"));
        }
        self.emit("mov rdx, rax");
        self.emit("pop rdi");
        self.depth -= 1;
        let off = FIELDS + 8 * i;
        if fty.is_heap() {
            self.emit("push rdi");
            self.emit("push rdx");
            self.depth += 2;
            self.emit(&format!("mov rdi, [rdi + {off}]"));
            self.call("rt_drop");
            self.emit("pop rdx");
            self.emit("pop rdi");
            self.depth -= 2;
        }
        self.emit(&format!("mov [rdi + {off}], rdx"));
        Ok(())
    }

    // ---- match -----------------------------------------------------------------------------

    /// `match subject:` The arms are tried in order. A scrutinee that is a variable or a borrowed
    /// place is only looked at (bindings borrow); an rvalue is consumed, and bindings take the
    /// parts they name out of it.
    pub(super) fn match_stmt(&mut self, scrut: &Expr, arms: &[Arm], line: usize) -> R<()> {
        let id = self.label();
        self.push_scope(); // holds the hidden scrutinee slot
        let (ty, own) = self.lower(scrut, None)?;
        // Taken after the scrutinee is lowered: `match move(x):` moves x, and every arm starts from that.
        let before = self.moved.clone();
        let consuming = ty.is_heap() && matches!(own, Own::Owned);
        let kind = if ty.is_heap() && !consuming { Kind::Ref } else { Kind::Owned };
        let slot = self.declare_var(&format!("$m{id}"), ty.clone(), kind);
        self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
        self.flush_temps(false);
        // While arms hold borrows into the scrutinee it must not be changed or moved.
        let borrowed_root = match (&own, root_var(scrut)) {
            (Own::Place { name, .. }, _) => Some(name.clone()),
            (Own::Borrowed, Some(r)) => Some(r.to_string()),
            _ => None,
        };
        let pushed = borrowed_root.filter(|r| !self.loop_borrows.contains(r)).map(|r| self.loop_borrows.push(r)).is_some();

        let end = format!(".Lmend{id}");
        let mut finals: Vec<(HashMap<String, usize>, bool)> = Vec::new();
        for (k, arm) in arms.iter().enumerate() {
            let next = format!(".Lmnext{id}_{k}");
            self.moved = before.clone();
            self.diverged = false;
            self.push_scope(); // the arm's bindings
            let mut binds = Vec::new();
            self.pattern(&arm.pat, &ty, &Self::slot_addr(slot), &next, &mut binds, Some(Source::Whole(Self::slot_addr(slot))), arm.line)?;
            // Bind first as borrows, so a guard can look at the values but not move them.
            let mut slots = Vec::new();
            for b in &binds {
                if self.vars.contains_key(&b.name) && self.scopes.last().unwrap().contains(&b.name) {
                    return Err(format!("line {}: '{}' is bound twice in one pattern", arm.line, b.name));
                }
                let bkind = if b.ty.is_heap() { Kind::Ref } else { Kind::Owned };
                let s = self.declare_var(&b.name, b.ty.clone(), bkind);
                self.emit(&format!("mov rax, {}", b.value));
                self.emit(&format!("mov {}, rax", Self::slot_addr(s)));
                slots.push(s);
            }
            if let Some(g) = &arm.guard {
                let t = self.expr(g)?;
                if t != Ty::Bool {
                    return Err(format!("line {}: a guard must be a bool, found {t}", arm.line));
                }
                self.flush_temps(true);
                self.emit("cmp rax, 0");
                self.emit(&format!("je .Lgfail{id}_{k}"));
            }
            // The arm is chosen. When consuming, bindings now own their parts: take them out.
            if consuming {
                for (b, s) in binds.iter().zip(&slots) {
                    if !b.ty.is_heap() {
                        continue;
                    }
                    if let Some(v) = self.vars.get_mut(&b.name) {
                        v.kind = Kind::Owned;
                    }
                    self.owned_slots.push(*s);
                    self.null_source(&b.source);
                }
            }
            for s in &arm.body {
                self.stmt(s)?;
            }
            self.pop_scope();
            self.emit(&format!("jmp {end}"));
            if arm.guard.is_some() {
                // The guard said no: the bindings were only looks at the scrutinee. Clear them, since
                // when consuming they are dropped at function exit like any owned slot.
                self.place(&format!(".Lgfail{id}_{k}"));
                for (b, s) in binds.iter().zip(&slots) {
                    if consuming && b.ty.is_heap() {
                        self.emit(&format!("mov qword ptr {}, 0", Self::slot_addr(*s)));
                    }
                }
            }
            self.place(&next);
            finals.push((self.moved.clone(), self.diverged));
        }
        self.die("no match arm matched");
        self.place(&end);
        self.check_exhaustive(&ty, arms, line)?;

        // A value moved on any arm that continues is unusable afterwards.
        let mut after = HashMap::new();
        let mut all_diverge = true;
        for (m, d) in finals {
            if !d {
                all_diverge = false;
                after.extend(m);
            }
        }
        self.diverged = all_diverge && !arms.is_empty();
        self.moved = if self.diverged { before } else { after };
        if pushed {
            self.loop_borrows.pop();
        }
        self.pop_scope();
        Ok(())
    }

    /// Take a bound value out of the scrutinee: null the place it came from.
    fn null_source(&mut self, s: &Source) {
        match s {
            Source::Whole(op) => self.emit(&format!("mov qword ptr {op}, 0")),
            Source::Field(obj, off) => {
                self.emit(&format!("mov rax, {obj}"));
                self.emit(&format!("mov qword ptr [rax + {off}], 0"));
            }
            Source::Choice(sel, sources) => {
                let l = self.label();
                for (i, src) in sources.iter().enumerate() {
                    self.emit(&format!("cmp qword ptr {sel}, {i}"));
                    self.emit(&format!("jne .Lchs{l}_{i}"));
                    self.null_source(src);
                    self.place(&format!(".Lchs{l}_{i}"));
                }
            }
        }
    }

    /// Emit a test of `pat` against the value in operand `val`; jump to `fail` if it does not
    /// match, and collect the variables it binds. `source` says how to move the value out.
    #[allow(clippy::too_many_arguments)]
    fn pattern(
        &mut self,
        pat: &Pattern,
        ty: &Ty,
        val: &str,
        fail: &str,
        binds: &mut Vec<Bind>,
        source: Option<Source>,
        line: usize,
    ) -> R<()> {
        match pat {
            Pattern::Wild => {}
            Pattern::Capture(name) => {
                let source = source.unwrap_or(Source::Whole(val.to_string()));
                binds.push(Bind { name: name.clone(), ty: ty.clone(), value: val.to_string(), source });
            }
            Pattern::Int(n) => {
                let Ty::Int(t) = ty else {
                    return Err(format!("line {line}: cannot match a {ty} against the number {n}"));
                };
                if *n < t.min() || *n > t.max() {
                    return Err(format!("line {line}: the pattern {n} does not fit in {}", t.name()));
                }
                self.emit(&format!("mov rax, {val}"));
                self.emit(&format!("mov rcx, {}", *n as i64));
                self.emit("cmp rax, rcx");
                self.emit(&format!("jne {fail}"));
            }
            Pattern::Bool(b) => {
                if *ty != Ty::Bool {
                    return Err(format!("line {line}: cannot match a {ty} against {}", if *b { "True" } else { "False" }));
                }
                self.emit(&format!("cmp qword ptr {val}, {}", i32::from(*b)));
                self.emit(&format!("jne {fail}"));
            }
            Pattern::Str(s) => {
                if *ty != Ty::Str {
                    return Err(format!("line {line}: cannot match a {ty} against a string"));
                }
                let lit = self.str_lit(s);
                self.emit(&format!("mov rdi, {val}"));
                self.emit(&format!("lea rsi, [rip + .LC{lit}]"));
                self.call("rt_str_eq");
                self.emit("test rax, rax");
                self.emit(&format!("jz {fail}"));
            }
            Pattern::Variant { ty: tn, variant, subs } => {
                let tn_inst = self.pattern_type_name(tn, ty);
                let tn = &tn_inst;
                let narrowing =
                    matches!(ty, Ty::Named(s) if s != tn && variant.is_none() && (self.is_subclass(tn, s) || self.implements(tn, s)));
                if narrowing {
                    // A subclass pattern is a checked downcast: test the object's class first.
                    self.emit(&format!("mov rdi, {val}"));
                    self.emit(&format!("lea rsi, [rip + .LD_{}]", mangle(tn)));
                    self.call("rt_isinstance");
                    self.emit("test rax, rax");
                    self.emit(&format!("jz {fail}"));
                } else if *ty != Ty::Named(tn.clone()) {
                    return Err(format!("line {line}: this pattern is for {tn}, but the value is a {ty}"));
                }
                let (idx, ftys): (Option<usize>, Vec<Ty>) = match variant {
                    Some(v) => match self.variant_info(tn, v) {
                        Some((i, t)) => (Some(i), t),
                        None => return Err(format!("line {line}: {tn} has no variant '{v}'")),
                    },
                    None => match self.struct_fields(tn) {
                        Some(f) => (None, f.into_iter().map(|f| f.1).collect()),
                        None => return Err(format!("line {line}: '{tn}' is an enum: write {tn}.Variant(...)")),
                    },
                };
                if subs.len() != ftys.len() {
                    return Err(format!("line {line}: this pattern has {} part(s) but {tn} has {}", subs.len(), ftys.len()));
                }
                if let Some(i) = idx {
                    self.emit(&format!("mov rax, {val}"));
                    self.emit(&format!("cmp qword ptr [rax + {VARIANT}], {i}"));
                    self.emit(&format!("jne {fail}"));
                }
                for (i, (sub, fty)) in subs.iter().zip(&ftys).enumerate() {
                    if matches!(sub, Pattern::Wild) {
                        continue;
                    }
                    let off = FIELDS + 8 * i;
                    let tmp = self.hidden(format!("$p{}", self.labels + 1));
                    self.label();
                    let tmp_addr = Self::slot_addr(tmp);
                    self.emit(&format!("mov rax, {val}"));
                    self.emit(&format!("mov rax, [rax + {off}]"));
                    self.emit(&format!("mov {tmp_addr}, rax"));
                    self.pattern(sub, fty, &tmp_addr, fail, binds, Some(Source::Field(val.to_string(), off)), line)?;
                }
            }
            Pattern::Or(alts) => {
                // Alternatives may bind variables if every one binds the same names with the same
                // types; each bound value is copied into a shared slot once its alternative matched.
                let ok = self.label();
                let any_binds = alts.iter().any(has_capture);
                let sel = if any_binds { Some(self.hidden(format!("$orsel{ok}"))) } else { None };
                let mut shared: Vec<(String, Ty, usize)> = Vec::new();
                let mut per_alt: Vec<Vec<Bind>> = Vec::new();
                for (j, alt) in alts.iter().enumerate() {
                    let last = j + 1 == alts.len();
                    let nextalt = if last { fail.to_string() } else { format!(".Lalt{}_{j}", self.label()) };
                    let mut local: Vec<Bind> = Vec::new();
                    self.pattern(alt, ty, val, &nextalt, &mut local, None, line)?;
                    if let Some(sel) = sel {
                        let mut mine: Vec<(&str, &Ty)> = local.iter().map(|b| (b.name.as_str(), &b.ty)).collect();
                        mine.sort_by(|a, b| a.0.cmp(b.0));
                        if j == 0 {
                            for (n, t) in &mine {
                                let slot = self.hidden(format!("$orb{ok}_{n}"));
                                shared.push((n.to_string(), (*t).clone(), slot));
                            }
                            shared.sort_by(|a, b| a.0.cmp(&b.0));
                        } else if mine.len() != shared.len() || mine.iter().zip(&shared).any(|(m, s)| m.0 != s.0 || *m.1 != s.1) {
                            return Err(format!(
                                "line {line}: every alternative of an or-pattern must bind the same variables with the same types"
                            ));
                        }
                        self.emit(&format!("mov qword ptr {}, {j}", Self::slot_addr(sel)));
                        for b in &local {
                            let slot = shared.iter().find(|s| s.0 == b.name).map(|s| s.2).unwrap();
                            self.emit(&format!("mov rax, {}", b.value));
                            self.emit(&format!("mov {}, rax", Self::slot_addr(slot)));
                        }
                    }
                    per_alt.push(local);
                    self.emit(&format!("jmp .Lor{ok}"));
                    if !last {
                        self.place(&nextalt);
                    }
                }
                self.place(&format!(".Lor{ok}"));
                if let Some(sel) = sel {
                    let mut maps: Vec<HashMap<String, Bind>> =
                        per_alt.into_iter().map(|l| l.into_iter().map(|b| (b.name.clone(), b)).collect()).collect();
                    for (name, bty, slot) in shared {
                        let sources: Vec<Source> = maps.iter_mut().map(|m| m.remove(&name).unwrap().source).collect();
                        binds.push(Bind {
                            name,
                            ty: bty,
                            value: Self::slot_addr(slot),
                            source: Source::Choice(Self::slot_addr(sel), sources),
                        });
                    }
                }
            }
            Pattern::Float(x) => {
                if *ty != Ty::Float {
                    return Err(format!("line {line}: cannot match a {ty} against the float {x}"));
                }
                self.emit(&format!("mov rax, {val}"));
                self.emit(&format!("mov rcx, {}", x.to_bits() as i64));
                self.emit("movq xmm0, rax");
                self.emit("movq xmm1, rcx");
                self.emit("ucomisd xmm0, xmm1");
                self.emit(&format!("jne {fail}"));
                self.emit(&format!("jp {fail}")); // NaN matches nothing
            }
        }
        Ok(())
    }

    /// A pattern spells `Option`; the value's type is the instance `Option[i64]` of it.
    fn pattern_type_name(&self, tn: &str, ty: &Ty) -> String {
        if let Ty::Named(n) = ty {
            let from_generic = self.types.get(n).and_then(|t| t.origin.as_ref()).is_some_and(|o| o.0 == tn);
            if n == tn || from_generic {
                return n.clone();
            }
        }
        tn.to_string()
    }

    /// Does `p` match every value of type `ty`?
    fn irrefutable_for(&self, p: &Pattern, ty: &Ty) -> bool {
        match p {
            Pattern::Wild | Pattern::Capture(_) => true,
            Pattern::Or(alts) => alts.iter().any(|a| self.irrefutable_for(a, ty)),
            Pattern::Variant { ty: tn, variant: None, subs } => {
                let tn = &self.pattern_type_name(tn, ty);
                *ty == Ty::Named(tn.clone())
                    && self.struct_fields(tn).is_some_and(|fs| {
                        fs.len() == subs.len() && subs.iter().zip(&fs).all(|(s, f)| self.irrefutable_for(s, &f.1))
                    })
            }
            _ => false,
        }
    }

    /// A `match` must cover every value: the compiler checks enums, bools, and the need for a
    /// catch-all everywhere else.
    fn check_exhaustive(&self, ty: &Ty, arms: &[Arm], line: usize) -> R<()> {
        let mut pats: Vec<&Pattern> = Vec::new();
        for a in arms.iter().filter(|a| a.guard.is_none()) {
            flatten(&a.pat, &mut pats);
        }
        if pats.iter().any(|p| self.irrefutable_for(p, ty)) {
            return Ok(());
        }
        let missing: Vec<String> = match ty {
            Ty::Named(tn) => match &self.types[tn].kind {
                TypeKind::Enum(vs) => vs
                    .iter()
                    .filter(|(v, payload)| {
                        !pats.iter().any(|p| matches!(p, Pattern::Variant { variant: Some(pv), subs, .. }
                            if pv == v && subs.len() == payload.len()
                                && subs.iter().zip(payload).all(|(s, t)| self.irrefutable_for(s, t))))
                    })
                    .map(|(v, _)| format!("{tn}.{v}"))
                    .collect(),
                TypeKind::Struct(_) => vec![format!("{tn}(...)")],
                TypeKind::Protocol(_) => vec!["other values".to_string()],
            },
            Ty::Bool => [true, false]
                .into_iter()
                .filter(|b| !pats.iter().any(|p| matches!(p, Pattern::Bool(pb) if pb == b)))
                .map(|b| if b { "True" } else { "False" }.to_string())
                .collect(),
            _ => vec!["other values".to_string()],
        };
        if missing.is_empty() {
            return Ok(());
        }
        Err(format!("line {line}: non-exhaustive match: not covered: {} (add the missing cases or `case _:`)", missing.join(", ")))
    }
}

fn flatten<'a>(p: &'a Pattern, out: &mut Vec<&'a Pattern>) {
    match p {
        Pattern::Or(alts) => alts.iter().for_each(|a| flatten(a, out)),
        other => out.push(other),
    }
}

fn has_capture(p: &Pattern) -> bool {
    match p {
        Pattern::Capture(_) => true,
        Pattern::Variant { subs, .. } => subs.iter().any(has_capture),
        Pattern::Or(alts) => alts.iter().any(has_capture),
        _ => false,
    }
}
