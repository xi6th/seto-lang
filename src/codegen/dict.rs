//! `dict[K, V]`: literals, `d[k]`, `d[k] = v`, `k in d`, `len`, and the methods.
//!
//! A dict owns its keys and values. A lookup borrows the key; inserting a new key copies it; a
//! value moves in. `d[k]` gives a borrowed value (copy it with `.clone()` to keep it), and
//! `d.get(k)` / `d.pop(k)` (written in Seto in stdlib.seto) give an `Option` of an owned value.
//! `for k in d` and `for k, v in d.items()` walk a copy of the keys, in insertion order.

use super::*;

/// Dict keys are hashed by the runtime: integers, bools and strings.
pub(super) fn hashable(t: &Ty) -> bool {
    matches!(t, Ty::Int(_) | Ty::Bool | Ty::Str)
}

impl Gen {
    /// `{"a": 1, "b": 2}`; an empty `{}` needs its type from the context (`d: dict[str, i64] = {}`).
    pub(super) fn dict_literal(&mut self, items: &[(Expr, Expr)], hint: Option<&Ty>, line: usize) -> R<(Ty, Own)> {
        let (mut kt, mut vt) = match hint {
            Some(Ty::Dict(k, v)) => (Some((**k).clone()), Some((**v).clone())),
            _ => (None, None),
        };
        if kt.is_none() {
            // No expected type: take the key and value types from the first entries that have one.
            kt = items.iter().find_map(|(k, _)| self.type_of(k).ok());
            vt = items.iter().find_map(|(_, v)| self.type_of(v).ok());
        }
        let (Some(kt), Some(vt)) = (kt, vt) else {
            return Err(format!("line {line}: cannot tell the types of an empty dict; write e.g. d: dict[str, i64] = {{}}"));
        };
        if !hashable(&kt) {
            return Err(format!("line {line}: dict keys must be integers, bools or strings, not {kt}"));
        }
        for (k, v) in items {
            let got = self.expr_hint(k, Some(&kt))?; // the key moves into the dict
            if !self.compatible(&got, &kt) {
                return Err(format!("line {line}: dict keys must all be {kt}: found {got}"));
            }
            self.emit("push rax");
            self.depth += 1;
            let got = self.expr_hint(v, Some(&vt))?;
            if !self.compatible(&got, &vt) {
                return Err(format!("line {line}: dict values must all be {vt}: found {got}"));
            }
            self.emit("push rax");
            self.depth += 1;
        }
        self.emit(&format!("mov rdi, {}", items.len()));
        self.emit(&format!("mov rsi, {}", kt.tag()));
        self.emit(&format!("mov rdx, {}", vt.tag()));
        self.emit("mov rcx, rsp");
        self.call("rt_dict_from_rev");
        if !items.is_empty() {
            self.emit(&format!("add rsp, {}", 16 * items.len()));
            self.depth -= 2 * items.len();
        }
        Ok((Ty::Dict(Box::new(kt), Box::new(vt)), Own::Owned))
    }

    /// `d[key]`: a borrowed value (an error with the line number if the key is missing).
    pub(super) fn dict_index(&mut self, obj: &Expr, idx: &Expr, line: usize) -> R<(Ty, Own)> {
        let dt = self.expr_ref(obj)?;
        let Ty::Dict(k, v) = &dt else { unreachable!("checked by the caller") };
        self.emit("push rax");
        self.depth += 1;
        let got = self.expr_ref_hint(idx, Some(k))?;
        if !self.compatible(&got, k) {
            return Err(format!("line {line}: this dict has {k} keys, found a {got}"));
        }
        self.emit("mov rsi, rax");
        self.emit("pop rdi");
        self.depth -= 1;
        self.emit(&format!("mov rdx, {line}"));
        self.call("rt_dict_get");
        let own = if v.is_heap() { Own::Borrowed } else { Own::Value };
        Ok(((**v).clone(), own))
    }

    /// `d[key] = value`: the key is copied if new, the value moves in (replacing the old one).
    pub(super) fn dict_assign(&mut self, obj: &Expr, idx: &Expr, val: &Expr, line: usize) -> R<()> {
        self.require_mut_place(obj, line)?;
        let dt = self.expr_ref(obj)?;
        let Ty::Dict(k, v) = &dt else { unreachable!("checked by the caller") };
        self.emit("push rax");
        self.depth += 1;
        let got = self.expr_ref_hint(idx, Some(k))?;
        if !self.compatible(&got, k) {
            return Err(format!("line {line}: this dict has {k} keys, found a {got}"));
        }
        self.emit("push rax");
        self.depth += 1;
        let gv = self.expr_hint(val, Some(v))?;
        if !self.compatible(&gv, v) {
            return Err(format!("line {line}: this dict holds {v}, cannot store {gv}"));
        }
        self.emit("mov rdx, rax");
        self.emit("pop rsi");
        self.emit("pop rdi");
        self.depth -= 2;
        self.emit(&format!("mov rcx, {line}"));
        self.call("rt_dict_set");
        Ok(())
    }

    /// `_dict_take(d, k)` (used by `pop` in stdlib.seto): remove the entry, moving its value out.
    pub(super) fn dict_take(&mut self, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let [d, k] = args else {
            return Err(format!("line {line}: _dict_take takes a dict and a key"));
        };
        self.require_mut_place(d, line)?;
        let dt = self.expr_ref(d)?;
        let Ty::Dict(kt, vt) = &dt else {
            return Err(format!("line {line}: _dict_take needs a dict, found {dt}"));
        };
        self.emit("push rax");
        self.depth += 1;
        self.expr_ref_hint(k, Some(kt))?;
        self.emit("mov rsi, rax");
        self.emit("pop rdi");
        self.depth -= 1;
        self.emit(&format!("mov rdx, {line}"));
        self.call("rt_dict_take");
        Ok(Some((**vt).clone()))
    }

    /// Methods of a dict. `Ok(None)`: not one of them.
    pub(super) fn dict_method(
        &mut self,
        recv: &Expr,
        dt: &Ty,
        name: &str,
        args: &[Expr],
        line: usize,
    ) -> R<Option<Option<(Ty, Own)>>> {
        let Ty::Dict(k, v) = dt else { return Ok(None) };
        let refd = Ty::Ref(Box::new(dt.clone()));
        let (sym, params, ret): (&str, Vec<Ty>, Option<Ty>) = match (name, args.len()) {
            ("keys", 0) => ("rt_dict_keys", vec![refd], Some(Ty::List(k.clone()))),
            ("values", 0) => ("rt_dict_values", vec![refd], Some(Ty::List(v.clone()))),
            ("clear", 0) => ("rt_dict_clear", vec![Ty::MutRef(Box::new(dt.clone()))], None),
            ("clone" | "copy", 0) => ("rt_dict_clone", vec![refd], Some(dt.clone())),
            ("items", _) => {
                return Err(format!("line {line}: items() is only for loops: for k, v in {}.items():", "d"));
            }
            // get / pop / update are generic functions written in Seto
            ("get", 1) | ("get", 2) | ("pop", 1) | ("update", 1) => {
                let f = match (name, args.len()) {
                    ("get", 1) => "_dict_get",
                    ("get", _) => "_dict_get_or",
                    ("pop", _) => "_dict_pop",
                    _ => "_dict_update",
                };
                let mut all = vec![recv.clone()];
                all.extend(args.iter().cloned());
                let t = self.call_named(f, &all, line, None)?;
                return Ok(Some(t.map(|t| {
                    let own = if t.is_heap() { Own::Owned } else { Own::Value };
                    (t, own)
                })));
            }
            _ => return Ok(None),
        };
        let sig = Sig {
            sym: sym.to_string(),
            names: params.iter().map(|_| "_".to_string()).collect(),
            defaults: params.iter().map(|_| None).collect(),
            params,
            ret,
            vslot: None,
            islot: None,
            init_call: false,
        };
        let t = self.call_sig(&sig, name, &[recv], line)?;
        Ok(Some(t.map(|t| {
            let own = if t.is_heap() { Own::Owned } else { Own::Value };
            (t, own)
        })))
    }

    /// `k in d`, `d == e`. lhs in rax, rhs in rcx.
    pub(super) fn try_dict_binop(&mut self, op: Op, lt: &Ty, rt: &Ty) -> Option<Ty> {
        match (lt, rt, op) {
            (needle, Ty::Dict(k, _), Op::In | Op::NotIn) if self.compatible(needle, k) => {
                self.emit("mov rdi, rcx");
                self.emit("mov rsi, rax");
                self.call("rt_dict_has");
                if op == Op::NotIn {
                    self.emit("xor rax, 1");
                }
                Some(Ty::Bool)
            }
            (Ty::Dict(..), Ty::Dict(..), Op::Eq | Op::Ne) if lt == rt => {
                self.emit("mov rdi, rax");
                self.emit("mov rsi, rcx");
                self.call("rt_dict_eq");
                if op == Op::Ne {
                    self.emit("xor rax, 1");
                }
                Some(Ty::Bool)
            }
            _ => None,
        }
    }
}
