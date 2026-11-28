//! Tuples and unpacking.
//!
//! A tuple is a heap object with one owner, like every heap value: `{rc, kind, n, elements...,
//! element tags...}` (element i at byte offset 24 + 8*i; the tags only matter to the runtime, which
//! uses them to drop, clone, compare and print the elements). Building a tuple moves its elements in.
//! Unpacking an rvalue moves the elements out; unpacking something that is only borrowed (a variable,
//! a loop variable) copies plain values and borrows or clones heap values.

use super::*;

const ELEMS: usize = 24; // byte offset of the first element

impl Gen {
    /// `(a, b)`: the elements move into a new tuple.
    pub(super) fn tuple_literal(&mut self, elems: &[Expr], hint: Option<&Ty>) -> R<(Ty, Own)> {
        let hints: Vec<Option<Ty>> = match hint {
            Some(Ty::Tuple(ts)) if ts.len() == elems.len() => ts.iter().cloned().map(Some).collect(),
            _ => vec![None; elems.len()],
        };
        let mut tys = Vec::new();
        for (e, h) in elems.iter().zip(&hints) {
            let t = self.expr_hint(e, h.as_ref())?;
            tys.push(match h {
                Some(h) if self.compatible(&t, h) => h.clone(),
                _ => t,
            });
            self.emit("push rax");
            self.depth += 1;
        }
        let packed: i64 = tys.iter().enumerate().map(|(i, t)| t.tag() << (4 * i)).sum();
        self.emit(&format!("mov rdi, {}", elems.len()));
        self.emit(&format!("mov rsi, {packed}"));
        self.emit("mov rdx, rsp");
        self.call("rt_tuple_from_rev");
        self.emit(&format!("add rsp, {}", 8 * elems.len()));
        self.depth -= elems.len();
        Ok((Ty::Tuple(tys), Own::Owned))
    }

    /// `t[0]`, `t[-1]`: the index of a tuple must be a constant, so that the type is known.
    pub(super) fn tuple_index(&mut self, obj: &Expr, idx: &Expr, line: usize) -> R<(Ty, Own)> {
        let n = match idx {
            Expr::Int(n) => *n,
            Expr::Neg(inner, _) => match &**inner {
                Expr::Int(n) => -*n,
                _ => return Err(format!("line {line}: a tuple index must be a constant number")),
            },
            _ => return Err(format!("line {line}: a tuple index must be a constant number (its type depends on it)")),
        };
        let ot = self.expr_ref(obj)?;
        let Ty::Tuple(ts) = &ot else { unreachable!("checked by the caller") };
        let len = ts.len() as i128;
        let i = if n < 0 { n + len } else { n };
        if i < 0 || i >= len {
            return Err(format!("line {line}: the tuple index {n} is out of range for a {ot}"));
        }
        let i = i as usize;
        self.emit(&format!("mov rax, [rax + {}]", ELEMS + 8 * i));
        let ty = ts[i].clone();
        let own = if ty.is_heap() { Own::Borrowed } else { Own::Value };
        Ok((ty, own))
    }

    /// An independent copy of the heap value in rax (rax stays the result).
    fn emit_clone(&mut self, ty: &Ty) {
        let f = match ty {
            Ty::Str => "rt_str_clone",
            Ty::List(_) => "rt_list_clone",
            Ty::Named(_) => "rt_obj_clone",
            Ty::Tuple(_) => "rt_tuple_clone",
            _ => return,
        };
        self.emit("mov rdi, rax");
        self.call(f);
    }

    /// `a, b = value`. `borrow` is set for the hidden unpacking of `for a, b in pairs:`.
    pub(super) fn unpack_stmt(&mut self, names: &[String], e: &Expr, borrow: bool, line: usize) -> R<()> {
        // a, b = x, y   (and the swap a, b = b, a): no tuple needs to exist.
        if let (Expr::Tuple(elems, _), false) = (e, borrow) {
            if elems.len() != names.len() {
                return Err(format!("line {line}: cannot unpack {} value(s) into {} name(s)", elems.len(), names.len()));
            }
            let mut tys = Vec::new();
            for (el, name) in elems.iter().zip(names) {
                let hint = self.target_type(name);
                tys.push(self.expr_hint(el, hint.as_ref())?);
                self.emit("push rax");
                self.depth += 1;
            }
            for (name, ty) in names.iter().zip(&tys).rev() {
                self.emit("pop rax");
                self.depth -= 1;
                if name == "_" {
                    if ty.is_heap() {
                        self.drop_rax();
                    }
                } else {
                    self.store_var(name, ty.clone(), line)?;
                }
            }
            self.flush_temps(false);
            return Ok(());
        }

        let (ty, own) = self.lower(e, None)?;
        let Ty::Tuple(ts) = &ty else {
            return Err(format!("line {line}: cannot unpack a {ty}: only tuples can be unpacked"));
        };
        if ts.len() != names.len() {
            return Err(format!("line {line}: cannot unpack a {ty} into {} name(s)", names.len()));
        }
        let id = self.label();
        // Where the tuple lives while its elements are taken: owned if we consume an rvalue.
        let consuming = matches!(own, Own::Owned);
        let slot = self.hidden_ty(format!("$u{id}"), ty.clone(), if consuming { Kind::Owned } else { Kind::Ref });
        let at = Self::slot_addr(slot);
        self.emit(&format!("mov {at}, rax"));
        for (i, (name, ety)) in names.iter().zip(ts).enumerate() {
            if name == "_" {
                continue;
            }
            let off = ELEMS + 8 * i;
            self.emit(&format!("mov rax, {at}"));
            self.emit(&format!("mov rax, [rax + {off}]"));
            if consuming {
                if ety.is_heap() {
                    // The element moves out of the tuple (which is dropped later, minus this element).
                    self.emit(&format!("mov rcx, {at}"));
                    self.emit(&format!("mov qword ptr [rcx + {off}], 0"));
                }
                self.store_var(name, ety.clone(), line)?;
            } else if !ety.is_heap() {
                self.store_var(name, ety.clone(), line)?;
            } else if borrow {
                // In a for loop the list (and so this tuple) outlives the body: borrow the element.
                if self.vars.contains_key(name) || self.globals.contains_key(name) {
                    return Err(format!("line {line}: '{name}' is already a variable; a loop cannot rebind it"));
                }
                let s = self.declare_var(name, ety.clone(), Kind::Ref);
                self.emit(&format!("mov {}, rax", Self::slot_addr(s)));
            } else {
                // Unpacking a variable: it keeps its tuple, so the new names get their own copies.
                self.emit_clone(ety);
                self.store_var(name, ety.clone(), line)?;
            }
        }
        self.flush_temps(false);
        Ok(())
    }
}
