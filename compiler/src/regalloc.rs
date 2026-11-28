//! Register promotion: keep the hottest locals in callee-saved registers instead of memory.
//!
//! The code generator is a stack machine whose locals live in frame slots `[rbp - 8*(n+1)]` and
//! whose top-level variables live in `.bss` globals, so a loop counter or an accumulator costs a
//! load and a store (and a store-to-load forwarding stall) on every iteration. This pass runs on
//! the finished assembly, after the peephole optimizer, and rewrites each function independently:
//!
//! 1. A *candidate* is a frame slot, or (in `main`) a global that no other function mentions.
//! 2. A candidate is *promotable* when every instruction touching it is one of a whitelist of forms
//!    that accept a 64-bit register in place of the memory operand (`mov`, the two-operand ALU
//!    operations, `push`, `movq` to or from xmm, ...), it is never accessed with another size, and
//!    its address is never taken (`lea`). If a function takes any slot's address, none of its slots
//!    are touched (a callee could reach the neighbours through it); the same holds for a function
//!    that uses rbp in a way the pass does not understand. A candidate that is only ever written is
//!    dead, and its stores are deleted.
//! 3. Up to five candidates, those with the highest use count weighted by loop depth (8^depth, found
//!    from backward jumps), get `rbx`, `r12`..`r15`. These are callee-saved in the System V ABI, so
//!    calls, including those into the runtime, preserve them, and no code the compiler or the
//!    runtime emits uses them for anything else.
//! 4. The function saves the registers it uses in new frame slots (the frame grows, staying 16-byte
//!    aligned) right after the prologue and restores them before each `leave`. Promoted globals are
//!    loaded once at entry; nobody else reads them, so they are never stored back.
//!
//! Every rewritten instruction keeps its flags behaviour (a memory operand becomes a register
//! operand of the same instruction), so overflow checks and conditional jumps are unaffected.

use crate::lir::{self, is_reg64, parse_ins, Ins, Loc, Opnd};
use std::collections::{HashMap, HashSet};

const REGS: [&str; 5] = ["rbx", "r12", "r13", "r14", "r15"];
/// A candidate must weigh at least this much (one use in a loop is 8) to be worth a save/restore.
const MIN_WEIGHT: u64 = 8;

/// Promote locals in every function of the assembly text. With `annotate`, each promoted function
/// gets a `# regalloc:` comment line describing the assignment (for `--emit-ir`).
pub fn promote(asm: &str, annotate: bool) -> String {
    let mut lines: Vec<String> = asm.lines().map(String::from).collect();
    let funcs = lir::functions(&lines);
    let eligible = eligible_globals(&lines, &funcs);
    let none = HashSet::new();
    let mut edits: Vec<(usize, usize, Vec<String>)> = Vec::new();
    for (name, start, end) in &funcs {
        let globals = if name == "main" { &eligible } else { &none };
        if let Some(new) = promote_function(&lines[*start..*end], globals, annotate) {
            edits.push((*start, *end, new));
        }
    }
    for (start, end, new) in edits.into_iter().rev() {
        lines.splice(start..end, new);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// Globals that only `main` mentions. Any other occurrence of the symbol (in another function, in
/// data, as `lea`) makes it ineligible; `.bss`/`.data` definitions (`sym:`) do not count.
fn eligible_globals(lines: &[String], funcs: &[(String, usize, usize)]) -> HashSet<String> {
    let mut in_main: HashSet<String> = HashSet::new();
    let mut elsewhere: HashSet<String> = HashSet::new();
    let main_range = funcs.iter().find(|f| f.0 == "main").map(|f| (f.1, f.2));
    for (i, l) in lines.iter().enumerate() {
        if !l.contains("seto_g_") {
            continue;
        }
        let inside = main_range.is_some_and(|(s, e)| i >= s && i < e);
        let is_def = !l.starts_with(' ') && l.ends_with(':');
        for tok in l.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
            if tok.starts_with("seto_g_") {
                if inside {
                    in_main.insert(tok.to_string());
                } else if !is_def {
                    elsewhere.insert(tok.to_string());
                }
            }
        }
    }
    in_main.difference(&elsewhere).cloned().collect()
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Cand {
    Slot(i64),
    Global(String),
}

/// May `ins` use its memory operand `at` as a 64-bit register instead? The operand must also be
/// accessed as a whole word (`size` is `qword` or absent).
fn register_form_ok(ins: &Ins, at: usize) -> bool {
    let whole = |o: &Opnd| matches!(o, Opnd::Mem { size, .. } if size.as_deref().is_none_or(|s| s == "qword"));
    let qword = |o: &Opnd| matches!(o, Opnd::Mem { size: Some(s), .. } if s == "qword");
    let reg64 = |o: &Opnd| matches!(o, Opnd::Reg(r) if is_reg64(r));
    let xmm = |o: &Opnd| matches!(o, Opnd::Reg(r) if r.starts_with("xmm"));
    let imm = |o: &Opnd| matches!(o, Opnd::Imm(_));
    let ops = &ins.ops;
    if !whole(&ops[at]) {
        return false;
    }
    match (ins.mn.as_str(), ops.len()) {
        ("mov", 2) => {
            (at == 1 && reg64(&ops[0])) || (at == 0 && reg64(&ops[1])) || (at == 0 && qword(&ops[0]) && imm(&ops[1]))
        }
        ("add" | "sub" | "and" | "or" | "xor" | "cmp" | "test" | "adc" | "sbb", 2) => {
            (at == 1 && reg64(&ops[0])) || (at == 0 && reg64(&ops[1])) || (at == 0 && qword(&ops[0]) && imm(&ops[1]))
        }
        ("imul", 2) => at == 1 && reg64(&ops[0]),
        ("imul", 3) => at == 1 && reg64(&ops[0]) && imm(&ops[2]),
        ("imul" | "mul" | "idiv" | "div" | "neg" | "not" | "inc" | "dec", 1) => qword(&ops[0]),
        ("push" | "pop", 1) => qword(&ops[0]) || at == 0,
        ("shl" | "shr" | "sar" | "rol" | "ror", 2) => at == 0 && qword(&ops[0]),
        ("movq", 2) => (at == 1 && xmm(&ops[0])) || (at == 0 && xmm(&ops[1])),
        ("cvtsi2sd", 2) => at == 1 && xmm(&ops[0]) && qword(&ops[1]),
        (m, 2) if m.starts_with("cmov") => at == 1 && reg64(&ops[0]),
        _ => false,
    }
}

fn weight(depth: u32) -> u64 {
    8u64.pow(depth.min(4))
}

/// Record one use of a candidate: its weight, and whether it is a pure store (`mov cand, x`) or a
/// load of some kind (anything that reads it).
fn note_use(
    weights: &mut HashMap<Cand, u64>,
    loads: &mut HashMap<Cand, u64>,
    stores: &mut HashSet<Cand>,
    c: Cand,
    x: &Ins,
    at: usize,
    depth: u32,
) {
    *weights.entry(c.clone()).or_insert(0) += weight(depth);
    if x.mn == "mov" && at == 0 {
        stores.insert(c);
    } else {
        *loads.entry(c).or_insert(0) += 1;
    }
}

/// Rewrite one function (its lines, label first), or `None` when nothing is worth promoting or the
/// function is not in the shape the pass understands.
fn promote_function(lines: &[String], globals: &HashSet<String>, annotate: bool) -> Option<Vec<String>> {
    // ---- shape: label, push rbp, mov rbp, rsp, [sub rsp, N] -----------------------------------
    if lines.len() < 4 || lines[1].trim() != "push rbp" || lines[2].trim() != "mov rbp, rsp" {
        return None;
    }
    if lines[3].trim() == "# seto-ir" {
        return None; // register-allocated by the IR back end already
    }
    let (frame, body_start) = match lines[3].trim().strip_prefix("sub rsp, ") {
        Some(n) => (n.trim().parse::<i64>().ok()?, 4),
        None => (0, 3),
    };
    if frame % 16 != 0 {
        return None;
    }

    // ---- parse and classify -------------------------------------------------------------------
    let mut ins: Vec<Option<Ins>> = Vec::with_capacity(lines.len());
    let mut labels: HashMap<&str, usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        if i < body_start {
            ins.push(None);
        } else if l.starts_with(' ') {
            ins.push(Some(parse_ins(l)));
        } else {
            if l.ends_with(':') {
                labels.insert(l.trim_end_matches(':'), i);
            }
            ins.push(None);
            if !l.ends_with(':') && !l.starts_with('.') {
                return None; // not an instruction, not a label, not a directive: leave it alone
            }
        }
    }

    // loop depth from backward jumps
    let mut depth = vec![0u32; lines.len() + 1];
    for (i, x) in ins.iter().enumerate() {
        if let Some(x) = x {
            if x.mn.starts_with('j') {
                if let Some(Opnd::Name(t)) = x.ops.first() {
                    if let Some(&target) = labels.get(t.as_str()) {
                        if target <= i {
                            for d in &mut depth[target..=i] {
                                *d += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    let mut weights: HashMap<Cand, u64> = HashMap::new();
    let mut loads: HashMap<Cand, u64> = HashMap::new();
    let mut stores: HashSet<Cand> = HashSet::new();
    let mut bad: HashSet<Cand> = HashSet::new();
    let mut slots_escape = false;
    let mut rets = 0usize;
    for (i, x) in ins.iter().enumerate() {
        let Some(x) = x else { continue };
        if x.mn == "leave" {
            if lines.get(i + 1).map(|l| l.trim()) != Some("ret") {
                return None;
            }
            continue;
        }
        if x.mn == "ret" {
            if i == 0 || ins[i - 1].as_ref().map(|p| p.mn.as_str()) != Some("leave") {
                return None;
            }
            rets += 1;
            continue;
        }
        for (k, o) in x.ops.iter().enumerate() {
            match o {
                Opnd::Reg(r) if r == "rbp" => return None, // rbp used as a value: the frame escapes
                Opnd::Mem { loc: Loc::Frame, .. } => return None,
                Opnd::Mem { loc: Loc::Slot(n), .. } => {
                    let c = Cand::Slot(*n);
                    if x.mn == "lea" {
                        // the address escapes: a callee may reach neighbouring slots through it,
                        // so no slot of this function is touched
                        slots_escape = true;
                    } else if !register_form_ok(x, k) {
                        bad.insert(c);
                    } else {
                        note_use(&mut weights, &mut loads, &mut stores, c, x, k, depth[i]);
                    }
                }
                Opnd::Mem { loc: Loc::Global(g), .. } if globals.contains(g) => {
                    let c = Cand::Global(g.clone());
                    if x.mn == "lea" || !register_form_ok(x, k) {
                        bad.insert(c);
                    } else {
                        note_use(&mut weights, &mut loads, &mut stores, c, x, k, depth[i]);
                    }
                }
                Opnd::Mem { loc: Loc::GlobalPart(g), .. } if globals.contains(g) => {
                    bad.insert(Cand::Global(g.clone()));
                }
                Opnd::Name(n) if n.contains("seto_g_") => {
                    // a symbol operand (`lea`, `call`, ...): the global's address is taken
                    for g in globals {
                        if n.contains(g.as_str()) {
                            bad.insert(Cand::Global(g.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if rets == 0 {
        return None;
    }
    if slots_escape {
        for c in weights.keys().chain(stores.iter()) {
            if matches!(c, Cand::Slot(_)) {
                bad.insert(c.clone());
            }
        }
    }

    // a candidate that is only ever written is dead: its stores can go
    let dead: HashSet<Cand> = stores.iter().filter(|c| !bad.contains(*c) && !loads.contains_key(*c)).cloned().collect();
    let is_dead_store = |x: &Ins| {
        x.mn == "mov"
            && match x.ops.first() {
                Some(Opnd::Mem { loc: Loc::Slot(n), .. }) => dead.contains(&Cand::Slot(*n)),
                Some(Opnd::Mem { loc: Loc::Global(g), .. }) => dead.contains(&Cand::Global(g.clone())),
                _ => false,
            }
    };

    // ---- choose -------------------------------------------------------------------------------
    let mut chosen: Vec<(Cand, u64)> =
        weights.into_iter().filter(|(c, w)| !bad.contains(c) && !dead.contains(c) && *w >= MIN_WEIGHT).collect();
    chosen.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| format!("{:?}", a.0).cmp(&format!("{:?}", b.0))));
    chosen.truncate(REGS.len());
    if chosen.is_empty() && dead.is_empty() {
        return None;
    }
    let assign: HashMap<Cand, &str> = chosen.iter().enumerate().map(|(i, (c, _))| (c.clone(), REGS[i])).collect();
    let used = chosen.len() as i64;
    let new_frame = (frame + 8 * used + 15) / 16 * 16;
    let save_at = |i: i64| format!("[rbp - {}]", frame + 8 * (i + 1));

    // ---- rewrite ------------------------------------------------------------------------------
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 4 * REGS.len());
    out.push(lines[0].clone());
    out.push(lines[1].clone());
    out.push(lines[2].clone());
    if chosen.is_empty() {
        if body_start == 4 {
            out.push(lines[3].clone());
        }
    } else if annotate {
        let desc: Vec<String> = chosen
            .iter()
            .enumerate()
            .map(|(i, (c, w))| match c {
                Cand::Slot(n) => format!("[rbp - {n}] -> {} (weight {w})", REGS[i]),
                Cand::Global(g) => format!("{g} -> {} (weight {w})", REGS[i]),
            })
            .collect();
        out.push(format!("    # regalloc: {}", desc.join("; ")));
    }
    if !chosen.is_empty() {
        out.push(format!("    sub rsp, {new_frame}"));
        for (i, (_, _)) in chosen.iter().enumerate() {
            out.push(format!("    mov {}, {}", save_at(i as i64), REGS[i]));
        }
        for (c, _) in &chosen {
            if let Cand::Global(g) = c {
                out.push(format!("    mov {}, [rip + {g}]", assign[c]));
            }
        }
    }
    for (i, l) in lines.iter().enumerate().skip(body_start) {
        let Some(x) = &ins[i] else {
            out.push(l.clone());
            continue;
        };
        if x.mn == "leave" {
            for (j, _) in chosen.iter().enumerate() {
                out.push(format!("    mov {}, {}", REGS[j], save_at(j as i64)));
            }
            out.push(l.clone());
            continue;
        }
        if is_dead_store(x) {
            continue;
        }
        let touched = x.ops.iter().any(|o| match o {
            Opnd::Mem { loc: Loc::Slot(n), .. } => assign.contains_key(&Cand::Slot(*n)),
            Opnd::Mem { loc: Loc::Global(g), .. } => assign.contains_key(&Cand::Global(g.clone())),
            _ => false,
        });
        if !touched {
            out.push(l.clone());
            continue;
        }
        let ops: Vec<String> = x
            .ops
            .iter()
            .zip(split_ops(l.trim()))
            .map(|(o, text)| match o {
                Opnd::Mem { loc: Loc::Slot(n), .. } if assign.contains_key(&Cand::Slot(*n)) => assign[&Cand::Slot(*n)].to_string(),
                Opnd::Mem { loc: Loc::Global(g), .. } if assign.contains_key(&Cand::Global(g.clone())) => {
                    assign[&Cand::Global(g.clone())].to_string()
                }
                _ => text.to_string(),
            })
            .collect();
        let new = format!("    {} {}", x.mn, ops.join(", "));
        // a move of a register into itself (`mov rbx, rbx`) is a no-op: drop it
        if x.mn == "mov" && ops.len() == 2 && ops[0] == ops[1] {
            continue;
        }
        out.push(new);
    }
    if !chosen.is_empty() {
        cleanup(&mut out);
    }
    Some(out)
}

/// The operand texts of an instruction line, split like `lir::parse_ins` does.
fn split_ops(line: &str) -> Vec<&str> {
    let rest = line.split_once(' ').map_or("", |x| x.1).trim();
    let rest = if line.starts_with("lock ") || line.starts_with("rep") { rest.split_once(' ').map_or("", |x| x.1).trim() } else { rest };
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in rest.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(rest[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = rest[start..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

// ---- cleanup of the chains promotion leaves behind ---------------------------------------------

/// Does the instruction line mention rax in any width (`rax`, `eax`, `ax`, `al`, `ah`), as an
/// operand or as the base of a memory operand?
fn mentions_rax(line: &str) -> bool {
    line.split(|c: char| !c.is_ascii_alphanumeric()).any(|t| matches!(t, "rax" | "eax" | "ax" | "al" | "ah"))
}

/// Instructions that read (or write) rax without naming it.
fn implicit_rax(x: &Ins) -> bool {
    matches!(
        x.mn.as_str(),
        "syscall" | "cqo" | "cdq" | "cdqe" | "cwde" | "cwd" | "cbw" | "rdtsc" | "cpuid" | "cmpxchg" | "xadd" | "xchg" | "mul" | "div" | "idiv"
            | "stosb" | "stosw" | "stosd" | "stosq" | "lodsb" | "lodsw" | "lodsd" | "lodsq" | "scasb" | "scasq"
    ) || (x.mn == "imul" && x.ops.len() == 1)
        || x.mn.starts_with("rep")
        || x.mn.starts_with("lock")
}

/// For every line, is rax live after it, i.e. may some path read its value before overwriting it?
/// A backward dataflow over the function's control-flow graph. Whatever is unclear counts as live:
/// a jump to an unknown label, an indirect jump, `ret` (rax is the return value), any instruction
/// that mentions rax other than as a plain overwrite.
fn rax_live_after(lines: &[String]) -> Vec<bool> {
    let n = lines.len();
    let mut labels: HashMap<&str, usize> = HashMap::new();
    for (i, l) in lines.iter().enumerate() {
        if !l.starts_with(' ') && l.ends_with(':') {
            labels.insert(l.trim_end_matches(':'), i);
        }
    }
    struct Node {
        reads: bool,
        kills: bool,
        succ: Vec<usize>,
        exit_live: bool,
    }
    let mut nodes: Vec<Node> = Vec::with_capacity(n);
    for (i, l) in lines.iter().enumerate() {
        let mut node = Node { reads: false, kills: false, succ: if i + 1 < n { vec![i + 1] } else { vec![] }, exit_live: i + 1 >= n };
        if l.starts_with(' ') {
            let x = parse_ins(l);
            let mn = x.mn.as_str();
            let target = match x.ops.first() {
                Some(Opnd::Name(t)) => labels.get(t.as_str()).copied(),
                _ => None,
            };
            if mn == "ret" {
                node.reads = true;
                node.succ.clear();
            } else if mn == "jmp" {
                node.succ.clear();
                match target {
                    Some(t) => node.succ.push(t),
                    None => node.exit_live = true,
                }
                node.reads = mentions_rax(l);
            } else if mn.starts_with('j') {
                match target {
                    Some(t) => node.succ.push(t),
                    None => node.exit_live = true,
                }
            } else if mn == "call" {
                node.reads = mentions_rax(l); // System V: nothing is passed in rax to a non-variadic callee
                node.kills = true;
            } else if implicit_rax(&x) {
                node.reads = true;
            } else if mentions_rax(l) {
                let overwrites = matches!(mn, "mov" | "movq" | "movzx" | "movsx" | "movsxd" | "lea" | "pop" | "cvttsd2si")
                    && matches!(x.ops.first(), Some(Opnd::Reg(r)) if r == "rax" || r == "eax")
                    && x.ops.iter().skip(1).all(|o| !matches!(o, Opnd::Reg(r) if matches!(r.as_str(), "rax" | "eax" | "ax" | "al" | "ah")))
                    && !l.contains("[rax")
                    && !l.contains("+ rax")
                    && !l.contains("* rax");
                let zeroing = mn == "xor" && x.ops.len() == 2 && x.ops[0] == x.ops[1] && matches!(&x.ops[0], Opnd::Reg(r) if r == "eax" || r == "rax");
                if overwrites || zeroing {
                    node.kills = true;
                } else {
                    node.reads = true;
                }
            }
        }
        nodes.push(node);
    }
    let mut live_in = vec![false; n];
    let mut live_out = vec![false; n];
    loop {
        let mut changed = false;
        for i in (0..n).rev() {
            let out = nodes[i].exit_live || nodes[i].succ.iter().any(|&s| live_in[s]);
            let inn = nodes[i].reads || (out && !nodes[i].kills);
            if out != live_out[i] || inn != live_in[i] {
                live_out[i] = out;
                live_in[i] = inn;
                changed = true;
            }
        }
        if !changed {
            return live_out;
        }
    }
}

/// Fold the chains that promotion leaves around rax, when rax is dead afterwards:
///   `mov rax, S ; mov D, rax`                    ->  `mov D, S`   (D a register, or S a register)
///   `mov rax, R ; OP rax, X ; mov R, rax`        ->  `OP R, X`    (OP add/sub/and/or/xor/imul, R promoted)
/// `mov` does not touch the flags and the folded operation sets the same flags as the original one,
/// so an overflow check that follows still sees the same result. Each round decides every fold from
/// one liveness snapshot; folding only removes writes of rax, so the snapshot stays valid.
fn cleanup(lines: &mut Vec<String>) {
    for _ in 0..4 {
        let live = rax_live_after(lines);
        let mut out: Vec<String> = Vec::with_capacity(lines.len());
        let mut changed = false;
        let mut i = 0;
        while i < lines.len() {
            let indented = |k: usize| lines.get(k).is_some_and(|l| l.starts_with(' '));
            if indented(i) && indented(i + 1) {
                let a = parse_ins(&lines[i]);
                let b = parse_ins(&lines[i + 1]);
                let is_rax = |o: Option<&Opnd>| matches!(o, Some(Opnd::Reg(r)) if r == "rax");
                if a.mn == "mov" && a.ops.len() == 2 && is_rax(a.ops.first()) {
                    // three-instruction form
                    if indented(i + 2) && !live[i + 2] {
                        if let Opnd::Reg(r) = &a.ops[1] {
                            let c = parse_ins(&lines[i + 2]);
                            let alu_ok = matches!(b.mn.as_str(), "add" | "sub" | "and" | "or" | "xor" | "imul");
                            let shape_ok = (b.ops.len() == 2 && is_rax(b.ops.first()))
                                || (b.mn == "imul" && b.ops.len() == 3 && is_rax(b.ops.first()) && is_rax(b.ops.get(1)));
                            let rest = split_ops(lines[i + 1].trim());
                            let x_text = if b.ops.len() == 3 { rest.get(2).copied() } else { rest.get(1).copied() };
                            let restores = c.mn == "mov" && c.ops.len() == 2 && c.ops[0] == Opnd::Reg(r.clone()) && is_rax(c.ops.get(1));
                            if let (true, true, true, true, Some(x_text)) = (REGS.contains(&r.as_str()), alu_ok, shape_ok, restores, x_text) {
                                if !mentions_rax(x_text) {
                                    out.push(if b.ops.len() == 3 { format!("    imul {r}, {r}, {x_text}") } else { format!("    {} {r}, {x_text}", b.mn) });
                                    i += 3;
                                    changed = true;
                                    continue;
                                }
                            }
                        }
                    }
                    // two-instruction form
                    if b.mn == "mov" && b.ops.len() == 2 && is_rax(b.ops.get(1)) && !live[i + 1] {
                        let d_reg = matches!(&b.ops[0], Opnd::Reg(r) if is_reg64(r) && r != "rax" && r != "rsp" && r != "rbp");
                        let d_mem_ok = matches!(&b.ops[0], Opnd::Mem { .. }) && matches!(&a.ops[1], Opnd::Reg(r) if is_reg64(r) && r != "rax");
                        let d_text = split_ops(lines[i + 1].trim())[0];
                        if (d_reg || d_mem_ok) && !mentions_rax(d_text) {
                            let s_text = split_ops(lines[i].trim())[1];
                            out.push(format!("    mov {d_text}, {s_text}"));
                            i += 2;
                            changed = true;
                            continue;
                        }
                    }
                }
            }
            out.push(lines[i].clone());
            i += 1;
        }
        *lines = out;
        if !changed {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> String {
        promote(text, false)
    }

    const LOOP: &str = ".intel_syntax noprefix\n.text\n.globl main\nmain:\n    push rbp\n    mov rbp, rsp\n    sub rsp, 32\n    mov qword ptr [rbp - 8], 0\n.Ltop:\n    mov rax, [rbp - 8]\n    cmp rax, 100\n    jge .Lend\n    add qword ptr [rbp - 8], 1\n    jmp .Ltop\n.Lend:\n    mov rdi, [rbp - 8]\n    call rt_print_int\n    xor eax, eax\n    leave\n    ret\n";

    #[test]
    fn promotes_a_loop_counter() {
        let out = run(LOOP);
        assert!(out.contains("sub rsp, 48"), "{out}");
        assert!(out.contains("mov [rbp - 40], rbx"), "{out}");
        assert!(out.contains("mov rbx, 0"), "{out}");
        assert!(out.contains("add rbx, 1"), "{out}");
        assert!(out.contains("mov rbx, [rbp - 40]\n    leave"), "{out}");
        assert!(!out.contains("[rbp - 8]"), "{out}");
    }

    #[test]
    fn address_taken_slot_stays() {
        let t = LOOP.replace("    xor eax, eax\n", "    lea rax, [rbp - 8]\n    xor eax, eax\n");
        assert_eq!(run(&t), t);
    }

    #[test]
    fn byte_access_stays() {
        let t = LOOP.replace("    xor eax, eax\n", "    movzx eax, byte ptr [rbp - 8]\n    xor eax, eax\n");
        assert_eq!(run(&t), t);
    }

    #[test]
    fn global_only_in_main_is_promoted_but_shared_one_is_not() {
        let t = ".text\nmain:\n    push rbp\n    mov rbp, rsp\n.Ltop:\n    mov rax, [rip + seto_g_a]\n    add rax, 1\n    mov [rip + seto_g_a], rax\n    mov rax, [rip + seto_g_b]\n    add rax, 1\n    mov [rip + seto_g_b], rax\n    cmp rax, 5\n    jl .Ltop\n    leave\n    ret\nseto_f:\n    push rbp\n    mov rbp, rsp\n    mov rax, [rip + seto_g_b]\n    leave\n    ret\n.bss\nseto_g_a:\n    .zero 8\nseto_g_b:\n    .zero 8\n";
        let out = run(t);
        assert!(out.contains("mov rbx, [rip + seto_g_a]"), "{out}");
        assert!(out.contains("[rip + seto_g_b]"), "{out}");
        assert!(!out.contains("mov [rip + seto_g_a]"), "{out}");
        assert!(out.contains("mov [rip + seto_g_b], rax"), "{out}");
    }

    fn cleaned(lines: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        cleanup(&mut v);
        v
    }

    #[test]
    fn folds_load_then_store_through_rax() {
        let out = cleaned(&["    mov rax, 0", "    mov rbx, rax", "    mov rax, 5", "    ret"]);
        assert_eq!(out, vec!["    mov rbx, 0", "    mov rax, 5", "    ret"]);
    }

    #[test]
    fn keeps_the_pair_when_rax_is_read_later() {
        let l = ["    mov rax, 0", "    mov rbx, rax", "    add rcx, rax", "    ret"];
        assert_eq!(cleaned(&l), l);
        // a label after the pair that reads rax: the pair stays; one that overwrites it first: it folds
        let l = ["    mov rax, 0", "    mov rbx, rax", ".L1:", "    mov rdx, rax"];
        assert_eq!(cleaned(&l), l);
        let out = cleaned(&["    mov rax, 0", "    mov rbx, rax", ".L1:", "    mov rax, 5"]);
        assert_eq!(out, vec!["    mov rbx, 0", ".L1:", "    mov rax, 5"]);
    }

    #[test]
    fn does_not_fold_a_store_through_rax_itself() {
        let l = ["    mov rax, rcx", "    mov [rax], rax", "    mov rax, 1"];
        assert_eq!(cleaned(&l), l);
    }

    #[test]
    fn folds_an_update_of_a_promoted_register() {
        // the overflow stub the compiler emits dies in rt_die without reading rax
        let stub = [".Lovf_f:", "    and rsp, -16", "    lea rdi, [rip + .LC0]", "    call rt_die"];
        let mut input = vec!["    mov rax, rbx", "    add rax, rcx", "    mov rbx, rax", "    jo .Lovf_f", "    xor eax, eax", "    ret"];
        input.extend(stub);
        let out = cleaned(&input);
        let mut want = vec!["    add rbx, rcx", "    jo .Lovf_f", "    xor eax, eax", "    ret"];
        want.extend(stub);
        assert_eq!(out, want);
        let out = cleaned(&["    mov rax, r12", "    imul rax, rax, 3", "    mov r12, rax", "    call rt_x"]);
        assert_eq!(out, vec!["    imul r12, r12, 3", "    call rt_x"]);
        // rax is the return value here, so it stays
        let l = ["    mov rax, rbx", "    add rax, 1", "    mov rbx, rax", "    leave", "    ret"];
        assert_eq!(cleaned(&l), l);
    }

    #[test]
    fn rax_liveness_follows_calls_overwrites_and_jumps() {
        let live = |l: &[&str]| rax_live_after(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(!live(&["    nop", "    mov rdi, rcx", "    call rt_x"])[0]);
        assert!(live(&["    nop", "    mov rdx, rax"])[0]);
        assert!(live(&["    nop", "    mov rax, [rax + 8]"])[0]);
        assert!(live(&["    nop", "    cqo", "    mov rax, 1"])[0]);
        // across a jump: the target overwrites rax first, so it is dead; a target that reads it is live
        assert!(!live(&["    nop", "    jmp .L1", ".L1:", "    mov rax, 1"])[0]);
        assert!(live(&["    nop", "    jmp .L1", ".L1:", "    mov rdx, rax"])[0]);
        // both branches of a conditional jump count
        assert!(live(&["    nop", "    je .L1", "    mov rax, 1", ".L1:", "    mov rdx, rax"])[0]);
        // loops: a read at the top keeps rax live around the back edge
        assert!(live(&[".L0:", "    mov rdx, rax", "    nop", "    jmp .L0"])[2]);
        // ret reads rax; an unknown label is live
        assert!(live(&["    nop", "    ret"])[0]);
        assert!(live(&["    nop", "    jmp .Lunknown"])[0]);
    }

    #[test]
    fn folds_across_a_jump_when_the_target_overwrites_rax() {
        let out = cleaned(&["    mov rax, r12", "    add rax, 1", "    mov r12, rax", "    jmp .L1", ".L1:", "    mov rax, rbx"]);
        assert_eq!(out, vec!["    add r12, 1", "    jmp .L1", ".L1:", "    mov rax, rbx"]);
    }

    #[test]
    fn write_only_slots_lose_their_stores() {
        let t = LOOP.replace("    add qword ptr [rbp - 8], 1\n", "    add qword ptr [rbp - 8], 1\n    mov [rbp - 16], rax\n");
        let out = run(&t);
        assert!(!out.contains("[rbp - 16]"), "{out}");
        assert!(out.contains("add rbx, 1"), "{out}");
    }

    #[test]
    fn dead_stores_go_even_when_nothing_is_promoted() {
        let t = ".text\nseto_f:\n    push rbp\n    mov rbp, rsp\n    sub rsp, 16\n    mov [rbp - 8], rdi\n    mov rax, rdi\n    leave\n    ret\n";
        let out = run(t);
        assert!(!out.contains("[rbp - 8]"), "{out}");
        assert!(out.contains("sub rsp, 16"), "{out}");
    }

    #[test]
    fn unknown_epilogue_is_left_alone() {
        let t = LOOP.replace("    leave\n    ret\n", "    mov rsp, rbp\n    pop rbp\n    ret\n");
        assert_eq!(run(&t), t);
    }

    #[test]
    fn cold_slots_are_not_promoted() {
        let t = ".text\nseto_f:\n    push rbp\n    mov rbp, rsp\n    sub rsp, 16\n    mov [rbp - 8], rdi\n    mov rax, [rbp - 8]\n    leave\n    ret\n";
        assert_eq!(run(t), t);
    }
}
