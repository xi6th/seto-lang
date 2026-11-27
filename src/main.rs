mod codegen;
mod lexer;
mod modules;
mod optimize;
mod parser;

use modules::{Fail, SourceFile, FILE_STRIDE, KNOWN_GENERICS};
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const RT_CPP: &str = include_str!("../runtime/rt.cpp");
const RT_ASM: &str = include_str!("../runtime/sys.s");
const RT_CONC: &str = include_str!("../runtime/conc.cpp");
const RT_STD: &str = include_str!("../runtime/stdlib_rt.cpp");
const RT_DICT: &str = include_str!("../runtime/dict_rt.cpp");
const RT_FMT: &str = include_str!("../runtime/fmt.cpp");
const PRELUDE: &str = include_str!("../runtime/prelude.seto");
const STDLIB: &str = include_str!("../runtime/stdlib.seto");

const HELP: &str = "\
setoc: the Seto compiler

usage:
  setoc build <file.seto> [-o output] [--emit-asm] [--release]
  setoc run   <file.seto> [--release] [program arguments...]
  setoc <file.seto> [-o output] [--emit-asm] [--release]        (same as build)

options:
  -o <file>        name of the executable (default: the file name without .seto)
  --emit-asm       write the generated assembly (<file>.s) instead of an executable
  --release, -O    wrap on integer overflow instead of stopping with an error
  --no-opt, -O0    skip the assembly optimizer (also SETOC_OPT=0)
  -h, --help       show this help

Programs may `import` other .seto files from their own directory and from the directories in
the SETO_PATH environment variable.";

fn usage() -> ! {
    eprintln!("{HELP}");
    exit(2);
}

/// Parse and merge the program (with the prelude and every imported module), then generate code.
fn compile(path: &Path, src: String, checked: bool) -> Result<(String, Vec<SourceFile>), Fail> {
    let mut loaded = modules::load(path, src, PRELUDE, "<prelude>")?;
    let files = std::mem::take(&mut loaded.files);
    let fail = |msg: String, files: Vec<SourceFile>| Fail { msg, files };
    // The prelude (Option, Result) is file id 1.
    let mut ptoks = match lexer::lex(PRELUDE) {
        Ok(t) => t,
        Err(e) => return Err(fail(format!("prelude: {e}"), files)),
    };
    for t in ptoks.iter_mut() {
        t.line += FILE_STRIDE;
    }
    let prelude = match parser::Parser::new(ptoks, KNOWN_GENERICS).program() {
        Ok(p) => p,
        Err(e) => return Err(fail(e, files)),
    };
    // The standard library's Seto side (Option/Result wrappers, generic min/max, dict helpers).
    let mut stoks = match lexer::lex(STDLIB) {
        Ok(t) => t,
        Err(e) => return Err(fail(format!("stdlib: {e}"), files)),
    };
    for t in stoks.iter_mut() {
        t.line += FILE_STRIDE;
    }
    let stdlib = match parser::Parser::new(stoks, KNOWN_GENERICS).program() {
        Ok(p) => p,
        Err(e) => return Err(fail(e, files)),
    };
    loaded.program.types.splice(0..0, prelude.types);
    loaded.program.funcs.splice(0..0, prelude.funcs);
    loaded.program.funcs.splice(0..0, stdlib.funcs);
    match codegen::Gen::new(checked).compile(&loaded.program) {
        Ok(asm) => Ok((asm, files)),
        Err(msg) => Err(fail(msg, files)),
    }
}

/// Print a compile error: `file: error: line N: message`, then the offending source line.
fn report(input: &str, f: &Fail) {
    let msg = modules::display_name(&modules::strip_offsets(&f.msg));
    match modules::locate(&f.msg) {
        Some((id, line)) if id < f.files.len() => {
            eprintln!("{}: error: {msg}", f.files[id].path);
            if let Some(text) = f.files[id].text.lines().nth(line.saturating_sub(1)).filter(|_| line > 0) {
                let lead = text.len() - text.trim_start().len();
                let width = text.trim().chars().count().max(1);
                eprintln!("  {line:>4} | {text}");
                eprintln!("       | {}{}", " ".repeat(lead), "^".repeat(width));
            }
        }
        _ => eprintln!("{input}: error: {msg}"),
    }
}

/// The compiled C++ runtime. It only changes when its sources do, so it is built once and kept in
/// the temp directory, keyed by a hash of the sources (compiling it takes longer than the rest).
/// The compiled C++ runtime, cached in the temp directory by a hash of its sources: a compile then
/// only assembles and links. `rt.cpp` pulls in the standard library and dict sources; the
/// concurrency and formatting runtimes are separate objects.
fn runtime_objects(tmp: &Path) -> Result<Vec<PathBuf>, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (RT_CPP, RT_STD, RT_DICT, RT_CONC, RT_FMT).hash(&mut h);
    let dir = std::env::temp_dir().join(format!("setoc-rt-{:016x}", h.finish()));
    let parts: [(&str, &[&str]); 3] = [("rt", &["-O2"]), ("conc", &["-O2", "-pthread"]), ("fmt", &["-O2"])];
    let cached: Vec<PathBuf> = parts.iter().map(|(n, _)| dir.join(format!("{n}.o"))).collect();
    if cached.iter().all(|p| p.exists()) {
        return Ok(cached);
    }
    for (name, text) in [
        ("rt.cpp", RT_CPP),
        ("stdlib_rt.cpp", RT_STD),
        ("dict_rt.cpp", RT_DICT),
        ("conc.cpp", RT_CONC),
        ("fmt.cpp", RT_FMT),
    ] {
        std::fs::write(tmp.join(name), text).map_err(|e| e.to_string())?;
    }
    let mut built = Vec::new();
    for (name, flags) in parts {
        let obj = tmp.join(format!("{name}.o"));
        run(
            Command::new("g++").args(flags).arg("-c").arg(tmp.join(format!("{name}.cpp"))).arg("-o").arg(&obj),
            &format!("compiling the {name} runtime"),
        )?;
        built.push(obj);
    }
    // Publish them for the next compile (copy then rename, so a concurrent reader never sees half a file).
    if std::fs::create_dir_all(&dir).is_ok() {
        let published = built.iter().zip(&cached).all(|(from, to)| {
            let part = dir.join(format!("part.{}.{}", std::process::id(), to.file_name().and_then(|n| n.to_str()).unwrap_or("o")));
            std::fs::copy(from, &part).is_ok() && std::fs::rename(&part, to).is_ok()
        });
        if published {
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

/// Assemble the program and link it with the runtime into `out`.
fn link(asm: &str, out: &Path) -> Result<(), String> {
    let tmp: PathBuf = std::env::temp_dir().join(format!("setoc-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
    let t = |n: &str| tmp.join(n);
    let result = (|| -> Result<(), String> {
        std::fs::write(t("prog.s"), asm).map_err(|e| e.to_string())?;
        std::fs::write(t("sys.s"), RT_ASM).map_err(|e| e.to_string())?;
        run(Command::new("as").arg(t("prog.s")).arg("-o").arg(t("prog.o")), "assembling program")?;
        run(Command::new("as").arg(t("sys.s")).arg("-o").arg(t("sys.o")), "assembling runtime")?;
        let objects = runtime_objects(&tmp)?;
        run(
            Command::new("g++").arg(t("prog.o")).arg(t("sys.o")).args(&objects).arg("-pthread").arg("-o").arg(out),
            "linking",
        )
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

fn main() {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    let mut run_mode = false;
    match argv.first().map(|s| s.as_str()) {
        Some("run") => {
            run_mode = true;
            argv.remove(0);
        }
        Some("build") => {
            argv.remove(0);
        }
        Some("help") => {
            println!("{HELP}");
            return;
        }
        _ => {}
    }

    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut emit_asm = false;
    let mut opt = std::env::var("SETOC_OPT").map_or(true, |v| v != "0"); // --no-opt / -O0 / SETOC_OPT=0 turn the peephole optimizer off
    let mut checked = true; // --release turns the integer overflow checks into wrapping arithmetic
    let mut prog_args: Vec<String> = Vec::new();

    let mut args = argv.into_iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return;
            }
            "-o" => output = Some(args.next().unwrap_or_else(|| usage())),
            "--emit-asm" => emit_asm = true,
            "--release" | "-O" => checked = false,
            "--no-opt" | "-O0" => opt = false,
            _ if input.is_none() => input = Some(a),
            _ if run_mode => {
                // everything after the file belongs to the program
                prog_args.push(a);
                prog_args.extend(args.by_ref());
            }
            _ => usage(),
        }
    }
    let input = input.unwrap_or_else(|| usage());
    let src = std::fs::read_to_string(&input).unwrap_or_else(|e| {
        eprintln!("setoc: cannot read {input}: {e}");
        exit(1);
    });

    let (asm, _files) = compile(Path::new(&input), src, checked).unwrap_or_else(|f| {
        report(&input, &f);
        exit(1);
    });

    let asm = if opt { optimize::optimize(&asm, checked) } else { asm };

    let stem = Path::new(&input).file_stem().and_then(|s| s.to_str()).unwrap_or("a").to_string();
    if emit_asm {
        let path = output.unwrap_or_else(|| format!("{stem}.s"));
        std::fs::write(&path, asm).unwrap_or_else(|e| {
            eprintln!("setoc: cannot write {path}: {e}");
            exit(1);
        });
        return;
    }

    if run_mode {
        let bin = std::env::temp_dir().join(format!("seto-run-{}", std::process::id()));
        if let Err(e) = link(&asm, &bin) {
            eprintln!("setoc: {e}");
            exit(1);
        }
        let status = Command::new(&bin).args(&prog_args).status();
        let _ = std::fs::remove_file(&bin);
        match status {
            Ok(s) => exit(s.code().unwrap_or(1)),
            Err(e) => {
                eprintln!("setoc: could not run the program: {e}");
                exit(1);
            }
        }
    }

    let out = output.unwrap_or(stem);
    if let Err(e) = link(&asm, Path::new(&out)) {
        eprintln!("setoc: {e}");
        exit(1);
    }
}
