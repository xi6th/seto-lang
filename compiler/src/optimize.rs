//! A conservative peephole optimizer over the generated assembly text.
//!
//! The code generator is a stack machine: every expression leaves its value in rax, a binary
//! operation pushes the left operand, evaluates the right one into rax, then does
//! `mov rcx, rax; pop rax`, and locals live at `[rbp - N]`. Those patterns are regular, so a few
//! local rewrites remove most of the shuffling. Every rule keeps the observable behavior exactly,
//! in particular the overflow traps (`jo` / `jc` are never removed or reordered relative to the
//! operation that sets them) and the 16-byte stack alignment at call sites (a push/pop pair is
//! only removed when no call can happen between them).
//!
//! Rules (each one is documented where it is implemented):
//!   * push/pop pairs become moves, and `push rax; mov rax, S; mov rcx, rax; pop rax` becomes
//!     `mov rcx, S`
//!   * a simple left operand is loaded after the right operand instead of being pushed
//!   * `mov rcx, S; op rax, rcx` folds the operand into the instruction
//!   * compare, set, test and branch chains fuse into one conditional jump
//!   * signed and unsigned division and remainder by a constant avoid `idiv`/`div` and drop their
//!     zero and -1 checks
//!   * redundant reloads, jumps to the next line and unreachable code are removed

/// The whole pipeline after code generation: the peephole optimizer, then register promotion
/// (`regalloc.rs`, unless `SETOC_REGALLOC=0`). `annotate` adds `# regalloc:` comments (`--emit-ir`).
pub fn run(asm: &str, checked: bool, annotate: bool) -> String {
    let text = optimize(asm, checked);
    if std::env::var("SETOC_REGALLOC").is_ok_and(|v| v == "0") {
        return text;
    }
    crate::regalloc::promote(&text, annotate)
}

/// Optimize the assembly text of a whole program. `checked` says whether integer overflow
/// checks are on (they appear in the text as `jo`/`jc`, which are always preserved).
pub fn optimize(asm: &str, _checked: bool) -> String {
    let mut lines: Vec<String> = asm.lines().map(|s| s.to_string()).collect();
    // Functions the IR back end produced (marked `# seto-ir`) are already optimized and register
    // allocated: the peephole rules, written for stack-machine code, leave them alone.
    let mut stash: Vec<Vec<String>> = Vec::new();
    for (_, start, end) in crate::lir::functions(&lines).into_iter().rev() {
        if lines.get(start + 3).map(|l| l.trim()) == Some("# seto-ir") {
            let body: Vec<String> = lines.splice(start..end, [format!("SETOIR_{}:", stash.len())]).collect();
            stash.push(body);
        }
    }
    for _ in 0..10 {
        let mut changed = false;
        changed |= peephole(&mut lines);
        changed |= fold_division(&mut lines);
        changed |= sink_lhs(&mut lines);
        changed |= drop_dead(&mut lines);
        if !changed {
            break;
        }
    }
    let mut restored: Vec<String> = Vec::with_capacity(lines.len());
    for l in lines {
        match l.strip_prefix("SETOIR_").and_then(|r| r.strip_suffix(':')).and_then(|r| r.parse::<usize>().ok()) {
            Some(k) => restored.extend(stash[k].iter().cloned()),
            None => restored.push(l),
        }
    }
    let mut out = restored.join("\n");
    out.push('\n');
    out
}

// ---- text helpers ------------------------------------------------------------------------

fn is_ins(l: &str) -> bool {
    l.starts_with("    ")
}

fn ind(s: &str) -> String {
    format!("    {s}")
}

/// (mnemonic, operands) of an instruction line.
fn parts(l: &str) -> (&str, &str) {
    let t = l.trim();
    match t.split_once(' ') {
        Some((m, o)) => (m, o.trim()),
        None => (t, ""),
    }
}

fn is_label(l: &str) -> bool {
    !l.starts_with(' ') && l.ends_with(':')
}

fn int_operand(s: &str) -> Option<i64> {
    s.parse::<i64>().ok()
}

fn imm32(s: &str) -> Option<i64> {
    int_operand(s).filter(|v| i32::try_from(*v).is_ok())
}

/// A memory operand that is a frame slot or a global: reading it has no side effects and it
/// does not depend on any register.
fn is_mem(s: &str) -> bool {
    (s.starts_with("[rbp - ") || s.starts_with("[rip + ")) && s.ends_with(']')
}

/// An operand that can be loaded without touching rax/rsp and without side effects.
fn is_simple(s: &str) -> bool {
    int_operand(s).is_some() || is_mem(s)
}

fn tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphanumeric())
}

fn mentions(s: &str, family: &[&str]) -> bool {
    tokens(s).any(|t| family.contains(&t))
}

const RAX: [&str; 5] = ["rax", "eax", "ax", "al", "ah"];
const RSP: [&str; 3] = ["rsp", "esp", "sp"];

fn is_plain_reg(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric())
}

/// The condition code that is true exactly when `cc` is false (no unordered handling needed:
/// the float conditions used by the code generator are a/ae/b/be, whose inverses include NaN).
fn invert_cc(cc: &str) -> Option<&'static str> {
    Some(match cc {
        "e" => "ne",
        "ne" => "e",
        "l" => "ge",
        "ge" => "l",
        "g" => "le",
        "le" => "g",
        "b" => "ae",
        "ae" => "b",
        "a" => "be",
        "be" => "a",
        _ => return None,
    })
}

/// Is the next executed instruction one that reads the flags?
fn reads_flags(next: Option<&str>) -> bool {
    match next {
        None => true,
        Some(l) if !is_ins(l) => true, // a label or directive: be conservative
        Some(l) => {
            let (m, _) = parts(l);
            (m.starts_with('j') && m != "jmp") || m.starts_with("set") || m.starts_with("cmov") || m == "adc" || m == "sbb"
        }
    }
}

// ---- local rewrites ----------------------------------------------------------------------

fn peephole(lines: &mut Vec<String>) -> bool {
    let mut changed = false;
    let mut i = 0;
    while i < lines.len() {
        if let Some((n, rep)) = match_at(lines, i) {
            lines.splice(i..i + n, rep);
            changed = true;
            i = i.saturating_sub(4);
        } else {
            i += 1;
        }
    }
    changed
}

fn match_at(lines: &[String], i: usize) -> Option<(usize, Vec<String>)> {
    let l = |k: usize| lines.get(i + k).map(|s| s.as_str());
    let cur = l(0)?;

    // push rax / mov rax, S / mov rcx, rax / pop rax  ==>  mov rcx, S
    // (rax comes back unchanged and nothing in between can touch the stack or call.)
    if cur == "    push rax" && l(2) == Some("    mov rcx, rax") && l(3) == Some("    pop rax") {
        let m = l(1)?;
        for op in ["mov", "lea"] {
            if let Some(src) = m.strip_prefix(&format!("    {op} rax, ")) {
                if is_simple(src) {
                    return Some((4, vec![ind(&format!("{op} rcx, {src}"))]));
                }
            }
        }
    }

    // cmp A, B / setCC al / movzx rax, al / cmp rax, 0 / je L  ==>  cmp A, B / jNCC L
    // Only for the labels of if/while/guards, where rax is dead at the target (a short-circuit
    // `and`/`or` uses .Llog labels, whose rax is live and is never matched here).
    if let (Some(set), Some("    movzx rax, al"), Some("    cmp rax, 0"), Some(je)) = (l(1), l(2), l(3), l(4)) {
        let (cm, _) = parts(cur);
        if cm == "cmp" || cm == "ucomisd" {
            if let (Some(cc), Some(target)) = (set.strip_prefix("    set").and_then(|s| s.strip_suffix(" al")), je.strip_prefix("    je ")) {
                if let Some(inv) = invert_cc(cc) {
                    if target.starts_with(".Lelse") || target.starts_with(".Lend") || target.starts_with(".Lgfail") {
                        return Some((5, vec![cur.to_string(), ind(&format!("j{inv} {target}"))]));
                    }
                }
            }
        }
    }

    // mov M, rax / mov rax, M  ==>  mov M, rax
    if let Some(m) = cur.strip_prefix("    mov ").and_then(|r| r.strip_suffix(", rax")) {
        if is_mem(m) && l(1) == Some(&format!("    mov rax, {m}")) {
            return Some((2, vec![cur.to_string()]));
        }
    }

    // mov M, rax / mov rcx, M  ==>  mov M, rax / mov rcx, rax   (forward the value just stored)
    if let Some(m) = cur.strip_prefix("    mov ").and_then(|r| r.strip_suffix(", rax")) {
        if is_mem(m) && l(1) == Some(&format!("    mov rcx, {m}")) {
            return Some((2, vec![cur.to_string(), ind("mov rcx, rax")]));
        }
    }

    // movq rax, xmm0 / mov rcx, rax / mov rax, IMM / movq xmm0, rax / movq xmm1, rcx
    //   ==>  movq xmm1, xmm0 / mov rax, IMM / movq xmm0, rax
    // (the float right operand moves register to register; rcx is scratch and dead afterwards)
    if cur == "    movq rax, xmm0" && l(1) == Some("    mov rcx, rax") && l(3) == Some("    movq xmm0, rax") && l(4) == Some("    movq xmm1, rcx") {
        if let Some(imm) = l(2).and_then(|x| x.strip_prefix("    mov rax, ")).filter(|x| int_operand(x).is_some()) {
            return Some((5, vec![ind("movq xmm1, xmm0"), ind(&format!("mov rax, {imm}")), ind("movq xmm0, rax")]));
        }
    }

    // push R1 / pop R2  ==>  mov R2, R1
    if let Some(r1) = cur.strip_prefix("    push ") {
        if let Some(r2) = l(1).and_then(|n| n.strip_prefix("    pop ")) {
            if is_plain_reg(r1) && is_plain_reg(r2) {
                return Some((2, if r1 == r2 { vec![] } else { vec![ind(&format!("mov {r2}, {r1}"))] }));
            }
        }
    }

    // jmp L / L:  ==>  L:
    if let Some(t) = cur.strip_prefix("    jmp ") {
        if l(1) == Some(&format!("{t}:")) {
            return Some((1, vec![]));
        }
    }

    // mov rcx, S / OP rax, rcx  ==>  OP rax, S
    // rcx is only a scratch register for the right operand of an operator in the generated code
    // and is never read afterwards, so folding the operand into the instruction is exact; the
    // flags (and so the overflow checks) are those of the same operation.
    if let Some(s) = cur.strip_prefix("    mov rcx, ") {
        if let Some(next) = l(1) {
            let (m, o) = parts(next);
            if o == "rax, rcx" && matches!(m, "add" | "sub" | "imul" | "cmp" | "and" | "or" | "xor") {
                if let Some(v) = imm32(s) {
                    let new = if m == "imul" { format!("imul rax, rax, {v}") } else { format!("{m} rax, {v}") };
                    return Some((2, vec![ind(&new)]));
                }
                if is_mem(s) {
                    return Some((2, vec![ind(&format!("{m} rax, {s}"))]));
                }
            }
        }
    }

    // mov rax, X / mov rax, Y  ==>  mov rax, Y   (when Y does not read rax)
    if cur.starts_with("    mov rax, ") {
        if let Some(next) = l(1) {
            if let Some(y) = next.strip_prefix("    mov rax, ") {
                if !mentions(y, &RAX) && !mentions(y, &RSP) {
                    return Some((2, vec![next.to_string()]));
                }
            }
        }
    }

    // imul rax, rax, 2^k  ==>  shl rax, k   (when no later instruction reads its overflow flags,
    // i.e. in --release builds; the checked build has a `jo` right after and keeps the imul)
    if let Some(v) = cur.strip_prefix("    imul rax, rax, ").and_then(int_operand) {
        if v > 1 && (v & (v - 1)) == 0 && !reads_flags(l(1)) {
            return Some((1, vec![ind(&format!("shl rax, {}", v.trailing_zeros()))]));
        }
    }
    None
}

// ---- keep a simple left operand out of the push/pop dance ---------------------------------

/// `mov rax, S / push rax / C / mov rcx, rax / pop rax`  ==>  `C / mov rcx, rax / mov rax, S`
/// where S is an immediate or a frame/global slot and C evaluates the right operand. Valid when
/// C has no call (so the stack alignment the code generator assumed is unaffected), never writes
/// S, never touches rsp except balanced push/pop, only jumps within itself (or to the overflow
/// stub), and writes rax before reading it (it no longer starts with rax = S).
fn sink_lhs(lines: &mut Vec<String>) -> bool {
    let mut changed = false;
    let mut i = 0;
    while i + 3 < lines.len() {
        if let Some(src) = lines[i].strip_prefix("    mov rax, ").map(|s| s.to_string()) {
            if is_simple(&src) && lines[i + 1] == "    push rax" {
                if let Some(j) = matching_pop(lines, i + 2) {
                    if lines[j - 1] == "    mov rcx, rax" && sink_ok(lines, i + 2, j - 1, &src) {
                        let mut rep: Vec<String> = lines[i + 2..j - 1].to_vec();
                        rep.push(ind("mov rcx, rax"));
                        rep.push(ind(&format!("mov rax, {src}")));
                        lines.splice(i..=j, rep);
                        changed = true;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    changed
}

/// The index of the `pop rax` that balances a push seen just before `from`.
fn matching_pop(lines: &[String], from: usize) -> Option<usize> {
    let mut depth = 1i32;
    for (k, l) in lines.iter().enumerate().skip(from) {
        if is_label(l) {
            continue;
        }
        if !is_ins(l) {
            return None;
        }
        let (m, o) = parts(l);
        match m {
            "push" => depth += 1,
            "pop" => {
                depth -= 1;
                if depth == 0 {
                    return (o == "rax").then_some(k);
                }
            }
            "ret" | "leave" => return None,
            _ => {}
        }
    }
    None
}

fn sink_ok(lines: &[String], a: usize, b: usize, src: &str) -> bool {
    let body = &lines[a..b];
    let defined: Vec<&str> = body.iter().filter(|l| is_label(l)).map(|l| l.trim_end_matches(':')).collect();
    let mut seen_label_or_jump = false;
    let mut first_rax_ok = None;
    for l in body {
        if is_label(l) {
            seen_label_or_jump = true;
            continue;
        }
        let (m, o) = parts(l);
        if m == "call" || m == "ret" || m == "leave" {
            return false;
        }
        if m != "push" && m != "pop" && mentions(o, &RSP) {
            return false;
        }
        // A write to the slot we would read later.
        if is_mem(src) {
            let first = o.split(", ").next().unwrap_or("").trim_start_matches("qword ptr ");
            if first == src && !matches!(m, "cmp" | "test" | "push") {
                return false;
            }
        }
        if m.starts_with('j') {
            let target = o;
            if !defined.contains(&target) && !target.starts_with(".Lovf_") {
                return false;
            }
            seen_label_or_jump = true;
            continue;
        }
        // rax must be written before it is read, on the straight-line start of C. Instructions
        // that read it implicitly count as reads.
        if first_rax_ok.is_none() && (matches!(m, "cqo" | "idiv" | "div" | "mul") || (m == "imul" && !o.contains(','))) {
            return false;
        }
        if first_rax_ok.is_none() && mentions(&format!("{m} {o}"), &RAX) {
            let writes = (m == "mov" || m == "lea" || m == "movzx") && o.starts_with("rax, ") && !mentions(&o["rax, ".len()..], &RAX)
                || (m == "xor" && o == "eax, eax");
            if seen_label_or_jump || !writes {
                return false;
            }
            first_rax_ok = Some(true);
        }
    }
    // Labels inside C must not be jumped to from outside it.
    for lab in defined {
        for (k, l) in lines.iter().enumerate() {
            if (k < a || k >= b) && is_ins(l) && parts(l).1 == lab && parts(l).0.starts_with('j') {
                return false;
            }
        }
    }
    true
}

// ---- unreachable code ---------------------------------------------------------------------

/// Instructions after an unconditional `jmp` or `ret` and before the next label can never run.
fn drop_dead(lines: &mut Vec<String>) -> bool {
    let mut changed = false;
    let mut i = 0;
    while i < lines.len() {
        if is_ins(&lines[i]) && (parts(&lines[i]).0 == "jmp" || lines[i] == "    ret") {
            while i + 1 < lines.len() && is_ins(&lines[i + 1]) {
                lines.remove(i + 1);
                changed = true;
            }
        }
        i += 1;
    }
    changed
}

// ---- division and remainder by a constant -------------------------------------------------

/// The generated division is
///   mov rcx, D / test rcx, rcx / jnz .LnzN / <die call> / .LnzN:
///   signed:   cmp rcx, -1 / jne .LdvN / <D == -1 case> / jmp .LdnN / .LdvN: / cqo / idiv rcx
///             [/ mov rax, rdx] / .LdnN:
///   unsigned: xor edx, edx / div rcx [/ mov rax, rdx]
/// When D is a known constant the zero check and the -1 case are dead, and division by a power of
/// two or a small constant becomes shifts or a multiplication by a magic number.
fn fold_division(lines: &mut Vec<String>) -> bool {
    let mut changed = false;
    let mut i = 0;
    while i + 3 < lines.len() {
        if let Some(d) = lines[i].strip_prefix("    mov rcx, ").and_then(int_operand) {
            if lines[i + 1] == "    test rcx, rcx" && lines[i + 2].starts_with("    jnz .Lnz") && d != 0 {
                if let Some((end, rep)) = rewrite_division(lines, i, d) {
                    lines.splice(i..end, rep);
                    changed = true;
                    continue;
                }
            }
        }
        i += 1;
    }
    changed
}

fn rewrite_division(lines: &[String], i: usize, d: i64) -> Option<(usize, Vec<String>)> {
    let nz = lines[i + 2].strip_prefix("    jnz ")?.to_string();
    let nz_at = (i + 3..lines.len().min(i + 14)).find(|&k| lines[k] == format!("{nz}:"))?;
    let after = nz_at + 1;
    if lines.get(after).map(|s| s.as_str()) == Some("    cmp rcx, -1") {
        // signed
        if d == -1 {
            return None;
        }
        let dv_target = lines.get(after + 1)?.strip_prefix("    jne ")?.to_string();
        let dv_at = (after + 2..lines.len().min(after + 20)).find(|&k| lines[k] == format!("{dv_target}:"))?;
        if lines.get(dv_at + 1).map(|s| s.as_str()) != Some("    cqo") || lines.get(dv_at + 2).map(|s| s.as_str()) != Some("    idiv rcx") {
            return None;
        }
        let is_mod = lines.get(dv_at + 3).map(|s| s.as_str()) == Some("    mov rax, rdx");
        let dn_at = dv_at + if is_mod { 4 } else { 3 };
        if !lines.get(dn_at)?.starts_with(".Ldn") {
            return None;
        }
        let code = signed_div(d, is_mod);
        return Some((dn_at + 1, code));
    }
    if lines.get(after).map(|s| s.as_str()) == Some("    xor edx, edx") && lines.get(after + 1).map(|s| s.as_str()) == Some("    div rcx") {
        if d <= 0 {
            return None;
        }
        let is_mod = lines.get(after + 2).map(|s| s.as_str()) == Some("    mov rax, rdx");
        let end = after + if is_mod { 3 } else { 2 };
        return Some((end, unsigned_div(d as u64, is_mod)));
    }
    None
}

fn unsigned_div(d: u64, is_mod: bool) -> Vec<String> {
    if d == 1 {
        return if is_mod { vec![ind("xor eax, eax")] } else { vec![] };
    }
    if d.is_power_of_two() {
        let k = d.trailing_zeros();
        if !is_mod {
            return vec![ind(&format!("shr rax, {k}"))];
        }
        if k <= 31 {
            return vec![ind(&format!("and rax, {}", d - 1))];
        }
    }
    let mut v = vec![ind(&format!("mov rcx, {d}")), ind("xor edx, edx"), ind("div rcx")];
    if is_mod {
        v.push(ind("mov rax, rdx"));
    }
    v
}

pub(crate) fn signed_div(d: i64, is_mod: bool) -> Vec<String> {
    if d == 1 {
        return if is_mod { vec![ind("xor eax, eax")] } else { vec![] };
    }
    if d > 1 && (d & (d - 1)) == 0 && d <= (1 << 31) {
        // Truncating division by 2^k: add (2^k - 1) to negative numerators before shifting.
        let k = d.trailing_zeros();
        let mut v = vec![ind("mov rdx, rax"), ind("sar rdx, 63"), ind(&format!("shr rdx, {}", 64 - k)), ind("add rax, rdx")];
        if is_mod {
            v.push(ind(&format!("and rax, {}", d - 1)));
            v.push(ind("sub rax, rdx"));
        } else {
            v.push(ind(&format!("sar rax, {k}")));
        }
        return v;
    }
    if d.unsigned_abs() >= 2 && d.unsigned_abs() < (1 << 31) {
        let (m, s) = magic_signed(d);
        let mut v = vec![ind("mov rcx, rax"), ind(&format!("mov rax, {m}")), ind("imul rcx")];
        if d > 0 && m < 0 {
            v.push(ind("add rdx, rcx"));
        } else if d < 0 && m > 0 {
            v.push(ind("sub rdx, rcx"));
        }
        if s > 0 {
            v.push(ind(&format!("sar rdx, {s}")));
        }
        v.push(ind("mov rax, rdx"));
        v.push(ind("shr rax, 63"));
        v.push(ind("add rdx, rax")); // rdx = the quotient
        if is_mod {
            v.push(ind(&format!("imul rdx, rdx, {d}")));
            v.push(ind("mov rax, rcx"));
            v.push(ind("sub rax, rdx"));
        } else {
            v.push(ind("mov rax, rdx"));
        }
        return v;
    }
    // Any other constant (not 0 or -1): just drop the dead checks.
    let mut v = vec![ind(&format!("mov rcx, {d}")), ind("cqo"), ind("idiv rcx")];
    if is_mod {
        v.push(ind("mov rax, rdx"));
    }
    v
}

/// Magic number and shift for the quotient of a non-negative `a < 2^63` by `d` (not a power of two, `d >= 3`):
/// `a / d == (mulhi(a, m)) >> shift`, with `mulhi` the high half of the 128-bit unsigned product.
/// With `l = ceil(log2 d)` and `m = floor(2^(63+l) / d) + 1` the product error stays below `2^l`, which is the
/// condition of Granlund and Montgomery's Theorem 4.2 for 63-bit numerators; `m` fits in 64 bits.
pub(crate) fn unsigned_magic(d: u64) -> (u64, u32) {
    debug_assert!(d >= 3 && !d.is_power_of_two() && d < (1 << 63));
    let l = 64 - (d - 1).leading_zeros();
    let m = ((1u128 << (63 + l)) / d as u128 + 1) as u64;
    (m, l - 1)
}

/// How to test `a % c == 0` without dividing, for a constant `|c| >= 2` (Hacker's Delight 10-17): with
/// `|c| = c0 * 2^k` and `c0` odd, `a` is divisible by `c` exactly when `rotr(a * inv, k) <=u limit`, where
/// `inv` is the inverse of `c0` modulo 2^64 and `limit = (2^64 - 1) / |c|`. Returns `(inv, k, limit)`.
pub(crate) fn divisibility_test(c: i64) -> (u64, u32, u64) {
    let a = c.unsigned_abs();
    let k = a.trailing_zeros();
    let a0 = a >> k;
    let mut inv: u64 = a0; // correct to 3 bits, and each step doubles the number of correct bits
    for _ in 0..6 {
        inv = inv.wrapping_mul(2u64.wrapping_sub(a0.wrapping_mul(inv)));
    }
    (inv, k, u64::MAX / a)
}

/// Magic multiplier and shift for signed 64-bit division by `d` (|d| >= 2); Hacker's Delight.
pub(crate) fn magic_signed(d: i64) -> (i64, u32) {
    const TWO63: u64 = 1 << 63;
    let ad = d.unsigned_abs();
    let t = TWO63.wrapping_add((d as u64) >> 63);
    let anc = t - 1 - t % ad;
    let mut p = 63u32;
    let mut q1 = TWO63 / anc;
    let mut r1 = TWO63 - q1 * anc;
    let mut q2 = TWO63 / ad;
    let mut r2 = TWO63 - q2 * ad;
    loop {
        p += 1;
        q1 = q1.wrapping_mul(2);
        r1 = r1.wrapping_mul(2);
        if r1 >= anc {
            q1 = q1.wrapping_add(1);
            r1 = r1.wrapping_sub(anc);
        }
        q2 = q2.wrapping_mul(2);
        r2 = r2.wrapping_mul(2);
        if r2 >= ad {
            q2 = q2.wrapping_add(1);
            r2 = r2.wrapping_sub(ad);
        }
        let delta = ad - r2;
        if !(q1 < delta || (q1 == delta && r1 == 0)) {
            break;
        }
    }
    let mut m = q2.wrapping_add(1) as i64;
    if d < 0 {
        m = m.wrapping_neg();
    }
    (m, p - 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run the emitted instruction sequence on a tiny model of rax/rcx/rdx and compare with `/`, `%`.
    fn run(code: &[String], n: i64, d: i64) -> i64 {
        let (mut rax, mut rcx, mut rdx) = (n as i128, 0i128, 0i128);
        let _ = d;
        for l in code {
            let (m, o) = parts(l);
            let args: Vec<&str> = o.split(", ").collect();
            let val = |s: &str, rax: i128, rcx: i128, rdx: i128| -> i128 {
                match s {
                    "rax" => rax,
                    "rcx" => rcx,
                    "rdx" => rdx,
                    x => x.parse::<i128>().unwrap(),
                }
            };
            match (m, args.as_slice()) {
                ("mov", [a, b]) => {
                    let v = val(b, rax, rcx, rdx);
                    match *a {
                        "rax" => rax = v,
                        "rcx" => rcx = v,
                        "rdx" => rdx = v,
                        _ => panic!("{l}"),
                    }
                }
                ("xor", ["eax", "eax"]) => rax = 0,
                ("imul", ["rcx"]) => {
                    let p = rax * rcx;
                    rax = (p as i64) as i128;
                    rdx = (p >> 64) as i64 as i128;
                }
                ("imul", ["rdx", "rdx", k]) => rdx = ((rdx * k.parse::<i128>().unwrap()) as i64) as i128,
                ("add", ["rdx", "rax"]) => rdx = ((rdx + rax) as i64) as i128,
                ("add", ["rdx", "rcx"]) => rdx = ((rdx + rcx) as i64) as i128,
                ("sub", ["rdx", "rcx"]) => rdx = ((rdx - rcx) as i64) as i128,
                ("add", ["rax", "rdx"]) => rax = ((rax + rdx) as i64) as i128,
                ("sub", ["rax", "rdx"]) => rax = ((rax - rdx) as i64) as i128,
                ("and", ["rax", k]) => rax = ((rax as i64) & k.parse::<i64>().unwrap()) as i128,
                ("sar", ["rdx", k]) => rdx = ((rdx as i64) >> k.parse::<u32>().unwrap()) as i128,
                ("sar", ["rax", k]) => rax = ((rax as i64) >> k.parse::<u32>().unwrap()) as i128,
                ("shr", ["rdx", k]) => rdx = ((rdx as i64 as u64) >> k.parse::<u32>().unwrap()) as i64 as i128,
                ("shr", ["rax", k]) => rax = ((rax as i64 as u64) >> k.parse::<u32>().unwrap()) as i64 as i128,
                _ => panic!("unmodelled instruction: {l}"),
            }
        }
        rax as i64
    }

    #[test]
    fn signed_division_by_constants_matches_idiv() {
        let nums: Vec<i64> = {
            let mut v = vec![0, 1, -1, 2, -2, 3, -3, 7, -7, 100, -100, i64::MAX, i64::MIN, i64::MAX - 1, i64::MIN + 1, 1 << 40, -(1 << 40)];
            let mut x: u64 = 0x9E3779B97F4A7C15;
            for _ in 0..400 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                v.push(x as i64);
                v.push((x >> 20) as i64);
                v.push(-((x >> 40) as i64));
            }
            v
        };
        let mut divisors: Vec<i64> = (2..120).chain((2..120).map(|d| -d)).collect();
        divisors.extend([1 << 20, 1 << 30, 1_000_000_007, -1_000_000_007, 2_147_483_646, -2_147_483_646, 641, 6700417, 10, 1000]);
        for &d in &divisors {
            let dv = signed_div(d, false);
            let md = signed_div(d, true);
            for &n in &nums {
                assert_eq!(run(&dv, n, d), n.wrapping_div(d), "{n} / {d}");
                assert_eq!(run(&md, n, d), n.wrapping_rem(d), "{n} % {d}");
            }
        }
    }

    #[test]
    fn unsigned_power_of_two() {
        for k in 1..=31u32 {
            let d = 1u64 << k;
            for n in [0u64, 1, d - 1, d, d + 1, u64::MAX, u64::MAX / 3] {
                assert_eq!(run(&unsigned_div(d, false), n as i64, d as i64) as u64, n / d);
                assert_eq!(run(&unsigned_div(d, true), n as i64, d as i64) as u64, n % d);
            }
        }
    }
    #[test]
    fn unsigned_magic_division_is_exact() {
        let mut x: u64 = 0x2545F4914F6CDD1D;
        let mut ds: Vec<u64> = (3u64..300).filter(|d| !d.is_power_of_two()).collect();
        ds.extend([1_000_000_007, (1 << 62) + 1, (1 << 63) - 1, 6700417, (1 << 32) + 1, (1 << 40) - 3]);
        for &d in &ds {
            let (m, sh) = unsigned_magic(d);
            let mut nums = vec![0u64, 1, d - 1, d, d + 1, (1 << 63) - 1, (1 << 63) - 2, 2 * d - 1, 2 * d];
            for _ in 0..300 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                nums.push(x >> 1);
                nums.push(x >> 20);
            }
            for n in nums {
                if n >= 1 << 63 {
                    continue;
                }
                let q = (((n as u128) * (m as u128)) >> 64) as u64 >> sh;
                assert_eq!(q, n / d, "{n} / {d}");
            }
        }
    }

    #[test]
    fn divisibility_test_matches_remainder() {
        let mut x: u64 = 0x9E3779B97F4A7C15;
        let mut cs: Vec<i64> = (2..200).chain((2..200).map(|c| -c)).collect();
        cs.extend([i64::MAX, i64::MIN, 1 << 40, -(1 << 40), 1_000_000_007, 6, 12, 1000, 96]);
        for &c in &cs {
            let (inv, rot, limit) = divisibility_test(c);
            // the test is for non-negative numerators (the IR proves that first)
            let mut nums: Vec<i64> = vec![0, 1, c.wrapping_abs(), c.wrapping_abs().wrapping_mul(7), i64::MAX, i64::MAX - 1];
            for _ in 0..300 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                nums.push((x >> 1) as i64);
                nums.push((x >> 12) as i64);
                // a multiple of c
                nums.push(((x as i64 >> 20) % 1_000_000).wrapping_abs().wrapping_mul(c.wrapping_abs()).wrapping_abs());
            }
            for n in nums.into_iter().filter(|&n| n >= 0) {
                let t = (n as u64).wrapping_mul(inv).rotate_right(rot) <= limit;
                assert_eq!(t, n.wrapping_rem(c) == 0, "{n} % {c}");
            }
        }
    }
}
