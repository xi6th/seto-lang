//! x86-64 from the allocated IR.
//!
//! The function has the usual frame (`push rbp; mov rbp, rsp; sub rsp, N`), so it can be called
//! from anywhere the stack-machine code can, and it keeps rsp 16-byte aligned at every call. Spilled
//! values and the saved callee-saved registers live in `[rbp - 8*(k+1)]`. Traps jump to two stubs at
//! the end: the overflow stub and the zero-divisor stub, both of which realign the stack and call
//! `rt_die` with the same messages as the stack-machine code.

use super::alloc::{Alloc, Loc};
use super::*;
use std::fmt::Write;

const ARGS: [&str; 6] = ["rdi", "rsi", "rdx", "rcx", "r8", "r9"];

#[derive(Clone, Copy)]
enum Src {
    Imm(i64),
    Reg(&'static str),
    Mem(usize),
}

struct E<'a> {
    f: &'a IrFunc,
    a: &'a Alloc,
    out: String,
    labels: usize,
    needs_ovf: bool,
    needs_div0: bool,
    /// Shrink-wrapping: the block that saves the callee-saved registers and the blocks that restore them.
    wrap: Option<(usize, Vec<bool>)>,
    /// 64-bit constants kept in registers the allocator left free (loaded once, in the prologue).
    consts: HashMap<i64, &'static str>,
    /// The frame (`push rbp` ...) is only set up behind the wrap block: the early-exit path is a bare `ret`.
    defer_frame: bool,
    /// Liveness at the end of each block, and the instruction being emitted (block, index).
    live_out: Vec<Vec<bool>>,
    at: (usize, usize),
    /// How often each register is read and written in the whole function.
    reads: Vec<usize>,
    defs: Vec<usize>,
    /// The block that ends in a test whose flags the branch uses directly: the condition for `yes`.
    fused: Option<&'static str>,
    /// How many loops enclose each block.
    depth: Vec<u32>,
    /// The blocks that are the header of a loop (aligned, so the loop's first fetch is one line).
    headers: Vec<bool>,
}

pub fn emit(f: &IrFunc, a: &Alloc) -> Compiled {
    let mut reads = vec![0usize; f.nvregs];
    let mut defs = vec![0usize; f.nvregs];
    for b in &f.blocks {
        for i in &b.insts {
            for u in super::alloc::uses(i) {
                reads[u] += 1;
            }
            if let Some(d) = super::alloc::def(i) {
                defs[d] += 1;
            }
        }
        for u in super::alloc::term_uses(&b.term) {
            reads[u] += 1;
        }
    }
    let mut e = E { f, a, out: String::new(), labels: 0, needs_ovf: false, needs_div0: false, wrap: None, defer_frame: false, consts: choose_consts(f, a), live_out: super::alloc::liveness(f).live_out, at: (0, 0), reads, defs, fused: None, depth: super::range::loop_depth(f), headers: loop_headers(f) };
    e.function();
    Compiled { text: e.out, msgs: f.msgs.clone(), needs_ovf: e.needs_ovf, needs_div0: e.needs_div0 }
}

/// The wide constants of the multiply-and-compare sequences that sit inside loops, and the free registers to
/// keep them in. Only for a function without calls (every candidate register is caller-saved).
fn choose_consts(f: &IrFunc, a: &Alloc) -> HashMap<i64, &'static str> {
    let mut out = HashMap::new();
    if f.blocks.iter().any(|b| b.insts.iter().any(|i| matches!(i, Inst::Call(..)))) {
        return out;
    }
    let depth = super::range::loop_depth(f);
    let mut weight: HashMap<i64, u64> = HashMap::new();
    for (bi, b) in f.blocks.iter().enumerate() {
        if depth[bi] == 0 {
            continue;
        }
        let w = 10u64.pow(depth[bi].min(4));
        for i in &b.insts {
            let wide: Vec<i64> = match i {
                Inst::DivTest(_, _, c) if *c > 1 && *c & (*c - 1) == 0 => vec![],
                Inst::DivTest(_, _, c) => {
                    let (inv, _, limit) = crate::optimize::divisibility_test(*c);
                    vec![if inv == 1 { 0 } else { inv as i64 }, limit as i64]
                }
                Inst::Bin(_, BinOp::UDiv | BinOp::UMod, _, Val::Imm(c)) if *c & (*c - 1) != 0 => vec![crate::optimize::unsigned_magic(*c as u64).0 as i64],
                _ => vec![],
            };
            for k in wide {
                if !fits32(k) {
                    *weight.entry(k).or_insert(0) += w;
                }
            }
        }
    }
    let used: Vec<&str> = a.loc.iter().filter_map(|l| if let super::alloc::Loc::Reg(r) = l { Some(*r) } else { None }).collect();
    let mut free: Vec<&'static str> = super::alloc::CR.iter().copied().filter(|r| !used.contains(r)).collect();
    let mut ks: Vec<(i64, u64)> = weight.into_iter().collect();
    ks.sort_by_key(|&(k, w)| (std::cmp::Reverse(w), k));
    for (k, _) in ks {
        match free.pop() {
            Some(r) => {
                out.insert(k, r);
            }
            None => break,
        }
    }
    out
}

fn loop_headers(f: &IrFunc) -> Vec<bool> {
    let dom = super::range::dominators(f);
    let mut h = vec![false; f.blocks.len()];
    for l in super::range::find_loops(f, &dom) {
        h[l.header] = true;
    }
    h
}

fn fits32(n: i64) -> bool {
    i32::try_from(n).is_ok()
}

fn mem(s: usize) -> String {
    format!("qword ptr [rbp - {}]", 8 * (s + 1))
}

impl E<'_> {
    fn line(&mut self, s: &str) {
        self.out.push_str("    ");
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn block_label(&self, b: usize) -> String {
        format!(".Lir_{}_{}", self.f.sym, b)
    }

    fn src(&self, v: Val) -> Src {
        match v {
            Val::Imm(n) => Src::Imm(n),
            Val::V(x) => match self.a.loc[x] {
                Loc::Reg(r) => Src::Reg(r),
                Loc::Spill(s) => Src::Mem(s),
                Loc::Unused => Src::Imm(0),
            },
        }
    }

    fn reg_of(&self, v: Val) -> Option<&'static str> {
        match self.src(v) {
            Src::Reg(r) => Some(r),
            _ => None,
        }
    }

    /// `mov reg, <src>` (nothing when it already is there).
    fn load(&mut self, reg: &str, s: Src) {
        match s {
            Src::Imm(n) => self.line(&format!("mov {reg}, {n}")),
            Src::Reg(r) if r == reg => {}
            Src::Reg(r) => self.line(&format!("mov {reg}, {r}")),
            Src::Mem(m) => self.line(&format!("mov {reg}, {}", mem(m))),
        }
    }

    fn is_f(&self, v: V) -> bool {
        self.f.vt[v] == T::F64
    }

    /// Load an `f64` operand into the SSE register `x` (an immediate is the raw bit pattern).
    fn fload(&mut self, x: &str, s: Src) {
        match s {
            Src::Imm(0) => self.line(&format!("pxor {x}, {x}")),
            Src::Imm(n) => {
                self.line(&format!("mov rax, {n}"));
                self.line(&format!("movq {x}, rax"));
            }
            Src::Reg(r) if r == x => {}
            Src::Reg(r) => self.line(&format!("movaps {x}, {r}")),
            Src::Mem(m) => self.line(&format!("movsd {x}, qword ptr [rbp - {}]", 8 * (m + 1))),
        }
    }

    /// The SSE register holding an `f64` operand: its own when it lives in one, else `scratch` (loaded).
    fn freg(&mut self, s: Src, scratch: &'static str) -> &'static str {
        match s {
            Src::Reg(r) if r.starts_with("xmm") => r,
            s => {
                self.fload(scratch, s);
                scratch
            }
        }
    }

    /// Put the `f64` in the SSE register `x` into the location of `d`.
    fn fstore(&mut self, d: V, x: &str) {
        match self.a.loc[d] {
            Loc::Reg(r) if r == x => {}
            Loc::Reg(r) => self.line(&format!("movaps {r}, {x}")),
            Loc::Spill(s) => self.line(&format!("movsd qword ptr [rbp - {}], {x}", 8 * (s + 1))),
            Loc::Unused => {}
        }
    }

    /// The SSE register a float result is computed in: its own, or xmm0 when it lives in memory.
    fn ftarget(&self, d: V) -> &'static str {
        match self.a.loc[d] {
            Loc::Reg(r) => r,
            _ => "xmm0",
        }
    }

    /// A second operand for an SSE instruction: a register, a memory operand, or xmm1 (loaded).
    fn foperand(&mut self, s: Src) -> String {
        match s {
            Src::Reg(r) => r.to_string(),
            Src::Mem(m) => format!("qword ptr [rbp - {}]", 8 * (m + 1)),
            Src::Imm(_) => {
                self.fload("xmm1", s);
                "xmm1".to_string()
            }
        }
    }

    /// Put the value in `reg` into the location of `d`.
    fn store(&mut self, d: V, reg: &str) {
        match self.a.loc[d] {
            Loc::Reg(r) if r == reg => {}
            Loc::Reg(r) => self.line(&format!("mov {r}, {reg}")),
            Loc::Spill(s) => self.line(&format!("mov {}, {reg}", mem(s))),
            Loc::Unused => {}
        }
    }

    /// The register a result is computed in: its own register, or rax when it lives in memory.
    fn target(&self, d: V) -> &'static str {
        match self.a.loc[d] {
            Loc::Reg(r) => r,
            _ => "rax",
        }
    }

    /// An operand text usable as the second operand of an ALU instruction (loads rcx for a wide
    /// immediate).
    fn operand(&mut self, s: Src) -> String {
        match s {
            Src::Imm(n) if fits32(n) => n.to_string(),
            Src::Imm(n) => {
                self.line(&format!("mov rcx, {n}"));
                "rcx".to_string()
            }
            Src::Reg(r) => r.to_string(),
            Src::Mem(m) => mem(m),
        }
    }

    fn trap(&mut self, cc: &str) {
        self.needs_ovf = true;
        let target = format!(".Lovf_{}", self.f.sym);
        self.line(&format!("j{cc} {target}"));
    }

    fn function(&mut self) {
        let f = self.f;
        let slots = self.a.nspill + self.a.saved.len() + self.cold_regs().len();
        let frame = (slots * 8).div_ceil(16) * 16;
        let _ = writeln!(self.out, "{}:", f.sym);
        self.wrap = self.check_wrap();
        self.defer_frame = self.wrap.is_some() && self.no_spill_outside_wrap();
        if self.defer_frame {
            self.line("# seto-ir");
        } else {
            self.line("push rbp");
            self.line("mov rbp, rsp");
            self.line("# seto-ir");
            if frame > 0 {
                self.line(&format!("sub rsp, {frame}"));
            }
        }
        if self.wrap.is_none() {
            self.save_regs();
        }
        // parameters: the ones that live in memory first (they only read the argument registers), then the
        // register-to-register moves as one parallel move
        let mut moves: Vec<(&'static str, Src)> = Vec::new();
        for (p, arg) in ARGS.iter().enumerate().take(f.nparams) {
            match self.a.loc[p] {
                Loc::Spill(s) => self.line(&format!("mov {}, {arg}", mem(s))),
                Loc::Reg(r) if r.starts_with("xmm") => self.line(&format!("movq {r}, {arg}")),
                Loc::Reg(r) => moves.push((r, Src::Reg(arg))),
                Loc::Unused => {}
            }
        }
        self.parallel_move(moves);
        let mut kept: Vec<(i64, &'static str)> = self.consts.iter().map(|(k, r)| (*k, *r)).collect();
        kept.sort();
        for (k, r) in kept {
            self.line(&format!("mov {r}, {k}"));
        }
        for (b, blk) in f.blocks.iter().enumerate() {
            if self.headers[b] {
                self.line(".p2align 5");
            }
            let _ = writeln!(self.out, "{}:", self.block_label(b));
            if matches!(&self.wrap, Some((e, _)) if *e == b) {
                if self.defer_frame {
                    self.line("push rbp");
                    self.line("mov rbp, rsp");
                    if frame > 0 {
                        self.line(&format!("sub rsp, {frame}"));
                    }
                }
                self.save_regs();
            }
            // a divisibility test that only feeds this block's branch leaves its answer in the flags
            let fuse = match (blk.insts.last(), &blk.term) {
                (Some(Inst::DivTest(t, ..)), Term::Br(cc @ (Cc::Eq | Cc::Ne), Val::V(x), Val::Imm(0), ..)) if t == x && self.reads[*t] == 1 && self.defs[*t] == 1 => {
                    Some(if *cc == Cc::Ne { "ae" } else { "b" })
                }
                _ => None,
            };
            let n = blk.insts.len();
            let mut k = 0;
            while k < n {
                let i = &blk.insts[k];
                self.at = (b, k);
                match (fuse, i) {
                    (Some(_), Inst::DivTest(_, a, c)) if k + 1 == n => self.div_test(*a, *c),
                    // `v += (x % c == 0)`: the test leaves its answer in the carry flag, which add-with-carry consumes
                    (_, Inst::DivTest(t, a, c)) if k + 1 < n && self.reads[*t] == 1 && self.defs[*t] == 1 && self.adds_carry(&blk.insts[k + 1], *t) => {
                        self.div_test(*a, *c);
                        let Inst::Bin(v, op, ..) = &blk.insts[k + 1] else { unreachable!() };
                        let target = match self.a.loc[*v] {
                            Loc::Reg(r) => r.to_string(),
                            Loc::Spill(m) => mem(m),
                            Loc::Unused => "rax".to_string(),
                        };
                        // not divisible: CF=1. `sbb v, -1` adds 1 - CF, `adc v, -1` subtracts 1 - CF
                        self.line(&format!("{} {target}, -1", if *op == BinOp::AddW { "sbb" } else { "adc" }));
                        k += 1;
                    }
                    // `t = [mem]; d = x op t` (t used once): the operation reads memory itself
                    (_, Inst::Load(t, base, idx, off, _)) if k + 1 < n && self.reads[*t] == 1 && self.defs[*t] == 1 && !self.is_f(*t) && self.fuse_load(&blk.insts[k + 1], *t, *base, *idx, *off) => {
                        k += 1;
                    }
                    _ => self.inst(i),
                }
                k += 1;
            }
            self.fused = fuse;
            self.term(b, &blk.term);
            self.fused = None;
        }
        if self.needs_ovf {
            let _ = writeln!(self.out, ".Lovf_{}:", f.sym);
            self.line("and rsp, -16");
            self.line("lea rdi, [rip + .LCOVF]");
            self.line("call rt_die");
        }
        if self.needs_div0 {
            let _ = writeln!(self.out, ".Ldz_{}:", f.sym);
            self.line("and rsp, -16");
            self.line("lea rdi, [rip + .LCDIV0]");
            self.line("call rt_die");
        }
    }

    /// The caller-saved registers some value lives in: the ones saved around a slow-path call (`opt::COLD_CALLS`).
    fn cold_regs(&self) -> Vec<&'static str> {
        if !self.f.blocks.iter().any(|b| b.insts.iter().any(|i| matches!(i, Inst::Call(_, s, _) if super::opt::COLD_CALLS.contains(&s.as_str())))) {
            return Vec::new();
        }
        let mut regs: Vec<&'static str> = Vec::new();
        for l in &self.a.loc {
            if let Loc::Reg(r) = l {
                if !super::alloc::CS.contains(r) && !regs.contains(r) {
                    regs.push(r);
                }
            }
        }
        regs.sort();
        regs
    }

    /// Save (`restore` false) or restore every register of `cold_regs` to its slot behind the spills and the saved registers.
    fn cold_move(&mut self, restore: bool) {
        let base = self.a.nspill + self.a.saved.len();
        for (k, r) in self.cold_regs().into_iter().enumerate() {
            let m = mem(base + k);
            let line = match (r.starts_with("xmm"), restore) {
                (false, false) => format!("mov {m}, {r}"),
                (false, true) => format!("mov {r}, {m}"),
                (true, false) => format!("movsd {m}, {r}"),
                (true, true) => format!("movsd {r}, {m}"),
            };
            self.line(&line);
        }
    }

    fn save_regs(&mut self) {
        for (j, r) in self.a.saved.clone().into_iter().enumerate() {
            let m = mem(self.a.nspill + j);
            self.line(&format!("mov {m}, {r}"));
        }
    }

    /// Does the code outside the wrap region (the entry and the early exits) keep every value in a register?
    /// Then it needs no frame, and the frame can be built behind the wrap block.
    fn no_spill_outside_wrap(&self) -> bool {
        let Some((_, region)) = &self.wrap else { return false };
        let spilled = |v: V| matches!(self.a.loc[v], Loc::Spill(_));
        if (0..self.f.nparams).any(spilled) {
            return false;
        }
        for (b, blk) in self.f.blocks.iter().enumerate() {
            if region[b] {
                continue;
            }
            for i in &blk.insts {
                if super::alloc::uses(i).into_iter().chain(super::alloc::def(i)).any(spilled) {
                    return false;
                }
                if matches!(i, Inst::Call(_, s, _) if super::opt::COLD_CALLS.contains(&s.as_str())) {
                    return false;
                }
            }
            if super::alloc::term_uses(&blk.term).into_iter().any(spilled) {
                return false;
            }
        }
        true
    }

    /// Shrink-wrapping (see `opt::shrink_wrap`) is used when no callee-saved register is written outside
    /// the region behind the wrap block: not by a parameter move, not by any instruction.
    fn check_wrap(&self) -> Option<(usize, Vec<bool>)> {
        let e = self.f.wrap?;
        if self.a.saved.is_empty() {
            return None;
        }
        let n = self.f.blocks.len();
        let mut region = vec![false; n];
        let mut stack = vec![e];
        while let Some(x) = stack.pop() {
            if !std::mem::replace(&mut region[x], true) {
                stack.extend(super::alloc::succs(&self.f.blocks[x].term));
            }
        }
        let is_cs = |v: V| matches!(self.a.loc[v], Loc::Reg(r) if super::alloc::CS.contains(&r));
        if (0..self.f.nparams).any(is_cs) {
            return None;
        }
        for (b, blk) in self.f.blocks.iter().enumerate() {
            if region[b] {
                continue;
            }
            for i in &blk.insts {
                if super::alloc::def(i).is_some_and(is_cs) {
                    return None;
                }
            }
        }
        Some((e, region))
    }

    /// Several moves into registers at once, as if simultaneous: the register sources first (a cycle is
    /// broken through rax), then the immediates and memory operands.
    fn parallel_move(&mut self, moves: Vec<(&'static str, Src)>) {
        let mut regs: Vec<(&'static str, &'static str)> = moves
            .iter()
            .filter_map(|(d, s)| match s {
                Src::Reg(r) if r != d => Some((*d, *r)),
                _ => None,
            })
            .collect();
        while !regs.is_empty() {
            let ready = (0..regs.len()).find(|&i| !regs.iter().enumerate().any(|(j, (_, s))| j != i && *s == regs[i].0));
            match ready {
                Some(i) => {
                    let (d, s) = regs.remove(i);
                    self.line(&format!("mov {d}, {s}"));
                }
                None => {
                    let (d, s) = regs[0];
                    self.line(&format!("mov rax, {s}"));
                    regs[0] = (d, "rax");
                }
            }
        }
        for (d, s) in moves {
            match s {
                Src::Imm(n) => self.line(&format!("mov {d}, {n}")),
                Src::Mem(m) => self.line(&format!("mov {d}, {}", mem(m))),
                Src::Reg(_) => {}
            }
        }
    }

    fn inst(&mut self, i: &Inst) {
        match i {
            Inst::Mov(d, v) if self.is_f(*d) => {
                let s = self.src(*v);
                match self.a.loc[*d] {
                    Loc::Unused => {}
                    Loc::Reg(r) => self.fload(r, s),
                    Loc::Spill(m) => match s {
                        Src::Reg(r) => self.line(&format!("movsd {}, {r}", mem(m))),
                        Src::Imm(n) if fits32(n) => self.line(&format!("mov {}, {n}", mem(m))),
                        s => {
                            self.load("rax", s);
                            self.line(&format!("mov {}, rax", mem(m)));
                        }
                    },
                }
            }
            Inst::FBin(d, op, a, b) => {
                let (mut a, mut b) = (*a, *b);
                let mut tr = self.ftarget(*d);
                let commutes = matches!(op, FOp::Add | FOp::Mul);
                if self.reg_of(b) == Some(tr) && self.reg_of(a) != Some(tr) {
                    if commutes {
                        std::mem::swap(&mut a, &mut b);
                    } else {
                        tr = "xmm0";
                    }
                }
                let sa = self.src(a);
                self.fload(tr, sa);
                let sb = self.src(b);
                let bt = self.foperand(sb);
                let m = match op {
                    FOp::Add => "addsd",
                    FOp::Sub => "subsd",
                    FOp::Mul => "mulsd",
                    FOp::Div => "divsd",
                };
                self.line(&format!("{m} {tr}, {bt}"));
                self.fstore(*d, tr);
            }
            Inst::FNeg(d, a) => {
                let sa = self.src(*a);
                self.fload("xmm0", sa);
                self.line("movq rax, xmm0");
                self.line("btc rax, 63"); // the sign bit, so -0.0 stays distinct from 0.0
                self.line("movq xmm0, rax");
                self.fstore(*d, "xmm0");
            }
            Inst::FCmp(d, cc, a, b) => {
                let (sa, sb) = (self.src(*a), self.src(*b));
                self.fload("xmm0", sa);
                self.fload("xmm1", sb);
                match cc {
                    // operands ordered so that NaN (unordered: CF=1) makes the comparison false
                    Cc::Lt | Cc::Le => self.line("ucomisd xmm1, xmm0"),
                    _ => self.line("ucomisd xmm0, xmm1"),
                }
                match cc {
                    Cc::Lt | Cc::Gt => self.line("seta al"),
                    Cc::Le | Cc::Ge => self.line("setae al"),
                    Cc::Eq | Cc::Ne => {
                        self.line("sete al");
                        self.line("setnp cl");
                        self.line("and al, cl");
                        if *cc == Cc::Ne {
                            self.line("xor al, 1");
                        }
                    }
                    Cc::Ult | Cc::Ule | Cc::Ugt | Cc::Uge => unreachable!("no unsigned float comparison"),
                }
                self.line("movzx eax, al");
                self.store(*d, "rax");
            }
            Inst::CvtIF(d, a) => {
                let sa = self.src(*a);
                let tr = self.ftarget(*d);
                let r = match sa {
                    Src::Reg(r) => r,
                    s => {
                        self.load("rax", s);
                        "rax"
                    }
                };
                self.line(&format!("pxor {tr}, {tr}")); // cvtsi2sd keeps the upper half: break the dependency on the last writer
                self.line(&format!("cvtsi2sd {tr}, {r}"));
                self.fstore(*d, tr);
            }
            Inst::Mov(d, v) => {
                let s = self.src(*v);
                match (self.a.loc[*d], s) {
                    (Loc::Unused, _) => {}
                    (Loc::Reg(r), s) => self.load(r, s),
                    (Loc::Spill(m), Src::Imm(n)) if fits32(n) => self.line(&format!("mov {}, {n}", mem(m))),
                    (Loc::Spill(m), Src::Reg(r)) => self.line(&format!("mov {}, {r}", mem(m))),
                    (Loc::Spill(_), s) => {
                        self.load("rax", s);
                        self.store(*d, "rax");
                    }
                }
            }
            Inst::Bin(d, op, a, b) => match op {
                BinOp::Div | BinOp::Mod => self.divmod(*d, *op == BinOp::Mod, *a, *b),
                BinOp::UDiv | BinOp::UMod => self.udivmod(*d, *op == BinOp::UMod, *a, *b),
                BinOp::Shl | BinOp::Shr => self.shift(*d, *op == BinOp::Shl, *a, *b),
                _ => self.alu(*d, *op, *a, *b),
            },
            Inst::DivTest(d, a, c) => {
                self.div_test(*a, *c);
                self.line("setae al");
                self.line("movzx eax, al");
                self.store(*d, "rax");
            }
            Inst::Neg(d, a) => {
                let tr = self.target(*d);
                let s = self.src(*a);
                self.load(tr, s);
                self.line(&format!("neg {tr}"));
                if self.f.checked {
                    self.trap("o");
                }
                self.store(*d, tr);
            }
            Inst::Compl(d, a) => {
                let tr = self.target(*d);
                let s = self.src(*a);
                self.load(tr, s);
                self.line(&format!("not {tr}"));
                self.store(*d, tr);
            }
            Inst::NotB(d, a) => {
                let tr = self.target(*d);
                let s = self.src(*a);
                self.load(tr, s);
                self.line(&format!("xor {tr}, 1"));
                self.store(*d, tr);
            }
            Inst::Cmp(d, cc, a, b) => {
                let (l, r) = self.cmp_operands(*a, *b);
                self.line(&format!("cmp {l}, {r}"));
                self.line(&format!("set{} al", cc.suffix()));
                self.line("movzx eax, al");
                self.store(*d, "rax");
            }
            Inst::Load(d, base, idx, off, _) => {
                let a = self.addr(*base, *idx, *off);
                if self.is_f(*d) {
                    let tr = self.ftarget(*d);
                    self.line(&format!("movsd {tr}, qword ptr {a}"));
                    self.fstore(*d, tr);
                } else {
                    let tr = self.target(*d);
                    self.line(&format!("mov {tr}, qword ptr {a}"));
                    self.store(*d, tr);
                }
            }
            Inst::Store(base, idx, off, v, _) => {
                let a = self.addr(*base, *idx, *off);
                let sv = self.src(*v);
                let is_f = matches!(v, Val::V(x) if self.is_f(*x));
                match sv {
                    Src::Reg(r) if is_f => self.line(&format!("movsd qword ptr {a}, {r}")),
                    Src::Reg(r) => self.line(&format!("mov qword ptr {a}, {r}")),
                    Src::Imm(n) if fits32(n) => self.line(&format!("mov qword ptr {a}, {n}")),
                    s => {
                        self.load("rdx", s);
                        self.line(&format!("mov qword ptr {a}, rdx"));
                    }
                }
            }
            Inst::GLoad(d, name) if self.is_f(*d) => {
                let tr = self.ftarget(*d);
                self.line(&format!("movsd {tr}, qword ptr [rip + seto_g_{name}]"));
                self.fstore(*d, tr);
            }
            Inst::GStore(name, v) if matches!(v, Val::V(x) if self.is_f(*x)) => {
                match self.src(*v) {
                    Src::Reg(r) => self.line(&format!("movsd qword ptr [rip + seto_g_{name}], {r}")),
                    s => {
                        self.load("rax", s);
                        self.line(&format!("mov qword ptr [rip + seto_g_{name}], rax"));
                    }
                }
            }
            Inst::GLoad(d, name) => {
                let tr = self.target(*d);
                self.line(&format!("mov {tr}, qword ptr [rip + seto_g_{name}]"));
                self.store(*d, tr);
            }
            Inst::GStore(name, v) => {
                let s = self.src(*v);
                match s {
                    Src::Imm(n) if fits32(n) => self.line(&format!("mov qword ptr [rip + seto_g_{name}], {n}")),
                    Src::Reg(r) => self.line(&format!("mov qword ptr [rip + seto_g_{name}], {r}")),
                    s => {
                        self.load("rax", s);
                        self.line(&format!("mov qword ptr [rip + seto_g_{name}], rax"));
                    }
                }
            }
            Inst::Call(d, sym, args) => {
                let cold = super::opt::COLD_CALLS.contains(&sym.as_str());
                if cold {
                    self.cold_move(false);
                }
                // f64 arguments travel as raw bits in the integer argument registers
                let mut moves: Vec<(&'static str, Src)> = Vec::new();
                let mut xmoves: Vec<(&'static str, &'static str)> = Vec::new();
                for (k, a) in args.iter().enumerate() {
                    match self.src(*a) {
                        Src::Reg(r) if r.starts_with("xmm") => xmoves.push((ARGS[k], r)),
                        s => moves.push((ARGS[k], s)),
                    }
                }
                self.parallel_move(moves);
                for (g, x) in xmoves {
                    self.line(&format!("movq {g}, {x}"));
                }
                self.line(&format!("call {sym}"));
                if cold {
                    self.cold_move(true);
                }
                if let Some(d) = d {
                    if self.is_f(*d) {
                        match self.a.loc[*d] {
                            Loc::Reg(r) => self.line(&format!("movq {r}, rax")),
                            Loc::Spill(m) => self.line(&format!("mov {}, rax", mem(m))),
                            Loc::Unused => {}
                        }
                    } else {
                        self.store(*d, "rax");
                    }
                }
            }
        }
    }

    fn alu(&mut self, d: V, op: BinOp, a: Val, b: Val) {
        let mnem = match op {
            BinOp::Add | BinOp::AddW => "add",
            BinOp::Sub | BinOp::SubW => "sub",
            BinOp::Mul | BinOp::MulW => "imul",
            BinOp::And => "and",
            BinOp::Or => "or",
            _ => "xor",
        };
        let (mut a, mut b) = (a, b);
        // a multiplication that cannot trap by a small constant: a shift or one `lea`
        if op == BinOp::MulW {
            if let (Val::Imm(c), Val::V(_)) | (Val::V(_), Val::Imm(c)) = (a, b) {
                let x = if matches!(a, Val::Imm(_)) { b } else { a };
                if c >= 2 && c.count_ones() == 1 || matches!(c, 3 | 5 | 9) {
                    let tr = self.target(d);
                    let sx = self.src(x);
                    if c.count_ones() == 1 {
                        self.load(tr, sx);
                        self.line(&format!("shl {tr}, {}", c.trailing_zeros()));
                    } else {
                        let r = match sx {
                            Src::Reg(r) => r,
                            s => {
                                self.load(tr, s);
                                tr
                            }
                        };
                        self.line(&format!("lea {tr}, [{r} + {r}*{}]", c - 1));
                    }
                    self.store(d, tr);
                    return;
                }
            }
        }
        let mut tr = self.target(d);
        // `d = a + b` into a register that is neither: one `lea` instead of a move and an add (no flags: only
        // for the additions that cannot trap)
        if matches!(op, BinOp::AddW) || (op == BinOp::Add && !self.f.checked) {
            if let (Loc::Reg(dr), Some(ra)) = (self.a.loc[d], self.reg_of(a)) {
                if !dr.starts_with("xmm") && dr != ra && self.reg_of(b) != Some(dr) {
                    match self.src(b) {
                        Src::Reg(rb) => {
                            self.line(&format!("lea {dr}, [{ra} + {rb}]"));
                            return;
                        }
                        Src::Imm(n) if fits32(n) => {
                            self.line(&format!("lea {dr}, [{ra} + {n}]"));
                            return;
                        }
                        _ => {}
                    }
                }
            }
        }
        // `b` already sits in the register the result is built in
        if self.reg_of(b) == Some(tr) && self.reg_of(a) != Some(tr) {
            if op.commutative() {
                std::mem::swap(&mut a, &mut b);
            } else {
                tr = "rax";
            }
        }
        let sa = self.src(a);
        self.load(tr, sa);
        let sb = self.src(b);
        let bt = self.operand(sb);
        self.line(&format!("{mnem} {tr}, {bt}"));
        if self.f.checked && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            self.trap("o");
        }
        self.store(d, tr);
    }

    fn divmod(&mut self, d: V, is_mod: bool, a: Val, b: Val) {
        match self.src(b) {
            Src::Imm(0) => {
                self.needs_div0 = true;
                self.line(&format!("jmp .Ldz_{}", self.f.sym));
            }
            Src::Imm(c) if c != -1 => {
                let sa = self.src(a);
                self.load("rax", sa);
                for l in crate::optimize::signed_div(c, is_mod) {
                    self.out.push_str(&l);
                    self.out.push('\n');
                }
                self.store(d, "rax");
            }
            sb => {
                self.load("rcx", sb);
                let sa = self.src(a);
                self.load("rax", sa);
                self.labels += 1;
                let id = self.labels;
                self.needs_div0 = true;
                let sym = self.f.sym.clone();
                self.line("test rcx, rcx");
                self.line(&format!("jz .Ldz_{sym}"));
                self.line("cmp rcx, -1");
                self.line(&format!("jne .Lir_dv{id}_{sym}"));
                if !is_mod {
                    self.line("neg rax");
                    if self.f.checked {
                        self.trap("o");
                    }
                } else {
                    if self.f.checked {
                        self.line("mov rdx, -9223372036854775808");
                        self.line("cmp rax, rdx");
                        self.trap("e");
                    }
                    self.line("xor eax, eax");
                }
                self.line(&format!("jmp .Lir_dn{id}_{sym}"));
                let _ = writeln!(self.out, ".Lir_dv{id}_{sym}:");
                self.line("cqo");
                self.line("idiv rcx");
                if is_mod {
                    self.line("mov rax, rdx");
                }
                let _ = writeln!(self.out, ".Lir_dn{id}_{sym}:");
                self.store(d, "rax");
            }
        }
    }

    /// `a / c` or `a % c` for `a >= 0` and a constant `c >= 2`: a multiply by a magic number and a shift.
    fn udivmod(&mut self, d: V, is_mod: bool, a: Val, c: Val) {
        let Val::Imm(c) = c else { unreachable!("UDiv needs a constant divisor") };
        let sa = self.src(a);
        if c & (c - 1) == 0 {
            let k = c.trailing_zeros();
            let tr = self.target(d);
            self.load(tr, sa);
            if is_mod {
                if fits32(c - 1) {
                    self.line(&format!("and {tr}, {}", c - 1));
                } else {
                    self.line(&format!("mov rcx, {}", c - 1));
                    self.line(&format!("and {tr}, rcx"));
                }
            } else {
                self.line(&format!("shr {tr}, {k}"));
            }
            self.store(d, tr);
            return;
        }
        let (m, shift) = crate::optimize::unsigned_magic(c as u64);
        self.load("rcx", sa);
        match self.consts.get(&(m as i64)) {
            Some(r) => self.line(&format!("mov rax, {r}")),
            None => self.line(&format!("mov rax, {}", m as i64)),
        }
        self.line("mul rcx");
        if shift > 0 {
            self.line(&format!("shr rdx, {shift}"));
        }
        if !is_mod {
            self.store(d, "rdx");
            return;
        }
        if fits32(c) {
            self.line(&format!("imul rdx, rdx, {c}"));
        } else {
            self.line(&format!("mov rax, {c}"));
            self.line("imul rdx, rax");
        }
        self.line("mov rax, rcx");
        self.line("sub rax, rdx");
        self.store(d, "rax");
    }

    /// Is `x` not read again after the instruction being emitted?
    fn dead_after(&self, x: V) -> bool {
        let (b, k) = self.at;
        let blk = &self.f.blocks[b];
        !self.live_out[b][x] && !blk.insts[k + 1..].iter().any(|i| super::alloc::uses(i).contains(&x)) && !super::alloc::term_uses(&blk.term).contains(&x)
    }

    /// The comparison that decides divisibility by `c` (see `optimize::divisibility_test`): afterwards CF is
    /// set when `a` is NOT divisible (`jae`/`setae` mean divisible).
    fn div_test(&mut self, a: Val, c: i64) {
        let sa = self.src(a);
        // a power of two: the low bits decide, whatever the sign. `bt` copies the lowest bit into CF (set when odd, so
        // not divisible by 2); for 4, 8, ... the masked bits are negated, which sets CF unless they are all zero
        if c > 1 && c & (c - 1) == 0 {
            if c == 2 {
                match sa {
                    Src::Reg(r) if !r.starts_with("xmm") => self.line(&format!("bt {r}, 0")),
                    s => {
                        self.load("rax", s);
                        self.line("bt rax, 0");
                    }
                }
            } else {
                self.load("rax", sa);
                if fits32(c - 1) {
                    self.line(&format!("and rax, {}", c - 1));
                } else {
                    self.line(&format!("mov rcx, {}", c - 1));
                    self.line("and rax, rcx");
                }
                self.line("neg rax");
            }
            return;
        }
        let (inv, rot, limit) = crate::optimize::divisibility_test(c);
        // a register nobody reads afterwards can be multiplied in place
        let own = match (a, sa) {
            (Val::V(x), Src::Reg(r)) if !r.starts_with("xmm") && self.dead_after(x) => Some(r),
            _ => None,
        };
        if let (Some(w), Some(r)) = (own, self.consts.get(&(inv as i64)).copied()) {
            if inv != 1 {
                self.line(&format!("imul {w}, {r}"));
                if rot > 0 {
                    self.line(&format!("ror {w}, {rot}"));
                }
                match self.consts.get(&(limit as i64)) {
                    Some(l) => self.line(&format!("cmp {l}, {w}")),
                    None => {
                        self.line(&format!("mov rcx, {}", limit as i64));
                        self.line(&format!("cmp rcx, {w}"));
                    }
                }
                return;
            }
        }
        if inv != 1 {
            if let Some(r) = self.consts.get(&(inv as i64)).copied() {
                self.load("rax", sa);
                self.line(&format!("imul rax, {r}"));
            } else {
                self.line(&format!("mov rax, {}", inv as i64));
                match sa {
                    Src::Reg(r) => self.line(&format!("imul rax, {r}")),
                    Src::Mem(m) => self.line(&format!("imul rax, {}", mem(m))),
                    Src::Imm(_) => {
                        self.load("rcx", sa);
                        self.line("imul rax, rcx");
                    }
                }
            }
        } else {
            self.load("rax", sa);
        }
        if rot > 0 {
            self.line(&format!("ror rax, {rot}"));
        }
        match self.consts.get(&(limit as i64)) {
            Some(r) => self.line(&format!("cmp {r}, rax")),
            None => {
                self.line(&format!("mov rcx, {}", limit as i64));
                self.line("cmp rcx, rax");
            }
        }
    }

    /// When `next` is an arithmetic instruction reading `t`, the value just loaded from memory, emit it with the
    /// memory operand in place of `t` and return true.
    fn fuse_load(&mut self, next: &Inst, t: V, base: Val, idx: Option<Val>, off: i64) -> bool {
        let Inst::Bin(d, op, x, y) = next else { return false };
        if !matches!(op, BinOp::Add | BinOp::AddW | BinOp::Sub | BinOp::SubW | BinOp::Mul | BinOp::MulW | BinOp::And | BinOp::Or | BinOp::Xor) || self.is_f(*d) {
            return false;
        }
        let a = if *y == Val::V(t) && *x != Val::V(t) {
            *x
        } else if *x == Val::V(t) && *y != Val::V(t) && op.commutative() {
            *y
        } else {
            return false;
        };
        let tr = self.target(*d);
        if tr == "rax" {
            return false;
        }
        // the address must not use the register the result is built in (the first operand is loaded there first)
        let uses_tr = |v: Val| matches!(self.src(v), Src::Reg(r) if r == tr);
        if uses_tr(base) || idx.is_some_and(uses_tr) {
            return false;
        }
        let m = self.addr(base, idx, off);
        let sa = self.src(a);
        self.load(tr, sa);
        let mnem = match op {
            BinOp::Add | BinOp::AddW => "add",
            BinOp::Sub | BinOp::SubW => "sub",
            BinOp::Mul | BinOp::MulW => "imul",
            BinOp::And => "and",
            BinOp::Or => "or",
            _ => "xor",
        };
        self.line(&format!("{mnem} {tr}, qword ptr {m}"));
        if self.f.checked && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            self.trap("o");
        }
        self.store(*d, tr);
        true
    }

    /// Is `i` the instruction `v = v + t` or `v = v - t` (wrapping)?
    fn adds_carry(&self, i: &Inst, t: V) -> bool {
        matches!(i, Inst::Bin(v, BinOp::AddW | BinOp::SubW, Val::V(x), Val::V(c)) if v == x && *c == t && *v != t && !self.is_f(*v))
    }

    /// The memory operand `[base + idx*8 + off]`; a spilled base goes through rax and a spilled index through rcx.
    fn addr(&mut self, base: Val, idx: Option<Val>, off: i64) -> String {
        let b = match self.src(base) {
            Src::Reg(r) => r.to_string(),
            s => {
                self.load("rax", s);
                "rax".to_string()
            }
        };
        let sign = |n: i64| if n < 0 { format!("- {}", -n) } else { format!("+ {n}") };
        match idx {
            None => format!("[{b} {}]", sign(off)),
            Some(i) => match self.src(i) {
                Src::Imm(k) => format!("[{b} {}]", sign(off + 8 * k)),
                Src::Reg(r) => format!("[{b} + {r}*8 {}]", sign(off)),
                s => {
                    self.load("rcx", s);
                    format!("[{b} + rcx*8 {}]", sign(off))
                }
            },
        }
    }

    fn shift(&mut self, d: V, left: bool, a: Val, b: Val) {
        let mnem = if left { "shl" } else { "sar" };
        match self.src(b) {
            Src::Imm(k) if (0..64).contains(&k) || !self.f.checked => {
                let k = k & 63;
                let tr = self.target(d);
                let sa = self.src(a);
                self.load(tr, sa);
                self.line(&format!("{mnem} {tr}, {k}"));
                self.store(d, tr);
            }
            Src::Imm(_) => {
                // a constant shift amount out of range: always the overflow trap
                self.needs_ovf = true;
                self.line(&format!("jmp .Lovf_{}", self.f.sym));
            }
            sb => {
                self.load("rcx", sb);
                if self.f.checked {
                    self.line("cmp rcx, 64");
                    self.trap("ae");
                } else {
                    self.line("and rcx, 63");
                }
                let sa = self.src(a);
                self.load("rax", sa);
                self.line(&format!("{mnem} rax, cl"));
                self.store(d, "rax");
            }
        }
    }

    /// The two operands of a `cmp`, loading what has to go through a register.
    fn cmp_operands(&mut self, a: Val, b: Val) -> (String, String) {
        let sa = self.src(a);
        let sb = self.src(b);
        let l = match sa {
            Src::Reg(r) => r.to_string(),
            Src::Mem(m) if !matches!(sb, Src::Mem(_)) => mem(m),
            s => {
                self.load("rax", s);
                "rax".to_string()
            }
        };
        let r = self.operand(sb);
        (l, r)
    }

    fn term(&mut self, b: usize, t: &Term) {
        let next = b + 1;
        match t {
            Term::Jmp(x) => {
                if *x != next {
                    let l = self.block_label(*x);
                    self.line(&format!("jmp {l}"));
                }
            }
            Term::Br(cc, a, c, yes, no) => {
                let (sfx, inv) = match self.fused {
                    Some(s) => (s, if s == "ae" { "b" } else { "ae" }),
                    None => {
                        let (l, r) = self.cmp_operands(*a, *c);
                        self.line(&format!("cmp {l}, {r}"));
                        (cc.suffix(), cc.invert().suffix())
                    }
                };
                let (ly, ln) = (self.block_label(*yes), self.block_label(*no));
                if *yes == next {
                    self.line(&format!("j{inv} {ln}"));
                } else if *no != next && self.depth[*no] > self.depth[*yes] {
                    // neither follows: the conditional jump goes to the one in the deeper loop (the loop's own
                    // header, normally), so that an iteration costs one taken branch
                    self.line(&format!("j{inv} {ln}"));
                    self.line(&format!("jmp {ly}"));
                } else {
                    self.line(&format!("j{sfx} {ly}"));
                    if *no != next {
                        self.line(&format!("jmp {ln}"));
                    }
                }
            }
            Term::FBr(cc, a, c, yes, no) => {
                let (sa, sc) = (self.src(*a), self.src(*c));
                // an operand already in an SSE register is compared where it is
                let xa = self.freg(sa, "xmm0");
                let xc = self.freg(sc, "xmm1");
                let (ly, ln) = (self.block_label(*yes), self.block_label(*no));
                // jump to `yes` when the comparison holds; an unordered result (a NaN) never holds, except for `!=`
                match cc {
                    Cc::Lt | Cc::Le | Cc::Gt | Cc::Ge => {
                        let (ops, hold, fail) = match cc {
                            Cc::Lt => (format!("{xc}, {xa}"), "a", "be"),
                            Cc::Le => (format!("{xc}, {xa}"), "ae", "b"),
                            Cc::Gt => (format!("{xa}, {xc}"), "a", "be"),
                            _ => (format!("{xa}, {xc}"), "ae", "b"),
                        };
                        self.line(&format!("ucomisd {ops}"));
                        if *yes == next {
                            self.line(&format!("j{fail} {ln}"));
                        } else {
                            self.line(&format!("j{hold} {ly}"));
                            if *no != next {
                                self.line(&format!("jmp {ln}"));
                            }
                        }
                    }
                    Cc::Eq => {
                        self.line(&format!("ucomisd {xa}, {xc}"));
                        self.line(&format!("jp {ln}"));
                        if *yes == next {
                            self.line(&format!("jne {ln}"));
                        } else {
                            self.line(&format!("je {ly}"));
                            if *no != next {
                                self.line(&format!("jmp {ln}"));
                            }
                        }
                    }
                    Cc::Ne => {
                        self.line(&format!("ucomisd {xa}, {xc}"));
                        self.line(&format!("jp {ly}"));
                        if *no == next {
                            self.line(&format!("jne {ly}"));
                        } else {
                            self.line(&format!("jne {ly}"));
                            self.line(&format!("jmp {ln}"));
                        }
                    }
                    Cc::Ult | Cc::Ule | Cc::Ugt | Cc::Uge => unreachable!("no unsigned float comparison"),
                }
            }
            Term::Trap(k) => {
                self.line("and rsp, -16");
                self.line(&format!("lea rdi, [rip + .LCMSG_{k}_]"));
                self.line("call rt_die");
            }
            Term::Ret(v) => {
                let s = self.src(*v);
                match s {
                    Src::Reg(r) if r.starts_with("xmm") => self.line(&format!("movq rax, {r}")),
                    s => self.load("rax", s),
                }
                if self.wrap.as_ref().is_none_or(|(_, region)| region[b]) {
                    for (j, r) in self.a.saved.clone().into_iter().enumerate() {
                        let m = mem(self.a.nspill + j);
                        self.line(&format!("mov {r}, {m}"));
                    }
                    self.line("leave");
                } else if !self.defer_frame {
                    self.line("leave");
                }
                self.line("ret");
            }
        }
    }
}
