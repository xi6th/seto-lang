//! The low-level layer for the runtime's own sources (see docs/RUNTIME.md).
//!
//! Raw pointers are plain integers (the alias `ptr` is `u64`), and these functions compile to a
//! few inline instructions each: memory loads and stores, `syscall`, atomics, bit casts and the
//! SSE operations that have one instruction, function addresses and indirect calls. They exist
//! only while a runtime source is being compiled (`Gen::runtime`); in a user program they are
//! rejected with an explanation (unless the program defines a function of the same name).
//!
//! Conventions: arguments arrive in rdi, rsi, rdx, rcx, r8, r9 and the result is left in rax,
//! like every other expression. Floats travel as raw bits in integer registers, as everywhere.

use super::*;

/// What an argument is: a machine word or an f64.
#[derive(Clone, Copy, PartialEq)]
enum A {
    W,
    F,
}

/// What a low-level function returns.
#[derive(Clone, Copy, PartialEq)]
enum Ret {
    Unit,
    U64,
    I64,
    Bool,
    F64,
}

struct Spec {
    params: &'static [A],
    ret: Ret,
    /// The instructions, with the arguments already in rdi, rsi, rdx, rcx ... `{L}` is a unique id.
    code: &'static [&'static str],
}

use Ret::{Bool, F64, I64, U64};
const W: A = A::W;
const F: A = A::F;

fn spec(name: &str) -> Option<Spec> {
    let s = |params: &'static [A], ret: Ret, code: &'static [&'static str]| Spec { params, ret, code };
    Some(match name {
        // ---- memory --------------------------------------------------------------------------
        "load8" => s(&[W], U64, &["movzx eax, byte ptr [rdi]"]),
        "load16" => s(&[W], U64, &["movzx eax, word ptr [rdi]"]),
        "load32" => s(&[W], U64, &["mov eax, dword ptr [rdi]"]),
        "load64" => s(&[W], U64, &["mov rax, [rdi]"]),
        "loadf64" => s(&[W], F64, &["mov rax, [rdi]"]),
        "store8" => s(&[W, W], Ret::Unit, &["mov byte ptr [rdi], sil"]),
        "store16" => s(&[W, W], Ret::Unit, &["mov word ptr [rdi], si"]),
        "store32" => s(&[W, W], Ret::Unit, &["mov dword ptr [rdi], esi"]),
        "store64" => s(&[W, W], Ret::Unit, &["mov [rdi], rsi"]),
        "storef64" => s(&[W, F], Ret::Unit, &["mov [rdi], rsi"]),
        "sext8" => s(&[W], I64, &["movsx rax, dil"]),
        "sext16" => s(&[W], I64, &["movsx rax, di"]),
        "sext32" => s(&[W], I64, &["movsxd rax, edi"]),
        // The routines of runtime/mem.s (SSE2; see the comment there for what they clobber).
        "memcpy" => s(&[W, W, W], Ret::Unit, &["call rt_mem_copy"]),
        "memmove" => s(&[W, W, W], Ret::Unit, &["call rt_mem_move"]),
        "memset" => s(&[W, W, W], Ret::Unit, &["call rt_mem_set"]),
        "memcmp" => s(&[W, W, W], I64, &["call rt_mem_cmp"]),
        "memchr" => s(&[W, W, W], U64, &["call rt_mem_chr"]),
        // ---- atomics (64-bit and 32-bit words; x86 loads and stores are already acquire/release) --
        "atomic_load" => s(&[W], U64, &["mov rax, [rdi]"]),
        "atomic_load32" => s(&[W], U64, &["mov eax, dword ptr [rdi]"]),
        "atomic_store" => s(&[W, W], Ret::Unit, &["xchg [rdi], rsi"]),
        "atomic_store32" => s(&[W, W], Ret::Unit, &["xchg dword ptr [rdi], esi"]),
        "atomic_add" => s(&[W, W], U64, &["mov rax, rsi", "lock xadd [rdi], rax"]),
        "atomic_add32" => s(&[W, W], U64, &["mov eax, esi", "lock xadd dword ptr [rdi], eax"]),
        "atomic_xchg" => s(&[W, W], U64, &["mov rax, rsi", "xchg [rdi], rax"]),
        "atomic_xchg32" => s(&[W, W], U64, &["mov eax, esi", "xchg dword ptr [rdi], eax"]),
        // atomic_cas(p, expected, new) -> did it swap?   atomic_cmpxchg(...) -> the value found
        "atomic_cas" => s(&[W, W, W], Bool, &["mov rax, rsi", "lock cmpxchg [rdi], rdx", "sete al", "movzx eax, al"]),
        "atomic_cas32" => s(&[W, W, W], Bool, &["mov eax, esi", "lock cmpxchg dword ptr [rdi], edx", "sete al", "movzx eax, al"]),
        "atomic_cmpxchg" => s(&[W, W, W], U64, &["mov rax, rsi", "lock cmpxchg [rdi], rdx"]),
        "atomic_cmpxchg32" => s(&[W, W, W], U64, &["mov eax, esi", "lock cmpxchg dword ptr [rdi], edx"]),
        "fence" => s(&[], Ret::Unit, &["mfence"]),
        "cpu_pause" => s(&[], Ret::Unit, &["pause"]),
        // ---- floats and bits ----------------------------------------------------------------
        "f64_from_bits" => s(&[W], F64, &["mov rax, rdi"]),
        "f64_bits" => s(&[F], I64, &["mov rax, rdi"]),
        "f64_sqrt" => s(&[F], F64, &["movq xmm0, rdi", "sqrtsd xmm0, xmm0", "movq rax, xmm0"]),
        "f64_floor" => s(&[F], F64, &["movq xmm0, rdi", "roundsd xmm0, xmm0, 9", "movq rax, xmm0"]),
        "f64_ceil" => s(&[F], F64, &["movq xmm0, rdi", "roundsd xmm0, xmm0, 10", "movq rax, xmm0"]),
        "f64_trunc" => s(&[F], F64, &["movq xmm0, rdi", "roundsd xmm0, xmm0, 11", "movq rax, xmm0"]),
        "f64_round_even" => s(&[F], F64, &["movq xmm0, rdi", "roundsd xmm0, xmm0, 8", "movq rax, xmm0"]),
        "f64_abs" => s(&[F], F64, &["mov rax, rdi", "btr rax, 63"]),
        "f64_to_i64" => s(&[F], I64, &["movq xmm0, rdi", "cvttsd2si rax, xmm0"]),
        "i64_to_f64" => s(&[W], F64, &["pxor xmm0, xmm0", "cvtsi2sd xmm0, rdi", "movq rax, xmm0"]),
        "rdtsc" => s(&[], U64, &["rdtsc", "shl rdx, 32", "or rax, rdx"]),
        // high 64 bits of the unsigned 128-bit product
        "mulhi" => s(&[W, W], U64, &["mov rax, rdi", "mul rsi", "mov rax, rdx"]),
        // bit scans are undefined for 0, as the instructions are
        "bsr" => s(&[W], U64, &["bsr rax, rdi"]),
        "bsf" => s(&[W], U64, &["bsf rax, rdi"]),
        "popcnt" => s(&[W], U64, &["popcnt rax, rdi"]),
        // ---- the machine ----------------------------------------------------------------------
        "stack_ptr" => s(&[], U64, &["mov rax, rsp"]),
        "trap" => s(&[], Ret::Unit, &["ud2"]),
        _ => return None,
    })
}

/// Names with special lowering (not simple register templates).
const SPECIAL: [&str; 5] = ["syscall", "addr_of", "call_ptr", "lit", "global_addr"];

/// Is `name` one of the low-level functions?
pub(super) fn is_low_level(name: &str) -> bool {
    SPECIAL.contains(&name) || spec(name).is_some()
}

impl Gen {
    /// Lower a call to a low-level function. `Ok(None)`: not one (or a user function shadows it).
    pub(super) fn low_level_call(&mut self, name: &str, args: &[Expr], line: usize) -> R<Option<Option<Ty>>> {
        if !is_low_level(name) {
            return Ok(None);
        }
        if !self.runtime {
            if self.sigs.contains_key(name) {
                return Ok(None); // a function of the program's own with that name
            }
            return Err(format!(
                "line {line}: '{name}' is a low-level runtime function; it can only be used in the runtime's own sources"
            ));
        }
        match name {
            "syscall" => return self.ll_syscall(args, line).map(Some),
            "addr_of" => return self.ll_addr_of(args, line).map(Some),
            "call_ptr" => return self.ll_call_ptr(args, line).map(Some),
            "lit" => return self.ll_lit(args, line).map(Some),
            "global_addr" => return self.ll_global_addr(args, line).map(Some),
            _ => {}
        }
        let sp = spec(name).expect("is_low_level");
        if args.len() != sp.params.len() {
            return Err(format!("line {line}: {name} takes {} argument(s), got {}", sp.params.len(), args.len()));
        }
        if let Some(size) = mem_width(name) {
            return self.ll_memory(name, size, name.starts_with("store"), args, line).map(Some);
        }
        for (a, kind) in args.iter().zip(sp.params) {
            self.ll_arg(a, *kind, name, line)?;
        }
        for i in (0..args.len()).rev() {
            self.emit(&format!("pop {}", ARG_REGS[i]));
            self.depth -= 1;
        }
        let id = self.label();
        for ins in sp.code {
            let text = ins.replace("{L}", &id.to_string());
            if text.ends_with(':') {
                self.place(&text[..text.len() - 1]);
            } else {
                self.emit(&text);
            }
        }
        Ok(Some(match sp.ret {
            Ret::Unit => None,
            Ret::U64 => Some(Ty::Int(IntTy::U64)),
            Ret::I64 => Some(Ty::INT),
            Ret::Bool => Some(Ty::Bool),
            Ret::F64 => Some(Ty::Float),
        }))
    }

    /// Evaluate an expression that must be an integer or a pointer; the value is left in rax.
    fn ll_word(&mut self, e: &Expr, name: &str, line: usize) -> R<()> {
        let got = self.expr_hint(e, None)?;
        if !matches!(got, Ty::Int(_) | Ty::Bool) {
            return Err(format!("line {line}: {name} needs an integer or pointer here, found {got}"));
        }
        Ok(())
    }

    /// Does evaluating `e` use no register but rax, in the code as generated (before the peephole pass)?
    /// A variable, a constant, or a `loadN` of one of those. Arithmetic is not: `x + 24` goes through rcx.
    fn simple_word(&self, e: &Expr) -> bool {
        match e {
            Expr::Int(_) | Expr::Bool(_) | Expr::Var(..) => true,
            Expr::Call(n, a, _) if n.starts_with("load") && mem_width(n).is_some() && a.len() == 1 => {
                let (base, idx, _) = split_address(&a[0]);
                idx.is_none() && self.simple_word(&base)
            }
            _ => false,
        }
    }

    /// Is `e` a constant or a local variable: nothing a side effect elsewhere can change?
    fn stable_word(&self, e: &Expr) -> bool {
        match e {
            Expr::Int(_) | Expr::Bool(_) => true,
            Expr::Var(n, _) => !self.globals.contains_key(n),
            _ => false,
        }
    }

    /// `loadN(address)` and `storeN(address, value)` with the address folded into the instruction's
    /// addressing mode: `p + 16` becomes `[rax + 16]` and `p + i * 8` becomes `[rax + rcx*8]`, so the
    /// runtime's hot paths do not pay for an add, a push and a pop per field access.
    fn ll_memory(&mut self, name: &str, size: u32, is_store: bool, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let (base, index, disp) = split_address(&args[0]);
        let base = &base;
        let index = index.as_ref().map(|(e, s)| (e, *s));
        let mem = |scaled: Option<u8>| match scaled {
            Some(s) => format!("[rax + rcx*{s}{}]", disp_text(disp)),
            None => format!("[rax{}]", disp_text(disp)),
        };
        let scale = index.map(|(_, s)| s);
        // Address parts that only read memory through rax (a variable, a constant, a load of one, plus a
        // constant) can be evaluated after the value without a push and a pop. The value goes first then,
        // which is only a different order if it has side effects that the address reads: that is ruled
        // out unless the address is made of local variables and constants alone.
        let parts_simple = self.simple_word(base) && index.is_none_or(|(i, _)| self.simple_word(i));
        let parts_stable = self.stable_word(base) && index.is_none_or(|(i, _)| self.stable_word(i));
        if is_store {
            if parts_simple && (parts_stable || call_free(&args[1])) {
                self.ll_word(&args[1], name, line)?;
                self.emit("mov rdx, rax");
                if let Some((idx, _)) = index {
                    self.ll_word(idx, name, line)?;
                    self.emit("mov rcx, rax");
                }
                self.ll_word(base, name, line)?;
            } else {
                self.ll_word(base, name, line)?;
                self.emit("push rax");
                self.depth += 1;
                if let Some((idx, _)) = index {
                    self.ll_word(idx, name, line)?;
                    self.emit("push rax");
                    self.depth += 1;
                }
                self.ll_word(&args[1], name, line)?;
                self.emit("mov rdx, rax");
                if index.is_some() {
                    self.emit("pop rcx");
                    self.depth -= 1;
                }
                self.emit("pop rax");
                self.depth -= 1;
            }
            let (ptr, reg) = match size {
                1 => ("byte ptr", "dl"),
                2 => ("word ptr", "dx"),
                4 => ("dword ptr", "edx"),
                _ => ("qword ptr", "rdx"),
            };
            self.emit(&format!("mov {ptr} {}, {reg}", mem(scale)));
            return Ok(None);
        }
        if let Some((idx, _)) = index {
            if parts_simple {
                self.ll_word(idx, name, line)?;
                self.emit("mov rcx, rax");
                self.ll_word(base, name, line)?;
            } else {
                self.ll_word(base, name, line)?;
                self.emit("push rax");
                self.depth += 1;
                self.ll_word(idx, name, line)?;
                self.emit("mov rcx, rax");
                self.emit("pop rax");
                self.depth -= 1;
            }
        } else {
            self.ll_word(base, name, line)?;
        }
        let a = mem(scale);
        self.emit(&match size {
            1 => format!("movzx eax, byte ptr {a}"),
            2 => format!("movzx eax, word ptr {a}"),
            4 => format!("mov eax, dword ptr {a}"),
            _ => format!("mov rax, {a}"),
        });
        Ok(Some(Ty::Int(IntTy::U64)))
    }

    /// Evaluate one argument and push it.
    fn ll_arg(&mut self, e: &Expr, kind: A, name: &str, line: usize) -> R<()> {
        let hint = (kind == A::F).then_some(Ty::Float);
        let got = self.expr_hint(e, hint.as_ref())?;
        let ok = match kind {
            A::W => matches!(got, Ty::Int(_) | Ty::Bool),
            A::F => got == Ty::Float,
        };
        if !ok {
            let want = if kind == A::W { "an integer or pointer" } else { "an f64" };
            return Err(format!("line {line}: {name} needs {want} here, found {got}"));
        }
        self.emit("push rax");
        self.depth += 1;
        Ok(())
    }

    /// `syscall(nr, a1, ... a6)`: a raw Linux x86-64 system call; negative results are -errno.
    fn ll_syscall(&mut self, args: &[Expr], line: usize) -> R<Option<Ty>> {
        if args.is_empty() || args.len() > 7 {
            return Err(format!("line {line}: syscall takes a system call number and up to 6 arguments"));
        }
        for a in args {
            self.ll_arg(a, A::W, "syscall", line)?;
        }
        const REGS: [&str; 7] = ["rax", "rdi", "rsi", "rdx", "r10", "r8", "r9"];
        for i in (0..args.len()).rev() {
            self.emit(&format!("pop {}", REGS[i]));
            self.depth -= 1;
        }
        self.emit("syscall");
        Ok(Some(Ty::INT))
    }

    /// `addr_of(function)`: the address of a function (to pass as a callback or thread entry).
    fn ll_addr_of(&mut self, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let [Expr::Var(f, _)] = args else {
            return Err(format!("line {line}: addr_of takes the name of a function, e.g. addr_of(worker)"));
        };
        let Some(sig) = self.sigs.get(f) else {
            return Err(format!("line {line}: addr_of: '{f}' is not a function of the runtime"));
        };
        let sym = sig.sym.clone();
        self.emit(&format!("lea rax, [rip + {sym}]"));
        Ok(Some(Ty::Int(IntTy::U64)))
    }

    /// `global_addr(name)`: the address of a module-level variable (to use it with atomics).
    fn ll_global_addr(&mut self, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let [Expr::Var(g, _)] = args else {
            return Err(format!("line {line}: global_addr takes the name of a global, e.g. global_addr(lock)"));
        };
        if !self.globals.contains_key(g) {
            return Err(format!("line {line}: global_addr: '{g}' is not a global variable"));
        }
        self.emit(&format!("lea rax, [rip + {}]", Self::global_sym(g)));
        Ok(Some(Ty::Int(IntTy::U64)))
    }

    /// `call_ptr(p, a1 ...)`: call the function at address `p` (System V convention, up to 6
    /// arguments); the result is whatever it left in rax, as an i64.
    fn ll_call_ptr(&mut self, args: &[Expr], line: usize) -> R<Option<Ty>> {
        if args.is_empty() || args.len() > 7 {
            return Err(format!("line {line}: call_ptr takes an address and up to 6 arguments"));
        }
        for a in args {
            self.ll_arg(a, A::W, "call_ptr", line)?;
        }
        for i in (1..args.len()).rev() {
            self.emit(&format!("pop {}", ARG_REGS[i - 1]));
            self.depth -= 1;
        }
        self.emit("pop r11");
        self.depth -= 1;
        self.call_reg("r11");
        Ok(Some(Ty::INT))
    }

    /// `lit("text")`: the address of an immortal string object (the same layout the compiler uses
    /// for string literals: refcount, kind, length, then the bytes and a NUL), as a plain pointer.
    fn ll_lit(&mut self, args: &[Expr], line: usize) -> R<Option<Ty>> {
        let [Expr::Str(s)] = args else {
            return Err(format!("line {line}: lit takes a string literal"));
        };
        let i = self.str_lit(s);
        self.emit(&format!("lea rax, [rip + .LC{i}]"));
        Ok(Some(Ty::Int(IntTy::U64)))
    }
}

/// The width in bytes of `load8 .. load64` / `store8 .. store64` (the integer ones that are folded).
fn mem_width(name: &str) -> Option<u32> {
    match name {
        "load8" | "store8" => Some(1),
        "load16" | "store16" => Some(2),
        "load32" | "store32" => Some(4),
        "load64" | "store64" => Some(8),
        _ => None,
    }
}

/// ` + 16` / ` - 8` / `` for an addressing mode.
fn disp_text(d: i64) -> String {
    match d {
        0 => String::new(),
        d if d > 0 => format!(" + {d}"),
        d => format!(" - {}", -d),
    }
}

/// Split an address expression into `base`, an optional `index * scale` (scale 1, 2, 4 or 8) and a
/// constant displacement: `p + 24 + i * 8` gives (p, Some((i, 8)), 24). The whole chain of additions is
/// flattened first, so the constants and the scaled term are found wherever they stand. Anything that
/// cannot be folded (a term with a call in it, a displacement that is too large) is returned as the base
/// alone, so the address is evaluated the ordinary way.
fn split_address(e: &Expr) -> (Expr, Option<(Expr, u8)>, i64) {
    fn walk<'a>(e: &'a Expr, terms: &mut Vec<&'a Expr>, disp: &mut i64) {
        match e {
            Expr::Bin(Op::Add, a, b, _) => {
                walk(a, terms, disp);
                walk(b, terms, disp);
            }
            Expr::Bin(Op::Sub, a, b, _) if matches!(&**b, Expr::Int(c) if c.abs() < (1 << 30)) => {
                walk(a, terms, disp);
                if let Expr::Int(c) = &**b {
                    *disp -= *c as i64;
                }
            }
            Expr::Int(c) if c.abs() < (1 << 30) => *disp += *c as i64,
            _ => terms.push(e),
        }
    }
    fn scaled(t: &Expr) -> Option<(&Expr, u8)> {
        if let Expr::Bin(Op::Mul, x, y, _) = t {
            for (idx, k) in [(&**x, &**y), (&**y, &**x)] {
                if let Expr::Int(s @ (1 | 2 | 4 | 8)) = k {
                    return Some((idx, *s as u8));
                }
            }
        }
        None
    }
    let mut terms: Vec<&Expr> = Vec::new();
    let mut disp: i64 = 0;
    walk(e, &mut terms, &mut disp);
    if disp.abs() >= (1 << 30) || !terms.iter().all(|t| call_free(t)) {
        return (e.clone(), None, 0);
    }
    let index = terms.iter().position(|t| scaled(t).is_some()).filter(|_| terms.len() > 1).map(|p| {
        let t = terms.remove(p);
        let (x, s) = scaled(t).expect("checked");
        (x.clone(), s)
    });
    let Some(first) = terms.first() else {
        return (Expr::Int(disp as i128), None, 0);
    };
    let mut base = (*first).clone();
    for t in &terms[1..] {
        base = Expr::Bin(Op::Add, Box::new(base), Box::new((*t).clone()), 0);
    }
    (base, index, disp)
}

/// Does the expression make no function call (so evaluating it has no side effects)? The loads of the
/// low-level layer are not calls.
fn call_free(e: &Expr) -> bool {
    match e {
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Var(..) | Expr::Str(_) => true,
        Expr::Not(a, _) | Expr::Neg(a, _) | Expr::Compl(a, _) => call_free(a),
        Expr::Bin(_, a, b, _) | Expr::Logic(_, a, b, _) => call_free(a) && call_free(b),
        Expr::Call(n, a, _) => n.starts_with("load") && mem_width(n).is_some() && a.iter().all(call_free),
        _ => false,
    }
}
