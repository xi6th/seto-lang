//! The `seto` commands.

use crate::edit;
use crate::fetch::{self, IndexEntry, Kind, Registry};
use crate::lockfile::{self, Lock};
use crate::manifest::{self, DepSpec, Manifest};
use crate::resolve::SourceId;
use crate::sched;
use crate::semver::Req;
use crate::sha256;
use crate::status;
use crate::toml;
use crate::workspace::{self, Ctx, Mode};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const HELP: &str = "\
seto: the Seto compiler and package manager

usage: seto <file.seto> [args]       compile a file and run it, like `python3 file.py`
       seto run|build|check|asm <file.seto> [options]
       seto <command> [options]      package commands, below

single files:
  <file.seto> [args]     compile to a temporary program and run it
  run <file.seto> [args] the same
  build <file.seto> [-o out] [--release]   write a native executable
  check <file.seto>      type-check a file without linking
  asm <file.seto>        write the generated assembly (file.s)
  version                print the version

package commands:
  new <name> [--lib]     create a package in a new directory
  init [--lib]           create a package in the current directory
  build                  compile the package and its dependencies
  run [-- args]          build and run the package's program
  test [filter]          run the programs in tests/
  check                  type-check the package without linking
  add <dep>              add a dependency (name, name@req, --path, --git)
  remove <name>          remove a dependency
  update [name]          re-resolve dependencies to newer versions
  fetch                  download every dependency
  tree                   print the dependency tree
  package                create the package tarball in target/package
  publish                publish the package to a registry
  search [text]          search a registry
  install                build a program and install it into $SETO_HOME/bin
  clean                  remove the target directory
  help [command]         show help

options for most commands:
  -j, --jobs <n>         run up to n compiles, tests or downloads at once (default: one per CPU;
                         1 is sequential; also SETO_JOBS)
  --release              optimize (wrap on integer overflow) and use target/release
  --registry <where>     directory, git+URL or http(s) URL of the registry
  --locked               fail if seto.lock would change

environment:
  SETO_HOME      cache and config directory (default ~/.seto)
  SETO_REGISTRY  the default registry
  SETO_JOBS      the default for -j
  SETOC          path of the setoc compiler (default: next to seto, then PATH)";

fn command_help(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "new" => "usage: seto new <name> [--lib]\n\nCreate <name>/ with seto.toml, src/main.seto (or src/lib.seto and a test with --lib) and a .gitignore.",
        "init" => "usage: seto init [--lib] [--name <name>]\n\nCreate seto.toml and the source layout in the current directory. Existing files are kept.",
        "build" => "usage: seto build [-j <n>] [--release] [--locked] [--registry <r>]\n\nResolve dependencies (writing seto.lock), then compile src/main.seto to target/debug/<name> (target/release with --release). A library is compiled and checked as well.",
        "run" => "usage: seto run [-j <n>] [--release] [--locked] [-- program arguments]\n\nBuild the package and run its program.",
        "test" => "usage: seto test [filter] [-j <n>] [--release]\n\nCompile and run every tests/*.seto (those whose name contains the filter). A test passes when its program exits with status 0. Tests can import the package's library by its name and use [dev-dependencies].",
        "check" => "usage: seto check [-j <n>]\n\nCompile the package to assembly without linking, to report errors quickly.",
        "add" => "usage: seto add <name>[@req] [--dev]\n       seto add <name> --git <url> [--tag <t> | --branch <b> | --rev <r>] [--dev]\n       seto add [<name>] --path <dir> [--dev]\n\nAdd a dependency to seto.toml and update seto.lock. Without a requirement the newest registry release is used as ^MAJOR.MINOR.",
        "remove" => "usage: seto remove <name>\n\nRemove a dependency from seto.toml and seto.lock.",
        "update" => "usage: seto update [name]\n\nRe-resolve to the newest allowed versions (only <name> when given) and rewrite seto.lock.",
        "fetch" => "usage: seto fetch [-j <n>]\n\nDownload and verify every package in seto.lock, several at a time.",
        "tree" => "usage: seto tree\n\nPrint the dependency tree with versions and sources. (*) marks a package listed above.",
        "package" => "usage: seto package\n\nCreate target/package/<name>-<version>.tar.gz and print its sha256 checksum.",
        "publish" => "usage: seto publish [--registry <r>] [--dry-run]\n\nBuild the package, create its tarball and add it to the registry's index and packages directory. Local registries are written directly; for git and HTTP registries the steps are printed. An existing version is never overwritten.",
        "search" => "usage: seto search [text] [--registry <r>]\n\nList registry packages whose name contains the text (local and git registries).",
        "install" => "usage: seto install [--path <dir>]\n\nBuild a package's program in release mode and copy it to $SETO_HOME/bin.",
        "clean" => "usage: seto clean\n\nRemove the target directory.",
        _ => return None,
    })
}

pub fn dispatch(argv: &[String]) -> Result<i32, String> {
    let Some(cmd) = argv.first() else {
        println!("{HELP}");
        return Ok(0);
    };
    let rest = &argv[1..];
    if cmd != "help" && (rest.iter().any(|a| a == "-h" || a == "--help")) {
        if let Some(h) = command_help(cmd) {
            println!("{h}");
            return Ok(0);
        }
    }
    // Single-file mode: `seto prog.seto`, `seto run prog.seto`, `seto build prog.seto -o out`, ...
    if cmd.ends_with(".seto") {
        return single_file("run", argv);
    }
    if matches!(cmd.as_str(), "run" | "build" | "check" | "asm") && rest.first().is_some_and(|a| a.ends_with(".seto")) {
        return single_file(cmd, rest);
    }
    match cmd.as_str() {
        "help" | "-h" | "--help" => {
            match rest.first().map(|s| s.as_str()) {
                None => println!("{HELP}"),
                Some(c) => println!("{}", command_help(c).ok_or_else(|| format!("no help for `{c}`"))?),
            }
            Ok(0)
        }
        "-V" | "--version" | "version" => {
            println!("seto {}", env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        "new" => cmd_new(rest),
        "init" => cmd_init(rest),
        "build" => cmd_build(rest),
        "run" => cmd_run(rest),
        "test" => cmd_test(rest),
        "check" => cmd_check(rest),
        "add" => cmd_add(rest),
        "remove" | "rm" => cmd_remove(rest),
        "update" => cmd_update(rest),
        "fetch" => cmd_fetch(rest),
        "tree" => cmd_tree(rest),
        "package" => cmd_package(rest),
        "publish" => cmd_publish(rest),
        "search" => cmd_search(rest),
        "install" => cmd_install(rest),
        "clean" => cmd_clean(rest),
        other => Err(format!("unknown command `{other}` (try `seto help`)")),
    }
}

// ---- argument parsing ----

#[derive(Default)]
struct Args {
    pos: Vec<String>,
    vals: HashMap<String, String>,
    flags: HashSet<String>,
    rest: Vec<String>,
}

impl Args {
    fn parse(argv: &[String], valued: &[&str], plain: &[&str]) -> Result<Args, String> {
        let mut a = Args::default();
        let mut it = argv.iter();
        while let Some(arg) = it.next() {
            if arg == "--" {
                a.rest = it.cloned().collect();
                break;
            }
            if let Some(flag) = arg.strip_prefix("--") {
                let (name, inline) = match flag.split_once('=') {
                    Some((n, v)) => (n, Some(v.to_string())),
                    None => (flag, None),
                };
                let full = format!("--{name}");
                if valued.contains(&full.as_str()) {
                    let v = match inline {
                        Some(v) => v,
                        None => it.next().cloned().ok_or_else(|| format!("{full} needs a value"))?,
                    };
                    a.vals.insert(full, v);
                } else if plain.contains(&full.as_str()) && inline.is_none() {
                    a.flags.insert(full);
                } else {
                    return Err(format!("unknown option `{full}`"));
                }
            } else if let Some(rest) = arg.strip_prefix("-j").filter(|_| valued.contains(&"--jobs")) {
                // -j N or -jN
                let v = if rest.is_empty() { it.next().cloned().ok_or("-j needs a value")? } else { rest.to_string() };
                a.vals.insert("--jobs".to_string(), v);
            } else if arg.starts_with('-') && arg.len() > 1 {
                return Err(format!("unknown option `{arg}`"));
            } else {
                a.pos.push(arg.clone());
            }
        }
        Ok(a)
    }
    fn val(&self, k: &str) -> Option<String> {
        self.vals.get(k).cloned()
    }
    fn has(&self, k: &str) -> bool {
        self.flags.contains(k)
    }
    fn no_positional(&self, cmd: &str) -> Result<(), String> {
        match self.pos.first() {
            Some(p) => Err(format!("`seto {cmd}` takes no argument `{p}`")),
            None => Ok(()),
        }
    }
}

// ---- project helpers ----

/// The number of parallel jobs: `-j`, else `SETO_JOBS`, else one per CPU.
fn jobs_of(a: &Args) -> Result<usize, String> {
    let raw = a.val("--jobs").or_else(|| std::env::var("SETO_JOBS").ok().filter(|s| !s.is_empty()));
    match raw {
        None => Ok(sched::default_jobs()),
        Some(s) => match s.trim().parse::<usize>() {
            Ok(n) if n >= 1 => Ok(n),
            _ => Err(format!("invalid number of jobs `{s}`: use a whole number, 1 or more")),
        },
    }
}

fn cwd() -> Result<PathBuf, String> {
    std::env::current_dir().map_err(|e| format!("cannot find the current directory: {e}"))
}

fn project() -> Result<Manifest, String> {
    let root = manifest::find_root(&cwd()?)?;
    Manifest::load(&root)
}

fn setoc() -> PathBuf {
    if let Some(p) = std::env::var_os("SETOC").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("setoc");
            if p.is_file() {
                return p;
            }
        }
    }
    PathBuf::from("setoc")
}

/// Run the compiler on one source file. `args[0]` is the file; the rest go to setoc (or to the program for `run`).
fn single_file(cmd: &str, args: &[String]) -> Result<i32, String> {
    let mut c = Command::new(setoc());
    let tmp;
    match cmd {
        "check" => {
            tmp = std::env::temp_dir().join(format!("seto-check-{}.s", std::process::id()));
            c.arg("build").args(args).arg("--emit-asm").arg("-o").arg(&tmp);
        }
        "asm" => {
            c.arg("build").args(args).arg("--emit-asm");
            tmp = PathBuf::new();
        }
        _ => {
            c.arg(cmd).args(args);
            tmp = PathBuf::new();
        }
    }
    let st = c.status().map_err(|e| format!("could not run `{}`: {e} (is setoc installed next to seto, or in PATH?)", setoc().display()))?;
    if cmd == "check" {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(st.code().unwrap_or(1))
}

fn mkdirs(p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p).map_err(|e| format!("cannot create {}: {e}", p.display()))
}

fn write_file(p: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        mkdirs(dir)?;
    }
    std::fs::write(p, text).map_err(|e| format!("cannot write {}: {e}", p.display()))
}

/// What a compiler run printed (stdout then stderr), and whether it succeeded.
struct Compiled {
    ok: bool,
    text: String,
}

/// Run setoc on `entry` with its output captured, so concurrent compiles never interleave their messages.
/// `packages` become `--package name=dir`.
fn compile(entry: &Path, out: &Path, release: bool, asm_only: bool, packages: &[(String, PathBuf)], cwd: &Path) -> Result<Compiled, String> {
    let mut c = Command::new(setoc());
    c.arg("build").arg(entry);
    if asm_only {
        c.arg("--emit-asm");
    }
    c.arg("-o").arg(out);
    if release {
        c.arg("--release");
    }
    for (n, d) in packages {
        c.arg("--package").arg(format!("{n}={}", d.display()));
    }
    c.current_dir(cwd).stdin(Stdio::null());
    let o = c.output().map_err(|e| format!("could not run `{}`: {e} (is setoc installed next to seto, or in PATH?)", setoc().display()))?;
    let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&o.stderr));
    Ok(Compiled { ok: o.status.success(), text })
}

/// Print a compiler's messages in one piece.
fn show_compiler_output(text: &str) {
    if !text.is_empty() {
        eprint!("{text}");
        let _ = std::io::stderr().flush();
    }
}

/// The dependency packages plus the package's own library (so its program and tests can import it).
fn with_own_lib(m: &Manifest, pkgs: &[(String, PathBuf)]) -> Vec<(String, PathBuf)> {
    let mut all = pkgs.to_vec();
    if m.has_lib() {
        all.push((m.name.clone(), m.dir.clone()));
    }
    all
}

fn profile(release: bool) -> &'static str {
    if release {
        "release"
    } else {
        "debug"
    }
}

/// Why a build step failed: the compiler rejected the source (its messages), or it could not be run.
enum StepError {
    Rejected(String),
    Other(String),
}

/// Compile the library (through a one-line program that imports it) and the program, at the same time when
/// `jobs` allows. Returns the program's path. If both fail, the library's messages are the ones shown.
fn build_targets(m: &Manifest, pkgs: &[(String, PathBuf)], release: bool, asm_only: bool, jobs: usize) -> Result<Option<PathBuf>, String> {
    if !m.has_bin() && !m.has_lib() {
        return Err(format!("the package `{}` has neither src/main.seto nor src/lib.seto", m.name));
    }
    let dir = m.dir.join("target").join(if asm_only { "check" } else { profile(release) });
    mkdirs(&dir)?;
    let all = with_own_lib(m, pkgs);
    status(if asm_only { "Checking" } else { "Compiling" }, &format!("{} v{} ({})", m.name, m.version, m.dir.display()));
    // the steps, in the order their messages are shown: (source, output)
    let mut steps: Vec<(PathBuf, PathBuf)> = Vec::new();
    let probe = dir.join(".libcheck.seto");
    let probe_out = dir.join(if asm_only { ".libcheck.s" } else { ".libcheck" });
    if m.has_lib() {
        write_file(&probe, &format!("import {}\n", m.name))?;
        steps.push((probe.clone(), probe_out.clone()));
    }
    let mut result = None;
    if m.has_bin() {
        let out = dir.join(if asm_only { format!("{}.s", m.name) } else { m.name.clone() });
        steps.push((m.dir.join("src/main.seto"), out.clone()));
        result = Some(out);
    }
    let no_deps: Vec<Vec<usize>> = vec![Vec::new(); steps.len()];
    let outcome = sched::run(&no_deps, jobs, |i| {
        let c = compile(&steps[i].0, &steps[i].1, release, asm_only, &all, &m.dir).map_err(StepError::Other)?;
        if c.ok {
            Ok(c.text)
        } else {
            Err(StepError::Rejected(c.text))
        }
    });
    if m.has_lib() {
        let _ = std::fs::remove_file(&probe);
        let _ = std::fs::remove_file(&probe_out);
    }
    for r in outcome.results.iter().flatten() {
        match r {
            Ok(text) => show_compiler_output(text),
            Err(StepError::Rejected(text)) => {
                show_compiler_output(text);
                return Err("could not compile the package".to_string());
            }
            Err(StepError::Other(e)) => return Err(e.clone()),
        }
    }
    status("Finished", if asm_only { "checks" } else { profile(release) });
    Ok(result)
}

struct Prepared {
    ctx: Ctx,
    m: Manifest,
    lock: Lock,
}

fn prepare(registry: Option<String>, mode: Mode) -> Result<Prepared, String> {
    let m = project()?;
    let mut ctx = Ctx::new(registry)?;
    let lock = workspace::ensure_lock(&mut ctx, &m, mode)?;
    Ok(Prepared { ctx, m, lock })
}

const COMMON_VALUED: &[&str] = &["--registry"];
/// The options of the commands that fetch or compile: the common ones and `-j`.
const JOB_VALUED: &[&str] = &["--registry", "--jobs"];

fn lock_mode(a: &Args) -> Mode {
    if a.has("--locked") {
        Mode::Locked
    } else {
        Mode::Normal
    }
}

// ---- new / init ----

fn sanitize_name(raw: &str) -> String {
    let mut s: String = raw.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if !s.chars().next().is_some_and(|c| c.is_ascii_lowercase()) {
        s.insert_str(0, "pkg_");
    }
    s
}

fn scaffold(dir: &Path, name: &str, lib: bool) -> Result<(), String> {
    let manifest_path = dir.join(manifest::FILE);
    if manifest_path.exists() {
        return Err(format!("`{}` already exists", manifest_path.display()));
    }
    write_file(&manifest_path, &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n\n[dependencies]\n"))?;
    let create = |p: PathBuf, text: String| -> Result<(), String> {
        if p.exists() {
            Ok(())
        } else {
            write_file(&p, &text)
        }
    };
    if lib {
        create(dir.join("src/lib.seto"), "def add(a: i64, b: i64) -> i64:\n    return a + b\n".to_string())?;
        create(
            dir.join("tests/basic.seto"),
            format!("from {name} import add\n\nif add(2, 3) != 5:\n    print(\"add(2, 3) should be 5\")\n    exit(1)\n"),
        )?;
    } else {
        create(dir.join("src/main.seto"), "print(\"Hello, world!\")\n".to_string())?;
    }
    let gi = dir.join(".gitignore");
    match std::fs::read_to_string(&gi) {
        Ok(t) if t.lines().any(|l| l.trim() == "/target") => {}
        Ok(t) => write_file(&gi, &format!("{}{}/target\n", t, if t.ends_with('\n') || t.is_empty() { "" } else { "\n" }))?,
        Err(_) => write_file(&gi, "/target\n")?,
    }
    Ok(())
}

fn cmd_new(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, &[], &["--lib"])?;
    let [name] = a.pos.as_slice() else { return Err("usage: seto new <name> [--lib]".to_string()) };
    if !manifest::valid_name(name) {
        return Err(format!("invalid package name `{name}`: use lowercase letters, digits and `_`, starting with a letter"));
    }
    let dir = cwd()?.join(name);
    if dir.exists() {
        return Err(format!("the directory `{name}` already exists"));
    }
    mkdirs(&dir)?;
    scaffold(&dir, name, a.has("--lib"))?;
    status("Created", &format!("{} package `{name}`", if a.has("--lib") { "library" } else { "binary" }));
    Ok(0)
}

fn cmd_init(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, &["--name"], &["--lib"])?;
    a.no_positional("init")?;
    let dir = cwd()?;
    let name = match a.val("--name") {
        Some(n) => n,
        None => sanitize_name(&dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
    };
    if !manifest::valid_name(&name) {
        return Err(format!("invalid package name `{name}`: pass --name"));
    }
    scaffold(&dir, &name, a.has("--lib"))?;
    status("Created", &format!("{} package `{name}`", if a.has("--lib") { "library" } else { "binary" }));
    Ok(0)
}

// ---- build / run / test / check ----

fn cmd_build(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, JOB_VALUED, &["--release", "--locked"])?;
    a.no_positional("build")?;
    let jobs = jobs_of(&a)?;
    let mut p = prepare(a.val("--registry"), lock_mode(&a))?;
    let pkgs = workspace::package_dirs(&mut p.ctx, &p.lock, &p.m, false, jobs)?;
    build_targets(&p.m, &pkgs, a.has("--release"), false, jobs)?;
    Ok(0)
}

fn cmd_run(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, JOB_VALUED, &["--release", "--locked"])?;
    a.no_positional("run")?;
    let jobs = jobs_of(&a)?;
    let mut p = prepare(a.val("--registry"), lock_mode(&a))?;
    if !p.m.has_bin() {
        return Err(format!("the package `{}` has no src/main.seto to run", p.m.name));
    }
    let pkgs = workspace::package_dirs(&mut p.ctx, &p.lock, &p.m, false, jobs)?;
    let exe = build_targets(&p.m, &pkgs, a.has("--release"), false, jobs)?.ok_or("nothing to run")?;
    status("Running", &exe.display().to_string());
    let st = Command::new(&exe).args(&a.rest).status().map_err(|e| format!("could not run {}: {e}", exe.display()))?;
    Ok(st.code().unwrap_or(1))
}

fn cmd_check(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, JOB_VALUED, &["--locked"])?;
    a.no_positional("check")?;
    let jobs = jobs_of(&a)?;
    let mut p = prepare(a.val("--registry"), lock_mode(&a))?;
    let pkgs = workspace::package_dirs(&mut p.ctx, &p.lock, &p.m, false, jobs)?;
    build_targets(&p.m, &pkgs, false, true, jobs)?;
    Ok(0)
}

fn cmd_test(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, JOB_VALUED, &["--release", "--locked"])?;
    let filter = a.pos.first().cloned();
    let jobs = jobs_of(&a)?;
    let mut p = prepare(a.val("--registry"), lock_mode(&a))?;
    let pkgs = workspace::package_dirs(&mut p.ctx, &p.lock, &p.m, true, jobs)?;
    let all = with_own_lib(&p.m, &pkgs);
    let mut tests: Vec<PathBuf> = match std::fs::read_dir(p.m.dir.join("tests")) {
        Ok(rd) => rd.flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "seto")).collect(),
        Err(_) => Vec::new(),
    };
    tests.sort();
    if let Some(f) = &filter {
        tests.retain(|t| t.file_name().is_some_and(|n| n.to_string_lossy().contains(f.as_str())));
    }
    if tests.is_empty() {
        println!("no tests found (put programs in tests/*.seto)");
        return Ok(0);
    }
    let out_dir = p.m.dir.join("target").join("test");
    mkdirs(&out_dir)?;
    let release = a.has("--release");
    let dir = &p.m.dir;
    // Every test compiles and runs on its own thread, its output captured; the lines are shown in test order.
    let ordered = sched::Ordered::new(tests.len());
    let show = |text: &str| {
        print!("{text}");
        let _ = std::io::stdout().flush();
    };
    let no_deps: Vec<Vec<usize>> = vec![Vec::new(); tests.len()];
    let outcome = sched::run(&no_deps, jobs, |i| -> Result<Option<String>, String> {
        let t = &tests[i];
        let stem = t.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let shown = fetch_rel(dir, t);
        let exe = out_dir.join(&stem);
        let mut text = String::new();
        let built = match compile(t, &exe, release, false, &all, dir) {
            Ok(c) => {
                if !c.ok {
                    text.push_str(&c.text);
                }
                c.ok
            }
            Err(_) => false,
        };
        if !built {
            text.push_str(&format!("test {shown} ... FAILED (does not compile)\n"));
            ordered.put(i, text, show);
            return Ok(Some(shown));
        }
        let run = Command::new(&exe).current_dir(dir).stdin(Stdio::null()).output().map_err(|e| format!("could not run {}: {e}", exe.display()))?;
        text.push_str(&String::from_utf8_lossy(&run.stdout));
        text.push_str(&String::from_utf8_lossy(&run.stderr));
        let failed = if run.status.success() {
            text.push_str(&format!("test {shown} ... ok\n"));
            None
        } else {
            text.push_str(&format!("test {shown} ... FAILED (exit status {})\n", run.status.code().map_or("signal".to_string(), |c| c.to_string())));
            Some(shown)
        };
        ordered.put(i, text, show);
        Ok(failed)
    });
    if let Some((_, e)) = outcome.first_failure() {
        return Err(e.clone());
    }
    let mut passed = 0;
    let mut failed = Vec::new();
    for r in outcome.results.into_iter().flatten().flatten() {
        match r {
            Some(name) => failed.push(name),
            None => passed += 1,
        }
    }
    println!("\ntest result: {}. {passed} passed; {} failed", if failed.is_empty() { "ok" } else { "FAILED" }, failed.len());
    if !failed.is_empty() {
        println!("failures:");
        for f in &failed {
            println!("    {f}");
        }
    }
    Ok(if failed.is_empty() { 0 } else { 1 })
}

fn fetch_rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).unwrap_or(p).display().to_string()
}

// ---- dependencies: add / remove / update / fetch / tree ----

fn manifest_path(m: &Manifest) -> PathBuf {
    m.dir.join(manifest::FILE)
}

/// Write a changed manifest, then bring the lock file up to date; on failure restore the old text.
fn change_manifest(registry: Option<String>, old_text: &str, new_text: &str) -> Result<Prepared, String> {
    let m = project()?;
    let path = manifest_path(&m);
    // the new text must still be a valid manifest
    Manifest::parse(new_text, &m.dir).map_err(|e| format!("the edited {} would be invalid: {e}", manifest::FILE))?;
    write_file(&path, new_text)?;
    let attempt = (|| {
        let m = Manifest::load(&m.dir)?;
        let mut ctx = Ctx::new(registry)?;
        let lock = workspace::ensure_lock(&mut ctx, &m, Mode::Normal)?;
        Ok(Prepared { ctx, m, lock })
    })();
    if attempt.is_err() {
        let _ = std::fs::write(&path, old_text);
    }
    attempt
}

fn cmd_add(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, &["--registry", "--path", "--git", "--tag", "--branch", "--rev"], &["--dev"])?;
    let m = project()?;
    let old = std::fs::read_to_string(manifest_path(&m)).map_err(|e| format!("cannot read {}: {e}", manifest::FILE))?;
    let (mut name, mut req) = match a.pos.as_slice() {
        [] => (None, None),
        [x] => match x.split_once('@') {
            Some((n, r)) => (Some(n.to_string()), Some(r.to_string())),
            None => (Some(x.clone()), None),
        },
        _ => return Err("usage: seto add <name>[@req] [--dev] [--path dir | --git url ...]".to_string()),
    };
    let section = if a.has("--dev") { "dev-dependencies" } else { "dependencies" };
    let git_refs = ["--tag", "--branch", "--rev"].iter().filter(|k| a.val(k).is_some()).count();
    let value;
    let summary;
    if let Some(p) = a.val("--path") {
        if a.val("--git").is_some() || req.is_some() {
            return Err("--path cannot be combined with --git or a version requirement".to_string());
        }
        let abs = cwd()?.join(&p).canonicalize().map_err(|_| format!("the path `{p}` does not exist"))?;
        let target = Manifest::load(&abs)?;
        if let Some(n) = &name {
            if n != &target.name {
                return Err(format!("the package in `{p}` is named `{}`, not `{n}`", target.name));
            }
        }
        name = Some(target.name.clone());
        let rel = lockfile::rel_path(&m.dir, &abs);
        value = format!("{{ path = {} }}", toml::quote(&rel.to_string_lossy()));
        summary = format!("{} v{} (path {})", target.name, target.version, rel.display());
    } else if let Some(url) = a.val("--git") {
        if git_refs > 1 {
            return Err("use only one of --tag, --branch and --rev".to_string());
        }
        if req.is_some() {
            return Err("--git cannot be combined with a version requirement".to_string());
        }
        let mut v = format!("{{ git = {}", toml::quote(&url));
        for k in ["tag", "branch", "rev"] {
            if let Some(x) = a.val(&format!("--{k}")) {
                v.push_str(&format!(", {k} = {}", toml::quote(&x)));
            }
        }
        v.push_str(" }");
        value = v;
        summary = format!("{} (git {url})", name.clone().unwrap_or_default());
    } else {
        if git_refs > 0 {
            return Err("--tag, --branch and --rev need --git".to_string());
        }
        let n = name.clone().ok_or("usage: seto add <name>[@req]")?;
        let text = match req.take() {
            Some(r) => {
                Req::parse(&r)?;
                r
            }
            None => {
                let mut ctx = Ctx::new(a.val("--registry"))?;
                ctx.set_sync(true);
                let v = ctx.latest_version(&n)?;
                Req::caret_for(&v)
            }
        };
        value = toml::quote(&text);
        summary = format!("{n} {text}");
    }
    let name = name.ok_or("a package name is required with --git")?;
    if !manifest::valid_name(&name) {
        return Err(format!("`{name}` is not a valid package name"));
    }
    let mut text = old.clone();
    if m.all_deps().iter().any(|d| d.name == name) {
        // moving between sections or replacing: drop the old entry first
        text = edit::remove_dep(&text, &name).unwrap_or(text);
    }
    let new_text = edit::set_dep(&text, section, &name, &value);
    change_manifest(a.val("--registry"), &old, &new_text)?;
    status("Adding", &format!("{summary} to {section}"));
    Ok(0)
}

fn cmd_remove(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, COMMON_VALUED, &[])?;
    let [name] = a.pos.as_slice() else { return Err("usage: seto remove <name>".to_string()) };
    let m = project()?;
    let old = std::fs::read_to_string(manifest_path(&m)).map_err(|e| format!("cannot read {}: {e}", manifest::FILE))?;
    let new_text = edit::remove_dep(&old, name).ok_or_else(|| format!("`{name}` is not a dependency of `{}`", m.name))?;
    change_manifest(a.val("--registry"), &old, &new_text)?;
    status("Removing", name);
    Ok(0)
}

fn cmd_update(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, COMMON_VALUED, &[])?;
    let name = match a.pos.as_slice() {
        [] => None,
        [n] => Some(n.clone()),
        _ => return Err("usage: seto update [name]".to_string()),
    };
    let m = project()?;
    let before = Lock::read(&m.dir)?;
    let mut ctx = Ctx::new(a.val("--registry"))?;
    let lock = workspace::ensure_lock(&mut ctx, &m, Mode::Update(name))?;
    if before.as_ref() == Some(&lock) {
        status("Unchanged", "everything is up to date");
    }
    Ok(0)
}

fn cmd_fetch(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, JOB_VALUED, &["--locked"])?;
    a.no_positional("fetch")?;
    let jobs = jobs_of(&a)?;
    let mut p = prepare(a.val("--registry"), lock_mode(&a))?;
    let pkgs = workspace::package_dirs(&mut p.ctx, &p.lock, &p.m, true, jobs)?;
    status("Fetched", &format!("{} package{}", pkgs.len(), if pkgs.len() == 1 { "" } else { "s" }));
    Ok(0)
}

fn describe_source(s: &SourceId, root: &Path) -> String {
    match s {
        SourceId::Registry(_) => String::new(),
        SourceId::Path(p) => format!(" (path {})", lockfile::rel_path(root, p).display()),
        SourceId::Git { url, commit, .. } => format!(" (git {url}#{})", &commit[..commit.len().min(8)]),
    }
}

fn print_tree(lock: &Lock, names: &[String], prefix: &str, seen: &mut HashSet<String>, root: &Path) {
    for (i, name) in names.iter().enumerate() {
        let last = i + 1 == names.len();
        let Some(p) = lock.get(name) else { continue };
        let repeated = !seen.insert(name.clone());
        let mark = if repeated && !p.deps.is_empty() { " (*)" } else { "" };
        println!("{prefix}{} {} v{}{}{mark}", if last { "└──" } else { "├──" }, p.name, p.version, describe_source(&p.source, root));
        if !repeated {
            let child = format!("{prefix}{}", if last { "    " } else { "│   " });
            print_tree(lock, &p.deps, &child, seen, root);
        }
    }
}

fn cmd_tree(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, COMMON_VALUED, &["--locked"])?;
    a.no_positional("tree")?;
    let p = prepare(a.val("--registry"), lock_mode(&a))?;
    println!("{} v{} ({})", p.m.name, p.m.version, p.m.dir.display());
    let mut seen = HashSet::new();
    let normal: Vec<String> = p.m.deps.iter().map(|d| d.name.clone()).collect();
    print_tree(&p.lock, &normal, "", &mut seen, &p.m.dir);
    if !p.m.dev_deps.is_empty() {
        println!("[dev-dependencies]");
        let dev: Vec<String> = p.m.dev_deps.iter().map(|d| d.name.clone()).collect();
        print_tree(&p.lock, &dev, "", &mut seen, &p.m.dir);
    }
    Ok(0)
}

// ---- package / publish / search / install / clean ----

fn copy_tree(from: &Path, to: &Path, count: &mut usize) -> Result<(), String> {
    mkdirs(to)?;
    let mut entries: Vec<_> = std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let (src, dst) = (e.path(), to.join(&name));
        if src.is_dir() {
            copy_tree(&src, &dst, count)?;
        } else {
            std::fs::copy(&src, &dst).map_err(|er| format!("cannot copy {}: {er}", src.display()))?;
            *count += 1;
        }
    }
    Ok(())
}

/// Create `target/package/<name>-<version>.tar.gz` and return its path and sha256.
fn build_tarball(m: &Manifest) -> Result<(PathBuf, String, usize), String> {
    if !m.has_bin() && !m.has_lib() {
        return Err(format!("the package `{}` has neither src/main.seto nor src/lib.seto", m.name));
    }
    let base = m.dir.join("target").join("package");
    let prefix = format!("{}-{}", m.name, m.version);
    let stage = base.join(&prefix);
    let _ = std::fs::remove_dir_all(&stage);
    mkdirs(&stage)?;
    let mut count = 0;
    std::fs::copy(m.dir.join(manifest::FILE), stage.join(manifest::FILE)).map_err(|e| format!("cannot copy {}: {e}", manifest::FILE))?;
    count += 1;
    for d in ["src", "tests", "examples", "docs"] {
        if m.dir.join(d).is_dir() {
            copy_tree(&m.dir.join(d), &stage.join(d), &mut count)?;
        }
    }
    if let Ok(rd) = std::fs::read_dir(&m.dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let up = n.to_uppercase();
            if e.path().is_file() && (up.starts_with("README") || up.starts_with("LICENSE")) {
                std::fs::copy(e.path(), stage.join(&n)).map_err(|er| format!("cannot copy {n}: {er}"))?;
                count += 1;
            }
        }
    }
    let tar = base.join(format!("{prefix}.tar"));
    let gz = base.join(format!("{prefix}.tar.gz"));
    let _ = std::fs::remove_file(&tar);
    let _ = std::fs::remove_file(&gz);
    let tarred = fetch::run(
        Command::new("tar")
            .args(["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mtime=@0", "-cf"])
            .arg(&tar)
            .arg("-C")
            .arg(&base)
            .arg(&prefix),
    )
    .or_else(|_| fetch::run(Command::new("tar").arg("-cf").arg(&tar).arg("-C").arg(&base).arg(&prefix)));
    let result = tarred.and_then(|_| fetch::run(Command::new("gzip").args(["-n", "-f"]).arg(&tar)));
    let _ = std::fs::remove_dir_all(&stage);
    result.map_err(|e| format!("cannot create the package: {e}"))?;
    let bytes = std::fs::read(&gz).map_err(|e| format!("cannot read {}: {e}", gz.display()))?;
    Ok((gz, sha256::hex(&bytes), count))
}

fn cmd_package(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, &[], &[])?;
    a.no_positional("package")?;
    let m = project()?;
    let (path, sum, n) = build_tarball(&m)?;
    status("Packaged", &format!("{n} files into {}", fetch_rel(&m.dir, &path)));
    println!("sha256 {sum}");
    Ok(0)
}

fn cmd_publish(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, COMMON_VALUED, &["--dry-run"])?;
    a.no_positional("publish")?;
    let mut p = prepare(a.val("--registry"), Mode::Normal)?;
    let m = &p.m;
    for d in &m.deps {
        match &d.spec {
            DepSpec::Registry(_) => {}
            other => {
                return Err(format!(
                    "cannot publish: the dependency `{}` is a {} dependency ({}); published packages may only depend on registry packages",
                    d.name,
                    if matches!(other, DepSpec::Path(_)) { "path" } else { "git" },
                    other.describe()
                ))
            }
        }
    }
    if m.description.is_none() {
        eprintln!("seto: warning: the package has no `description` in [package]");
    }
    let url = p.ctx.default_registry()?;
    let reg = Registry::open(&url, &p.ctx.home, true)?;
    if let Some(entries) = reg.index(&m.name)? {
        if entries.iter().any(|e| e.vers == m.version) {
            return Err(format!("{} v{} is already published to {url}; bump the version in {}", m.name, m.version, manifest::FILE));
        }
    }
    let pkgs = workspace::package_dirs(&mut p.ctx, &p.lock, m, false, sched::default_jobs())?;
    build_targets(m, &pkgs, false, false, sched::default_jobs())?;
    let (tarball, sum, n) = build_tarball(m)?;
    let entry = IndexEntry {
        vers: m.version.clone(),
        deps: m
            .deps
            .iter()
            .map(|d| (d.name.clone(), if let DepSpec::Registry(r) = &d.spec { r.text().to_string() } else { "*".to_string() }))
            .collect(),
        checksum: sum.clone(),
        yanked: false,
        description: m.description.clone(),
    };
    let entry_text = fetch::index_entry_text(&entry);
    status("Packaged", &format!("{n} files, sha256 {}", &sum[..16]));
    if a.has("--dry-run") {
        status("Dry run", &format!("would publish {} v{} to {url}; nothing was written", m.name, m.version));
        return Ok(0);
    }
    if reg.kind != Kind::Local {
        println!("The registry {url} is not a local directory, so seto cannot write to it. To publish:");
        println!("  1. copy {} to packages/{}-{}.tar.gz in the registry", tarball.display(), m.name, m.version);
        println!("  2. append this to index/{} in the registry:\n", m.name);
        println!("{entry_text}");
        println!("  3. commit and push (git registry) or upload both files (HTTP registry)");
        return Ok(0);
    }
    let dir = reg.dir();
    mkdirs(&dir.join("packages"))?;
    mkdirs(&dir.join("index"))?;
    let dest = dir.join("packages").join(format!("{}-{}.tar.gz", m.name, m.version));
    std::fs::copy(&tarball, &dest).map_err(|e| format!("cannot write {}: {e}", dest.display()))?;
    let index = dir.join("index").join(&m.name);
    let mut text = std::fs::read_to_string(&index).unwrap_or_default();
    if !text.is_empty() {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str(&entry_text);
    write_file(&index, &text)?;
    status("Published", &format!("{} v{} to {url}", m.name, m.version));
    Ok(0)
}

fn cmd_search(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, COMMON_VALUED, &[])?;
    let needle = a.pos.first().map(|s| s.to_lowercase()).unwrap_or_default();
    let ctx = Ctx::new(a.val("--registry"))?;
    let url = ctx.default_registry()?;
    let reg = Registry::open(&url, &ctx.home, true)?;
    let mut shown = 0;
    for name in reg.names()? {
        if !name.to_lowercase().contains(&needle) {
            continue;
        }
        let Some(entries) = reg.index(&name)? else { continue };
        let Some(latest) = entries.iter().filter(|e| !e.yanked).max_by(|x, y| x.vers.cmp(&y.vers)) else { continue };
        println!("{name} = \"{}\"{}", latest.vers, latest.description.as_ref().map(|d| format!("    # {d}")).unwrap_or_default());
        shown += 1;
    }
    if shown == 0 {
        println!("no packages found in {url}");
    }
    Ok(0)
}

fn cmd_install(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, &["--path", "--registry"], &["--locked"])?;
    a.no_positional("install")?;
    let dir = match a.val("--path") {
        Some(p) => cwd()?.join(p).canonicalize().map_err(|_| format!("the path `{}` does not exist", a.val("--path").unwrap_or_default()))?,
        None => manifest::find_root(&cwd()?)?,
    };
    let m = Manifest::load(&dir)?;
    if !m.has_bin() {
        return Err(format!("the package `{}` has no src/main.seto, so there is no program to install", m.name));
    }
    let mut ctx = Ctx::new(a.val("--registry"))?;
    let lock = workspace::ensure_lock(&mut ctx, &m, lock_mode(&a))?;
    let pkgs = workspace::package_dirs(&mut ctx, &lock, &m, false, sched::default_jobs())?;
    let exe = build_targets(&m, &pkgs, true, false, sched::default_jobs())?.ok_or("nothing was built")?;
    let bin = ctx.home.join("bin");
    mkdirs(&bin)?;
    let dest = bin.join(&m.name);
    std::fs::copy(&exe, &dest).map_err(|e| format!("cannot install to {}: {e}", dest.display()))?;
    status("Installed", &format!("{} v{} to {}", m.name, m.version, dest.display()));
    let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d == bin));
    if !on_path {
        eprintln!("seto: warning: {} is not in your PATH", bin.display());
    }
    Ok(0)
}

fn cmd_clean(argv: &[String]) -> Result<i32, String> {
    let a = Args::parse(argv, &[], &[])?;
    a.no_positional("clean")?;
    let m = project()?;
    let target = m.dir.join("target");
    if target.exists() {
        std::fs::remove_dir_all(&target).map_err(|e| format!("cannot remove {}: {e}", target.display()))?;
        status("Removed", &target.display().to_string());
    } else {
        status("Clean", "there is no target directory");
    }
    Ok(0)
}
