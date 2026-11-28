mod codegen;
mod lexer;
mod modules;
mod ir;
mod lir;
mod optimize;
mod regalloc;
mod parser;

use modules::{Fail, Package, SourceFile, FILE_STRIDE, KNOWN_GENERICS};
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const RT_CPP: &str = include_str!("../../runtime/rt.cpp");
const RT_STD: &str = include_str!("../../runtime/stdlib_rt.cpp");
const RT_DICT: &str = include_str!("../../runtime/dict_rt.cpp");
/// The runtime's own sources, written in Seto and compiled in runtime mode (see docs/RUNTIME.md).
/// They are one compilation unit: names are global, so a file may call any function of the others.
const RT_SETO: &[(&str, &str)] = &[
    ("runtime/core/mem.seto", include_str!("../../runtime/core/mem.seto")),
    ("runtime/core/sys.seto", include_str!("../../runtime/core/sys.seto")),
    ("runtime/core/print.seto", include_str!("../../runtime/core/print.seto")),
    ("runtime/core/conc.seto", include_str!("../../runtime/core/conc.seto")),
    ("runtime/core/io.seto", include_str!("../../runtime/core/io.seto")),
    ("runtime/core/net.seto", include_str!("../../runtime/core/net.seto")),
    ("runtime/core/bignum.seto", include_str!("../../runtime/core/bignum.seto")),
    ("runtime/core/dtoa.seto", include_str!("../../runtime/core/dtoa.seto")),
    ("runtime/core/strtod_table.seto", include_str!("../../runtime/core/strtod_table.seto")),
    ("runtime/core/strtod.seto", include_str!("../../runtime/core/strtod.seto")),
    ("runtime/core/num.seto", include_str!("../../runtime/core/num.seto")),
    ("runtime/core/fmt.seto", include_str!("../../runtime/core/fmt.seto")),
    ("runtime/core/math_tables.seto", include_str!("../../runtime/core/math_tables.seto")),
    ("runtime/core/math.seto", include_str!("../../runtime/core/math.seto")),
];
/// `_start` for programs linked without libc (the only hand-written assembly of the runtime).
const RT_START: &str = include_str!("../../runtime/start.s");
/// `rt_clone`: the one way to start a thread (hand-written; always linked).
const RT_THREAD: &str = include_str!("../../runtime/thread.s");
const PRELUDE: &str = include_str!("../../library/core/prelude.seto");
const STDLIB: &str = include_str!("../../library/std/stdlib.seto");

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
  --package NAME=DIR
                   declare a package (repeatable): `import NAME` reads DIR/src/lib.seto and
                   `import NAME.a.b` reads DIR/src/a/b.seto
  --no-libc        link with ld only: no libc, no g++ (also SETO_NOLIBC=1); needs a runtime without C++
  --runtime        the file is a runtime-mode source (low-level layer, no prelude), not a program
  --emit-ir        like --emit-asm, with the register allocator's decisions as `# regalloc:` comments
  --dump-types     like --emit-asm, with a `# types:` comment per declared variable (type, ownership, slot)
  --emit-runtime   write the generated assembly of the runtime's own Seto sources (-o file, default stdout)
  --version, -V    print the compiler version
  -h, --help       show this help

Programs may `import` other .seto files from their own directory, from declared packages and from
the directories in the SETO_PATH environment variable. `import a.b` names the file a/b.seto.";

fn usage() -> ! {
    eprintln!("{HELP}");
    exit(2);
}

/// Parse and merge the program (with the prelude and every imported module), then generate code.
fn compile(path: &Path, src: String, checked: bool, packages: &[Package]) -> Result<(String, Vec<SourceFile>), Fail> {
    let mut loaded = modules::load(path, src, PRELUDE, "<prelude>", packages)?;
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
    // A program's own `assert` / `assert_eq` replace the library's (they are conveniences, not intrinsics).
    let mut stdlib_funcs = stdlib.funcs;
    for name in ["assert", "assert_eq"] {
        if loaded.program.funcs.iter().any(|f| f.name == name) {
            stdlib_funcs.retain(|f| f.name != name);
        }
    }
    loaded.program.funcs.splice(0..0, stdlib_funcs);
    match codegen::Gen::new(checked).compile(&loaded.program) {
        Ok(asm) => Ok((asm, files)),
        Err(msg) => Err(fail(msg, files)),
    }
}

/// Compile the runtime's own Seto sources (RT_SETO) into one assembly text. Every file gets its
/// own file id, so an error in the runtime names the file and line like any other.
fn compile_runtime_sources(opt: bool) -> Result<String, Fail> {
    let mut files = vec![SourceFile { path: "<runtime>".to_string(), text: String::new() }];
    let mut program = parser::Program { imports: Vec::new(), types: Vec::new(), funcs: Vec::new(), main: Vec::new() };
    for (i, (path, text)) in RT_SETO.iter().enumerate() {
        files.push(SourceFile { path: path.to_string(), text: text.to_string() });
        let id = i + 1;
        let fail = |msg: String, files: &[SourceFile]| Fail {
            msg,
            files: files.iter().map(|f| SourceFile { path: f.path.clone(), text: f.text.clone() }).collect(),
        };
        let mut toks = lexer::lex(text).map_err(|e| fail(format!("line {}: {e}", id * FILE_STRIDE), &files))?;
        for t in toks.iter_mut() {
            t.line += id * FILE_STRIDE;
        }
        let p = parser::Parser::new(toks, KNOWN_GENERICS).program().map_err(|e| fail(e, &files))?;
        program.types.extend(p.types);
        program.funcs.extend(p.funcs);
        program.main.extend(p.main);
    }
    match codegen::Gen::new(false).runtime().compile(&program) {
        Ok(asm) => Ok(if opt { optimize::run(&asm, false, false) } else { asm }),
        Err(msg) => Err(Fail { msg, files }),
    }
}

/// Compile a runtime-mode program (`--runtime`): a source file written in the low-level dialect,
/// with its imports but without the prelude and the standard library.
fn compile_runtime_program(path: &Path, src: String, packages: &[Package]) -> Result<String, Fail> {
    let mut loaded = modules::load(path, src, "", "<none>", packages)?;
    let files = std::mem::take(&mut loaded.files);
    match codegen::Gen::new(false).runtime().compile(&loaded.program) {
        Ok(asm) => Ok(asm),
        Err(msg) => Err(Fail { msg, files }),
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

/// The compiled runtime, cached in the temp directory by a hash of everything it is built from: a
/// compile then only assembles the program and links. The runtime has two parts: the Seto sources
/// (RT_SETO, compiled by this very compiler in runtime mode, always needed) and the C++ that has not
/// been ported yet (`rt.cpp` pulls in the standard library and dict sources), which is only needed
/// when linking with libc.
/// `start.o` (`_start`) is only for linking without libc; `thread.o` (`rt_clone`) is always linked.
fn runtime_objects(tmp: &Path, libc: bool, opt: bool) -> Result<Vec<PathBuf>, String> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (RT_CPP, RT_STD, RT_DICT, RT_START, RT_THREAD).hash(&mut h);
    RT_SETO.hash(&mut h);
    // The Seto part is the output of this compiler: a different compiler build may make different code.
    if let Ok(meta) = std::env::current_exe().and_then(std::fs::metadata) {
        meta.len().hash(&mut h);
        meta.modified().ok().hash(&mut h);
    }
    env!("CARGO_PKG_VERSION").hash(&mut h);
    opt.hash(&mut h);
    let dir = std::env::temp_dir().join(format!("setoc-rt-{:016x}", h.finish()));
    let mut names: Vec<&str> = vec!["rtseto", "start", "thread"];
    let cpp_parts: [(&str, &[&str]); 1] = [("rt", &["-O2"])];
    if libc {
        names.extend(cpp_parts.iter().map(|p| p.0));
    }
    let cached: Vec<PathBuf> = names.iter().map(|n| dir.join(format!("{n}.o"))).collect();
    if cached.iter().all(|p| p.exists()) {
        return Ok(cached);
    }
    // The Seto runtime and `_start` are assembled; the C++ parts are compiled.
    let rt_asm = compile_runtime_sources(opt).map_err(|f| {
        report("<runtime>", &f);
        "the runtime's own Seto sources do not compile (a bug in the runtime)".to_string()
    })?;
    std::fs::write(tmp.join("rtseto.s"), rt_asm).map_err(|e| e.to_string())?;
    std::fs::write(tmp.join("start.s"), RT_START).map_err(|e| e.to_string())?;
    std::fs::write(tmp.join("thread.s"), RT_THREAD).map_err(|e| e.to_string())?;
    let mut built = Vec::new();
    for n in ["rtseto", "start", "thread"] {
        let obj = tmp.join(format!("{n}.o"));
        run(assembler().arg(tmp.join(format!("{n}.s"))).arg("-o").arg(&obj), &format!("assembling the {n} runtime"))?;
        built.push(obj);
    }
    if libc {
        for (name, text) in [("rt.cpp", RT_CPP), ("stdlib_rt.cpp", RT_STD), ("dict_rt.cpp", RT_DICT)] {
            std::fs::write(tmp.join(name), text).map_err(|e| e.to_string())?;
        }
        for (name, flags) in cpp_parts {
            let obj = tmp.join(format!("{name}.o"));
            run(
                Command::new("g++").args(flags).arg("-c").arg(tmp.join(format!("{name}.cpp"))).arg("-o").arg(&obj),
                &format!("compiling the {name} runtime"),
            )?;
            built.push(obj);
        }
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

/// The assembler. It is told to pad branches so that none crosses a 32-byte boundary: on Skylake-family
/// cores the JCC erratum makes such a jump slow (a hot loop ran three times slower for the shift of one
/// instruction). Skipped when `as` does not know the option; `SETOC_AS_PAD=0` turns it off.
fn assembler() -> Command {
    use std::sync::OnceLock;
    const FLAG: &str = "-mbranches-within-32B-boundaries";
    static PAD: OnceLock<bool> = OnceLock::new();
    let pad = *PAD.get_or_init(|| {
        std::env::var("SETOC_AS_PAD").map_or(true, |v| v != "0")
            && Command::new("as").arg("--help").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(FLAG))
    });
    let mut cmd = Command::new("as");
    if pad {
        cmd.arg(FLAG);
    }
    cmd
}

fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
    let status = cmd.status().map_err(|e| format!("{what}: could not start ({e})"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what} failed"))
    }
}

/// Assemble the program and link it with the runtime into `out`. With libc (the default for now)
/// g++ links the program, the Seto runtime and the C++ runtime; without it `ld` links the program
/// with `_start` and the Seto runtime alone, which works once no C++ is left (docs/RUNTIME.md).
fn link(asm: &str, out: &Path, libc: bool, opt: bool) -> Result<(), String> {
    let tmp: PathBuf = std::env::temp_dir().join(format!("setoc-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
    let t = |n: &str| tmp.join(n);
    let result = (|| -> Result<(), String> {
        std::fs::write(t("prog.s"), asm).map_err(|e| e.to_string())?;
        run(assembler().arg(t("prog.s")).arg("-o").arg(t("prog.o")), "assembling program")?;
        let objects = runtime_objects(&tmp, libc, opt)?;
        if libc {
            // `_start` comes from the C runtime start files
            let objs: Vec<&PathBuf> = objects.iter().filter(|o| o.file_name().is_some_and(|n| n != "start.o")).collect();
            run(Command::new("g++").arg(t("prog.o")).args(objs).arg("-pthread").arg("-o").arg(out), "linking")
        } else {
            run(
                Command::new("ld").arg("-static").arg("-nostdlib").arg("-z").arg("noexecstack").arg("-o").arg(out).arg(t("prog.o")).args(&objects),
                "linking without libc (some of the runtime is still C++: see docs/RUNTIME.md)",
            )
        }
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// `NAME=DIR` of `--package`.
fn parse_package(spec: &str) -> Package {
    let Some((name, dir)) = spec.split_once('=') else {
        eprintln!("setoc: --package expects NAME=DIR, got '{spec}'");
        exit(2);
    };
    let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit());
    if !ok {
        eprintln!("setoc: '{name}' is not a valid package name (letters, digits and _)");
        exit(2);
    }
    if !Path::new(dir).join("src").is_dir() {
        eprintln!("setoc: the package '{name}' has no src directory in {dir}");
        exit(2);
    }
    Package { name: name.to_string(), dir: PathBuf::from(dir) }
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
    let mut packages: Vec<Package> = Vec::new();
    let mut libc = std::env::var("SETO_NOLIBC").map_or(true, |v| v != "1");
    let mut runtime_mode = false;
    let mut emit_runtime = false;
    let mut emit_ir = false;

    let mut args = argv.into_iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return;
            }
            "--version" | "-V" => {
                println!("setoc {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "--package" => {
                let spec = args.next().unwrap_or_else(|| usage());
                packages.push(parse_package(&spec));
            }
            _ if a.starts_with("--package=") => packages.push(parse_package(&a["--package=".len()..])),
            "-o" => output = Some(args.next().unwrap_or_else(|| usage())),
            "--emit-asm" => emit_asm = true,
            "--no-libc" => libc = false,
            "--runtime" => runtime_mode = true,
            "--emit-runtime" => emit_runtime = true,
            "--emit-ir" => {
                emit_ir = true;
                emit_asm = true;
            }
            "--dump-types" => {
                codegen::set_dump_types(true);
                emit_asm = true;
            }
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
    if emit_runtime {
        let asm = compile_runtime_sources(opt).unwrap_or_else(|f| {
            report("<runtime>", &f);
            exit(1);
        });
        match output {
            Some(path) => std::fs::write(&path, asm).unwrap_or_else(|e| {
                eprintln!("setoc: cannot write {path}: {e}");
                exit(1);
            }),
            None => print!("{asm}"),
        }
        return;
    }
    let input = input.unwrap_or_else(|| usage());
    let src = std::fs::read_to_string(&input).unwrap_or_else(|e| {
        eprintln!("setoc: cannot read {input}: {e}");
        exit(1);
    });

    ir::set_enabled(opt);
    let compiled = if runtime_mode {
        compile_runtime_program(Path::new(&input), src, &packages).map(|asm| (asm, Vec::new()))
    } else {
        compile(Path::new(&input), src, checked, &packages)
    };
    let (asm, _files) = compiled.unwrap_or_else(|f| {
        report(&input, &f);
        exit(1);
    });

    let asm = if opt { optimize::run(&asm, checked, emit_ir) } else { asm };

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
        if let Err(e) = link(&asm, &bin, libc, opt) {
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
    if let Err(e) = link(&asm, Path::new(&out), libc, opt) {
        eprintln!("setoc: {e}");
        exit(1);
    }
}
