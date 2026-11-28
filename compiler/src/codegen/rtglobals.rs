//! Constant globals and tables of a runtime source (see docs/RUNTIME.md).
//!
//! The top level of a runtime source holds only definitions and constant globals:
//!
//! ```text
//! COUNT: u64 = 0                         a word in .data
//! DIGITS: ptr = table8([48, 49, 50])     a pointer to bytes (table16 / table32 / table64 too)
//! NAME: ptr = cstr("SETO_DEBUG_LEAKS")   a pointer to a NUL-terminated byte string
//! BUF: ptr = zeros(4096)                 a pointer to a zeroed buffer in .bss
//! ```
//!
//! Functions read them like any module-level variable and assign them with `global NAME`.

use super::*;

/// The integer value of a literal (`5`, `-5`).
fn literal_word(e: &Expr) -> Option<i128> {
    match e {
        Expr::Int(n) => Some(*n),
        Expr::Neg(inner, _) => match &**inner {
            Expr::Int(n) => Some(-*n),
            _ => None,
        },
        _ => None,
    }
}

impl Gen {
    pub(super) fn runtime_globals(&mut self, main: &[Stmt]) -> R<()> {
        for st in main {
            match st {
                Stmt::Pass => {}
                Stmt::Assign(name, e, line) => self.runtime_global(name, None, e, *line)?,
                Stmt::AnnAssign(name, ty, e, line) => self.runtime_global(name, Some(ty), e, *line)?,
                Stmt::Expr(e) => {
                    return Err(format!(
                        "line {}: a runtime source can only hold definitions and constant globals at its top level",
                        expr_line(e)
                    ))
                }
                _ => return Err("line 0: a runtime source can only hold definitions and constant globals at its top level".to_string()),
            }
        }
        Ok(())
    }

    fn runtime_global(&mut self, name: &str, ty: Option<&Ty>, e: &Expr, line: usize) -> R<()> {
        if self.globals.contains_key(name) {
            return Err(format!("line {line}: the global '{name}' is already defined"));
        }
        let sym = Self::global_sym(name);
        let mut gty = Ty::Int(IntTy::U64);
        let mut data = String::new();
        match e {
            Expr::Call(f, args, _) if matches!(f.as_str(), "table8" | "table16" | "table32" | "table64") => {
                let [Expr::List(items, _)] = args.as_slice() else {
                    return Err(format!("line {line}: {f} takes a list of integer literals"));
                };
                let (dir, bits) = match f.as_str() {
                    "table8" => (".byte", 8),
                    "table16" => (".short", 16),
                    "table32" => (".long", 32),
                    _ => (".quad", 64),
                };
                let _ = writeln!(data, ".balign 16\nseto_t_{name}:");
                for chunk in items.chunks(16) {
                    let mut vals = Vec::new();
                    for it in chunk {
                        let Some(n) = literal_word(it) else {
                            return Err(format!("line {line}: {f} takes only integer literals"));
                        };
                        if n < -(1i128 << (bits - 1)) || n >= (1i128 << bits) {
                            return Err(format!("line {line}: {n} does not fit a {bits}-bit table entry"));
                        }
                        vals.push(if bits == 64 { (n as i64).to_string() } else { n.to_string() });
                    }
                    let _ = writeln!(data, "    {dir} {}", vals.join(", "));
                }
                if items.is_empty() {
                    let _ = writeln!(data, "    .zero 8");
                }
                let _ = writeln!(data, ".balign 8\n{sym}:\n    .quad seto_t_{name}");
            }
            Expr::Call(f, args, _) if f == "cstr" => {
                let [Expr::Str(s)] = args.as_slice() else {
                    return Err(format!("line {line}: cstr takes a string literal"));
                };
                let _ = writeln!(data, "seto_t_{name}:\n    .asciz \"{}\"", s.escape_default());
                let _ = writeln!(data, ".balign 8\n{sym}:\n    .quad seto_t_{name}");
            }
            Expr::Call(f, args, _) if f == "zeros" => {
                let [n] = args.as_slice() else {
                    return Err(format!("line {line}: zeros takes a size"));
                };
                let Some(n) = literal_word(n).filter(|n| *n > 0) else {
                    return Err(format!("line {line}: zeros takes a positive integer literal"));
                };
                let _ = writeln!(
                    data,
                    ".bss\n.balign 4096\nseto_t_{name}:\n    .zero {n}\n.data\n.balign 8\n{sym}:\n    .quad seto_t_{name}"
                );
            }
            other => {
                let Some(n) = literal_word(other) else {
                    return Err(format!(
                        "line {line}: the value of the global '{name}' must be an integer literal, table8/16/32/64([...]), cstr(\"...\") or zeros(n)"
                    ));
                };
                if let Some(t) = ty {
                    gty = self.resolve_ty(t, line)?;
                    if !matches!(gty, Ty::Int(_) | Ty::Bool) {
                        return Err(format!("line {line}: a runtime global holds an integer or pointer, not {gty}"));
                    }
                } else {
                    gty = Ty::INT;
                }
                let _ = writeln!(data, ".balign 8\n{sym}:\n    .quad {}", n as i64);
            }
        }
        // Global symbols, so the C++ that remains can reach them (`extern "C" long seto_g_LIVE;`).
        self.rt_data.push_str(&format!(".globl {sym}\n"));
        self.rt_data.push_str(&data);
        self.globals.insert(name.to_string(), gty);
        Ok(())
    }
}
