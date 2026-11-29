#!/usr/bin/env bash
# Integration tests for the seto package manager.
#
# Part 1 uses a fake setoc (tests/pkg/fake_setoc.sh) that records its arguments, so everything
# except real compilation is tested: scaffolding, path/git/registry dependencies, resolution
# with backtracking, lock files, checksums, publishing, add/remove/update, tree, test.
# Part 2 builds and runs real programs, and is skipped when setoc has no --package option yet.
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
cargo build -q || exit 1
S=$ROOT/target/debug/seto
REAL_SETOC=$ROOT/target/debug/setoc
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export SETO_HOME=$tmp/home
unset SETO_REGISTRY SETOC
cp tests/pkg/fake_setoc.sh "$tmp/setoc"; chmod +x "$tmp/setoc"
export SETOC=$tmp/setoc
export FAKE_SETOC_LOG=$tmp/setoc.log
: > "$FAKE_SETOC_LOG"
fails=0
out=""

pass() { echo "ok    $1"; }
bad() { echo "FAIL  $1"; printf '%s\n' "$2" | sed 's/^/      /'; fails=$((fails + 1)); }
seto_in() { local d=$1; shift; (cd "$d" && "$S" "$@"); }
# run <description> <0|fail> <command...>: run, keep the output in $out, check the exit status
run() {
    local desc=$1 want=$2; shift 2
    out=$("$@" 2>&1); local st=$?
    if [ "$want" = 0 ] && [ $st -ne 0 ]; then bad "$desc (exit status $st)" "$out"; return 1; fi
    if [ "$want" = fail ] && [ $st -eq 0 ]; then bad "$desc (should have failed)" "$out"; return 1; fi
    pass "$desc"
}
has() { case "$out" in *"$2"*) pass "$1";; *) bad "$1: expected '$2' in the output" "$out";; esac; }
lacks() { case "$out" in *"$2"*) bad "$1: unexpected '$2' in the output" "$out";; *) pass "$1";; esac; }
filehas() { if grep -qF -- "$3" "$2" 2>/dev/null; then pass "$1"; else bad "$1: $2 lacks '$3'" "$(cat "$2" 2>/dev/null)"; fi; }
filelacks() { if grep -qF -- "$3" "$2" 2>/dev/null; then bad "$1: $2 has '$3'" "$(cat "$2")"; else pass "$1"; fi; }
exists() { if [ -e "$2" ]; then pass "$1"; else bad "$1: missing $2" ""; fi; }
missing() { if [ -e "$2" ]; then bad "$1: $2 should not exist" ""; else pass "$1"; fi; }

# mkpkg <dir> <name> <version> [dependency lines] : a library package
mkpkg() {
    mkdir -p "$1/src"
    printf '[package]\nname = "%s"\nversion = "%s"\ndescription = "test package %s"\n\n[dependencies]\n%s\n' "$2" "$3" "$2" "${4:-}" > "$1/seto.toml"
    printf 'def %s_value() -> i64:\n    return 1\n' "$2" > "$1/src/lib.seto"
}

cd "$tmp"

echo "== scaffolding and building"
run "new" 0 "$S" new hello
exists "new: manifest" hello/seto.toml
exists "new: main" hello/src/main.seto
exists "new: gitignore" hello/.gitignore
run "new refuses an existing directory" fail "$S" new hello
run "new rejects bad names" fail "$S" new Bad-Name
run "new --lib" 0 "$S" new mylib --lib
exists "new --lib: library" mylib/src/lib.seto
exists "new --lib: test" mylib/tests/basic.seto
run "build" 0 seto_in hello build
exists "build: program" hello/target/debug/hello
run "build --release" 0 seto_in hello build --release
exists "build --release: program" hello/target/release/hello
filehas "release is passed to setoc" "$FAKE_SETOC_LOG" "--release"
run "run passes arguments" 0 seto_in hello run -- one two
has "run: arguments" "fake program: one two"
run "check" 0 seto_in hello check
exists "check: assembly" hello/target/check/hello.s
run "build a library" 0 seto_in mylib build
filehas "library is checked through an import" "$FAKE_SETOC_LOG" "mylib=$tmp/mylib"
run "run needs a program" fail seto_in mylib run
run "clean" 0 seto_in hello clean
missing "clean: target" hello/target
mkdir initdir
run "init" 0 seto_in initdir init
filehas "init: name from the directory" initdir/seto.toml 'name = "initdir"'
run "unknown command" fail "$S" frobnicate
run "no manifest" fail seto_in "$tmp" build
has "no manifest: message" "could not find"
run "version" 0 "$S" --version
run "help" 0 "$S" help add
has "help text" "seto add"

echo "== path dependencies"
mkpkg utils utils 0.3.0
mkdir -p app/src && printf '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nutils = { path = "../utils" }\n' > app/seto.toml
echo 'print("app")' > app/src/main.seto
: > "$FAKE_SETOC_LOG"
run "build with a path dependency" 0 seto_in app build
filehas "dependency is passed to setoc" "$FAKE_SETOC_LOG" "--package utils=$tmp/utils"
filehas "lock: version" app/seto.lock 'version = "0.3.0"'
filehas "lock: relative path source" app/seto.lock 'source = "path+../utils"'
cp app/seto.lock "$tmp/lock.before"
run "second build keeps the lock" 0 seto_in app build --locked
cmp -s app/seto.lock "$tmp/lock.before" && pass "lock unchanged" || bad "lock changed" ""
run "tree" 0 seto_in app tree
has "tree: root" "app v0.1.0"
has "tree: dependency" "utils v0.3.0 (path ../utils)"
# a new dependency makes --locked fail until the lock is updated
mkpkg extra extra 1.0.0
printf 'extra = { path = "../extra" }\n' >> app/seto.toml
run "--locked refuses to change the lock" fail seto_in app build --locked
has "--locked message" "--locked"
run "build updates the lock" 0 seto_in app build
filehas "lock: new package" app/seto.lock 'name = "extra"'
# a path package whose version changes invalidates the lock
sed -i 's/version = "1.0.0"/version = "1.1.0"/' extra/seto.toml
run "changed path package is re-locked" 0 seto_in app build
filehas "lock: new version" app/seto.lock 'version = "1.1.0"'
run "remove" 0 seto_in app remove extra
filelacks "remove: manifest" app/seto.toml "extra"
filelacks "remove: lock" app/seto.lock 'name = "extra"'
run "remove unknown" fail seto_in app remove nothing
run "add --path" 0 seto_in app add --path ../extra
filehas "add --path: manifest" app/seto.toml 'extra = { path = "../extra" }'
run "add --path --dev moves nothing else" 0 seto_in app add extra --path ../extra --dev
filehas "add --dev: section" app/seto.toml '[dev-dependencies]'
run "dependency names are checked" fail seto_in app add wrongname --path ../extra
mkpkg cyc_a cyc_a 1.0.0 'cyc_b = { path = "../cyc_b" }'
mkpkg cyc_b cyc_b 1.0.0 'cyc_a = { path = "../cyc_a" }'
run "cycles are reported" fail seto_in cyc_a build
has "cycle message" "cyclic dependency"

echo "== registry: publishing and resolving"
REG=$tmp/reg; mkdir -p "$REG"
export SETO_REGISTRY=$REG
mkpkg pk/utils10 utils 1.0.0
mkpkg pk/utils11 utils 1.1.0
mkpkg pk/utils20 utils 2.0.0
mkpkg pk/mathx10 mathx 1.0.0 'utils = "^1.0"'
mkpkg pk/mathx11 mathx 1.1.0 'utils = "^2.0"'
mkpkg pk/solo10 solo 1.0.0
mkpkg pk/solo123 solo 1.2.3
run "publish dry run" 0 seto_in pk/utils10 publish --dry-run
missing "dry run writes nothing" "$REG/index/utils"
for d in utils10 utils11 utils20 mathx10 mathx11 solo10 solo123; do run "publish $d" 0 seto_in pk/$d publish; done
exists "registry: index" "$REG/index/utils"
exists "registry: tarball" "$REG/packages/utils-1.1.0.tar.gz"
filehas "index: dependency" "$REG/index/mathx" 'name = "utils"'
run "publish refuses to overwrite" fail seto_in pk/utils10 publish
has "overwrite message" "already published"
mkdir -p pk/withpath/src && printf '[package]\nname = "withpath"\nversion = "1.0.0"\n[dependencies]\nutils = { path = "../utils10" }\n' > pk/withpath/seto.toml
printf 'def f() -> i64:\n    return 1\n' > pk/withpath/src/lib.seto
run "publish rejects path dependencies" fail seto_in pk/withpath publish
has "path dependency message" "registry packages"
run "package" 0 seto_in pk/utils10 package
has "package: checksum" "sha256 "
cmp -s pk/utils10/target/package/utils-1.0.0.tar.gz "$REG/packages/utils-1.0.0.tar.gz" && pass "tarballs are reproducible" || bad "tarball differs from the published one" ""
run "search" 0 "$S" search util
has "search: hit" 'utils = "2.0.0"'
run "search: no hit" 0 "$S" search zzz
has "search: nothing" "no packages found"

# a program needing mathx ^1 and utils ^1: mathx 1.1 wants utils ^2, so it backtracks to mathx 1.0
mkdir -p reg_app/src && printf '[package]\nname = "reg_app"\nversion = "0.1.0"\n\n[dependencies]\nmathx = "1"\nutils = "^1.0"\n' > reg_app/seto.toml
echo 'print("x")' > reg_app/src/main.seto
: > "$FAKE_SETOC_LOG"
run "resolve with backtracking" 0 seto_in reg_app build
filehas "backtracking picks mathx 1.0.0" reg_app/seto.lock 'version = "1.0.0"'
filehas "highest utils within ^1" reg_app/seto.lock 'version = "1.1.0"'
filehas "lock: registry source" reg_app/seto.lock "source = \"registry+$REG\""
filehas "lock: checksum" reg_app/seto.lock 'checksum = "'
filehas "setoc gets the extracted utils" "$FAKE_SETOC_LOG" "--package utils=$SETO_HOME/pkg/utils-1.1.0"
filehas "setoc gets the extracted mathx" "$FAKE_SETOC_LOG" "--package mathx=$SETO_HOME/pkg/mathx-1.0.0"
exists "cache: extracted sources" "$SETO_HOME/pkg/utils-1.1.0/src/lib.seto"
run "tree shows transitive dependencies" 0 seto_in reg_app tree
has "tree: transitive" "utils v1.1.0"
# conflicting requirements are reported with their origin
mkdir -p conflict/src && printf '[package]\nname = "conflict"\nversion = "0.1.0"\n\n[dependencies]\nmathx = "^1.1"\nutils = "^1"\n' > conflict/seto.toml
echo 'print("x")' > conflict/src/main.seto
run "unsatisfiable requirements" fail seto_in conflict build
has "conflict names the package" "utils"
has "conflict names who asked" "mathx v1.1.0"
mkdir -p missing/src && printf '[package]\nname = "missing"\nversion = "0.1.0"\n[dependencies]\nnosuchpkg = "1"\n' > missing/seto.toml
echo 'print("x")' > missing/src/main.seto
run "unknown package" fail seto_in missing build
has "unknown package message" "not found"
printf '[package]\nname = "missing"\nversion = "0.1.0"\n[dependencies]\nutils = "^7"\n' > missing/seto.toml
run "no matching version" fail seto_in missing build
has "lists available versions" "2.0.0, 1.1.0, 1.0.0"

echo "== registry: add, update, yanking, checksums"
mkdir -p adder/src && printf '[package]\nname = "adder"\nversion = "0.1.0"\n' > adder/seto.toml
echo 'print("x")' > adder/src/main.seto
run "add the latest release" 0 seto_in adder add solo
filehas "add: caret requirement" adder/seto.toml 'solo = "^1.2"'
run "add with a requirement" 0 seto_in adder add "mathx@=1.0.0"
filehas "add: explicit requirement" adder/seto.toml 'mathx = "=1.0.0"'
run "add: unknown package leaves the manifest alone" fail seto_in adder add nosuchpkg
filelacks "add failure is rolled back" adder/seto.toml nosuchpkg
# the newest utils is 2.0, but the pinned mathx 1.0.0 needs utils ^1
run "add: a conflicting dependency is refused" fail seto_in adder add utils
filelacks "conflict is rolled back" adder/seto.toml 'utils = "^2.0"'
run "add: a compatible requirement" 0 seto_in adder add utils@^1.0
# yank utils 1.1.0 and update reg_app
awk '/vers = "1.1.0"/ { hit = 1 } hit && /yanked = false/ { sub(/false/, "true"); hit = 0 } { print }' "$REG/index/utils" > "$tmp/idx" && mv "$tmp/idx" "$REG/index/utils"
run "build does not change a satisfied lock" 0 seto_in reg_app build --locked
run "update skips yanked releases" 0 seto_in reg_app update
filehas "update: older release" reg_app/seto.lock 'version = "1.0.0"'
run "update unknown package" fail seto_in reg_app update nothere
# fresh resolution never picks a yanked release
rm reg_app/seto.lock
run "relock without the yanked release" 0 seto_in reg_app build
filelacks "yanked release is not locked" reg_app/seto.lock 'version = "1.1.0"'
# checksums
rm -rf "$SETO_HOME/pkg"
printf 'tampered' >> "$REG/packages/mathx-1.0.0.tar.gz"
run "tampered package is rejected" fail seto_in reg_app fetch
has "checksum mismatch" "checksum mismatch"
missing "nothing is installed from a bad package" "$SETO_HOME/pkg/mathx-1.0.0"
run "build rejects it too" fail seto_in reg_app build
head -c -8 "$REG/packages/mathx-1.0.0.tar.gz" > "$tmp/fixed" && cp "$tmp/fixed" "$REG/packages/mathx-1.0.0.tar.gz"
run "restored package verifies" 0 seto_in reg_app fetch
has "fetch reports" "Fetched"

echo "== registry from config.toml and flags"
unset SETO_REGISTRY
mkdir -p noreg/src && printf '[package]\nname = "noreg"\nversion = "0.1.0"\n' > noreg/seto.toml
run "no registry configured" fail seto_in noreg add solo@1.0
has "registry hint" "no registry is configured"
printf 'registry = "%s"\n' "$REG" > "$SETO_HOME/config.toml"
run "config.toml registry" 0 seto_in reg_app fetch
rm "$SETO_HOME/config.toml"
run "--registry flag" 0 "$S" search util --registry "$REG"
export SETO_REGISTRY=$REG

echo "== git dependencies"
mkpkg gitlib gl 0.5.0
(cd gitlib && git init -q && git add . && git -c user.email=t@t -c user.name=t commit -q -m one && git tag v1)
mkdir -p gapp/src && printf '[package]\nname = "gapp"\nversion = "0.1.0"\n\n[dependencies]\ngl = { git = "%s", tag = "v1" }\n' "$tmp/gitlib" > gapp/seto.toml
echo 'print("x")' > gapp/src/main.seto
: > "$FAKE_SETOC_LOG"
run "build with a git dependency" 0 seto_in gapp build
filehas "lock: git source with commit" gapp/seto.lock "source = \"git+$tmp/gitlib?tag=v1#"
filehas "setoc gets the checkout" "$FAKE_SETOC_LOG" "--package gl=$SETO_HOME/git/checkouts/"
run "tree shows the git source" 0 seto_in gapp tree
has "tree: git" "gl v0.5.0 (git"
# a new commit on the default branch does not change a locked tag build
(cd gitlib && sed -i 's/0.5.0/0.6.0/' seto.toml && git -c user.email=t@t -c user.name=t commit -q -am two)
run "locked git dependency stays put" 0 seto_in gapp build --locked
mkdir -p gapp2/src && printf '[package]\nname = "gapp2"\nversion = "0.1.0"\n' > gapp2/seto.toml
echo 'print("x")' > gapp2/src/main.seto
run "add --git" 0 seto_in gapp2 add gl --git "$tmp/gitlib" --tag v1
filehas "add --git: manifest" gapp2/seto.toml "gl = { git = \"$tmp/gitlib\", tag = \"v1\" }"
run "a missing tag is an error" fail seto_in gapp2 add gl --git "$tmp/gitlib" --tag nope
mkdir -p gapp3/src && printf '[package]\nname = "gapp3"\nversion = "0.1.0"\n\n[dependencies]\ngl = { git = "%s" }\n' "$tmp/gitlib" > gapp3/seto.toml
echo 'print("x")' > gapp3/src/main.seto
run "default branch" 0 seto_in gapp3 build
filehas "default branch gets the newest commit" gapp3/seto.lock 'version = "0.6.0"'

echo "== tests, install"
mkdir -p mylib/tests && printf 'from mylib import add\nprint(add(1, 2))\n' > mylib/tests/second.seto
: > "$FAKE_SETOC_LOG"
run "test" 0 seto_in mylib test
has "test: passes" "test tests/basic.seto ... ok"
has "test: summary" "test result: ok. 2 passed; 0 failed"
filehas "tests see the library" "$FAKE_SETOC_LOG" "--package mylib=$tmp/mylib"
run "test filter" 0 seto_in mylib test second
lacks "filter excludes other tests" "basic.seto"
FAKE_SETOC_RUNFAIL='*second.seto' run "a failing test fails the command" fail seto_in mylib test
has "failure is named" "test tests/second.seto ... FAILED"
has "failure summary" "1 failed"
FAKE_SETOC_FAIL='*basic.seto' run "a test that does not compile fails" fail seto_in mylib test
has "compile failure" "does not compile"
mkpkg devd devd 1.0.0
mkdir -p withdev/src withdev/tests
printf '[package]\nname = "withdev"\nversion = "0.1.0"\n\n[dev-dependencies]\ndevd = { path = "../devd" }\n' > withdev/seto.toml
echo 'print("x")' > withdev/src/main.seto; echo 'print("t")' > withdev/tests/t.seto
: > "$FAKE_SETOC_LOG"
run "build ignores dev-dependencies" 0 seto_in withdev build
filelacks "dev dependency not passed to build" "$FAKE_SETOC_LOG" "devd="
run "test uses dev-dependencies" 0 seto_in withdev test
filehas "dev dependency passed to tests" "$FAKE_SETOC_LOG" "--package devd=$tmp/devd"
run "install" 0 seto_in hello install
exists "install: binary" "$SETO_HOME/bin/hello"
run "install needs a program" fail seto_in mylib install

echo "== parallel builds, tests and downloads"
# peak <prefix>: the most compiler runs seen at the same moment (the fake setoc counts them)
peak() { sort -n "$1.counts" 2>/dev/null | tail -1; }
mkpkg par par 0.1.0
mkdir -p par/tests
for i in 01 02 03 04 05 06 07 08 09 10 11 12; do printf 'from par import par_value\nprint(par_value())\n' > par/tests/t$i.seto; done
rm -f "$tmp"/peak*
export FAKE_SETOC_SLEEP=0.3

FAKE_SETOC_PEAK=$tmp/peak_j1 run "test -j1" 0 seto_in par test -j1
seq_out=$out
has "test -j1: summary" "test result: ok. 12 passed; 0 failed"
[ "$(peak "$tmp/peak_j1")" = 1 ] && pass "-j1 runs one compile at a time" || bad "-j1 overlapped" "peak $(peak "$tmp/peak_j1")"
FAKE_SETOC_PEAK=$tmp/peak_env SETO_JOBS=1 run "SETO_JOBS=1" 0 seto_in par test
[ "$(peak "$tmp/peak_env")" = 1 ] && pass "SETO_JOBS=1 is sequential" || bad "SETO_JOBS=1 overlapped" "peak $(peak "$tmp/peak_env")"
FAKE_SETOC_PEAK=$tmp/peak_j4 run "test -j4" 0 seto_in par test -j4
par_out=$out
p4=$(peak "$tmp/peak_j4")
{ [ "${p4:-0}" -ge 2 ] && [ "${p4:-0}" -le 4 ]; } && pass "-j4 overlaps compiles (peak $p4, at most 4)" || bad "-j4 peak out of range" "peak $p4"
[ "$par_out" = "$seq_out" ] && pass "test output is identical for -j1 and -j4" || bad "test output differs between -j1 and -j4" "$(diff <(echo "$seq_out") <(echo "$par_out"))"
printf '%s\n' "$par_out" | grep '^test tests/' | sort -c && pass "test lines come in test order" || bad "test lines are out of order" "$par_out"
FAKE_SETOC_PEAK=$tmp/peak_j3 run "test -j3 (attached)" 0 seto_in par test -j3
[ "$(peak "$tmp/peak_j3")" -le 3 ] && pass "-j3 stays within three" || bad "-j3 ran more than three" "peak $(peak "$tmp/peak_j3")"
run "test --jobs 2" 0 seto_in par test --jobs 2 t0
has "test --jobs: filter" "test result: ok. 9 passed"

FAKE_SETOC_RUNFAIL='*t05.seto' run "a failing test in parallel" fail seto_in par test -j6
has "parallel failure is named" "test tests/t05.seto ... FAILED"
has "parallel failure summary" "11 passed; 1 failed"
FAKE_SETOC_FAIL='*t03.seto' FAKE_SETOC_RUNFAIL='*t09.seto' run "several failures in parallel" fail seto_in par test -j6
has "compile failure listed" "test tests/t03.seto ... FAILED (does not compile)"
has "run failure listed" "test tests/t09.seto ... FAILED (exit status 1)"
has "two failures counted" "10 passed; 2 failed"
run "-j 0 is rejected" fail seto_in par test -j0
has "-j 0 message" "invalid number of jobs"
run "-j with text is rejected" fail seto_in par test --jobs many
SETO_JOBS=lots run "a bad SETO_JOBS is rejected" fail seto_in par build
has "SETO_JOBS message" "invalid number of jobs"

# the library and the program of one package compile at the same time, and the library's errors come first
mkpkg libbin libbin 0.1.0
mkdir -p libbin/src && echo 'print("x")' > libbin/src/main.seto
FAKE_SETOC_PEAK=$tmp/peak_b2 run "build compiles the library and the program together" 0 seto_in libbin build -j2
[ "$(peak "$tmp/peak_b2")" = 2 ] && pass "the library and the program overlap" || bad "no overlap while building" "peak $(peak "$tmp/peak_b2")"
FAKE_SETOC_PEAK=$tmp/peak_b1 run "build -j1" 0 seto_in libbin build -j1
[ "$(peak "$tmp/peak_b1")" = 1 ] && pass "build -j1 compiles one at a time" || bad "build -j1 overlapped" "peak $(peak "$tmp/peak_b1")"
FAKE_SETOC_FAIL='*' run "both fail: the library's message is shown" fail seto_in libbin build -j2
has "library error first" "libcheck"
lacks "program error is not shown as well" "main.seto"
FAKE_SETOC_FAIL='*main.seto' run "only the program fails" fail seto_in libbin build -j2
has "program error" "main.seto"
unset FAKE_SETOC_SLEEP

# many dependencies from a registry: fetched in parallel, the same files whatever the job count
mkdir -p many_reg && MREG=$tmp/many_reg
deps=""
for i in $(seq -w 1 30); do
    mkpkg pk/many$i many$i 1.0.0
    head -c 200000 /dev/urandom | od -An -tx1 > pk/many$i/src/data.txt
    SETO_REGISTRY=$MREG run "publish many$i" 0 seto_in pk/many$i publish || break
    deps="${deps}many$i = \"1.0\"\n"
done
mkdir -p many_app/src && printf '[package]\nname = "many_app"\nversion = "0.1.0"\n\n[dependencies]\n%b' "$deps" > many_app/seto.toml
echo 'print("x")' > many_app/src/main.seto
treehash() { (cd "$SETO_HOME/pkg" && find . -type f | sort | xargs sha256sum | sha256sum); }
export SETO_REGISTRY=$MREG
rm -rf "$SETO_HOME/pkg"
run "resolve 30 dependencies" 0 seto_in many_app fetch -j1
has "fetched all 30" "Fetched 30 packages"
h1=$(treehash)
rm -rf "$SETO_HOME/pkg"
run "fetch 30 dependencies with -j8" 0 seto_in many_app fetch -j8 --locked
has "fetched all 30 in parallel" "Fetched 30 packages"
[ "$(treehash)" = "$h1" ] && pass "the unpacked packages are the same for -j1 and -j8" || bad "package files differ between -j1 and -j8" ""
ls "$SETO_HOME/pkg" | grep -c '^many' | grep -qx 30 && pass "all 30 packages are unpacked" || bad "missing packages" "$(ls "$SETO_HOME/pkg")"
ls "$SETO_HOME/pkg" | grep -q '^\.tmp' && bad "temporary directories left behind" "$(ls -a "$SETO_HOME/pkg")" || pass "no temporary directories left behind"
: > "$FAKE_SETOC_LOG"
rm -rf "$SETO_HOME/pkg"
run "build with 30 dependencies" 0 seto_in many_app build -j8
[ "$(grep -o -- '--package many' "$FAKE_SETOC_LOG" | wc -l)" -ge 30 ] && pass "setoc gets all 30 packages" || bad "setoc did not get all 30 packages" "$(head -c 400 "$FAKE_SETOC_LOG")"
export SETO_REGISTRY=$REG

echo "== real compiler"
if "$REAL_SETOC" --help 2>&1 | grep -q -- '--package'; then
    export SETOC=$REAL_SETOC
    mkpkg real_shapes shapes 0.1.0
    printf 'def area(w: i64, h: i64) -> i64:\n    return w * h\n' > real_shapes/src/lib.seto
    mkdir -p real_app/src real_app/tests
    printf '[package]\nname = "real_app"\nversion = "0.1.0"\n\n[dependencies]\nshapes = { path = "../real_shapes" }\n' > real_app/seto.toml
    printf 'from shapes import area\nprint(area(3, 4))\n' > real_app/src/main.seto
    printf 'from shapes import area\nif area(2, 3) != 6:\n    exit(1)\n' > real_app/tests/area.seto
    run "real: run" 0 seto_in real_app run
    has "real: output" "12"
    run "real: test" 0 seto_in real_app test
    has "real: test result" "1 passed"
    printf 'from shapes import area\nif area(2, 3) != 7:\n    exit(1)\n' > real_app/tests/area.seto
    run "real: a failing test" fail seto_in real_app test
    run "real: check" 0 seto_in real_app check
else
    echo "skip  real compiler: setoc has no --package option yet"
fi

echo
if [ $fails = 0 ]; then echo "all package manager tests passed"; else echo "$fails check(s) failed"; fi
exit $((fails > 0))
