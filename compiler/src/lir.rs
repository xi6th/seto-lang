//! The low-level IR: the x86-64 instructions the code generator emits, in structured form.
//!
//! The code generator writes assembly text; every pass that needs to reason about operands (the
//! register allocator, the IR dump) first parses that text into `Ins` and `Opnd`. Only the subset
//! the generator and the runtime-mode intrinsics produce is understood; anything else parses as
//! `Opnd::Name` and passes treat it conservatively.
//!
//! A *function* is the text between a global label (`name:`, not `.L...`) and the next one, or the
//! next section directive. `functions` finds them without parsing instructions.

/// Where a memory operand points, as far as the passes care.
#[derive(Clone, Debug, PartialEq)]
pub enum Loc {
    /// `[rbp - N]` with N a positive multiple of 8: a frame slot of the current function.
    Slot(i64),
    /// `[rip + sym]`: a global variable or other symbol.
    Global(String),
    /// `[rip + sym + k]` or similar: a symbol accessed in a way that is not a plain word.
    GlobalPart(String),
    /// Some other use of rbp (`[rbp - 5]`, `[rbp + rax]`, ...): not analysable.
    Frame,
    /// `[rbp + N]` (stack arguments) or any other address (`[rax]`, `[rsp]`, `[rcx + 8]`, ...).
    Plain,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Opnd {
    /// A register by name (`rax`, `eax`, `al`, `xmm0`, ...).
    Reg(String),
    Imm(i64),
    Mem { size: Option<String>, loc: Loc },
    /// A label, symbol or anything not understood.
    Name(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ins {
    pub mn: String,
    pub ops: Vec<Opnd>,
}

const REGS64: [&str; 16] =
    ["rax", "rbx", "rcx", "rdx", "rsi", "rdi", "rbp", "rsp", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15"];

/// Is `s` a 64-bit general-purpose register?
pub fn is_reg64(s: &str) -> bool {
    REGS64.contains(&s)
}

/// Is `s` the name of any x86-64 register (any width, general purpose or xmm)?
pub fn is_reg(s: &str) -> bool {
    if is_reg64(s) || s.starts_with("xmm") && s[3..].parse::<u8>().is_ok() {
        return true;
    }
    const OTHER: [&str; 24] = [
        "eax", "ebx", "ecx", "edx", "esi", "edi", "ebp", "esp", "ax", "bx", "cx", "dx", "si", "di", "bp", "sp", "al",
        "bl", "cl", "dl", "ah", "bh", "ch", "dh",
    ];
    if OTHER.contains(&s) || matches!(s, "sil" | "dil" | "bpl" | "spl") {
        return true;
    }
    // r8d, r9w, r10b, ...
    if let Some(rest) = s.strip_prefix('r') {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        let suffix = &rest[digits.len()..];
        if let Ok(n) = digits.parse::<u8>() {
            return (8..=15).contains(&n) && matches!(suffix, "d" | "w" | "b");
        }
    }
    false
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$')
}

/// Split `a, [b + c], d` at the commas that are not inside brackets.
fn split_operands(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = s[start..].trim();
    if !last.is_empty() {
        out.push(last);
    }
    out
}

fn mem_loc(inner: &str) -> Loc {
    let inner = inner.trim();
    if let Some(rest) = inner.strip_prefix("rbp") {
        let rest = rest.trim_start();
        if let Some(n) = rest.strip_prefix("- ") {
            return match n.trim().parse::<i64>() {
                Ok(n) if n > 0 && n % 8 == 0 => Loc::Slot(n),
                _ => Loc::Frame,
            };
        }
        if let Some(n) = rest.strip_prefix("+ ") {
            if n.trim().parse::<i64>().is_ok() {
                return Loc::Plain; // a stack argument above the return address
            }
        }
        return Loc::Frame;
    }
    if inner.contains("rbp") {
        return Loc::Frame;
    }
    if let Some(rest) = inner.strip_prefix("rip + ") {
        let rest = rest.trim();
        return if is_ident(rest) { Loc::Global(rest.to_string()) } else { Loc::GlobalPart(rest.split([' ', '+', '-']).next().unwrap_or("").to_string()) };
    }
    Loc::Plain
}

fn parse_operand(s: &str) -> Opnd {
    let (size, rest) = ["qword ptr ", "dword ptr ", "word ptr ", "byte ptr ", "xmmword ptr "]
        .iter()
        .find_map(|p| s.strip_prefix(p).map(|r| (Some(p.trim_end_matches(" ptr ").to_string()), r)))
        .unwrap_or((None, s));
    if let Some(inner) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return Opnd::Mem { size, loc: mem_loc(inner) };
    }
    if size.is_some() {
        return Opnd::Name(s.to_string());
    }
    if is_reg(s) {
        return Opnd::Reg(s.to_string());
    }
    if let Ok(n) = s.parse::<i64>() {
        return Opnd::Imm(n);
    }
    Opnd::Name(s.to_string())
}

/// Parse one instruction line (leading blanks allowed). A `lock` / `rep` prefix stays part of the
/// mnemonic (`lock xadd`), so passes see that it is not a plain instruction.
pub fn parse_ins(line: &str) -> Ins {
    let t = line.trim();
    let (first, rest) = t.split_once(' ').map_or((t, ""), |(m, r)| (m, r.trim()));
    let (mn, rest) = if matches!(first, "lock" | "rep" | "repe" | "repne" | "repz" | "repnz") {
        let (second, ops) = rest.split_once(' ').map_or((rest, ""), |(m, r)| (m, r.trim()));
        (format!("{first} {second}"), ops)
    } else {
        (first.to_string(), rest)
    };
    Ins { mn, ops: split_operands(rest).into_iter().map(parse_operand).collect() }
}

/// A function's line range in the assembly text: `(name, first line, one past the last line)`.
pub fn functions(lines: &[String]) -> Vec<(String, usize, usize)> {
    let mut out: Vec<(String, usize, usize)> = Vec::new();
    let mut in_text = false;
    let mut open: Option<(String, usize)> = None;
    let close = |open: &mut Option<(String, usize)>, end: usize, out: &mut Vec<(String, usize, usize)>| {
        if let Some((name, start)) = open.take() {
            out.push((name, start, end));
        }
    };
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with(' ') {
            continue;
        }
        if l.starts_with('.') && !l.starts_with(".L") {
            // a directive: sections switch the region, `.globl` and friends do not end a function
            if l.starts_with(".text") || l.starts_with(".data") || l.starts_with(".bss") || l.starts_with(".section") || l.starts_with(".intel_syntax") {
                close(&mut open, i, &mut out);
                in_text = l.starts_with(".text");
            }
            continue;
        }
        if in_text && l.ends_with(':') && !l.starts_with(".L") {
            close(&mut open, i, &mut out);
            open = Some((l.trim_end_matches(':').to_string(), i));
        }
    }
    close(&mut open, lines.len(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operands() {
        let i = parse_ins("    mov qword ptr [rbp - 16], 0");
        assert_eq!(i.mn, "mov");
        assert_eq!(i.ops, vec![Opnd::Mem { size: Some("qword".into()), loc: Loc::Slot(16) }, Opnd::Imm(0)]);
        let i = parse_ins("    mov rax, [rip + seto_g_total]");
        assert_eq!(i.ops[1], Opnd::Mem { size: None, loc: Loc::Global("seto_g_total".into()) });
        let i = parse_ins("    lea rdi, [rip + .LC3]");
        assert_eq!(i.mn, "lea");
        let i = parse_ins("    lock xadd [rax], rcx");
        assert_eq!(i.mn, "lock xadd");
        assert_eq!(i.ops.len(), 2);
        let i = parse_ins("    mov rcx, [rbp + 16]");
        assert_eq!(i.ops[1], Opnd::Mem { size: None, loc: Loc::Plain });
        let i = parse_ins("    mov rax, [rbp - 5]");
        assert_eq!(i.ops[1], Opnd::Mem { size: None, loc: Loc::Frame });
        let i = parse_ins("    movzx eax, byte ptr [rax + rcx]");
        assert!(matches!(i.ops[1], Opnd::Mem { loc: Loc::Plain, .. }));
        let i = parse_ins("    jmp .Ltop1");
        assert_eq!(i.ops, vec![Opnd::Name(".Ltop1".into())]);
    }

    #[test]
    fn register_names() {
        for r in ["rax", "r15", "eax", "r8d", "r10b", "xmm3", "sil", "al"] {
            assert!(is_reg(r), "{r}");
        }
        for r in ["rax1", "foo", "r16", "xmmx", "r"] {
            assert!(!is_reg(r), "{r}");
        }
    }

    #[test]
    fn function_ranges() {
        let text = ".intel_syntax noprefix\n.section .rodata\n.LC0:\n    .byte 0\n.text\n.globl main\nmain:\n    ret\n.Lx:\nfoo:\n    ret\n.bss\ng:\n    .zero 8\n";
        let lines: Vec<String> = text.lines().map(String::from).collect();
        let f = functions(&lines);
        assert_eq!(f.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["main", "foo"]);
        assert_eq!((f[0].1, f[0].2), (6, 9));
    }
}
