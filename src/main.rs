mod codegen;
mod lexer;
mod parser;

use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const RT_CPP: &str = include_str!("../runtime/rt.cpp");
const RT_ASM: &str = include_str!("../runtime/sys.s");
const RT_CONC: &str = include_str!("../runtime/conc.cpp");
/// Generic names written with type arguments in expressions (`Channel[i64](4)`, `__from_word[T](w)`).
const KNOWN_GENERICS: &[&str] = &["Option", "Result", "Channel", "Mutex", "__from_word", "__is_heap"];
const PRELUDE: &str = include_str!("../runtime/prelude.seto");

fn usage() -> ! {
    eprintln!("usage: setoc <file.seto> [-o output] [--emit-asm] [--release]");
    exit(2);
}

fn compile(src: &str, checked: bool) -> Result<String, String> {
    // The prelude (Option, Result) is parsed separately and put in front of the program.
    let mut prog = parser::Parser::new(lexer::lex(src)?, KNOWN_GENERICS).program()?;
    let prelude = parser::Parser::new(lexer::lex(PRELUDE).map_err(|e| format!("prelude: {e}"))?, KNOWN_GENERICS)
        .program()
        .map_err(|e| format!("prelude: {e}"))?;
    prog.types.splice(0..0, prelude.types);
    prog.funcs.splice(0..0, prelude.funcs);
    codegen::Gen::new(checked).compile(&prog)
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("{what}: could not start ({e})"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed"))
    }
}

fn main() {
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut emit_asm = false;
    let mut checked = true; // --release turns the integer overflow checks into wrapping arithmetic

    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" => output = Some(args.next().unwrap_or_else(|| usage())),
            "--emit-asm" => emit_asm = true,
            "--release" => checked = false,
            "-h" | "--help" => usage(),
            _ if input.is_none() => input = Some(a),
            _ => usage(),
        }
    }
    let input = input.unwrap_or_else(|| usage());
    let src = std::fs::read_to_string(&input).unwrap_or_else(|e| {
        eprintln!("setoc: cannot read {input}: {e}");
        exit(1);
    });

    let asm = compile(&src, checked).unwrap_or_else(|e| {
        eprintln!("{input}: error: {e}");
        exit(1);
    });

    let stem = Path::new(&input).file_stem().and_then(|s| s.to_str()).unwrap_or("a").to_string();
    if emit_asm {
        let path = output.unwrap_or_else(|| format!("{stem}.s"));
        std::fs::write(&path, asm).unwrap_or_else(|e| {
            eprintln!("setoc: cannot write {path}: {e}");
            exit(1);
        });
        return;
    }

    let out = output.unwrap_or_else(|| stem.clone());
    let tmp: PathBuf = std::env::temp_dir().join(format!("setoc-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("cannot create temp dir");
    let t = |n: &str| tmp.join(n);

    let result = (|| -> Result<(), String> {
        std::fs::write(t("prog.s"), &asm).map_err(|e| e.to_string())?;
        std::fs::write(t("sys.s"), RT_ASM).map_err(|e| e.to_string())?;
        std::fs::write(t("rt.cpp"), RT_CPP).map_err(|e| e.to_string())?;
        std::fs::write(t("conc.cpp"), RT_CONC).map_err(|e| e.to_string())?;
        run(Command::new("as").arg(t("prog.s")).arg("-o").arg(t("prog.o")), "assembling program")?;
        run(Command::new("as").arg(t("sys.s")).arg("-o").arg(t("sys.o")), "assembling runtime")?;
        run(Command::new("g++").args(["-O2", "-c"]).arg(t("rt.cpp")).arg("-o").arg(t("rt.o")), "compiling C++ runtime")?;
        run(Command::new("g++").args(["-O2", "-pthread", "-c"]).arg(t("conc.cpp")).arg("-o").arg(t("conc.o")), "compiling the concurrency runtime")?;
        run(
            Command::new("g++").arg(t("prog.o")).arg(t("sys.o")).arg(t("rt.o")).arg(t("conc.o")).arg("-pthread").arg("-o").arg(&out),
            "linking",
        )
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    if let Err(e) = result {
        eprintln!("setoc: {e}");
        exit(1);
    }
}
