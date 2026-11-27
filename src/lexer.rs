//! Python-style lexer: significant indentation (INDENT/DEDENT/NEWLINE tokens),
//! `#` comments, single or double quoted strings, implicit line joining inside () and [].

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(u64),
    Float(f64),
    Str(String),
    Ident(String),
    If,
    Elif,
    Else,
    While,
    True,
    False,
    And,
    Or,
    Not,
    Pass,
    Def,
    Class,
    With,
    As,
    Return,
    For,
    In,
    Break,
    Continue,
    Global,
    Arrow,
    PlusEq,
    MinusEq,
    StarEq,
    DSlashEq,
    PercentEq,
    Plus,
    Minus,
    Star,
    DSlash,
    Slash,
    SlashEq,
    Percent,
    DStar,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,
    LParen,
    RParen,
    LBracket,
    LBrace,
    RBrace,
    RBracket,
    Comma,
    Dot,
    Ellipsis,
    At,
    Colon,
    Assign,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Newline,
    Indent,
    Dedent,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub line: usize,
}

pub fn lex(src: &str) -> Result<Vec<Token>, String> {
    let mut out: Vec<Token> = Vec::new();
    let mut indents: Vec<usize> = vec![0];
    let mut paren: usize = 0;
    let mut last_line = 1;

    for (idx, raw) in src.lines().enumerate() {
        let line = idx + 1;
        last_line = line;
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;

        if paren == 0 {
            let mut width = 0;
            while i < chars.len() && (chars[i] == ' ' || chars[i] == '\t') {
                if chars[i] == '\t' {
                    return Err(format!("line {line}: tabs are not allowed, indent with spaces"));
                }
                width += 1;
                i += 1;
            }
            if i >= chars.len() || chars[i] == '#' {
                continue; // blank or comment-only line
            }
            let top = *indents.last().unwrap();
            if width > top {
                indents.push(width);
                out.push(Token { tok: Tok::Indent, line });
            } else if width < top {
                while width < *indents.last().unwrap() {
                    indents.pop();
                    out.push(Token { tok: Tok::Dedent, line });
                }
                if width != *indents.last().unwrap() {
                    return Err(format!("line {line}: unindent does not match any outer indentation level"));
                }
            }
        }

        while i < chars.len() {
            let c = chars[i];
            match c {
                ' ' | '\t' | '\r' => i += 1,
                '#' => break,
                '"' | '\'' => {
                    let quote = c;
                    i += 1;
                    let mut s = String::new();
                    loop {
                        match chars.get(i) {
                            None => return Err(format!("line {line}: unterminated string")),
                            Some(&q) if q == quote => {
                                i += 1;
                                break;
                            }
                            Some('\\') => {
                                i += 1;
                                match chars.get(i) {
                                    Some('n') => s.push('\n'),
                                    Some('t') => s.push('\t'),
                                    Some('r') => s.push('\r'),
                                    Some('0') => s.push('\0'),
                                    Some('"') => s.push('"'),
                                    Some('\'') => s.push('\''),
                                    Some('\\') => s.push('\\'),
                                    other => return Err(format!("line {line}: bad escape {other:?}")),
                                }
                                i += 1;
                            }
                            Some(&ch) => {
                                s.push(ch);
                                i += 1;
                            }
                        }
                    }
                    out.push(Token { tok: Tok::Str(s), line });
                }
                c if c.is_ascii_digit() => {
                    let start = i;
                    if c == '0' && matches!(chars.get(i + 1), Some('x' | 'X' | 'b' | 'B' | 'o' | 'O')) {
                        let radix = match chars[i + 1] {
                            'x' | 'X' => 16,
                            'b' | 'B' => 2,
                            _ => 8,
                        };
                        i += 2;
                        let from = i;
                        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                            i += 1;
                        }
                        let digits: String = chars[from..i].iter().filter(|c| **c != '_').collect();
                        let n = u64::from_str_radix(&digits, radix)
                            .map_err(|_| format!("line {line}: bad base-{radix} number"))?;
                        out.push(Token { tok: Tok::Int(n), line });
                        continue;
                    }
                    let digit = |k: usize| chars.get(k).is_some_and(|d| d.is_ascii_digit() || *d == '_');
                    let mut is_float = false;
                    while digit(i) {
                        i += 1;
                    }
                    if chars.get(i) == Some(&'.') && digit(i + 1) {
                        is_float = true;
                        i += 1;
                        while digit(i) {
                            i += 1;
                        }
                    }
                    if matches!(chars.get(i), Some('e' | 'E')) {
                        let j = i + 1 + usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                        if digit(j) {
                            is_float = true;
                            i = j;
                            while digit(i) {
                                i += 1;
                            }
                        }
                    }
                    let text: String = chars[start..i].iter().filter(|c| **c != '_').collect();
                    let tok = if is_float {
                        Tok::Float(text.parse::<f64>().map_err(|_| format!("line {line}: bad number: {text}"))?)
                    } else {
                        Tok::Int(text.parse::<u64>().map_err(|_| format!("line {line}: integer literal too large: {text}"))?)
                    };
                    out.push(Token { tok, line });
                }
                c if c.is_alphabetic() || c == '_' => {
                    let start = i;
                    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                        i += 1;
                    }
                    let word: String = chars[start..i].iter().collect();
                    let tok = match word.as_str() {
                        "if" => Tok::If,
                        "elif" => Tok::Elif,
                        "else" => Tok::Else,
                        "while" => Tok::While,
                        "True" => Tok::True,
                        "False" => Tok::False,
                        "and" => Tok::And,
                        "or" => Tok::Or,
                        "not" => Tok::Not,
                        "pass" => Tok::Pass,
                        "def" => Tok::Def,
                        "class" => Tok::Class,
                        "with" => Tok::With,
                        "as" => Tok::As,
                        "return" => Tok::Return,
                        "for" => Tok::For,
                        "in" => Tok::In,
                        "break" => Tok::Break,
                        "continue" => Tok::Continue,
                        "global" => Tok::Global,
                        _ => Tok::Ident(word),
                    };
                    out.push(Token { tok, line });
                }
                _ => {
                    let next = chars.get(i + 1).copied();
                    let (tok, len) = match (c, next) {
                        ('=', Some('=')) => (Tok::Eq, 2),
                        ('-', Some('>')) => (Tok::Arrow, 2),
                        ('!', Some('=')) => (Tok::Ne, 2),
                        ('/', Some('/')) if chars.get(i + 2) == Some(&'=') => (Tok::DSlashEq, 3),
                        ('/', Some('/')) => (Tok::DSlash, 2),
                        ('+', Some('=')) => (Tok::PlusEq, 2),
                        ('-', Some('=')) => (Tok::MinusEq, 2),
                        ('*', Some('*')) => (Tok::DStar, 2),
                        ('*', Some('=')) => (Tok::StarEq, 2),
                        ('%', Some('=')) => (Tok::PercentEq, 2),
                        ('/', Some('=')) => (Tok::SlashEq, 2),
                        ('/', _) => (Tok::Slash, 1),
                        ('=', _) => (Tok::Assign, 1),
                        ('<', Some('=')) => (Tok::Le, 2),
                        ('>', Some('=')) => (Tok::Ge, 2),
                        ('<', Some('<')) if chars.get(i + 2) == Some(&'=') => (Tok::ShlEq, 3),
                        ('>', Some('>')) if chars.get(i + 2) == Some(&'=') => (Tok::ShrEq, 3),
                        ('<', Some('<')) => (Tok::Shl, 2),
                        ('>', Some('>')) => (Tok::Shr, 2),
                        ('&', Some('=')) => (Tok::AmpEq, 2),
                        ('|', Some('=')) => (Tok::PipeEq, 2),
                        ('^', Some('=')) => (Tok::CaretEq, 2),
                        ('&', _) => (Tok::Amp, 1),
                        ('|', _) => (Tok::Pipe, 1),
                        ('^', _) => (Tok::Caret, 1),
                        ('~', _) => (Tok::Tilde, 1),
                        ('<', _) => (Tok::Lt, 1),
                        ('>', _) => (Tok::Gt, 1),
                        ('+', _) => (Tok::Plus, 1),
                        ('-', _) => (Tok::Minus, 1),
                        ('*', _) => (Tok::Star, 1),
                        ('%', _) => (Tok::Percent, 1),
                        ('{', _) => {
                            paren += 1;
                            (Tok::LBrace, 1)
                        }
                        ('}', _) => {
                            paren = paren.checked_sub(1).ok_or(format!("line {line}: unmatched '}}'"))?;
                            (Tok::RBrace, 1)
                        }
                        ('[', _) => {
                            paren += 1;
                            (Tok::LBracket, 1)
                        }
                        (']', _) => {
                            paren = paren.checked_sub(1).ok_or(format!("line {line}: unmatched ']'"))?;
                            (Tok::RBracket, 1)
                        }
                        (',', _) => (Tok::Comma, 1),
                        ('.', Some('.')) if chars.get(i + 2) == Some(&'.') => (Tok::Ellipsis, 3),
                        ('.', _) => (Tok::Dot, 1),
                        ('@', _) => (Tok::At, 1),
                        (':', _) => (Tok::Colon, 1),
                        ('(', _) => {
                            paren += 1;
                            (Tok::LParen, 1)
                        }
                        (')', _) => {
                            paren = paren.checked_sub(1).ok_or(format!("line {line}: unmatched ')'"))?;
                            (Tok::RParen, 1)
                        }
                        _ => return Err(format!("line {line}: unexpected character '{c}'")),
                    };
                    out.push(Token { tok, line });
                    i += len;
                }
            }
        }
        if paren == 0 {
            out.push(Token { tok: Tok::Newline, line });
        }
    }

    if paren != 0 {
        return Err(format!("line {last_line}: missing ')' or ']'"));
    }
    while indents.len() > 1 {
        indents.pop();
        out.push(Token { tok: Tok::Dedent, line: last_line });
    }
    out.push(Token { tok: Tok::Eof, line: last_line });
    Ok(out)
}
