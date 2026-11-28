use crate::lexer::{Tok, Token};

/// Sized integer types, as in Rust: i8 i16 i32 i64 u8 u16 u32 u64 (`int` is an alias of i64).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntTy {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
}

impl IntTy {
    pub fn from_name(n: &str) -> Option<IntTy> {
        Some(match n {
            "i8" => IntTy::I8,
            "i16" => IntTy::I16,
            "i32" => IntTy::I32,
            "i64" | "int" => IntTy::I64,
            "u8" => IntTy::U8,
            "u16" => IntTy::U16,
            "u32" => IntTy::U32,
            "u64" => IntTy::U64,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::U8 => "u8",
            IntTy::U16 => "u16",
            IntTy::U32 => "u32",
            IntTy::U64 => "u64",
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 => 32,
            IntTy::I64 | IntTy::U64 => 64,
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64)
    }

    pub fn min(self) -> i128 {
        if self.signed() { -(1i128 << (self.bits() - 1)) } else { 0 }
    }

    pub fn max(self) -> i128 {
        if self.signed() { (1i128 << (self.bits() - 1)) - 1 } else { (1i128 << self.bits()) - 1 }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Int(IntTy),
    Float,
    Str,
    Bool,
    List(Box<Ty>),
    /// `dict[K, V]`: an insertion-ordered hash map.
    Dict(Box<Ty>, Box<Ty>),
    /// `tuple[A, B]`: a fixed number of values of different types, one owner like every heap value.
    Tuple(Vec<Ty>),
    /// A class or enum defined by the program (a generic one is `Named("Box[i64]")` once instantiated).
    Named(String),
    /// A generic type parameter such as `T` inside `class Box[T]` or `def first[T]`.
    Param(String),
    /// A generic type applied to arguments, `Box[i64]`; the compiler turns it into a `Named`.
    App(String, Vec<Ty>),
    /// `Callable[[A, B], R]`: a function value (a top-level function, lambda or closure); `None` result = no value.
    Fn(Vec<Ty>, Option<Box<Ty>>),
    /// `ref[T]` / `mut[T]`: a borrowed parameter. Only valid as a function parameter type.
    Ref(Box<Ty>),
    MutRef(Box<Ty>),
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ty::Int(t) => f.write_str(t.name()),
            Ty::Float => f.write_str("f64"),
            Ty::Str => f.write_str("str"),
            Ty::Bool => f.write_str("bool"),
            Ty::List(e) => write!(f, "list[{e}]"),
            Ty::Dict(k, v) => write!(f, "dict[{k}, {v}]"),
            Ty::Tuple(ts) => {
                f.write_str("tuple[")?;
                for (i, t) in ts.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{t}")?;
                }
                f.write_str("]")
            }
            Ty::Named(n) | Ty::Param(n) => f.write_str(n),
            Ty::App(n, args) => {
                write!(f, "{n}[")?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{a}")?;
                }
                f.write_str("]")
            }
            Ty::Fn(ps, ret) => {
                f.write_str("Callable[[")?;
                for (i, p) in ps.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{p}")?;
                }
                match ret {
                    Some(r) => write!(f, "], {r}]"),
                    None => f.write_str("], None]"),
                }
            }
            Ty::Ref(e) => write!(f, "ref[{e}]"),
            Ty::MutRef(e) => write!(f, "mut[{e}]"),
        }
    }
}

impl Ty {
    pub const INT: Ty = Ty::Int(IntTy::I64);

    /// Heap values are reference counted; the rest are plain 64-bit words.
    pub fn is_heap(&self) -> bool {
        matches!(self, Ty::Str | Ty::List(_) | Ty::Dict(..) | Ty::Named(_) | Ty::Tuple(_) | Ty::Fn(..))
    }

    /// Runtime element tag (must match the Tag enum in rt.cpp).
    pub fn tag(&self) -> i64 {
        match self {
            Ty::Int(t) if t.signed() => 0,
            Ty::Int(_) => 1,
            Ty::Float => 2,
            Ty::Bool => 3,
            Ty::Str => 4,
            Ty::List(_) => 5,
            Ty::Tuple(_) => 7,
            Ty::Named(_) => 6,
            Ty::Dict(..) => 40,
            Ty::Fn(..) => 6,
            Ty::Param(_) | Ty::App(..) => 0,
            Ty::Ref(t) | Ty::MutRef(t) => t.tag(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div, // written //
    TrueDiv, // written /
    Pow,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    In,
    NotIn,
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
    Int(i128),
    Float(f64),
    Str(String),
    Bool(bool),
    Var(String, usize),
    Not(Box<Expr>, usize),
    Neg(Box<Expr>, usize),
    Compl(Box<Expr>, usize), // ~x
    Logic(bool, Box<Expr>, Box<Expr>, usize), // true = and, false = or (short-circuit)
    Bin(Op, Box<Expr>, Box<Expr>, usize),
    Slice(Box<Expr>, Option<Box<Expr>>, Option<Box<Expr>>, usize), // s[lo:hi], either bound optional
    Index(Box<Expr>, Box<Expr>, usize),
    /// `{key: value, ...}`
    Dict(Vec<(Expr, Expr)>, usize),
    Field(Box<Expr>, String, usize),
    /// `(a, b)`
    Tuple(Vec<Expr>, usize),
    /// `f"... {expr:spec} ..."`
    FString(Vec<FPiece>, usize),
    /// `name=value` inside a call's argument list; not an expression anywhere else.
    Kw(String, Box<Expr>, usize),
    List(Vec<Expr>, usize),
    Method(Box<Expr>, String, Vec<Expr>, usize),
    Call(String, Vec<Expr>, usize),
    /// `lambda x, y: body`
    Lambda(Vec<String>, Box<Expr>, usize),
    /// Calling the value of an expression: `make_adder(3)(4)`, `(lambda x: x)(1)`, `fs[0](2)`.
    CallValue(Box<Expr>, Vec<Expr>, usize),
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Assign(String, Expr, usize), // first assignment declares the variable
    If(Expr, Vec<Stmt>, Vec<Stmt>, usize),
    While(Expr, Vec<Stmt>, usize),
    Expr(Expr),
    Return(Option<Expr>, usize),
    ForRange(String, Expr, Expr, i64, Vec<Stmt>, usize), // for v in range(start, stop, literal step)
    AnnAssign(String, Ty, Expr, usize), // name: type = value
    IndexAssign(Expr, Expr, Expr, usize), // target[index] = value
    FieldAssign(Expr, String, Expr, usize), // target.field = value
    /// `self.field: T = value` in `__init__`: declares the field's type as it assigns it.
    FieldInit(String, Ty, Expr, usize),
    Match(Expr, Vec<Arm>, usize),
    /// `a, b = value`; the bool marks the hidden unpacking of a `for a, b in ...` loop, which borrows.
    Unpack(Vec<String>, Expr, bool, usize),
    /// `with resource as name:` body; `resource.__exit__()` runs when the body ends.
    With(Expr, Option<String>, Vec<Stmt>, usize),
    ForIn(String, Expr, Vec<Stmt>, usize),
    /// `def f(...)` inside a function: a closure bound to the name `f`.
    NestedDef(Box<Func>, usize),
    /// `nonlocal n`: the nested function may assign its captured `n`.
    Nonlocal(Vec<String>, usize),
    Break(usize),
    Continue(usize),
    Global(Vec<String>, usize),
    Pass,
}

/// One piece of an f-string expression.
#[derive(Debug, Clone)]
pub enum FPiece {
    Lit(String),
    Val(Expr, String),
}

/// A pattern in a `case`.
#[derive(Debug, Clone)]
pub enum Pattern {
    Wild,
    Capture(String),
    Int(i128),
    Float(f64),
    Str(String),
    Bool(bool),
    /// `Shape.Circle(r)` (an enum variant) or `Point(x, y)` (a class, `variant` is None).
    Variant { ty: String, variant: Option<String>, subs: Vec<Pattern> },
    Or(Vec<Pattern>),
}

#[derive(Debug, Clone)]
pub struct Arm {
    pub pat: Pattern,
    pub guard: Option<Expr>,
    pub body: Vec<Stmt>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub enum TypeKind {
    Struct(Vec<(String, Ty)>),
    /// Variants with their payload types (none for a unit variant).
    Enum(Vec<(String, Vec<Ty>)>),
    /// `class P(Protocol)`: the method names, in order (their signatures are ordinary functions `P.m`).
    Protocol(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct TypeDef {
    pub name: String,
    pub kind: TypeKind,
    /// Type parameters of `class Box[T]`.
    pub generics: Vec<String>,
    /// `T: Trait` bounds of the type parameters.
    pub bounds: Vec<(String, Vec<String>)>,
    /// For an instance of a generic class: the generic's name and the type arguments.
    pub origin: Option<(String, Vec<Ty>)>,
    /// The bases written in `class Dog(Animal, Speaker)` (the compiler sorts them into a parent class and traits).
    pub bases: Vec<String>,
    /// The base class of `class Dog(Animal)`.
    pub parent: Option<String>,
    /// The protocols the class declares it implements.
    pub traits: Vec<String>,
    /// Default of each field of a class (same length as its fields; empty for an enum).
    pub defaults: Vec<Option<Expr>>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub struct Func {
    pub name: String,
    pub params: Vec<(String, Ty)>,
    /// Default value of each parameter, if it has one (same length as `params`).
    pub defaults: Vec<Option<Expr>>,
    /// Type parameters of `def first[T](...)` (a method of a generic class carries the class's).
    pub generics: Vec<String>,
    /// `T: Trait` bounds of the type parameters.
    pub bounds: Vec<(String, Vec<String>)>,
    /// Type parameters of the method itself (`def map[U](self, ...)`), as opposed to its class's.
    pub method_generics: Vec<String>,
    /// Decorators: "staticmethod", "classmethod", "property", "setter:NAME".
    pub decorators: Vec<String>,
    pub ret: Option<Ty>,
    pub body: Vec<Stmt>,
    pub line: usize,
}

/// `import m [as a]` (`names` empty) or `from m import x [as y], ...`.
#[derive(Debug, Clone)]
pub struct Import {
    pub module: String,
    pub alias: Option<String>,
    pub names: Vec<(String, Option<String>)>,
    pub is_from: bool,
    pub line: usize,
}

#[derive(Debug)]
pub struct Program {
    pub imports: Vec<Import>,
    pub types: Vec<TypeDef>,
    pub funcs: Vec<Func>,
    pub main: Vec<Stmt>,
}

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    /// Names declared generic (`class Box[T]`, `def first[T]`): `Box[i64](...)` is a type application.
    generic_names: std::collections::HashSet<String>,
    /// The type parameters in scope while parsing a generic definition.
    tparams: Vec<String>,
}

type R<T> = Result<T, String>;

/// Type parameter names and their `T: Trait` bounds.
type GenericParams = (Vec<String>, Vec<(String, Vec<String>)>);

/// The operator of an augmented assignment token (`+=` and friends).
fn aug_op(t: &Tok) -> Option<Op> {
    Some(match t {
        Tok::PlusEq => Op::Add,
        Tok::MinusEq => Op::Sub,
        Tok::StarEq => Op::Mul,
        Tok::DSlashEq => Op::Div,
        Tok::SlashEq => Op::TrueDiv,
        Tok::PercentEq => Op::Mod,
        Tok::AmpEq => Op::BitAnd,
        Tok::PipeEq => Op::BitOr,
        Tok::CaretEq => Op::BitXor,
        Tok::ShlEq => Op::Shl,
        Tok::ShrEq => Op::Shr,
        _ => return None,
    })
}

/// An integer literal, possibly negated.
fn const_int(e: &Expr) -> Option<i64> {
    match e {
        Expr::Int(n) => i64::try_from(*n).ok(),
        Expr::Neg(inner, _) => const_int(inner)?.checked_neg(),
        _ => None,
    }
}

impl Parser {
    /// `known` are generic names declared elsewhere (the prelude's Option and Result).
    pub fn new(toks: Vec<Token>, known: &[&str]) -> Self {
        let mut generic_names: std::collections::HashSet<String> = known.iter().map(|s| s.to_string()).collect();
        for w in toks.windows(3) {
            if let (Tok::Class | Tok::Def, Tok::Ident(n), Tok::LBracket) = (&w[0].tok, &w[1].tok, &w[2].tok) {
                generic_names.insert(n.clone());
            }
        }
        Parser { toks, pos: 0, generic_names, tparams: Vec::new() }
    }

    /// `[T, U]` after a class or function name; the names stay in scope until `pop_tparams`.
    fn generic_params(&mut self) -> R<GenericParams> {
        let mut names = Vec::new();
        let mut bounds: Vec<(String, Vec<String>)> = Vec::new();
        if *self.peek() == Tok::LBracket {
            let line = self.line();
            self.next();
            loop {
                match self.next().tok {
                    Tok::Ident(n) => names.push(n),
                    t => return Err(format!("line {line}: expected a type parameter name, found {t:?}")),
                }
                if *self.peek() == Tok::Colon {
                    // T: Trait   or   T: (TraitA, TraitB)   (all of them)
                    self.next();
                    let mut traits = Vec::new();
                    if *self.peek() == Tok::LParen {
                        self.next();
                        loop {
                            match self.next().tok {
                                Tok::Ident(t) => traits.push(t),
                                other => return Err(format!("line {line}: expected a trait name, found {other:?}")),
                            }
                            if *self.peek() == Tok::Comma {
                                self.next();
                            } else {
                                break;
                            }
                        }
                        self.expect(Tok::RParen, "')'")?;
                    } else {
                        match self.next().tok {
                            Tok::Ident(t) => traits.push(t),
                            other => return Err(format!("line {line}: expected a trait name, found {other:?}")),
                        }
                    }
                    bounds.push((names.last().cloned().unwrap(), traits));
                }
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
            self.expect(Tok::RBracket, "']'")?;
        }
        self.tparams.extend(names.iter().cloned());
        Ok((names, bounds))
    }

    fn pop_tparams(&mut self, n: usize) {
        let keep = self.tparams.len() - n;
        self.tparams.truncate(keep);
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
        let mut imports = Vec::new();
        let mut types = Vec::new();
        let mut funcs = Vec::new();
        let mut main = Vec::new();
        while *self.peek() != Tok::Eof {
            if self.at_import() {
                self.import_stmt(&mut imports)?;
                continue;
            }
            match self.peek() {
                Tok::Indent => return Err(format!("line {}: unexpected indent", self.line())),
                Tok::Def => funcs.push(self.funcdef(None, Vec::new())?),
                Tok::Class => types.push(self.classdef(&mut funcs)?),
                Tok::At => {
                    let line = self.line();
                    let decos = self.decorators()?;
                    match self.peek() {
                        Tok::Class if decos.iter().all(|d| d == "dataclass") => types.push(self.classdef(&mut funcs)?),
                        Tok::Def if decos.iter().all(|d| d.starts_with("export:") || d.starts_with("extern:")) => {
                            funcs.push(self.funcdef(None, decos)?)
                        }
                        _ => return Err(format!("line {line}: only @dataclass can decorate a class, and the other decorators are for methods")),
                    }
                }
                _ => main.push(self.stmt()?),
            }
        }
        Ok(Program { imports, types, funcs, main })
    }

    /// `import x` / `from x import y` (soft keywords: ordinary names elsewhere).
    fn at_import(&self) -> bool {
        match self.peek() {
            Tok::Ident(n) if n == "import" => matches!(self.peek_at(1), Tok::Ident(_)),
            Tok::Ident(n) if n == "from" => {
                if !matches!(self.peek_at(1), Tok::Ident(_)) {
                    return false;
                }
                let mut k = 2;
                while matches!(self.peek_at(k), Tok::Dot) && matches!(self.peek_at(k + 1), Tok::Ident(_)) {
                    k += 2;
                }
                matches!(self.peek_at(k), Tok::Ident(i) if i == "import")
            }
            _ => false,
        }
    }

    fn import_stmt(&mut self, out: &mut Vec<Import>) -> R<()> {
        let line = self.line();
        let Tok::Ident(kw) = self.next().tok else { unreachable!() };
        let ident = |p: &mut Self, what: &str| -> R<String> {
            match p.next().tok {
                Tok::Ident(n) => Ok(n),
                t => Err(format!("line {line}: expected {what}, found {t:?}")),
            }
        };
        // a module path: `name` or `a.b.c`
        let dotted = |p: &mut Self, what: &str| -> R<String> {
            let mut s = ident(p, what)?;
            while *p.peek() == Tok::Dot {
                p.next();
                s.push('.');
                s.push_str(&ident(p, "a module name after '.'")?);
            }
            Ok(s)
        };
        let alias = |p: &mut Self| -> R<Option<String>> {
            if matches!(p.peek(), Tok::As) {
                p.next();
                return ident(p, "a name after 'as'").map(Some);
            }
            Ok(None)
        };
        if kw == "import" {
            loop {
                let module = dotted(self, "a module name")?;
                let a = alias(self)?;
                out.push(Import { module, alias: a, names: Vec::new(), is_from: false, line });
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
        } else {
            let module = dotted(self, "a module name")?;
            self.next(); // import
            if *self.peek() == Tok::Star {
                return Err(format!("line {line}: 'from {module} import *' is not supported; name what you import"));
            }
            let mut names = Vec::new();
            loop {
                let n = ident(self, "a name to import")?;
                names.push((n, alias(self)?));
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
            out.push(Import { module, alias: None, names, is_from: true, line });
        }
        self.end_of_stmt()
    }

    fn type_name(&mut self) -> R<Ty> {
        let t = self.next();
        match &t.tok {
            Tok::Ident(n) if IntTy::from_name(n).is_some() => Ok(Ty::Int(IntTy::from_name(n).unwrap())),
            Tok::Ident(n) if n == "float" || n == "f64" => Ok(Ty::Float),
            Tok::Ident(n) if n == "str" => Ok(Ty::Str),
            Tok::Ident(n) if n == "bool" => Ok(Ty::Bool),
            Tok::Ident(n) if n == "dict" => {
                self.expect(Tok::LBracket, "'[' after 'dict', e.g. dict[str, i64]")?;
                let key = self.type_name()?;
                self.expect(Tok::Comma, "',' between the key and value types")?;
                let value = self.type_name()?;
                self.expect(Tok::RBracket, "']'")?;
                Ok(Ty::Dict(Box::new(key), Box::new(value)))
            }
            Tok::Ident(n) if n == "list" => {
                self.expect(Tok::LBracket, "'[' after 'list', e.g. list[int]")?;
                let elem = self.type_name()?;
                self.expect(Tok::RBracket, "']'")?;
                Ok(Ty::List(Box::new(elem)))
            }
            Tok::Ident(n) if n == "ref" || n == "mut" => Err(format!(
                "line {}: ref[...] and mut[...] are only for parameters (a borrow cannot be stored or returned)",
                t.line
            )),
            Tok::Ident(n) if *self.peek() == Tok::Dot && matches!(self.peek_at(1), Tok::Ident(_)) => {
                // `module.Type` (resolved when the modules are merged)
                let mut qualified = n.clone();
                while *self.peek() == Tok::Dot && matches!(self.peek_at(1), Tok::Ident(_)) {
                    self.next();
                    let Tok::Ident(m) = self.next().tok else { unreachable!() };
                    qualified = format!("{qualified}.{m}");
                }
                if *self.peek() == Tok::LBracket {
                    self.next();
                    let mut args = vec![self.type_name()?];
                    while *self.peek() == Tok::Comma {
                        self.next();
                        args.push(self.type_name()?);
                    }
                    self.expect(Tok::RBracket, "']'")?;
                    return Ok(Ty::App(qualified, args));
                }
                Ok(Ty::Named(qualified))
            }
            Tok::Ident(n) if n == "tuple" && *self.peek() == Tok::LBracket => {
                self.next();
                let mut elems = vec![self.type_name()?];
                while *self.peek() == Tok::Comma {
                    self.next();
                    elems.push(self.type_name()?);
                }
                self.expect(Tok::RBracket, "']'")?;
                if elems.len() > 15 {
                    return Err(format!("line {}: a tuple holds at most 15 values", t.line));
                }
                Ok(Ty::Tuple(elems))
            }
            Tok::Ident(n) if n == "Callable" => {
                self.expect(Tok::LBracket, "'[' after Callable")?;
                self.expect(Tok::LBracket, "'[' to start the parameter types, e.g. Callable[[i64], bool]")?;
                let mut ps = Vec::new();
                if *self.peek() != Tok::RBracket {
                    loop {
                        ps.push(self.type_name()?);
                        if *self.peek() == Tok::Comma {
                            self.next();
                        } else {
                            break;
                        }
                    }
                }
                self.expect(Tok::RBracket, "']' after the parameter types")?;
                self.expect(Tok::Comma, "',' and the result type")?;
                let ret = if matches!(self.peek(), Tok::Ident(n) if n == "None") {
                    self.next();
                    None
                } else {
                    Some(Box::new(self.type_name()?))
                };
                self.expect(Tok::RBracket, "']'")?;
                Ok(Ty::Fn(ps, ret))
            }
            Tok::Ident(n) if self.tparams.contains(n) => Ok(Ty::Param(n.clone())),
            Tok::Ident(n) if *self.peek() == Tok::LBracket => {
                self.next();
                let mut args = vec![self.type_name()?];
                while *self.peek() == Tok::Comma {
                    self.next();
                    args.push(self.type_name()?);
                }
                self.expect(Tok::RBracket, "']'")?;
                Ok(Ty::App(n.clone(), args))
            }
            Tok::Ident(n) => Ok(Ty::Named(n.clone())),
            other => Err(format!("line {}: expected a type, found {other:?}", t.line)),
        }
    }

    /// A parameter type: a plain type (the callee takes ownership), or ref[T] / mut[T] (borrowed).
    fn param_type(&mut self) -> R<Ty> {
        let kind = match self.peek() {
            Tok::Ident(n) if (n == "ref" || n == "mut") && *self.peek_at(1) == Tok::LBracket => n.clone(),
            _ => return self.type_name(),
        };
        self.next();
        self.next();
        let inner = self.type_name()?;
        self.expect(Tok::RBracket, "']'")?;
        Ok(if kind == "ref" { Ty::Ref(Box::new(inner)) } else { Ty::MutRef(Box::new(inner)) })
    }

    /// def name(a: int, b: str) -> bool:
    fn funcdef(&mut self, owner: Option<&str>, decos: Vec<String>) -> R<Func> {
        let line = self.line();
        self.next(); // def
        let name = match self.next().tok {
            Tok::Ident(n) => n,
            t => return Err(format!("line {line}: expected function name, found {t:?}")),
        };
        let is_classmethod = decos.iter().any(|d| d == "classmethod");
        let (own_generics, own_bounds) = self.generic_params()?;
        let class_count = self.tparams.len() - own_generics.len();
        let generics = if owner.is_some() { self.tparams[..class_count].to_vec() } else { own_generics.clone() };
        let bounds = own_bounds;
        let name = match (owner, decos.iter().find_map(|d| d.strip_prefix("setter:"))) {
            (Some(o), Some(prop)) if prop == name => format!("{o}.{name}__set"),
            (Some(_), Some(prop)) => return Err(format!("line {line}: @{prop}.setter must decorate a method named '{prop}'")),
            (Some(o), None) => format!("{o}.{name}"),
            (None, _) => name,
        };
        self.expect(Tok::LParen, "'('")?;
        let mut params = Vec::new();
        let mut defaults: Vec<Option<Expr>> = Vec::new();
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
                if pname == "cls" && params.is_empty() && is_classmethod && *self.peek() != Tok::Colon {
                    // `cls` is the class itself; it is not passed at run time.
                } else if pname == "other" && owner.is_some() && name.contains(".__") && *self.peek() != Tok::Colon {
                    // `def __eq__(self, other)`: the other operand is a borrowed object of the same class.
                    params.push((pname, Ty::Ref(Box::new(Ty::Named(owner.unwrap().to_string())))));
                    defaults.push(None);
                } else if pname == "self" && params.is_empty() && *self.peek() != Tok::Colon {
                    // A bare `self` borrows the object (use `self: mut[T]` to change it, `self: T` to consume it);
                    // in `__init__` and the setter it is the object being built or changed.
                    let Some(o) = owner else {
                        return Err(format!("line {pline}: 'self' is only for methods inside a class"));
                    };
                    let this = Box::new(Ty::Named(o.to_string()));
                    let mutating = name.ends_with(".__init__") || name.ends_with("__set") || name.ends_with(".__setitem__");
                    params.push((pname, if mutating { Ty::MutRef(this) } else { Ty::Ref(this) }));
                    defaults.push(None);
                } else {
                    if *self.peek() != Tok::Colon {
                        return Err(format!("line {pline}: parameter '{pname}' needs a type, e.g. {pname}: int"));
                    }
                    self.next();
                    params.push((pname.clone(), self.param_type()?));
                    let default = if *self.peek() == Tok::Assign {
                        self.next();
                        Some(self.expr()?)
                    } else {
                        None
                    };
                    if default.is_none() && defaults.iter().any(|d| d.is_some()) {
                        return Err(format!("line {pline}: parameter '{pname}' without a default follows one with a default"));
                    }
                    defaults.push(default);
                }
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
        let method_generics = if owner.is_some() { own_generics.clone() } else { Vec::new() };
        self.pop_tparams(own_generics.len());
        Ok(Func { name, params, defaults, generics, bounds, method_generics, decorators: decos, ret, body, line })
    }

    /// `@name` lines before a def or class. Known: dataclass, staticmethod, classmethod, property,
    /// and `@prop.setter`.
    fn decorators(&mut self) -> R<Vec<String>> {
        let mut out = Vec::new();
        while *self.peek() == Tok::At {
            let line = self.line();
            self.next();
            let Tok::Ident(first) = self.next().tok else {
                return Err(format!("line {line}: expected a decorator name after '@'"));
            };
            let deco = if *self.peek() == Tok::Dot {
                self.next();
                match self.next().tok {
                    Tok::Ident(m) if m == "setter" => format!("setter:{first}"),
                    _ => return Err(format!("line {line}: the only dotted decorator is @name.setter")),
                }
            } else {
                match first.as_str() {
                    "dataclass" | "staticmethod" | "classmethod" | "property" => first,
                    // Runtime sources only (the code generator rejects them elsewhere):
                    // @export("symbol") names the machine-code symbol of a function, and
                    // @extern("symbol") declares a function that some other object provides.
                    "export" | "extern" if *self.peek() == Tok::LParen => {
                        self.next();
                        let Tok::Str(sym) = self.next().tok else {
                            return Err(format!("line {line}: @{first}(...) takes a string, e.g. @{first}(\"rt_name\")"));
                        };
                        self.expect(Tok::RParen, "')'")?;
                        format!("{first}:{sym}")
                    }
                    other => return Err(format!("line {line}: unknown decorator @{other}")),
                }
            };
            self.expect(Tok::Newline, "a new line after the decorator")?;
            out.push(deco);
        }
        Ok(out)
    }

    /// class Name:            fields (`x: f64`) and methods
    /// class Name(Enum):      variants (`Circle: f64`, `Rect: tuple[f64, f64]`, `Empty: None`) and methods
    fn classdef(&mut self, funcs: &mut Vec<Func>) -> R<TypeDef> {
        let line = self.line();
        self.next(); // class
        let name = match self.next().tok {
            Tok::Ident(n) => n,
            t => return Err(format!("line {line}: expected a class name, found {t:?}")),
        };
        let (generics, bounds) = self.generic_params()?;
        let mut is_enum = false;
        let mut is_protocol = false;
        let mut bases: Vec<String> = Vec::new();
        if *self.peek() == Tok::LParen {
            self.next();
            loop {
                match self.next().tok {
                    Tok::Ident(b) if b == "Enum" => is_enum = true,
                    Tok::Ident(b) if b == "Protocol" => is_protocol = true,
                    Tok::Ident(b) if *self.peek() == Tok::LBracket => {
                        // A generic base with type arguments: class Derived[T](Base[T])
                        self.next();
                        let mut args = vec![self.type_name()?];
                        while *self.peek() == Tok::Comma {
                            self.next();
                            args.push(self.type_name()?);
                        }
                        self.expect(Tok::RBracket, "']'")?;
                        bases.push(Ty::App(b, args).to_string());
                    }
                    Tok::Ident(b) => bases.push(b),
                    _ => return Err(format!("line {line}: expected a base class name")),
                }
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
            self.expect(Tok::RParen, "')'")?;
            if (is_enum || is_protocol) && (!bases.is_empty() || (is_enum && is_protocol)) {
                return Err(format!("line {line}: an Enum or Protocol cannot have other base classes"));
            }
        }
        self.expect(Tok::Colon, "':'")?;
        self.expect(Tok::Newline, "a new line after ':'")?;
        if *self.peek() != Tok::Indent {
            return Err(format!("line {}: expected an indented class body", self.line()));
        }
        self.next();
        let mut fields: Vec<(String, Ty)> = Vec::new();
        let mut field_defaults: Vec<Option<Expr>> = Vec::new();
        let mut variants: Vec<(String, Vec<Ty>)> = Vec::new();
        let mut proto_methods: Vec<String> = Vec::new();
        let funcs_before = funcs.len();
        while *self.peek() != Tok::Dedent && *self.peek() != Tok::Eof {
            let iline = self.line();
            match self.peek().clone() {
                Tok::Pass | Tok::Ellipsis => {
                    self.next();
                    self.end_of_stmt()?;
                }
                Tok::Def => funcs.push(self.funcdef(Some(&name), Vec::new())?),
                Tok::At => {
                    let decos = self.decorators()?;
                    if *self.peek() != Tok::Def {
                        return Err(format!("line {iline}: a decorator must be followed by a method"));
                    }
                    if is_enum && decos.iter().any(|d| d == "dataclass") {
                        return Err(format!("line {iline}: @dataclass is for classes, not enums"));
                    }
                    funcs.push(self.funcdef(Some(&name), decos)?);
                }
                Tok::Ident(item) if *self.peek_at(1) == Tok::Colon => {
                    self.next();
                    self.next();
                    if is_protocol {
                        return Err(format!("line {iline}: a Protocol lists methods, not fields"));
                    }
                    if is_enum {
                        if variants.iter().any(|(v, _)| *v == item) {
                            return Err(format!("line {iline}: duplicate variant '{item}'"));
                        }
                        let payload = self.variant_payload()?;
                        variants.push((item, payload));
                    } else {
                        if fields.iter().any(|(f, _)| *f == item) {
                            return Err(format!("line {iline}: duplicate field '{item}'"));
                        }
                        fields.push((item.clone(), self.type_name()?));
                        let default = if *self.peek() == Tok::Assign {
                            self.next();
                            Some(self.expr()?)
                        } else {
                            None
                        };
                        if default.is_none() && field_defaults.iter().any(|d| d.is_some()) {
                            return Err(format!("line {iline}: field '{item}' without a default follows one with a default"));
                        }
                        field_defaults.push(default);
                    }
                    self.end_of_stmt()?;
                }
                t => return Err(format!("line {iline}: a class body holds fields (`x: int`), methods (`def`) and `pass`, found {t:?}")),
            }
        }
        self.expect(Tok::Dedent, "end of class")?;
        self.pop_tparams(generics.len());
        if is_enum && variants.is_empty() {
            return Err(format!("line {line}: enum '{name}' needs at least one variant"));
        }
        if is_protocol {
            // A method whose body is just `...` or `pass` is required; one with code is a default.
            for f in funcs[funcs_before..].iter_mut() {
                proto_methods.push(f.name.split_once('.').map(|x| x.1.to_string()).unwrap_or_default());
                if matches!(f.body.as_slice(), [Stmt::Pass]) {
                    f.decorators.push("required".to_string());
                }
            }
        }
        let kind = if is_protocol {
            TypeKind::Protocol(proto_methods)
        } else if is_enum {
            TypeKind::Enum(variants)
        } else {
            TypeKind::Struct(fields)
        };
        Ok(TypeDef { name, kind, generics, bounds, origin: None, bases, parent: None, traits: Vec::new(), defaults: field_defaults, line })
    }

    /// The type after `Variant:` in an enum: None, one type, or tuple[a, b, ...].
    fn variant_payload(&mut self) -> R<Vec<Ty>> {
        if matches!(self.peek(), Tok::Ident(n) if n == "None") {
            self.next();
            return Ok(Vec::new());
        }
        if matches!(self.peek(), Tok::Ident(n) if n == "tuple") && *self.peek_at(1) == Tok::LBracket {
            self.next();
            self.next();
            let mut tys = vec![self.type_name()?];
            while *self.peek() == Tok::Comma {
                self.next();
                tys.push(self.type_name()?);
            }
            self.expect(Tok::RBracket, "']'")?;
            return Ok(tys);
        }
        Ok(vec![self.type_name()?])
    }

    /// ':' NEWLINE INDENT stmt+ DEDENT
    fn block(&mut self) -> R<Vec<Stmt>> {
        self.expect(Tok::Colon, "':'")?;
        if *self.peek() != Tok::Newline {
            // `if x: return 1` -- a one-line suite holds a single simple statement.
            if matches!(self.peek(), Tok::If | Tok::While | Tok::For | Tok::Def | Tok::Class) {
                return Err(format!("line {}: a compound statement cannot sit on the same line as ':'", self.line()));
            }
            return Ok(vec![self.stmt()?]);
        }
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

    /// `for i, x in enumerate(xs)`, `for a, b in zip(xs, ys)` and `for k, v in d.items()` become
    /// ordinary loops over an index (or the keys) that copy the items into the loop variables.
    fn unpack_loop(a: String, b: String, iter: Expr, body: Vec<Stmt>, line: usize) -> R<Stmt> {
        fn place(e: &Expr) -> bool {
            matches!(e, Expr::Var(..)) || matches!(e, Expr::Field(o, _, _) if place(o))
        }
        let bx = |e: Expr| Box::new(e);
        let var = |n: &str| Expr::Var(n.to_string(), line);
        let item = |seq: &Expr, idx: Expr| Expr::Method(bx(Expr::Index(bx(seq.clone()), bx(idx), line)), "clone".into(), vec![], line);
        let with = |first: Vec<Stmt>| first.into_iter().chain(body.clone()).collect::<Vec<_>>();
        match &iter {
            Expr::Call(n, args, _) if n == "enumerate" && args.len() == 1 && place(&args[0]) => {
                let xs = &args[0];
                let len = Expr::Call("len".into(), vec![xs.clone()], line);
                let take = Stmt::Assign(b, item(xs, var(&a)), line);
                Ok(Stmt::ForRange(a, Expr::Int(0), len, 1, with(vec![take]), line))
            }
            Expr::Call(n, args, _) if n == "zip" && args.len() == 2 && place(&args[0]) && place(&args[1]) => {
                let hidden = format!("$zip{line}");
                let la = Expr::Call("len".into(), vec![args[0].clone()], line);
                let lb = Expr::Call("len".into(), vec![args[1].clone()], line);
                let stop = Expr::Call("min".into(), vec![la, lb], line);
                let first = Stmt::Assign(a, item(&args[0], var(&hidden)), line);
                let second = Stmt::Assign(b, item(&args[1], var(&hidden)), line);
                Ok(Stmt::ForRange(hidden, Expr::Int(0), stop, 1, with(vec![first, second]), line))
            }
            Expr::Method(d, m, args, _) if m == "items" && args.is_empty() && place(d) => {
                let keys = Expr::Method(d.clone(), "keys".into(), vec![], line);
                let take = Stmt::Assign(b, item(d, var(&a)), line);
                Ok(Stmt::ForIn(a, keys, with(vec![take]), line))
            }
            _ => Err(format!(
                "line {line}: 'for a, b in ...' works with enumerate(xs), zip(xs, ys) and d.items() on variables"
            )),
        }
    }

    /// `match` is only a keyword when it starts `match subject:` followed by an indented `case`.
    fn looks_like_match(&self) -> bool {
        let mut i = self.pos + 1;
        while i < self.toks.len() && self.toks[i].tok != Tok::Newline && self.toks[i].tok != Tok::Eof {
            i += 1;
        }
        i + 2 < self.toks.len()
            && self.toks[i - 1].tok == Tok::Colon
            && self.toks[i + 1].tok == Tok::Indent
            && matches!(&self.toks[i + 2].tok, Tok::Ident(n) if n == "case")
    }

    /// match subject:
    ///     case pattern [if guard]:
    ///         body
    fn match_stmt(&mut self) -> R<Stmt> {
        let line = self.line();
        self.next(); // match
        let subject = self.expr()?;
        self.expect(Tok::Colon, "':'")?;
        self.expect(Tok::Newline, "a new line after ':'")?;
        self.expect(Tok::Indent, "an indented block of `case` arms")?;
        let mut arms = Vec::new();
        while matches!(self.peek(), Tok::Ident(n) if n == "case") {
            let aline = self.line();
            self.next();
            let pat = self.pattern()?;
            let guard = if *self.peek() == Tok::If {
                self.next();
                Some(self.expr()?)
            } else {
                None
            };
            let body = self.block()?;
            arms.push(Arm { pat, guard, body, line: aline });
        }
        if arms.is_empty() || *self.peek() != Tok::Dedent {
            return Err(format!("line {}: expected a `case` arm", self.line()));
        }
        self.next();
        Ok(Stmt::Match(subject, arms, line))
    }

    /// pattern := closed ('|' closed)*
    fn pattern(&mut self) -> R<Pattern> {
        let mut alts = vec![self.closed_pattern()?];
        while *self.peek() == Tok::Pipe {
            self.next();
            alts.push(self.closed_pattern()?);
        }
        Ok(if alts.len() == 1 { alts.remove(0) } else { Pattern::Or(alts) })
    }

    fn closed_pattern(&mut self) -> R<Pattern> {
        let t = self.next();
        let line = t.line;
        match t.tok {
            Tok::Int(n) => Ok(Pattern::Int(n as i128)),
            Tok::Float(x) => Ok(Pattern::Float(x)),
            Tok::Minus => match self.next().tok {
                Tok::Int(n) => Ok(Pattern::Int(-(n as i128))),
                Tok::Float(x) => Ok(Pattern::Float(-x)),
                other => Err(format!("line {line}: expected a number after '-', found {other:?}")),
            },
            Tok::Str(s) => Ok(Pattern::Str(s)),
            Tok::True => Ok(Pattern::Bool(true)),
            Tok::False => Ok(Pattern::Bool(false)),
            Tok::LParen => {
                let p = self.pattern()?;
                self.expect(Tok::RParen, "')'")?;
                Ok(p)
            }
            Tok::Ident(name) if name == "_" => Ok(Pattern::Wild),
            Tok::Ident(name) if name == "None" => {
                Ok(Pattern::Variant { ty: "Option".to_string(), variant: Some("Nothing".to_string()), subs: Vec::new() })
            }
            Tok::Ident(name) if matches!(name.as_str(), "Some" | "Ok" | "Err") && *self.peek() == Tok::LParen => {
                let subs = self.sub_patterns()?;
                let ty = if name == "Some" { "Option" } else { "Result" };
                Ok(Pattern::Variant { ty: ty.to_string(), variant: Some(name), subs })
            }
            Tok::Ident(name) => {
                if *self.peek() == Tok::Dot {
                    // `Enum.Variant`, `module.Class(..)`, `pkg.mod.Enum.Variant`: the last segment is the variant
                    let mut name = name;
                    let mut variant = String::new();
                    while *self.peek() == Tok::Dot {
                        self.next();
                        let seg = match self.next().tok {
                            Tok::Ident(v) => v,
                            other => return Err(format!("line {line}: expected a variant name after '.', found {other:?}")),
                        };
                        if !variant.is_empty() {
                            name = format!("{name}.{variant}");
                        }
                        variant = seg;
                    }
                    let subs = if *self.peek() == Tok::LParen { self.sub_patterns()? } else { Vec::new() };
                    Ok(Pattern::Variant { ty: name, variant: Some(variant), subs })
                } else if *self.peek() == Tok::LParen {
                    let subs = self.sub_patterns()?;
                    Ok(Pattern::Variant { ty: name, variant: None, subs })
                } else {
                    Ok(Pattern::Capture(name))
                }
            }
            other => Err(format!("line {line}: expected a pattern, found {other:?}")),
        }
    }

    fn sub_patterns(&mut self) -> R<Vec<Pattern>> {
        self.expect(Tok::LParen, "'('")?;
        let mut subs = Vec::new();
        if *self.peek() != Tok::RParen {
            loop {
                subs.push(self.pattern()?);
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
        }
        self.expect(Tok::RParen, "')'")?;
        Ok(subs)
    }

    /// for v in range(stop) | range(start, stop) | range(start, stop, <integer literal>):
    fn for_stmt(&mut self) -> R<Stmt> {
        let line = self.line();
        self.next(); // for
        let var = match self.next().tok {
            Tok::Ident(n) => n,
            t => return Err(format!("line {line}: expected a loop variable after 'for', found {t:?}")),
        };
        let mut unpack = Vec::new();
        if *self.peek() == Tok::Comma {
            unpack.push(var.clone());
            while *self.peek() == Tok::Comma {
                self.next();
                match self.next().tok {
                    Tok::Ident(n) => unpack.push(n),
                    t => return Err(format!("line {line}: expected a loop variable, found {t:?}")),
                }
            }
        }
        self.expect(Tok::In, "'in'")?;
        if !unpack.is_empty() {
            // for a, b in pairs:  ==>  for $t in pairs: (a, b = $t, borrowing) ...
            let iter = self.expr()?;
            let mut body = self.block()?;
            // enumerate(xs), zip(xs, ys) and d.items() are loops over indexes (see unpack_loop);
            // anything else is a list of tuples.
            let std_iter = matches!(&iter, Expr::Call(n, _, _) if n == "enumerate" || n == "zip")
                || matches!(&iter, Expr::Method(_, m, _, _) if m == "items");
            if unpack.len() == 2 && std_iter {
                return Self::unpack_loop(unpack[0].clone(), unpack[1].clone(), iter, body, line);
            }
            let hidden = format!("$t{}", self.pos);
            body.insert(0, Stmt::Unpack(unpack, Expr::Var(hidden.clone(), line), true, line));
            return Ok(Stmt::ForIn(hidden, iter, body, line));
        }
        if !(matches!(self.peek(), Tok::Ident(n) if n == "range") && *self.peek_at(1) == Tok::LParen) {
            let iter = self.expr()?;
            let body = self.block()?;
            return Ok(Stmt::ForIn(var, iter, body, line));
        }
        self.next(); // range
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
                let e = self.expr_or_tuple()?;
                self.end_of_stmt()?;
                Ok(Stmt::Assign(name, e, line))
            }
            Tok::Ident(first) if *self.peek_at(1) == Tok::Comma => {
                // a, b = value
                self.next();
                let mut targets = vec![first];
                while *self.peek() == Tok::Comma {
                    self.next();
                    match self.next().tok {
                        Tok::Ident(n) => targets.push(n),
                        t => return Err(format!("line {line}: expected a variable name in the unpacking, found {t:?}")),
                    }
                }
                self.expect(Tok::Assign, "'=' after the names to unpack into")?;
                let e = self.expr_or_tuple()?;
                self.end_of_stmt()?;
                Ok(Stmt::Unpack(targets, e, false, line))
            }
            Tok::Ident(name) if *self.peek_at(1) == Tok::Colon => {
                self.next();
                self.next();
                let ty = self.type_name()?;
                self.expect(Tok::Assign, "'=' (a declaration needs a value)")?;
                let e = self.expr_or_tuple()?;
                self.end_of_stmt()?;
                Ok(Stmt::AnnAssign(name, ty, e, line))
            }
            Tok::Ident(name) if aug_op(self.peek_at(1)).is_some() => {
                self.next();
                let op = aug_op(&self.next().tok).unwrap();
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
            Tok::With => {
                self.next();
                let resource = self.expr()?;
                let name = if *self.peek() == Tok::As {
                    self.next();
                    match self.next().tok {
                        Tok::Ident(n) => Some(n),
                        t => return Err(format!("line {line}: expected a name after 'as', found {t:?}")),
                    }
                } else {
                    None
                };
                let body = self.block()?;
                Ok(Stmt::With(resource, name, body, line))
            }
            Tok::Ident(n) if n == "match" && self.looks_like_match() => self.match_stmt(),
            Tok::Elif | Tok::Else => Err(format!("line {line}: '{:?}' without a matching 'if'", self.peek())),
            Tok::While => {
                self.next();
                let cond = self.expr()?;
                let body = self.block()?;
                Ok(Stmt::While(cond, body, line))
            }
            Tok::Pass | Tok::Ellipsis => {
                self.next();
                self.end_of_stmt()?;
                Ok(Stmt::Pass)
            }
            Tok::Def => {
                let f = self.funcdef(None, Vec::new())?;
                Ok(Stmt::NestedDef(Box::new(f), line))
            }
            Tok::Nonlocal => {
                self.next();
                let mut names = Vec::new();
                loop {
                    match self.next().tok {
                        Tok::Ident(n) => names.push(n),
                        t => return Err(format!("line {line}: expected a variable name after 'nonlocal', found {t:?}")),
                    }
                    if *self.peek() == Tok::Comma {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.end_of_stmt()?;
                Ok(Stmt::Nonlocal(names, line))
            }
            Tok::Return => {
                self.next();
                let e = if matches!(self.peek(), Tok::Newline | Tok::Eof) { None } else { Some(self.expr_or_tuple()?) };
                self.end_of_stmt()?;
                Ok(Stmt::Return(e, line))
            }
            _ => {
                let e = self.expr()?;
                if *self.peek() == Tok::Colon {
                    if let Expr::Field(obj, field, _) = &e {
                        if matches!(&**obj, Expr::Var(n, _) if n == "self") {
                            self.next();
                            let ty = self.type_name()?;
                            self.expect(Tok::Assign, "'=' (a field needs a value)")?;
                            let value = self.expr()?;
                            self.end_of_stmt()?;
                            return Ok(Stmt::FieldInit(field.clone(), ty, value, line));
                        }
                    }
                }
                let op = aug_op(self.peek());
                if *self.peek() != Tok::Assign && op.is_none() {
                    self.end_of_stmt()?;
                    return Ok(Stmt::Expr(e));
                }
                if !matches!(e, Expr::Index(..) | Expr::Field(..)) {
                    return Err(format!("line {line}: only a variable, an item (x[i]) or a field (x.f) can be assigned to"));
                }
                self.next();
                let mut value = self.expr()?;
                self.end_of_stmt()?;
                if let Some(op) = op {
                    // x[i] += v  ==>  x[i] = x[i] + v   (x and i are evaluated twice)
                    value = Expr::Bin(op, Box::new(e.clone()), Box::new(value), line);
                }
                Ok(match e {
                    Expr::Index(obj, idx, _) => Stmt::IndexAssign(*obj, *idx, value, line),
                    Expr::Field(obj, name, _) => Stmt::FieldAssign(*obj, name, value, line),
                    _ => unreachable!(),
                })
            }
        }
    }

    // or < and < not < comparison < additive < term < unary < postfix < primary
    fn expr(&mut self) -> R<Expr> {
        if *self.peek() == Tok::Lambda {
            let line = self.line();
            self.next();
            let mut params = Vec::new();
            if *self.peek() != Tok::Colon {
                loop {
                    match self.next().tok {
                        Tok::Ident(n) if !params.contains(&n) => params.push(n),
                        t => return Err(format!("line {line}: expected a distinct parameter name in lambda, found {t:?}")),
                    }
                    if *self.peek() == Tok::Comma {
                        self.next();
                    } else {
                        break;
                    }
                }
            }
            self.expect(Tok::Colon, "':' after the lambda's parameters")?;
            let body = self.expr()?;
            return Ok(Expr::Lambda(params, Box::new(body), line));
        }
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
        let lhs = self.bit_or()?;
        let line = self.line();
        let op = match self.peek().clone() {
            Tok::In => Op::In,
            Tok::Not if *self.peek_at(1) == Tok::In => {
                self.next();
                Op::NotIn
            }
            Tok::Eq => Op::Eq,
            Tok::Ne => Op::Ne,
            Tok::Lt => Op::Lt,
            Tok::Gt => Op::Gt,
            Tok::Le => Op::Le,
            Tok::Ge => Op::Ge,
            _ => return Ok(lhs),
        };
        self.next();
        let rhs = self.bit_or()?;
        Ok(Expr::Bin(op, Box::new(lhs), Box::new(rhs), line))
    }

    // | < ^ < & < shifts < additive, as in Python and C
    fn bit_or(&mut self) -> R<Expr> {
        self.left_assoc(Self::bit_xor, &[(Tok::Pipe, Op::BitOr)])
    }

    fn bit_xor(&mut self) -> R<Expr> {
        self.left_assoc(Self::bit_and, &[(Tok::Caret, Op::BitXor)])
    }

    fn bit_and(&mut self) -> R<Expr> {
        self.left_assoc(Self::shift, &[(Tok::Amp, Op::BitAnd)])
    }

    fn shift(&mut self) -> R<Expr> {
        self.left_assoc(Self::additive, &[(Tok::Shl, Op::Shl), (Tok::Shr, Op::Shr)])
    }

    fn left_assoc(&mut self, next: fn(&mut Self) -> R<Expr>, ops: &[(Tok, Op)]) -> R<Expr> {
        let mut lhs = next(self)?;
        while let Some(&(_, op)) = ops.iter().find(|(t, _)| t == self.peek()) {
            let line = self.line();
            self.next();
            let rhs = next(self)?;
            lhs = Expr::Bin(op, Box::new(lhs), Box::new(rhs), line);
        }
        Ok(lhs)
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
        if *self.peek() == Tok::Tilde {
            self.next();
            let e = self.unary()?;
            return Ok(Expr::Compl(Box::new(e), line));
        }
        let base = self.postfix()?;
        if *self.peek() == Tok::DStar {
            let line = self.line();
            self.next();
            let exp = self.unary()?; // right associative: 2 ** 3 ** 2 == 2 ** 9
            return Ok(Expr::Bin(Op::Pow, Box::new(base), Box::new(exp), line));
        }
        Ok(base)
    }

    /// primary ( '[' index ']' | '[' [expr] ':' [expr] ']' | '.' name '(' args ')' )*
    fn postfix(&mut self) -> R<Expr> {
        let mut e = self.primary()?;
        loop {
            let line = self.line();
            match self.peek() {
                Tok::LBracket => {
                    self.next();
                    let lo = if *self.peek() == Tok::Colon { None } else { Some(Box::new(self.expr()?)) };
                    if *self.peek() != Tok::Colon {
                        self.expect(Tok::RBracket, "']'")?;
                        let idx = lo.ok_or(format!("line {line}: empty index"))?;
                        e = Expr::Index(Box::new(e), idx, line);
                        continue;
                    }
                    self.next();
                    let hi = if *self.peek() == Tok::RBracket { None } else { Some(Box::new(self.expr()?)) };
                    self.expect(Tok::RBracket, "']'")?;
                    e = Expr::Slice(Box::new(e), lo, hi, line);
                }
                Tok::LParen => {
                    let args = self.call_args()?;
                    e = Expr::CallValue(Box::new(e), args, line);
                }
                Tok::Dot => {
                    self.next();
                    let name = match self.next().tok {
                        Tok::Ident(n) => n,
                        t => return Err(format!("line {line}: expected a method name after '.', found {t:?}")),
                    };
                    if *self.peek() != Tok::LParen {
                        e = Expr::Field(Box::new(e), name, line);
                        continue;
                    }
                    let args = self.call_args()?;
                    e = Expr::Method(Box::new(e), name, args, line);
                }
                _ => return Ok(e),
            }
        }
    }

    /// '(' [expr (',' expr)*] ')'
    fn call_args(&mut self) -> R<Vec<Expr>> {
        self.expect(Tok::LParen, "'('")?;
        let mut args = Vec::new();
        if *self.peek() != Tok::RParen {
            loop {
                if matches!(self.peek(), Tok::Ident(_)) && *self.peek_at(1) == Tok::Assign {
                    let line = self.line();
                    let Tok::Ident(name) = self.next().tok else { unreachable!() };
                    self.next(); // =
                    args.push(Expr::Kw(name, Box::new(self.expr()?), line));
                } else {
                    args.push(self.expr()?);
                }
                if *self.peek() == Tok::Comma {
                    self.next();
                } else {
                    break;
                }
            }
        }
        self.expect(Tok::RParen, "')'")?;
        Ok(args)
    }

    /// `a, b` without parentheses (after `return` or `=`) is a tuple.
    fn expr_or_tuple(&mut self) -> R<Expr> {
        let line = self.line();
        let e = self.expr()?;
        if *self.peek() != Tok::Comma {
            return Ok(e);
        }
        let mut elems = vec![e];
        while *self.peek() == Tok::Comma {
            self.next();
            if matches!(self.peek(), Tok::Newline | Tok::Eof) {
                break;
            }
            elems.push(self.expr()?);
        }
        Ok(Expr::Tuple(elems, line))
    }

    /// Parse the expressions inside an f-string with the ordinary expression parser.
    fn fstring(&mut self, parts: Vec<crate::lexer::FPart>, line: usize) -> R<Expr> {
        let mut pieces = Vec::new();
        for p in parts {
            match p {
                crate::lexer::FPart::Lit(s) => pieces.push(FPiece::Lit(s)),
                crate::lexer::FPart::Expr { src, spec } => {
                    let mut toks = crate::lexer::lex(&src).map_err(|e| format!("line {line}: in f-string: {e}"))?;
                    for t in toks.iter_mut() {
                        t.line = line;
                    }
                    let known: Vec<String> = self.generic_names.iter().cloned().collect();
                    let known_refs: Vec<&str> = known.iter().map(|s| s.as_str()).collect();
                    let mut sub = Parser::new(toks, &known_refs);
                    sub.tparams = self.tparams.clone();
                    let e = sub.expr().map_err(|e| format!("in f-string: {e}"))?;
                    if !matches!(sub.peek(), Tok::Newline | Tok::Eof) {
                        return Err(format!("line {line}: unexpected {:?} in the f-string expression '{src}'", sub.peek()));
                    }
                    pieces.push(FPiece::Val(e, spec));
                }
            }
        }
        Ok(Expr::FString(pieces, line))
    }

    fn primary(&mut self) -> R<Expr> {
        let t = self.next();
        match t.tok {
            Tok::Int(n) => Ok(Expr::Int(n as i128)),
            Tok::Float(x) => Ok(Expr::Float(x)),
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::True => Ok(Expr::Bool(true)),
            Tok::False => Ok(Expr::Bool(false)),
            Tok::LBrace => {
                let mut items = Vec::new();
                if *self.peek() != Tok::RBrace {
                    loop {
                        let key = self.expr()?;
                        self.expect(Tok::Colon, "':' between a key and its value")?;
                        items.push((key, self.expr()?));
                        if *self.peek() == Tok::Comma {
                            self.next();
                            if *self.peek() == Tok::RBrace {
                                break; // a trailing comma
                            }
                        } else {
                            break;
                        }
                    }
                }
                self.expect(Tok::RBrace, "'}'")?;
                Ok(Expr::Dict(items, t.line))
            }
            Tok::LBracket => {
                let mut elems = Vec::new();
                if *self.peek() != Tok::RBracket {
                    loop {
                        elems.push(self.expr()?);
                        if *self.peek() == Tok::Comma {
                            self.next();
                        } else {
                            break;
                        }
                    }
                }
                self.expect(Tok::RBracket, "']'")?;
                Ok(Expr::List(elems, t.line))
            }
            Tok::LParen => {
                if *self.peek() == Tok::RParen {
                    return Err(format!("line {}: the empty tuple () is not supported", t.line));
                }
                let e = self.expr()?;
                if *self.peek() == Tok::Comma {
                    // (a, b) or (a,)
                    let mut elems = vec![e];
                    while *self.peek() == Tok::Comma {
                        self.next();
                        if *self.peek() == Tok::RParen {
                            break;
                        }
                        elems.push(self.expr()?);
                    }
                    self.expect(Tok::RParen, "')'")?;
                    return Ok(Expr::Tuple(elems, t.line));
                }
                self.expect(Tok::RParen, "')'")?;
                Ok(e)
            }
            Tok::FStr(parts) => self.fstring(parts, t.line),
            Tok::Ident(name) => {
                // `Box[i64](5)`, `Option[i64].Nothing`: a generic applied to types, spelled as one name.
                let name = if *self.peek() == Tok::LBracket && self.generic_names.contains(&name) {
                    self.next();
                    let mut args = vec![self.type_name()?];
                    while *self.peek() == Tok::Comma {
                        self.next();
                        args.push(self.type_name()?);
                    }
                    self.expect(Tok::RBracket, "']'")?;
                    Ty::App(name, args).to_string()
                } else {
                    name
                };
                if *self.peek() == Tok::LParen {
                    let args = self.call_args()?;
                    Ok(Expr::Call(name, args, t.line))
                } else {
                    Ok(Expr::Var(name, t.line))
                }
            }
            other => Err(format!("line {}: unexpected {other:?}", t.line)),
        }
    }
}
