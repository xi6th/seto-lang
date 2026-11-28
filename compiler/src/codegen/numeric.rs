//! Integer and float arithmetic for the code generator.
//!
//! Integers live in 64-bit registers in canonical form (sign-extended for signed types,
//! zero-extended for unsigned ones); f64 values are kept as raw bits in the integer registers.

use super::{Gen, R};
use crate::parser::{Expr, IntTy, Op, Ty};

impl Gen {
    /// An integer literal takes the integer type the context expects (default i64) and must fit it.
    pub(super) fn int_literal(&mut self, n: i128, hint: Option<&Ty>, line: usize) -> R<Ty> {
        let ty = match hint {
            Some(Ty::Int(t)) => *t,
            _ => IntTy::I64,
        };
        // Runtime code treats 64-bit values as raw words, as C does: -8 and 0xFFFFFFFFFFFFFFF8 are both fine.
        let word = self.runtime && ty.bits() == 64 && n >= i64::MIN as i128 && n <= u64::MAX as i128;
        if !word && (n < ty.min() || n > ty.max()) {
            return Err(format!("line {line}: the literal {n} does not fit in {}", ty.name()));
        }
        self.emit(&format!("mov rax, {}", n as i64));
        Ok(Ty::Int(ty))
    }

    pub(super) fn int_compare(&mut self, op: Op, signed: bool) -> Ty {
        let cc = match (op, signed) {
            (Op::Eq, _) => "e",
            (Op::Ne, _) => "ne",
            (Op::Lt, true) => "l",
            (Op::Gt, true) => "g",
            (Op::Le, true) => "le",
            (Op::Ge, true) => "ge",
            (Op::Lt, false) => "b",
            (Op::Gt, false) => "a",
            (Op::Le, false) => "be",
            _ => "ae",
        };
        self.emit("cmp rax, rcx");
        self.emit(&format!("set{cc} al"));
        self.emit("movzx rax, al");
        Ty::Bool
    }

    // ---- sized integers -------------------------------------------------------------------
    // Values live in 64-bit registers in canonical form: sign-extended for signed types and
    // zero-extended for unsigned ones. After an operation the result is either checked to still
    // fit (debug builds, the default: stop with "integer overflow") or wrapped back into range
    // (--release), as in Rust.

    /// Re-extend rax from the low bits of `ty` (wrap into range).
    pub(super) fn canon(&mut self, ty: IntTy) {
        match (ty.bits(), ty.signed()) {
            (8, true) => self.emit("movsx rax, al"),
            (16, true) => self.emit("movsx rax, ax"),
            (32, true) => self.emit("movsxd rax, eax"),
            (8, false) => self.emit("movzx eax, al"),
            (16, false) => self.emit("movzx eax, ax"),
            (32, false) => self.emit("mov eax, eax"),
            _ => {}
        }
    }

    /// Jump to this function's overflow stub when condition `cc` holds.
    pub(super) fn jump_overflow(&mut self, cc: &str) {
        self.ovf_used = true;
        let target = format!(".Lovf_{}", self.cur.sym);
        self.emit(&format!("j{cc} {target}"));
    }

    /// After a 64-bit operation: check that rax still fits `ty`, or wrap it.
    pub(super) fn finish_int(&mut self, ty: IntTy, flag_cc: &str) {
        if !self.checked {
            return self.canon(ty);
        }
        if ty.bits() == 64 {
            self.jump_overflow(flag_cc);
            return;
        }
        match (ty.bits(), ty.signed()) {
            (8, true) => self.emit("movsx rdx, al"),
            (16, true) => self.emit("movsx rdx, ax"),
            (32, true) => self.emit("movsxd rdx, eax"),
            (8, false) => self.emit("movzx edx, al"),
            (16, false) => self.emit("movzx edx, ax"),
            _ => self.emit("mov edx, eax"),
        }
        self.emit("cmp rdx, rax");
        self.jump_overflow("ne");
    }

    /// Integer arithmetic. `//` and `%` truncate toward zero (as in Rust, C, Java and Go) and
    /// stop with an error on a zero divisor.
    pub(super) fn int_op(&mut self, op: Op, ty: IntTy) -> Ty {
        let signed = ty.signed();
        match op {
            Op::Add | Op::Sub => {
                self.emit(if op == Op::Add { "add rax, rcx" } else { "sub rax, rcx" });
                self.finish_int(ty, if signed { "o" } else { "c" });
            }
            Op::Mul => {
                if !signed && ty.bits() == 64 && self.checked {
                    self.emit("mul rcx"); // CF is set when the high half is non-zero
                } else {
                    self.emit("imul rax, rcx");
                }
                self.finish_int(ty, if signed { "o" } else { "c" });
            }
            Op::Div | Op::Mod => {
                let id = self.label();
                let msg = self.str_lit("integer division or modulo by zero");
                self.emit("test rcx, rcx");
                self.emit(&format!("jnz .Lnz{id}"));
                self.emit(&format!("lea rdi, [rip + .LC{msg}]"));
                self.call("rt_die");
                self.place(&format!(".Lnz{id}"));
                if signed {
                    // x / -1 is computed by negation: idiv would fault on MIN / -1.
                    self.emit("cmp rcx, -1");
                    self.emit(&format!("jne .Ldv{id}"));
                    if op == Op::Div {
                        self.emit("neg rax");
                        if self.checked && ty.bits() == 64 {
                            self.jump_overflow("o");
                        }
                    } else {
                        if self.checked {
                            // Like Rust, MIN % -1 counts as overflow.
                            if ty.bits() == 64 {
                                self.emit("mov rdx, -9223372036854775808");
                                self.emit("cmp rax, rdx");
                            } else {
                                self.emit(&format!("cmp rax, {}", ty.min()));
                            }
                            self.jump_overflow("e");
                        }
                        self.emit("xor eax, eax");
                    }
                    self.emit(&format!("jmp .Ldn{id}"));
                    self.place(&format!(".Ldv{id}"));
                    self.emit("cqo");
                    self.emit("idiv rcx");
                    if op == Op::Mod {
                        self.emit("mov rax, rdx");
                    }
                    self.place(&format!(".Ldn{id}"));
                    if op == Op::Div && ty.bits() < 64 {
                        self.finish_int(ty, "o");
                    }
                } else {
                    self.emit("xor edx, edx");
                    self.emit("div rcx");
                    if op == Op::Mod {
                        self.emit("mov rax, rdx");
                    }
                }
            }
            Op::BitAnd => self.emit("and rax, rcx"),
            Op::BitOr => self.emit("or rax, rcx"),
            Op::BitXor => self.emit("xor rax, rcx"),
            Op::Shl | Op::Shr => {
                if self.checked {
                    self.emit(&format!("cmp rcx, {}", ty.bits()));
                    self.jump_overflow("ae"); // unsigned compare: also catches negative amounts
                } else {
                    self.emit(&format!("and rcx, {}", ty.bits() - 1));
                }
                if op == Op::Shl {
                    self.emit("shl rax, cl");
                    self.canon(ty);
                } else {
                    self.emit(if signed { "sar rax, cl" } else { "shr rax, cl" });
                }
            }
            _ => return self.int_compare(op, signed),
        }
        Ty::Int(ty)
    }

    /// f64 arithmetic and comparisons, with IEEE semantics (x / 0.0 is inf or NaN, no error).
    pub(super) fn float_op(&mut self, op: Op, line: usize) -> R<Ty> {
        self.emit("movq xmm0, rax");
        self.emit("movq xmm1, rcx");
        match op {
            Op::Add | Op::Sub | Op::Mul | Op::TrueDiv => {
                let ins = match op {
                    Op::Add => "addsd",
                    Op::Sub => "subsd",
                    Op::Mul => "mulsd",
                    _ => "divsd",
                };
                self.emit(&format!("{ins} xmm0, xmm1"));
                self.emit("movq rax, xmm0");
                Ok(Ty::Float)
            }
            Op::Pow => {
                self.emit("movq rdi, xmm0");
                self.emit("movq rsi, xmm1");
                self.call("rt_pow");
                Ok(Ty::Float)
            }
            Op::Mod => {
                self.emit("movq rdi, xmm0");
                self.emit("movq rsi, xmm1");
                self.call("rt_float_rem"); // remainder with the sign of the dividend, like C fmod
                Ok(Ty::Float)
            }
            // Operands are ordered so that NaN makes every comparison false except !=.
            Op::Lt => Ok(self.fcmp("xmm1, xmm0", "a")),
            Op::Gt => Ok(self.fcmp("xmm0, xmm1", "a")),
            Op::Le => Ok(self.fcmp("xmm1, xmm0", "ae")),
            Op::Ge => Ok(self.fcmp("xmm0, xmm1", "ae")),
            Op::Eq | Op::Ne => {
                self.emit("ucomisd xmm0, xmm1");
                self.emit("sete al");
                self.emit("setnp cl");
                self.emit("and al, cl");
                if op == Op::Ne {
                    self.emit("xor al, 1");
                }
                self.emit("movzx rax, al");
                Ok(Ty::Bool)
            }
            _ => Err(format!("line {line}: '{}' does not work on f64 values", op_symbol(op))),
        }
    }

    pub(super) fn fcmp(&mut self, operands: &str, cc: &str) -> Ty {
        self.emit(&format!("ucomisd {operands}"));
        self.emit(&format!("set{cc} al"));
        self.emit("movzx rax, al");
        Ty::Bool
    }
}

pub(super) fn op_symbol(op: Op) -> &'static str {
    match op {
        Op::Add => "+",
        Op::Sub => "-",
        Op::Mul => "*",
        Op::Pow => "**",
        Op::Div => "//",
        Op::TrueDiv => "/",
        Op::Mod => "%",
        Op::BitAnd => "&",
        Op::BitOr => "|",
        Op::BitXor => "^",
        Op::Shl => "<<",
        Op::Shr => ">>",
        Op::Eq => "==",
        Op::Ne => "!=",
        Op::Lt => "<",
        Op::Gt => ">",
        Op::Le => "<=",
        Op::Ge => ">=",
        Op::In => "in",
        Op::NotIn => "not in",
    }
}

/// An expression made only of integer literals: it has no type of its own and takes the type of
/// whatever it is combined with (like an untyped constant in Go or a literal in Rust).
pub(super) fn is_literal_expr(e: &Expr) -> bool {
    match e {
        Expr::Int(_) => true,
        Expr::Neg(x, _) | Expr::Compl(x, _) => is_literal_expr(x),
        Expr::Bin(op, a, b, _) => {
            !matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge | Op::In | Op::NotIn | Op::TrueDiv)
                && is_literal_expr(a)
                && is_literal_expr(b)
        }
        _ => false,
    }
}
