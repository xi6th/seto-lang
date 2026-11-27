mod codegen;
mod lexer;
mod parser;

use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const RT_CPP: &str = include_str!("../runtime/rt.cpp");
const RT_ASM: &str = include_str!("../runtime/sys.s");
const RT_STD: &str = include_str!("../runtime/stdlib_rt.cpp");
const RT_DICT: &str = include_str!("../runtime/dict_rt.cpp");
const PRELUDE: &str = include_str!("../runtime/prelude.seto");
const STDLIB: &str = include_str!("../runtime/stdlib.seto");

fn usage() -> ! {
    eprintln!("usage: setoc <file.seto> [-o output] [--emit-asm] [--release]");
    exit(2);
}

fn compile(src: &str, checked: bool) -> Result<String, String> {
    // The prelude (Option, Result) is parsed separately and put in front of the program.
    let mut prog = parser::Parser::new(lexer::lex(src)?, &["Option", "Result"]).program()?;
    let prelude = parser::Parser::new(lexer::lex(PRELUDE).map_err(|e| format!("prelude: {e}"))?, &[])
        .program()
        .map_err(|e| format!("prelude: {e}"))?;
    let stdlib = parser::Parser::new(lexer::lex(STDLIB).map_err(|e| format!("stdlib: {e}"))?, &["Option", "Result"])
        .program()
        .map_err(|e| format!("stdlib: {e}"))?;
    prog.types.splice(0..0, prelude.types);
    prog.funcs.splice(0..0, prelude.funcs);
    prog.funcs.splice(0..0, stdlib.funcs);
    codegen::Gen::new(checked).compile(&prog)
}

/// The compiled C++ runtime. It only changes when its sources do, so it is built once and kept in
/// the temp directory, keyed by a hash of the sources (compiling it takes longer than the rest).
fn runtime_object(tmp: &Path) -> Result<PathBuf, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (RT_CPP, RT_STD, RT_DICT).hash(&mut h);
    let dir = std::env::temp_dir().join(format!("setoc-rt-{:016x}", h.finish()));
    let cached = dir.join("rt.o");
    if cached.exists() {
        return Ok(cached);
    }
    for (name, text) in [("rt.cpp", RT_CPP), ("stdlib_rt.cpp", RT_STD), ("dict_rt.cpp", RT_DICT)] {
        std::fs::write(tmp.join(name), text).map_err(|e| e.to_string())?;
    }
    let built = tmp.join("rt.o");
    run(Command::new("g++").args(["-O2", "-c"]).arg(tmp.join("rt.cpp")).arg("-o").arg(&built), "compiling C++ runtime")?;
    // Publish it for the next compile (copy then rename, so a concurrent reader never sees half a file).
    if std::fs::create_dir_all(&dir).is_ok() {
        let part = dir.join(format!("rt.o.{}", std::process::id()));
        if std::fs::copy(&built, &part).is_ok() && std::fs::rename(&part, &cached).is_ok() {
            return Ok(cached);
        }
    }
    Ok(built)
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
        run(Command::new("as").arg(t("prog.s")).arg("-o").arg(t("prog.o")), "assembling program")?;
        run(Command::new("as").arg(t("sys.s")).arg("-o").arg(t("sys.o")), "assembling runtime")?;
        let rt_o = runtime_object(&tmp)?;
        run(
            Command::new("g++").arg(t("prog.o")).arg(t("sys.o")).arg(&rt_o).arg("-o").arg(&out),
            "linking",
        )
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    if let Err(e) = result {
        eprintln!("setoc: {e}");
        exit(1);
    }
}
