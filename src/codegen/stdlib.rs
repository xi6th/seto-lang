//! The standard library's compiler side: tables of built-in functions and methods (strings, lists,
//! math, I/O) that are thin calls into the runtime (runtime/stdlib_rt.cpp), plus the few forms
//! that need the compiler (`abs`, `**`, `print(a, b, sep=..., end=...)`, `str * n`).
//! Functions that return `Option` / `Result` are written in Seto (runtime/stdlib.seto) on top of
//! the primitives here.

use super::*;

fn rs() -> Ty {
    Ty::Ref(Box::new(Ty::Str))
}

fn sig(sym: String, params: Vec<Ty>, ret: Option<Ty>) -> Sig {
    Sig {
        sym,
        names: params.iter().map(|_| "_".to_string()).collect(), // positional only
        defaults: params.iter().map(|_| None).collect(),
        params,
        ret,
        vslot: None,
        islot: None,
    }
}

/// Built-in functions that are plain calls into the runtime.
pub(super) fn std_sig(name: &str) -> Option<Sig> {
    let (f, i, s, b) = (Ty::Float, Ty::INT, Ty::Str, Ty::Bool);
    let rt = |n: &str| format!("rt_{n}");
    Some(match name {
        "sqrt" | "floor" | "ceil" | "round" | "trunc" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "exp" | "log"
        | "log10" | "log2" => sig(rt(name), vec![f.clone()], Some(f)),
        "pow" | "atan2" | "hypot" => sig(rt(name), vec![f.clone(), f.clone()], Some(f)),
        "gcd" => sig(rt(name), vec![i.clone(), i.clone()], Some(i)),
        "time_ms" => sig(rt(name), vec![], Some(i)),
        "rand_seed" => sig(rt(name), vec![i], None),
        "rand_int" => sig(rt(name), vec![i.clone(), i.clone()], Some(i)),
        "exit" => sig(rt(name), vec![i], None),
        "args" => sig(rt(name), vec![], Some(Ty::List(Box::new(s)))),
        "ord" => sig(rt(name), vec![rs()], Some(i)),
        "chr" => sig(rt(name), vec![i], Some(s)),
        // primitives behind the Option/Result wrappers in stdlib.seto
        "_rl_next" => sig(rt("rl_next"), vec![], Some(b)),
        "_io_take" => sig(rt("io_take"), vec![], Some(s)),
        "_file_read" => sig(rt("file_read"), vec![rs()], Some(b)),
        "_file_write" => sig(rt("file_write"), vec![rs(), rs()], Some(b)),
        "_env_get" => sig(rt("env_get"), vec![rs()], Some(b)),
        "_parse_int_ok" => sig(rt("parse_int_ok"), vec![rs()], Some(b)),
        "_parse_int_val" => sig(rt("parse_int_val"), vec![rs()], Some(i)),
        "_parse_float_ok" => sig(rt("parse_float_ok"), vec![rs()], Some(b)),
        "_parse_float_val" => sig(rt("parse_float_val"), vec![rs()], Some(f)),
        _ => return None,
    })
}

/// Names the compiler itself gives meaning to (a program cannot redefine them).
pub(super) fn is_std_special(name: &str) -> bool {
    matches!(name, "abs" | "sum" | "sorted" | "reversed" | "enumerate" | "zip" | "_dict_take")
}

/// The signature of a `str` method: (runtime function, parameters after self, result).
fn str_method_sig(name: &str, nargs: usize) -> Option<Sig> {
    let (i, s, b) = (Ty::INT, Ty::Str, Ty::Bool);
    let strs = Ty::List(Box::new(Ty::Str));
    let (sym, extra, ret): (&str, Vec<Ty>, Ty) = match (name, nargs) {
        ("upper", 0) => ("rt_str_upper", vec![], s),
        ("lower", 0) => ("rt_str_lower", vec![], s),
        ("capitalize", 0) => ("rt_str_capitalize", vec![], s),
        ("strip", 0) => ("rt_str_strip", vec![], s),
        ("lstrip", 0) => ("rt_str_lstrip", vec![], s),
        ("rstrip", 0) => ("rt_str_rstrip", vec![], s),
        ("startswith", 1) => ("rt_str_startswith", vec![rs()], b),
        ("endswith", 1) => ("rt_str_endswith", vec![rs()], b),
        ("find", 1) => ("rt_str_find", vec![rs()], i),
        ("rfind", 1) => ("rt_str_rfind", vec![rs()], i),
        ("count", 1) => ("rt_str_count", vec![rs()], i),
        ("replace", 2) => ("rt_str_replace", vec![rs(), rs()], s),
        ("split", 0) => ("rt_str_split_ws", vec![], strs),
        ("split", 1) => ("rt_str_split", vec![rs()], strs),
        ("splitlines", 0) => ("rt_str_splitlines", vec![], strs),
        ("join", 1) => ("rt_str_join", vec![Ty::Ref(Box::new(strs.clone()))], s),
        ("isdigit", 0) => ("rt_str_isdigit", vec![], b),
        ("isalpha", 0) => ("rt_str_isalpha", vec![], b),
        ("isalnum", 0) => ("rt_str_isalnum", vec![], b),
        ("isspace", 0) => ("rt_str_isspace", vec![], b),
        ("isupper", 0) => ("rt_str_isupper", vec![], b),
        ("islower", 0) => ("rt_str_islower", vec![], b),
        ("ljust", 1) => ("rt_str_ljust", vec![i], s),
        ("rjust", 1) => ("rt_str_rjust", vec![i], s),
        ("zfill", 1) => ("rt_str_zfill", vec![i], s),
        _ => return None,
    };
    let mut params = vec![rs()];
    params.extend(extra);
    Some(sig(sym.to_string(), params, Some(ret)))
}

/// Method names the standard library defines on `str`, `list` and `dict`.
fn is_std_method(name: &str) -> bool {
    matches!(
        name,
        "upper" | "lower" | "capitalize" | "strip" | "lstrip" | "rstrip" | "startswith" | "endswith" | "find"
            | "rfind" | "count" | "replace" | "split" | "splitlines" | "join" | "isdigit" | "isalpha" | "isalnum"
            | "isspace" | "isupper" | "islower" | "ljust" | "rjust" | "zfill" | "sort" | "reverse" | "clear" | "insert"
            | "remove" | "pop" | "extend" | "index" | "copy" | "keys" | "values" | "get" | "update" | "clone" | "items"
    )
}

fn orderable(t: &Ty) -> bool {
    matches!(t, Ty::Int(_) | Ty::Float | Ty::Str)
}

/// The signature of a list method for a list of `e`; `None` when it is not one of these.
fn list_method_sig(e: &Ty, name: &str, nargs: usize) -> Option<Sig> {
    let l = Ty::List(Box::new(e.clone()));
    let mutl = Ty::MutRef(Box::new(l.clone()));
    let refl = Ty::Ref(Box::new(l.clone()));
    let re = Ty::Ref(Box::new(e.clone()));
    let (sym, params, ret): (&str, Vec<Ty>, Option<Ty>) = match (name, nargs) {
        ("sort", 0) => ("rt_list_sort", vec![mutl], None),
        ("reverse", 0) => ("rt_list_reverse", vec![mutl], None),
        ("clear", 0) => ("rt_list_clear", vec![mutl], None),
        ("insert", 2) => ("rt_list_insert", vec![mutl, Ty::INT, e.clone()], None),
        ("remove", 1) => ("rt_list_remove", vec![mutl, re], Some(Ty::Bool)),
        ("pop", 1) => ("rt_list_pop_at", vec![mutl, Ty::INT], Some(e.clone())),
        ("extend", 1) => ("rt_list_extend", vec![mutl, refl], None),
        ("index", 1) => ("rt_list_index", vec![refl, re], Some(Ty::INT)),
        ("count", 1) => ("rt_list_count", vec![refl, re], Some(Ty::INT)),
        ("copy", 0) => ("rt_list_clone", vec![refl], Some(l)),
        _ => return None,
    };
    Some(sig(sym.to_string(), params, ret))
}

impl Gen {
    /// A method of `str` (and, below, of lists and dicts) that the standard library provides.
    /// `Ok(None)`: not a standard-library method. `Ok(Some(None))`: handled, and it returns nothing.
    pub(super) fn std_method(&mut self, recv: &Expr, name: &str, args: &[Expr], line: usize) -> R<Option<Option<(Ty, Own)>>> {
        if !is_std_method(name) {
            return Ok(None);
        }
        let Ok(rt) = self.type_of(recv) else { return Ok(None) };
        let sig = match &rt {
            Ty::Str => match str_method_sig(name, args.len()) {
                Some(s) => s,
                // a known str method called with the wrong number of arguments
                None if (0..=2).any(|n| str_method_sig(name, n).is_some()) => {
                    return Err(format!("line {line}: str has no method '{name}' taking {} argument(s)", args.len()))
                }
                None => return Ok(None), // not a str method (clone, ...): the core handles it
            },
            Ty::List(e) => match list_method_sig(e, name, args.len()) {
                Some(s) => {
                    if name == "sort" && !orderable(e) {
                        return Err(format!("line {line}: a list of {e} cannot be sorted (only integers, floats and strings)"));
                    }
                    s
                }
                None => return Ok(None),
            },
            Ty::Dict(..) => return self.dict_method(recv, &rt, name, args, line),
            _ => return Ok(None),
        };
        let mut all: Vec<&Expr> = vec![recv];
        all.extend(args.iter());
        let t = self.call_sig(&sig, name, &all, line)?;
        Ok(Some(t.map(|t| {
            let own = if t.is_heap() { Own::Owned } else { Own::Value };
            (t, own)
        })))
    }

    /// Calls the compiler treats specially. `Ok(None)`: not one of them.
    pub(super) fn std_special_call(&mut self, name: &str, args: &[Expr], line: usize) -> R<Option<Option<Ty>>> {
        match name {
            "abs" => {
                let [arg] = args else {
                    return Err(format!("line {line}: abs takes 1 argument"));
                };
                let t = self.expr_ref(arg)?;
                match &t {
                    Ty::Int(it) if it.signed() => {
                        let id = self.label();
                        self.emit("test rax, rax");
                        self.emit(&format!("jns .Labs{id}"));
                        self.emit("neg rax");
                        self.finish_int(*it, "o"); // abs(MIN) overflows, as in Rust
                        self.place(&format!(".Labs{id}"));
                    }
                    Ty::Int(_) => {}
                    Ty::Float => self.emit("btr rax, 63"),
                    other => return Err(format!("line {line}: abs needs a number, found {other}")),
                }
                Ok(Some(Some(t)))
            }
            "sorted" | "reversed" | "sum" | "min" | "max" => {
                if name != "sum" && name != "sorted" && name != "reversed" && args.len() != 1 {
                    return Ok(None); // min(a, b) / max(a, b) are the generic functions in stdlib.seto
                }
                let [arg] = args else {
                    return Err(format!("line {line}: {name} takes 1 argument (a list)"));
                };
                let t = self.expr_ref(arg)?;
                let Ty::List(e) = &t else {
                    return Err(format!("line {line}: {name} needs a list, found {t}"));
                };
                let e = (**e).clone();
                if matches!(name, "sorted" | "min" | "max") && !orderable(&e) {
                    return Err(format!("line {line}: {name} needs a list of integers, floats or strings, found {t}"));
                }
                self.emit("mov rdi, rax");
                match (name, &e) {
                    ("sorted", _) => self.call("rt_list_sorted"),
                    ("reversed", _) => self.call("rt_list_reversed"),
                    ("min", _) => self.call("rt_list_min"),
                    ("max", _) => self.call("rt_list_max"),
                    (_, Ty::Int(it)) => {
                        self.emit(&format!("mov rsi, {}", it.bits()));
                        self.emit(&format!("mov rdx, {}", i32::from(it.signed())));
                        self.call("rt_list_sum_int");
                    }
                    (_, Ty::Float) => self.call("rt_list_sum_float"),
                    _ => return Err(format!("line {line}: sum needs a list of numbers, found {t}")),
                }
                Ok(Some(Some(if matches!(name, "sorted" | "reversed") { t } else { e })))
            }
            "_dict_take" => self.dict_take(args, line).map(Some),
            _ => Ok(None),
        }
    }

    /// `PI` and `E`, unless the program has a variable of that name.
    pub(super) fn std_const(&self, name: &str) -> Option<f64> {
        if self.vars.contains_key(name) || self.globals.contains_key(name) {
            return None;
        }
        match name {
            "PI" => Some(std::f64::consts::PI),
            "E" => Some(std::f64::consts::E),
            _ => None,
        }
    }

    /// `str * n`, `n * str`, `list * n`, `n * list`. lhs in rax, rhs in rcx.
    pub(super) fn try_std_binop(&mut self, op: Op, lt: &Ty, rt: &Ty) -> Option<Ty> {
        if let Some(t) = self.try_dict_binop(op, lt, rt) {
            return Some(t);
        }
        if op != Op::Mul {
            return None;
        }
        let (sym, swap, result) = match (lt, rt) {
            (Ty::Str, Ty::Int(_)) => ("rt_str_repeat", false, Ty::Str),
            (Ty::Int(_), Ty::Str) => ("rt_str_repeat", true, Ty::Str),
            (Ty::List(_), Ty::Int(_)) => ("rt_list_repeat", false, lt.clone()),
            (Ty::Int(_), Ty::List(_)) => ("rt_list_repeat", true, rt.clone()),
            _ => return None,
        };
        let (first, second) = if swap { ("rcx", "rax") } else { ("rax", "rcx") };
        self.emit(&format!("mov rdi, {first}"));
        self.emit(&format!("mov rsi, {second}"));
        self.call(sym);
        Some(result)
    }

    /// `a ** b` on integers: the runtime checks for overflow (or wraps, with --release).
    pub(super) fn int_pow(&mut self, ty: IntTy) -> Ty {
        self.emit("mov rsi, rcx");
        self.emit("mov rdi, rax");
        self.emit(&format!("mov rdx, {}", ty.bits()));
        self.emit(&format!("mov rcx, {}", i32::from(ty.signed())));
        self.emit(&format!("mov r8, {}", i32::from(self.checked)));
        self.call("rt_ipow");
        Ty::Int(ty)
    }

    /// `print(a, b, sep=" ", end="\n")`: the general form of print.
    pub(super) fn print_call(&mut self, args: &[Expr], line: usize) -> R<()> {
        let mut items: Vec<&Expr> = Vec::new();
        let (mut sep, mut end): (Option<&Expr>, Option<&Expr>) = (None, None);
        for a in args {
            match a {
                Expr::Kw(n, v, _) if n == "sep" => sep = Some(v),
                Expr::Kw(n, v, _) if n == "end" => end = Some(v),
                Expr::Kw(n, _, kline) => return Err(format!("line {kline}: print has no parameter named '{n}' (only sep and end)")),
                e => {
                    if sep.is_some() || end.is_some() {
                        return Err(format!("line {line}: in print(), a positional argument follows a keyword argument"));
                    }
                    items.push(e);
                }
            }
        }
        for (i, a) in items.iter().enumerate() {
            if i > 0 {
                self.write_text(sep, " ", line)?;
            }
            let t = self.expr_ref(a)?;
            self.emit("mov rdi, rax");
            self.call(match t {
                Ty::Int(t) if t.signed() => "rt_write_int",
                Ty::Int(_) => "rt_write_uint",
                Ty::Str => "rt_write_str",
                Ty::Float => "rt_write_float",
                Ty::Bool => "rt_write_bool",
                Ty::List(_) => "rt_write_list",
                Ty::Dict(..) => "rt_write_dict",
                Ty::Named(_) => "rt_write_obj",
                other => return Err(format!("line {line}: cannot print a {other}")),
            });
        }
        self.write_text(end, "\n", line)
    }

    /// Write the string expression `e` (or the literal `default`).
    fn write_text(&mut self, e: Option<&Expr>, default: &str, line: usize) -> R<()> {
        match e {
            Some(e) => {
                let t = self.expr_ref(e)?;
                if t != Ty::Str {
                    return Err(format!("line {line}: sep and end must be strings, found {t}"));
                }
                self.emit("mov rdi, rax");
            }
            None => {
                let lit = self.str_lit(default);
                self.emit(&format!("lea rdi, [rip + .LC{lit}]"));
            }
        }
        self.call("rt_write_str");
        Ok(())
    }
}
