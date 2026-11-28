//! f-strings, and the multi-argument `print`.
//!
//! An f-string is lowered to a list of string pieces that are only *borrowed*: a literal is an
//! immortal constant, a `str` expression is looked at in place, and everything else is converted to
//! a fresh string that lives until the end of the statement (like any temporary). The runtime then
//! joins the pieces into a new string. Nothing in the expressions is moved.

use super::*;
use crate::parser::FPiece;

/// A parsed format spec: `[[fill]align][+][0][width][,][.precision][type]`.
struct Spec {
    fill: u32,
    align: u32, // '<', '>', '^' or 0 for the default of the type
    zero: bool,
    plus: bool,
    comma: bool,
    width: usize,
    prec: Option<usize>,
    ty: char, // '\0' when absent
}

impl Spec {
    fn flags(&self, extra: i64) -> i64 {
        i64::from(self.zero) | (i64::from(self.comma) << 1) | (i64::from(self.plus) << 2) | extra | ((self.ty as i64) << 8)
    }
}

fn parse_spec(spec: &str, line: usize) -> R<Spec> {
    let chars: Vec<char> = spec.chars().collect();
    let bad = || format!("line {line}: invalid format spec '{spec}' (expected [[fill]align][+][0][width][,][.precision][type])");
    let mut s = Spec { fill: ' ' as u32, align: 0, zero: false, plus: false, comma: false, width: 0, prec: None, ty: '\0' };
    let mut i = 0;
    if chars.len() >= 2 && matches!(chars[1], '<' | '>' | '^') {
        if !chars[0].is_ascii() {
            return Err(format!("line {line}: the fill character in '{spec}' must be ASCII"));
        }
        s.fill = chars[0] as u32;
        s.align = chars[1] as u32;
        i = 2;
    } else if matches!(chars.first(), Some('<' | '>' | '^')) {
        s.align = chars[0] as u32;
        i = 1;
    }
    match chars.get(i) {
        Some('+') => {
            s.plus = true;
            i += 1;
        }
        Some('-' | ' ') => i += 1,
        _ => {}
    }
    if chars.get(i) == Some(&'0') {
        s.zero = true;
        i += 1;
    }
    let digits = |i: &mut usize| -> Option<usize> {
        let start = *i;
        while chars.get(*i).is_some_and(|c| c.is_ascii_digit()) {
            *i += 1;
        }
        chars[start..*i].iter().collect::<String>().parse().ok()
    };
    if let Some(w) = digits(&mut i) {
        s.width = w;
    }
    if chars.get(i) == Some(&',') {
        s.comma = true;
        i += 1;
    }
    if chars.get(i) == Some(&'.') {
        i += 1;
        s.prec = Some(digits(&mut i).ok_or_else(bad)?);
    }
    if let Some(&c) = chars.get(i) {
        if !"dxXboeEfs".contains(c) {
            return Err(bad());
        }
        s.ty = c;
        i += 1;
    }
    if i != chars.len() {
        return Err(bad());
    }
    Ok(s)
}

impl Gen {
    /// Leave a pointer to the text of `e` (formatted by `spec`) in rax. The string is borrowed or a
    /// temporary of the statement.
    fn fstring_piece(&mut self, e: &Expr, spec: &str, line: usize) -> R<()> {
        let sp = parse_spec(spec, line)?;
        let plain = spec.is_empty();
        let t = self.expr_ref(e)?;
        let bad_type = |sp: &Spec, t: &Ty| format!("line {line}: the format type '{}' does not work for a {t}", sp.ty);
        match &t {
            Ty::Int(it) => {
                if matches!(sp.ty, 'f' | 'e' | 'E') {
                    // Like Python, a number format for floats converts the integer first.
                    if *it == IntTy::U64 {
                        self.emit("mov rdi, rax");
                        self.call("rt_u64_to_f64");
                    } else {
                        self.emit("pxor xmm0, xmm0");
                        self.emit("cvtsi2sd xmm0, rax");
                        self.emit("movq rax, xmm0");
                    }
                    self.format_float(&sp);
                } else if matches!(sp.ty, '\0' | 'd' | 'x' | 'X' | 'b' | 'o') {
                    if sp.prec.is_some() {
                        return Err(format!("line {line}: a precision does not work for an integer"));
                    }
                    if plain {
                        self.emit("mov rdi, rax");
                        self.call(if it.signed() { "rt_str_from_int" } else { "rt_str_from_uint" });
                    } else {
                        let unsigned = if it.signed() { 0 } else { 8 };
                        self.emit("mov rdi, rax");
                        self.emit(&format!("mov rsi, {}", sp.fill));
                        self.emit(&format!("mov rdx, {}", sp.align));
                        self.emit(&format!("mov rcx, {}", sp.width));
                        self.emit(&format!("mov r8, {}", sp.flags(unsigned)));
                        self.call("rt_fmt_int");
                    }
                    self.stash_temp(&Ty::Str);
                } else {
                    return Err(bad_type(&sp, &t));
                }
            }
            Ty::Float => {
                if !matches!(sp.ty, '\0' | 'f' | 'e' | 'E') {
                    return Err(bad_type(&sp, &t));
                }
                if plain {
                    self.emit("mov rdi, rax");
                    self.call("rt_str_from_float");
                    self.stash_temp(&Ty::Str);
                } else {
                    self.format_float(&sp);
                }
            }
            Ty::Str => {
                if !matches!(sp.ty, '\0' | 's') {
                    return Err(bad_type(&sp, &t));
                }
                if !plain {
                    self.format_str(&sp);
                }
            }
            Ty::Bool | Ty::List(_) | Ty::Named(_) | Ty::Tuple(_) => {
                if !matches!(sp.ty, '\0' | 's') {
                    return Err(bad_type(&sp, &t));
                }
                let conv = match &t {
                    Ty::Bool => "rt_str_from_bool",
                    Ty::List(_) => "rt_str_from_list",
                    Ty::Named(_) => "rt_str_from_obj",
                    _ => "rt_str_from_tuple",
                };
                self.emit("mov rdi, rax");
                self.call(conv);
                self.stash_temp(&Ty::Str);
                if !plain {
                    self.format_str(&sp);
                }
            }
            _ => return Err(format!("line {line}: cannot put a {t} in an f-string")),
        }
        Ok(())
    }

    /// rax holds f64 bits; leave a fresh formatted string (kept until the end of the statement).
    fn format_float(&mut self, sp: &Spec) {
        self.emit("mov rdi, rax");
        self.emit(&format!("mov rsi, {}", sp.fill));
        self.emit(&format!("mov rdx, {}", sp.align));
        self.emit(&format!("mov rcx, {}", sp.width));
        self.emit(&format!("mov r8, {}", sp.prec.map_or(-1, |p| p as i64)));
        self.emit(&format!("mov r9, {}", sp.flags(0)));
        self.call("rt_fmt_float");
        self.stash_temp(&Ty::Str);
    }

    /// rax holds a string pointer; leave it padded or truncated.
    fn format_str(&mut self, sp: &Spec) {
        self.emit("mov rdi, rax");
        self.emit(&format!("mov rsi, {}", sp.fill));
        self.emit(&format!("mov rdx, {}", sp.align));
        self.emit(&format!("mov rcx, {}", sp.width));
        self.emit(&format!("mov r8, {}", sp.prec.map_or(-1, |p| p as i64)));
        self.call("rt_fmt_str");
        self.stash_temp(&Ty::Str);
    }

    /// `f"... {x:spec} ..."`
    pub(super) fn fstring(&mut self, pieces: &[FPiece], line: usize) -> R<(Ty, Own)> {
        if let [FPiece::Lit(s)] = pieces {
            let i = self.str_lit(s);
            self.emit(&format!("lea rax, [rip + .LC{i}]"));
            return Ok((Ty::Str, Own::Owned));
        }
        for p in pieces {
            match p {
                FPiece::Lit(s) => {
                    let i = self.str_lit(s);
                    self.emit(&format!("lea rax, [rip + .LC{i}]"));
                }
                FPiece::Val(e, spec) => self.fstring_piece(e, spec, line)?,
            }
            self.emit("push rax");
            self.depth += 1;
        }
        self.emit(&format!("mov rdi, {}", pieces.len()));
        self.emit("mov rsi, rsp");
        self.call("rt_fstr_join");
        self.emit(&format!("add rsp, {}", 8 * pieces.len()));
        self.depth -= pieces.len();
        Ok((Ty::Str, Own::Owned))
    }

    /// `print(a, b, c)` and `print(..., sep="-", end="")`; a lone argument is handled by the caller.
    pub(super) fn print_args(&mut self, args: &[Expr], line: usize) -> R<()> {
        let mut shown: Vec<&Expr> = Vec::new();
        let (mut sep, mut end): (Option<&Expr>, Option<&Expr>) = (None, None);
        for a in args {
            match a {
                Expr::Kw(n, v, _) if n == "sep" => sep = Some(&**v),
                Expr::Kw(n, v, _) if n == "end" => end = Some(&**v),
                Expr::Kw(n, _, kline) => return Err(format!("line {kline}: print has no parameter named '{n}' (only sep and end)")),
                e => {
                    if sep.is_some() || end.is_some() {
                        return Err(format!("line {line}: in print(), a positional argument follows a keyword argument"));
                    }
                    shown.push(e);
                }
            }
        }
        for e in &shown {
            self.fstring_piece(e, "", line)?;
            self.emit("push rax");
            self.depth += 1;
        }
        for (e, default) in [(sep, " "), (end, "\n")] {
            match e {
                Some(e) => {
                    let t = self.expr_ref(e)?;
                    if t != Ty::Str {
                        return Err(format!("line {line}: sep and end must be strings, found {t}"));
                    }
                }
                None => {
                    let i = self.str_lit(default);
                    self.emit(&format!("lea rax, [rip + .LC{i}]"));
                }
            }
            self.emit("push rax");
            self.depth += 1;
        }
        self.emit(&format!("mov rdi, {}", shown.len()));
        self.emit("lea rsi, [rsp + 16]");
        self.emit("mov rdx, [rsp + 8]");
        self.emit("mov rcx, [rsp]");
        self.call("rt_print_args");
        self.emit(&format!("add rsp, {}", 8 * (shown.len() + 2)));
        self.depth -= shown.len() + 2;
        Ok(())
    }
}
