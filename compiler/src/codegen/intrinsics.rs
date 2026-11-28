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
        "memcpy" => s(&[W, W, W], Ret::Unit, &["mov rcx, rdx", "rep movsb"]),
        "memmove" => s(
            &[W, W, W],
            Ret::Unit,
            &[
                "mov rcx, rdx",
                "cmp rdi, rsi",
                "jbe .Lmm{L}f",
                "lea rax, [rsi + rdx]",
                "cmp rdi, rax",
                "jae .Lmm{L}f",
                "std",
                "lea rdi, [rdi + rdx - 1]",
                "lea rsi, [rsi + rdx - 1]",
                "rep movsb",
                "cld",
                "jmp .Lmm{L}e",
                ".Lmm{L}f:",
                "rep movsb",
                ".Lmm{L}e:",
            ],
        ),
        "memset" => s(&[W, W, W], Ret::Unit, &["mov eax, esi", "mov rcx, rdx", "rep stosb"]),
        "memcmp" => s(
            &[W, W, W],
            I64,
            &[
                "mov rcx, rdx",
                "xor eax, eax",
                "test rcx, rcx",
                "jz .Lmc{L}e",
                "repe cmpsb",
                "je .Lmc{L}e",
                "movzx eax, byte ptr [rdi - 1]",
                "movzx edx, byte ptr [rsi - 1]",
                "sub rax, rdx",
                ".Lmc{L}e:",
            ],
        ),
        "memchr" => s(
            &[W, W, W],
            U64,
            &[
                "mov eax, esi",
                "mov rcx, rdx",
                "test rcx, rcx",
                "jz .Lmh{L}n",
                "repne scasb",
                "jne .Lmh{L}n",
                "lea rax, [rdi - 1]",
                "jmp .Lmh{L}e",
                ".Lmh{L}n:",
                "xor eax, eax",
                ".Lmh{L}e:",
            ],
        ),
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
