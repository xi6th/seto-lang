use crate::lexer::{Tok, Token};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ty {
    Int,
    Float,
    Str,
    Bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div, // written //
    TrueDiv, // written /
    Mod,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
}

#[derive(Debug, Clone)]
pub enum Expr {
    Int(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Var(String, usize),
    Not(Box<Expr>, usize),
    Neg(Box<Expr>, usize),
    Logic(bool, Box<Expr>, Box<Expr>, usize), // true = and, false = or (short-circuit)
    Bin(Op, Box<Expr>, Box<Expr>, usize),
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>, usize), // s[lo:hi], either bound optional
    Call(String, Vec<Expr>, usize),
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Assign(String, Expr, usize), // first assignment declares the variable
    If(Expr, Vec<Stmt>, Vec<Stmt>, usize),
    While(Expr, Vec<Stmt>, usize),
    Expr(Expr),
    Return(Option<Expr>, usize),
    ForRange(String, Expr, Expr, i64, Vec<Stmt>, usize), // for v in range(start, stop, literal step)
    Break(usize),
    Continue(usize),
    Global(Vec<String>, usize),
    Pass,
}

#[derive(Debug, Clone)]
pub struct Func {
    pub name: String,
    pub params: Vec<(String, Ty)>,
    pub ret: Option<Ty>,
    pub body: Vec<Stmt>,
    pub line: usize,
}

#[derive(Debug)]
pub struct Program {
    pub funcs: Vec<Func>,
    pub main: Vec<Stmt>,
}

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

type R<T> = Result<T, String>;

/// An integer literal, possibly negated.
fn const_int(e: &Expr) -> Option<i64> {
    match e {
        Expr::Int(n) => Some(*n),
        Expr::Neg(inner, _) => const_int(inner)?.checked_neg(),
        _ => None,
    }
}

impl Parser {
    pub fn new(toks: Vec<Token>) -> Self {
        Parser { toks, pos: 0 }
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }

    fn line(&self) -> usize {
        self.toks[self.pos].line
    }

    fn next(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, want: Tok, what: &str) -> R<()> {
        if *self.peek() == want {
            self.next();
            Ok(())
        } else {
            Err(format!("line {}: expected {what}, found {:?}", self.line(), self.peek()))
        }
    }

    pub fn program(&mut self) -> R<Program> {
        let mut funcs = Vec::new();
        let mut main = Vec::new();
        while *self.peek() != Tok::Eof {
            match self.peek() {
                Tok::Indent => return Err(format!("line {}: unexpected indent", self.line())),
                Tok::Def => funcs.push(self.funcdef()?),
                _ => main.push(self.stmt()?),
            }
        }
        Ok(Program { funcs, main })
    }

    fn type_name(&mut self) -> R<Ty> {
        let t = self.next();
        match &t.tok {
            Tok::Ident(n) if n == "int" => Ok(Ty::Int),
            Tok::Ident(n) if n == "float" => Ok(Ty::Float),
            Tok::Ident(n) if n == "str" => Ok(Ty::Str),
            Tok::Ident(n) if n == "bool" => Ok(Ty::Bool),
            other => Err(format!("line {}: expected a type (int, float, str or bool), found {other:?}", t.line)),
        }
    }

    /// def name(a: int, b: str) -> bool:
    fn funcdef(&mut self) -> R<Func> {
        let line = self.line();
        self.next(); // def
        let name = match self.next().tok {
            Tok::Ident(n) => n,
            t => return Err(format!("line {line}: expected function name, found {t:?}")),
        };
        self.expect(Tok::LParen, "'('")?;
        let mut params = Vec::new();
        if *self.peek() != Tok::RParen {
            loop {
                let pline = self.line();
                let pname = match self.next().tok {
                    Tok::Ident(n) => n,
                    t => return Err(format!("line {pline}: expected parameter name, found {t:?}")),
                };
                if params.iter().any(|(n, _)| *n == pname) {
                    return Err(format!("line {pline}: duplicate parameter '{pname}'"));
                }
                if *self.peek() != Tok::Colon {
                    return Err(format!("line {pline}: parameter '{pname}' needs a type, e.g. {pname}: int"));
                }
                self.next();
                params.push((pname, self.type_name()?));
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
        }
        self.expect(Tok::RParen, "')'")?;
        let ret = if *self.peek() == Tok::Arrow {
            self.next();
            Some(self.type_name()?)
        } else {
            None
        };
        let body = self.block()?;
        Ok(Func { name, params, ret, body, line })
    }

    /// ':' NEWLINE INDENT stmt+ DEDENT
    fn block(&mut self) -> R<Vec<Stmt>> {
        self.expect(Tok::Colon, "':'")?;
        self.expect(Tok::Newline, "a new line after ':'")?;
        if *self.peek() != Tok::Indent {
            return Err(format!("line {}: expected an indented block", self.line()));
        }
        self.next();
        let mut stmts = Vec::new();
        while *self.peek() != Tok::Dedent && *self.peek() != Tok::Eof {
            stmts.push(self.stmt()?);
        }
        self.expect(Tok::Dedent, "end of block")?;
        Ok(stmts)
    }

    fn end_of_stmt(&mut self) -> R<()> {
        match self.peek() {
            Tok::Newline => {
                self.next();
                Ok(())
            }
            Tok::Eof => Ok(()),
            t => Err(format!("line {}: expected end of line, found {t:?}", self.line())),
        }
    }

    fn if_stmt(&mut self) -> R<Stmt> {
        let line = self.line();
        self.next(); // 'if' or 'elif'
        let cond = self.expr()?;
        let then = self.block()?;
        let els = match self.peek() {
            Tok::Elif => vec![self.if_stmt()?],
            Tok::Else => {
                self.next();
                self.block()?
            }
            _ => Vec::new(),
        };
        Ok(Stmt::If(cond, then, els, line))
    }

    /// for v in range(stop) | range(start, stop) | range(start, stop, <integer literal>):
    fn for_stmt(&mut self) -> R<Stmt> {
        let line = self.line();
        self.next(); // for
        let var = match self.next().tok {
            Tok::Ident(n) => n,
            t => return Err(format!("line {line}: expected a loop variable after 'for', found {t:?}")),
        };
        self.expect(Tok::In, "'in'")?;
        match self.next().tok {
            Tok::Ident(n) if n == "range" => {}
            _ => return Err(format!("line {line}: only 'for {var} in range(...)' is supported so far")),
        }
        self.expect(Tok::LParen, "'('")?;
        let mut args = vec![self.expr()?];
        while *self.peek() == Tok::Comma && args.len() < 3 {
            self.next();
            args.push(self.expr()?);
        }
        self.expect(Tok::RParen, "')'")?;
        let (start, stop, step) = match args.len() {
            1 => (Expr::Int(0), args.remove(0), 1),
            2 => {
                let stop = args.remove(1);
                (args.remove(0), stop, 1)
            }
            _ => {
                let step = const_int(&args[2])
                    .filter(|s| *s != 0)
                    .ok_or(format!("line {line}: the range step must be a non-zero integer literal"))?;
                let stop = args.remove(1);
                (args.remove(0), stop, step)
            }
        };
        let body = self.block()?;
        Ok(Stmt::ForRange(var, start, stop, step, body, line))
    }

    fn stmt(&mut self) -> R<Stmt> {
        let line = self.line();
        match self.peek().clone() {
            Tok::Ident(name) if *self.peek_at(1) == Tok::Assign => {
                self.next();
                self.next();
                let e = self.expr()?;
                self.end_of_stmt()?;
                Ok(Stmt::Assign(name, e, line))
            }
            Tok::Ident(name)
                if matches!(
                    self.peek_at(1),
                    Tok::PlusEq | Tok::MinusEq | Tok::StarEq | Tok::DSlashEq | Tok::SlashEq | Tok::PercentEq
                ) =>
            {
                self.next();
                let op = match self.next().tok {
                    Tok::PlusEq => Op::Add,
                    Tok::MinusEq => Op::Sub,
                    Tok::StarEq => Op::Mul,
                    Tok::DSlashEq => Op::Div,
                    Tok::SlashEq => Op::TrueDiv,
                    _ => Op::Mod,
                };
                let rhs = self.expr()?;
                self.end_of_stmt()?;
                let cur = Expr::Var(name.clone(), line);
                Ok(Stmt::Assign(name, Expr::Bin(op, Box::new(cur), Box::new(rhs), line), line))
            }
            Tok::If => self.if_stmt(),
            Tok::Break => {
                self.next();
                self.end_of_stmt()?;
                Ok(Stmt::Break(line))
            }
            Tok::Continue => {
                self.next();
                self.end_of_stmt()?;
                Ok(Stmt::Continue(line))
            }
            Tok::Global => {
                self.next();
                let mut names = Vec::new();
                loop {
                    match self.next().tok {
                        Tok::Ident(n) => names.push(n),
                        t => return Err(format!("line {line}: expected a variable name after 'global', found {t:?}")),
                    }
                    if *self.peek() == Tok::Comma {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.end_of_stmt()?;
                Ok(Stmt::Global(names, line))
            }
            Tok::For => self.for_stmt(),
            Tok::Elif | Tok::Else => Err(format!("line {line}: '{:?}' without a matching 'if'", self.peek())),
            Tok::While => {
                self.next();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::While(cond, body, line))
            }
            Tok::Pass => {
                self.next();
                self.end_of_stmt()?;
                Ok(Stmt::Pass)
            }
            Tok::Def => Err(format!("line {line}: define functions at the top level, not inside blocks")),
            Tok::Return => {
                self.next();
                let e = if matches!(self.peek(), Tok::Newline | Tok::Eof) { None } else { Some(self.expr()?) };
                self.end_of_stmt()?;
                Ok(Stmt::Return(e, line))
            }
            _ => {
                let e = self.expr()?;
                self.end_of_stmt()?;
                Ok(Stmt::Expr(e))
            }
        }
    }

    // or < and < not < comparison < additive < term < unary < postfix < primary
    fn expr(&mut self) -> R<Expr> {
        let mut lhs = self.and_expr()?;
        while *self.peek() == Tok::Or {
            let line = self.line();
            self.next();
            let rhs = self.and_expr()?;
            lhs = Expr::Logic(false, Box::new(lhs), Box::new(rhs), line);
        }
        Ok(lhs)
    }

    fn and_expr(&mut self) -> R<Expr> {
        let mut lhs = self.not_expr()?;
        while *self.peek() == Tok::And {
            let line = self.line();
            self.next();
            let rhs = self.not_expr()?;
            lhs = Expr::Logic(true, Box::new(lhs), Box::new(rhs), line);
        }
        Ok(lhs)
    }

    fn not_expr(&mut self) -> R<Expr> {
        if *self.peek() == Tok::Not {
            let line = self.line();
            self.next();
            return Ok(Expr::Not(Box::new(self.not_expr()?), line));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> R<Expr> {
        let lhs = self.additive()?;
        let line = self.line();
        let op = match self.peek() {
            Tok::Eq => Op::Eq,
            Tok::Ne => Op::Ne,
            Tok::Lt => Op::Lt,
            Tok::Gt => Op::Gt,
            Tok::Le => Op::Le,
            Tok::Ge => Op::Ge,
            _ => return Ok(lhs),
        };
        self.next();
        let rhs = self.additive()?;
        Ok(Expr::Bin(op, Box::new(lhs), Box::new(rhs), line))
    }

    fn additive(&mut self) -> R<Expr> {
        let mut lhs = self.term()?;
        loop {
            let line = self.line();
            let op = match self.peek() {
                Tok::Plus => Op::Add,
                Tok::Minus => Op::Sub,
                _ => return Ok(lhs),
            };
            self.next();
            let rhs = self.term()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs), line);
        }
    }

    fn term(&mut self) -> R<Expr> {
        let mut lhs = self.unary()?;
        loop {
            let line = self.line();
            let op = match self.peek() {
                Tok::Star => Op::Mul,
                Tok::DSlash => Op::Div,
                Tok::Slash => Op::TrueDiv,
                Tok::Percent => Op::Mod,
                _ => return Ok(lhs),
            };
            self.next();
            let rhs = self.unary()?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs), line);
        }
    }

    fn unary(&mut self) -> R<Expr> {
        let line = self.line();
        if *self.peek() == Tok::Minus {
            self.next();
            let e = self.unary()?;
            return Ok(Expr::Neg(Box::new(e), line));
        }
        self.postfix()
    }

    /// primary ('[' [expr] ':' [expr] ']')*
    fn postfix(&mut self) -> R<Expr> {
        let mut e = self.primary()?;
        while *self.peek() == Tok::LBracket {
            let line = self.line();
            self.next();
            let lo = if *self.peek() == Tok::Colon { None } else { Some(Box::new(self.expr()?)) };
            if *self.peek() != Tok::Colon {
                return Err(format!("line {line}: indexing is not supported yet; use a slice such as s[i:i+1]"));
            }
            self.next();
            let hi = if *self.peek() == Tok::RBracket { None } else { Some(Box::new(self.expr()?)) };
            self.expect(Tok::RBracket, "']'")?;
            e = Expr::Slice(Box::new(e), lo, hi, line);
        }
        Ok(e)
    }

    fn primary(&mut self) -> R<Expr> {
        let t = self.next();
        match t.tok {
            Tok::Int(n) => Ok(Expr::Int(n)),
            Tok::Float(x) => Ok(Expr::Float(x)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::True => Ok(Expr::Bool(true)),
            Tok::False => Ok(Expr::Bool(false)),
            Tok::LParen => {
                let e = self.expr()?;
                self.expect(Tok::RParen, "')'")?;
                Ok(e)
            }
            Tok::Ident(name) => {
                if *self.peek() == Tok::LParen {
                    self.next();
                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            args.push(self.expr()?);
                            if *self.peek() == Tok::Comma {
                                self.next();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(Tok::RParen, "')'")?;
                    Ok(Expr::Call(name, args, t.line))
                } else {
                    Ok(Expr::Var(name, t.line))
                }
            }
            other => Err(format!("line {}: unexpected {other:?}", t.line)),
        }
    }
}
