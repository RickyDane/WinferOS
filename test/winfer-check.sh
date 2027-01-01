#!/bin/bash
# Checks that winfer-check finds what the project's own commands find, in small projects of the usual layouts.
# Needs Node, npm, git, Rust, Go and Python; downloads TypeScript, three times, pytest, ruff and mypy.
set -euo pipefail
check="$(cd "$(dirname "$0")/.." && pwd)/os/rootfs/usr/local/bin/winfer-check"
lib="$(cd "$(dirname "$0")/.." && pwd)/os/rootfs/usr/local/lib/winfer-os/check-languages.js"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export XDG_CACHE_HOME="$work/cache" npm_config_fund=false npm_config_audit=false
mkdir "$work/tools" "$work/tools6" "$work/native"
(cd "$work/tools" && npm init -y >/dev/null && npm install --silent typescript@5.9)
(cd "$work/tools6" && npm init -y >/dev/null && npm install --silent typescript@6.0)
(cd "$work/native" && npm init -y >/dev/null && npm install --silent typescript@7.1.2)
export WINFER_TSC=/none # the project's own TypeScript alone, up to the part about the native one

project() { # <name> <scripts as JSON>: an empty one, and goes there
  mkdir -p "$work/$1/src"
  cd "$work/$1"
  ln -s "$work/tools/node_modules" node_modules
  printf '{"name":"x","scripts":%s,"devDependencies":{"typescript":"5"}}\n' "$2" > package.json
  printf 'node_modules\ndist\n' > .gitignore
  git init -q .
}
commit() { git add -A && git -c user.name=t -c user.email=t@t commit -qm 1; }
expect() { # <exit code> <text in the output> <what> [options instead of --all]
  local got=0
  # shellcheck disable=SC2086
  out="$("$check" ${4---all} 2>&1)" || got=$?
  if [ "$got" = "$1" ] && grep -qF -- "$2" <<< "$out"; then echo "ok      $3"; else echo "FAILED  $3 (exit code $got): $out"; exit 1; fi
}

project vite '{"build":"tsc -b && vite build"}'
echo '{"files":[],"references":[{"path":"./tsconfig.app.json"},{"path":"./tsconfig.node.json"}]}' > tsconfig.json
echo '{"compilerOptions":{"noEmit":true,"strict":true},"include":["src"]}' > tsconfig.app.json
echo '{"compilerOptions":{"noEmit":true,"strict":true},"include":["vite.config.ts"]}' > tsconfig.node.json
echo 'export const a: number = 1' > src/a.ts
echo 'export default {}' > vite.config.ts
expect 0 "ok     types" "a configuration that only lists others passes"
echo 'export const a: number = "wrong"' > src/a.ts
expect 1 TS2322 "and its projects' errors are found"

project chain '{"typecheck":"tsc -p one.json --noEmit && tsc -p two.json --noEmit"}'
echo '{"files":["src/one.ts"]}' > one.json
echo '{"files":["src/two.ts"]}' > two.json
echo 'export const a: number = 1' > src/one.ts
echo 'export const a: number = "wrong"' > src/two.ts
expect 1 "src/two.ts" "each tsc of a script runs"

project other '{"typecheck":"node check.js"}'
echo '{}' > tsconfig.json
echo 'export const a = 1' > src/a.ts
echo 'console.log("own check"); process.exit(1)' > check.js
expect 1 "own check" "a type check that isn't tsc runs as it is"

project linked '{}'
mkdir lib app
echo '{"files":[],"references":[{"path":"./lib"},{"path":"./app"}]}' > tsconfig.json
echo '{"compilerOptions":{"composite":true,"outDir":"../dist/lib","rootDir":"."}}' > lib/tsconfig.json
echo '{"compilerOptions":{"composite":true,"outDir":"../dist/app","rootDir":"."},"references":[{"path":"../lib"}]}' > app/tsconfig.json
echo 'export const x = 1' > lib/index.ts
echo 'import { x } from "../lib/index"; export const y: string = x' > app/index.ts
expect 2 "need each other's output" "projects that can only be built aren't called checked"
echo '{"name":"x","scripts":{"build":"tsc -b"},"devDependencies":{"typescript":"5"}}' > package.json
expect 1 TS2322 "unless the project says how to build them"

project emits '{"build":"tsc"}'
echo '{"compilerOptions":{"incremental":true,"outDir":"dist","rootDir":"src"},"include":["src"]}' > tsconfig.json
echo 'export const a = 1' > src/a.ts
echo 'export const b = 1' > src/b.ts
commit
npm run --silent build
"$check" --all >/dev/null
git worktree add -q ../emits2
cd ../emits2
ln -s "$work/tools/node_modules" node_modules
echo 'export const b = 2' > src/b.ts
"$check" >/dev/null
npm run --silent build
if [ -e dist/a.js ] && [ -e dist/b.js ]; then echo "ok      a build in a new worktree writes every file"; else echo "FAILED  the build left out files: $(ls dist)"; exit 1; fi

lacks() { ! grep -qF -- "$1" <<< "$out" || { echo "FAILED  $2: $out"; exit 1; }; echo "ok      $2"; }

# --- The native TypeScript ---

WINFER_TSC="$(find "$work/native/node_modules/@typescript" -path '*linux*/lib/tsc' | head -n 1)"
[ -x "$WINFER_TSC" ] || { echo "FAILED  no native TypeScript came with npm"; exit 1; }
project older '{"typecheck":"tsc --noEmit"}'
echo '{"compilerOptions":{"strict":true},"include":["src"]}' > tsconfig.json
echo 'export const a: number = 1' > src/a.ts
"$check" --all >/dev/null
expect 0 "ok     types" "a project on TypeScript 5 passes"
lacks "native TypeScript" "by its own compiler, as the native one takes more"
project compared '{"typecheck":"tsc --noEmit"}'
ln -sfn "$work/tools6/node_modules" node_modules
echo '{"compilerOptions":{"strict":true},"include":["src"]}' > tsconfig.json
echo 'export const a: number = 1' > src/a.ts
expect 0 "ok     types" "the first check compares both compilers"
lacks "native TypeScript" "and answers with the project's own"
expect 0 "by the native TypeScript" "the next one is the native compiler's"
echo 'export const a: number = "wrong"' > src/a.ts
expect 1 TS2322 "which finds an error"
expect 1 TS2322 "and finds it again"
expect 1 TS2322 "as does the project's own with --exact" "--all --exact"
export WINFER_TSC=/none

# --- The project's own scripts ---

project scripts '{"lint":"eslint -c ci.js src","format":"prettier -c src"}'
rm node_modules && mkdir -p node_modules/.bin
for t in eslint prettier; do printf '#!/bin/sh\necho "$0 $*" >> "%s/calls"\n' "$PWD" > node_modules/.bin/$t; done
chmod +x node_modules/.bin/*
expect 0 "ok     lint" "--fix with the project's scripts" "--all --fix"
grep -q 'eslint -c ci.js src --fix$' calls && grep -q 'prettier -c src$' calls || { echo "FAILED  called: $(cat calls)"; exit 1; }
echo "ok      keeps eslint's configuration"

project slow '{"test":"sleep 321"}'
"$check" --all > /dev/null 2>&1 & pid=$!
for _ in $(seq 100); do pgrep -f 'sleep 321' > /dev/null && break; sleep 0.1; done
kill "$pid"; wait "$pid" || true
for _ in $(seq 30); do pgrep -f 'sleep 321' > /dev/null || break; sleep 0.1; done
if pgrep -f 'sleep 321' > /dev/null; then pkill -f 'sleep 321'; echo "FAILED  the tests go on after winfer-check was ended"; exit 1; fi
echo "ok      ending it ends the tests"

# --- Rust ---

mkdir -p "$work/rust"/{a,b,c}/src && cd "$work/rust" && git init -q .
printf '[workspace]\nmembers = ["a", "b", "c"]\nresolver = "2"\n' > Cargo.toml
for p in a b c; do printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n' $p > $p/Cargo.toml; done
printf '\n[dependencies]\na = { path = "../a" }\n' >> b/Cargo.toml
echo target > .gitignore
printf 'pub fn one() -> u32 {\n    1\n}\n\n#[test]\nfn is_one() {\n    assert_eq!(one(), 1);\n}\n' > a/src/lib.rs
printf 'pub fn two() -> u32 {\n    a::one() + 1\n}\n\n#[test]\nfn is_two() {\n    assert_eq!(two(), 2);\n}\n' > b/src/lib.rs
printf 'pub fn three()->u32 { 3 }\n' > c/src/lib.rs
cargo generate-lockfile --quiet
commit
echo '// changed' >> a/src/lib.rs
expect 0 "2 passed" "Rust: the tests of the changed package and of what uses it run" ""
lacks "-p c" "and nothing of packages that don't use it"
lacks "cargo fmt" "and no formatter that the project doesn't use"
sed -i 's/one() -> u32/one() -> u64/' a/src/lib.rs
expect 1 E0308 "what no longer fits in a package that uses it is found" ""
git checkout -q . && touch rustfmt.toml
echo 'pub fn  x() {}' >> a/src/lib.rs
expect 1 "FAILED format" "a project with formatting rules has them checked" ""
expect 0 "ok     format" "and --fix sees to them" --fix
[ "$(tail -n 1 a/src/lib.rs)" = 'pub fn x() {}' ] || { echo "FAILED  a/src/lib.rs isn't formatted"; exit 1; }
sed -i 's/^    1$/    2/' a/src/lib.rs
expect 1 "left: 2" "a failing test is shown" ""
sed -i 's/one(), 1)/one(), 2)/' a/src/lib.rs
expect 1 "left: 3" "also one of a package that uses the change" ""

mkdir -p "$work/rust2"/{src,.github/workflows} && cd "$work/rust2" && git init -q .
printf '[package]\nname = "d"\nversion = "0.1.0"\nedition = "2021"\n\n[features]\nmore = []\n' > Cargo.toml
echo target > .gitignore
printf 'pub fn one() -> u32 {\n    1\n}\n' > src/lib.rs
cargo generate-lockfile --quiet
printf 'jobs:\n  a:\n    steps:\n      - name: Run cargo clippy\n        run: cargo clippy --all-targets -- -D warnings\n      - run: cargo test --all-features\n' > .github/workflows/ci.yml
printf '# cargo clippy is run in CI\nfix:\n    cargo clippy --fix --allow-dirty --allow-staged\n' > justfile
commit
printf 'pub fn one() -> u32 {\n    return 1;\n}\n' > src/lib.rs
expect 1 needless_return "the linter is called as in CI, not as its title or a comment says" ""
grep -q 'return 1;' src/lib.rs || { echo "FAILED  a check without --fix changed the code"; exit 1; }
printf 'pub fn one() -> u32 {\n    1\n}\n\n#[cfg(feature = "more")]\n#[test]\nfn more() {\n    assert_eq!(one(), 5);\n}\n' > src/lib.rs
expect 1 "right: 5" "tests run with the features that CI has" ""
printf 'env:\n  RUSTFLAGS: "-Dwarnings"\njobs:\n  a:\n    steps:\n      - run: cargo test\n' > .github/workflows/ci.yml
rm justfile
printf 'pub fn one() -> u32 {\n    1\n}\n\nfn unused() {}\n' > src/lib.rs
expect 1 "warnings are denied" "warnings fail where they do in CI" ""
printf 'jobs:\n  a:\n    steps:\n      - run: cargo +nightly-2020-01-01 fmt --check\n' > .github/workflows/ci.yml
expect 0 "not checked: format" "a formatter that isn't here is named" ""
lacks "running them again" "and the result isn't called the project's"

# --- Go ---

mkdir -p "$work/go"/{one,two} && cd "$work/go" && git init -q .
printf 'module example.org/x\n\ngo 1.21\n' > go.mod
printf 'package one\n\nfunc One() int { return 1 }\n' > one/one.go
printf 'package two\n\nimport "example.org/x/one"\n\nfunc Two() int { return one.One() + 1 }\n' > two/two.go
printf 'package two\n\nimport "testing"\n\nfunc TestTwo(t *testing.T) {\n\tif Two() != 2 {\n\t\tt.Fatal("not two")\n\t}\n}\n' > two/two_test.go
commit
printf 'func  Other() {}\n' >> one/one.go
expect 1 "not formatted (gofmt): one/one.go" "Go: formatting is checked" ""
expect 0 "ok     tests" "and fixed" --fix
sed -i 's/return 1/return 3/' one/one.go
expect 1 "not two" "a test of a package that uses the changed one fails" ""

mkdir -p "$work/go2"/{lib/vendor/v,app} && cd "$work/go2" && git init -q .
printf 'go 1.21\n\nuse (\n\t./app\n\t./lib\n)\n' > go.work
printf 'module example.org/lib\n\ngo 1.21\n' > lib/go.mod
printf 'module example.org/app\n\ngo 1.21\n\nrequire example.org/lib v0.0.0\n' > app/go.mod
printf 'package lib\n\nfunc One() int { return 1 }\n' > lib/lib.go
printf 'package app\n\nimport (\n\t"testing"\n\n\t"example.org/lib"\n)\n\nfunc TestOne(t *testing.T) {\n\tif lib.One() != 1 {\n\t\tt.Fatal("not one")\n\t}\n}\n' > app/app_test.go
commit
sed -i 's/return 1/return 3/' lib/lib.go
expect 1 "not one" "also one of another module in go.work" ""
sed -i 's/return 3/return 1 + 0/' lib/lib.go
printf 'package v\nfunc  V() {}\n' > lib/vendor/v/v.go
if ! command -v golangci-lint > /dev/null; then
  touch .golangci.yml
  expect 0 "not checked: lint in lib (golangci-lint is set up here" "a linter that isn't installed is named" --fix
fi
grep -q 'func  V' lib/vendor/v/v.go || { echo "FAILED  --fix changed somebody else's code in vendor"; exit 1; }

# --- Python ---

mkdir -p "$work/python"/{src/pkg,tests} && cd "$work/python" && git init -q .
python3 -m venv .venv && .venv/bin/pip install --quiet --disable-pip-version-check pytest ruff
printf '[project]\nname = "pkg"\nversion = "1"\n[tool.pytest.ini_options]\npythonpath = ["src"]\n[tool.ruff]\n' > pyproject.toml
printf '.venv\n__pycache__\n' > .gitignore
touch src/pkg/__init__.py
echo 'ONE = 1' > src/pkg/one.py
printf 'from .one import ONE\n\nTWO = ONE + 1\n' > src/pkg/two.py
echo 'THREE = 3' > src/pkg/three.py
printf 'from pkg.two import TWO\n\n\ndef test_two():\n    assert TWO == 2\n' > tests/test_two.py
printf 'from pkg import three\n\n\ndef test_three():\n    assert three.THREE == 3\n' > tests/test_three.py
commit
echo 'ONE = 2' > src/pkg/one.py
expect 1 "assert 3 == 2" "Python: a test that reaches the change through another file fails" ""
lacks test_three "and only those that reach it run"
printf 'import os\n\nONE = 1\n' > src/pkg/one.py
expect 1 F401 "the linter the project uses runs" ""
expect 0 "1 passed" "and fixes" --fix
expect 0 "2 passed" "all tests run with --all"
printf '\nimport os\n' >> src/pkg/three.py
printf 'extend-exclude = ["src/pkg/three.py"]\n' >> pyproject.toml
expect 0 "ok     lint" "a file that the linter's settings leave out" --fix
grep -q 'import os' src/pkg/three.py || { echo "FAILED  --fix changed a file that the settings leave out"; exit 1; }
echo "ok      stays as it is"

mkdir -p "$work/python2"/{pkg,shop,tests} && cd "$work/python2" && git init -q .
ln -s ../python/.venv .venv && .venv/bin/pip install --quiet --disable-pip-version-check mypy
printf '[project]\nname = "pkg"\nversion = "1"\n[tool.pytest.ini_options]\npython_files = ["tests.py", "test_*.py"]\n[tool.mypy]\n' > pyproject.toml
printf 'test:\n\tpython -m pytest\ntypes:\n\tmypy pkg\n' > Makefile
printf '.venv\n__pycache__\n.mypy_cache\n' > .gitignore
touch pkg/__init__.py shop/__init__.py
printf 'def f(x: str) -> str:\n    return x\n' > pkg/one.py
printf 'from pkg.one import f\n\nG: str = f("a")\n' > pkg/two.py
printf 'PRICE = 1\n' > shop/models.py
printf 'from shop.models import PRICE\n\n\ndef test_price():\n    assert PRICE == 1\n' > shop/tests.py
printf 'def help_me():\n    return 1\n' > tests/test_utils.py
printf 'from pkg.two import G\n\n\ndef test_g():\n    assert G == "a"\n' > tests/test_two.py
commit
echo 'PRICE = 2' > shop/models.py
expect 1 "assert 2 == 1" "tests in files that the settings name" ""
git checkout -q .
printf 'def f(x: int) -> str:\n    return str(x)\n' > pkg/one.py
expect 1 arg-type "types are checked where the changed file is used" ""
git checkout -q .
printf 'def help_me():\n    return 2\n' > tests/test_utils.py
expect 0 "ok     tests" "a changed file without tests in it doesn't fail" ""
git checkout -q . && git mv pkg/one.py pkg/uno.py
expect 1 "No module named 'pkg.one'" "what used a renamed file fails" ""
git reset -q --hard && rm .venv && touch pkg/one.py && echo '# changed' >> pkg/one.py
if ! command -v pytest > /dev/null; then expect 2 "not checked: tests (the project uses pytest" "without pytest it doesn't say that all is well" ""; fi

# --- Python without pytest: unittest runs what pytest would, and says why not for the rest ---

if command -v pytest > /dev/null; then echo "skipped unittest checks: pytest is on PATH"; else
mkdir -p "$work/plain"/{pkg,tests} && cd "$work/plain" && git init -q .
printf '[project]\nname = "plain"\nversion = "1"\n' > pyproject.toml
printf '.venv\n__pycache__\nignored_test.py\n' > .gitignore
touch pkg/__init__.py tests/__init__.py
echo 'ONE = 1' > pkg/one.py
echo 'TWO = 2' > pkg/two.py
printf 'import unittest\n\nfrom pkg.one import ONE\n\n\nclass OneTest(unittest.TestCase):\n    def test_one(self):\n        self.assertEqual(ONE, 1)\n' > tests/test_one.py
printf 'import unittest\n\nfrom pkg.two import TWO\n\n\nclass TwoTest(unittest.TestCase):\n    def test_two(self):\n        self.assertEqual(TWO, 2)\n' > tests/test_two.py
commit
echo '# changed' >> pkg/one.py
expect 0 "ok     tests" "a project of plain unittest tests passes without pytest" --all
grep -qF "(all: 2 tests)" <<< "$out" || { echo "FAILED  not both tests counted: $out"; exit 1; }
echo "ok      and both are counted"
commit
echo '# changed' >> pkg/two.py
expect 0 "tests.test_two" "a change runs the tests that reach it, without pytest" ""
lacks "test_one" "and not the others"
commit
echo 'ONE = 2' > pkg/one.py
expect 1 "FAILED tests" "a failing test is found without pytest" ""
echo 'ONE = 1' > pkg/one.py && commit
printf 'import pytest\n\nfrom pkg.one import ONE\n\n\ndef test_pytest():\n    assert ONE\n' > tests/test_pytest.py
echo '# changed' >> pkg/one.py
expect 2 "not checked: tests (tests/test_pytest.py imports pytest" "a test that imports pytest keeps the tests that reach it unchecked" ""
lacks "ok     tests" "and the others are not called ok in its place"
expect 2 "not checked: tests (tests/test_pytest.py imports pytest" "with --all, too" --all
rm tests/test_pytest.py
printf 'def test_loose():\n    assert True\n' > tests/test_loose.py
expect 2 "not checked: tests (tests/test_loose.py test_loose is a test-named function" "a test function that unittest wouldn't run is not passed over" --all
rm tests/test_loose.py
printf 'import unittest\n\n\nclass T(unittest.TestCase):\n    def test_t(self):\n        pass\n' > ignored_test.py
expect 2 "not checked: tests (ignored_test.py isn't in git's list" "a test file that git ignores is not passed over" --all
rm ignored_test.py

mkdir -p "$work/judged"/{pkg,tests} && cd "$work/judged" && git init -q .
printf '[project]\nname = "judged"\nversion = "1"\n' > pyproject.toml
printf '.venv\n__pycache__\n' > .gitignore
touch pkg/__init__.py tests/__init__.py && echo 'ONE = 1' > pkg/one.py
printf 'import unittest\n\nfrom pkg.one import ONE\n\n\nclass MyTestCase:\n    pass\n\n\nclass TestFake(MyTestCase):\n    def test_fake(self):\n        assert ONE == 2\n\n\nclass TestReal(unittest.TestCase):\n    def test_real(self):\n        self.assertEqual(ONE, 1)\n' > tests/test_fake.py
commit
echo '# changed' >> pkg/one.py
expect 2 "not checked: tests (tests/test_fake.py TestFake is a test-named class that is not a TestCase" "a class named Test that isn't a TestCase is not passed over" --all
printf 'import unittest\n\nfrom pkg.one import ONE\n\ntest_x = lambda: 1 / 0\n\n\nclass TestReal(unittest.TestCase):\n    def test_real(self):\n        self.assertEqual(ONE, 1)\n' > tests/test_fake.py
expect 2 "not checked: tests (tests/test_fake.py test_x is a test-named function" "a test function bound by assignment is not passed over" --all
printf 'import unittest\n\nprint("noise on import")\n\nfrom pkg.one import ONE\n\n\nclass TestReal(unittest.TestCase):\n    def test_real(self):\n        self.assertEqual(ONE, 1)\n' > tests/test_fake.py
expect 0 "ok     tests" "what a module prints on import is no reason" --all
rm tests/test_fake.py && commit
printf 'import time\nimport unittest\n\ntime.sleep(100)\n\n\nclass TestHang(unittest.TestCase):\n    def test_hang(self):\n        pass\n' > tests/test_hang.py
echo '# changed' >> pkg/one.py
expect 2 "not checked: tests (importing the tests took too long)" "a test file that hangs on import is not checked after a few seconds" --all
printf 'import time\nimport unittest\n\ntime.sleep(100)\n\n\nclass TestHang(unittest.TestCase):\n    def test_hang(self):\n        pass\n' > tests/test_hang.py
start=$SECONDS
"$check" --all > /dev/null 2>&1 & pid=$!
for _ in $(seq 100); do pgrep -f winfer-probe > /dev/null && break; sleep 0.1; done
kill -TERM "$pid"; code=0; wait "$pid" || code=$?
for _ in $(seq 100); do pgrep -f winfer-probe > /dev/null || break; sleep 0.1; done
if pgrep -f winfer-probe > /dev/null; then pkill -f winfer-probe; echo "FAILED  the import goes on after winfer-check was ended"; exit 1; fi
[ "$code" = 143 ] && [ $((SECONDS - start)) -lt 3 ] || { echo "FAILED  ended with exit code $code after $((SECONDS - start)) s"; exit 1; }
echo "ok      ending it while a test hangs on import ends the import at once"
rm tests/test_hang.py
printf 'import unittest\n\nfrom pkg.one import ONE\n\n\nclass TestReal(unittest.TestCase):\n    def test_real(self):\n        self.assertEqual(ONE, 1)\n' > tests/test_real.py
echo '# changed' >> pkg/one.py
PYTEST_ADDOPTS=-q expect 2 "not checked: tests (pytest is set up in the environment" "pytest settings in the environment are not passed over" --all
mkdir -p tests/scratch && echo 'import pytest' > tests/scratch/conftest.py && printf 'tests/scratch/\n' > .gitignore
expect 2 "not checked: tests (pytest is set up in tests/scratch/conftest.py" "a conftest.py that git ignores is not passed over" --all
rm -rf tests/scratch && printf '.venv\n__pycache__\n' > .gitignore
mkdir -p "$work/once"/{pkg,tests,.github/workflows} && cd "$work/once" && git init -q .
printf '[project]\nname = "once"\nversion = "1"\n' > pyproject.toml
printf '.venv\n__pycache__\nimports.log\n' > .gitignore
touch pkg/__init__.py tests/__init__.py && echo 'ONE = 1' > pkg/one.py
printf 'import unittest\n\nwith open("imports.log", "a") as log:\n    log.write("imported\\n")\n\n\nclass TestOnce(unittest.TestCase):\n    def test_one(self):\n        self.assertEqual(1, 1)\n\n    def test_two(self):\n        self.assertEqual(1, 2)\n' > tests/test_once.py
printf 'jobs:\n  version:\n    steps:\n      - run: python -m unittest tests.test_once.TestOnce.test_one\n' > .github/workflows/ci.yml
commit
echo '# changed' >> pkg/one.py
expect 1 "FAILED tests" "a CI line that names one test does not decide what --all runs" --all
[ "$(wc -l < imports.log)" = 1 ] || { echo "FAILED  the module was imported $(wc -l < imports.log) times"; exit 1; }
echo "ok      a module is imported once"
printf 'import os\nimport unittest\n\n\nclass TestOnce(unittest.TestCase):\n    def test_a(self):\n        os._exit(0)\n\n    def test_b(self):\n        self.fail()\n' > tests/test_once.py
expect 1 "A test ended the whole run" "a test that ends the process with 0 is no pass" --all
# Django's command isn't something plain unittest could stand in for.
printf 'import sys\n\nprint("Ran 7 tests in 0.1s")\nsys.exit(sys.argv[1:] != ["test"])\n' > manage.py
printf 'jobs:\n  test:\n    steps:\n      - run: python manage.py test\n' > .github/workflows/ci.yml
expect 0 "python3 manage.py test" "a project's own command for its tests is what runs" --all

mkdir -p "$work/empty"/{pkg,tests} && cd "$work/empty" && git init -q .
printf '[project]\nname = "empty"\nversion = "1"\n' > pyproject.toml
touch pkg/__init__.py tests/__init__.py && echo 'ONE = 1' > pkg/one.py
printf 'class Helper:\n    pass\n' > tests/test_empty.py
commit
echo '# changed' >> pkg/one.py
expect 2 "unittest finds no tests in these files" "no tests run is not a pass" --all

mkdir -p "$work/loose"/tests && cd "$work/loose" && git init -q .
printf '[project]\nname = "loose"\nversion = "1"\n' > pyproject.toml
echo 'ONE = 1' > one.py
echo 'VALUE = 1' > tests/helpers.py
printf 'import unittest\n\nfrom helpers import VALUE\nfrom one import ONE\n\n\nclass T(unittest.TestCase):\n    def test_one(self):\n        self.assertEqual(VALUE + ONE, 2)\n' > tests/test_loose.py
commit
echo '# changed' >> one.py
expect 0 "unittest test_loose" "a folder without __init__.py runs its tests as pytest does" ""
expect 0 "ok     tests" "with the helpers beside them" --all

mkdir -p "$work/twins"/{a,b} && cd "$work/twins" && git init -q .
printf '[project]\nname = "twins"\nversion = "1"\n' > pyproject.toml
for d in a b; do printf 'import unittest\n\n\nclass T(unittest.TestCase):\n    def test_t(self):\n        pass\n' > "$d/test_same.py"; done
commit
expect 2 "two of the test files have the same name" "two test files with one name are not passed over" --all
fi

# --- Side by side ---

mkdir -p "$work/mixed/server" && cd "$work/mixed" && git init -q .
echo '{"name":"x","scripts":{"test":"echo the tests of the page"}}' > package.json
cp -R "$work/go/go.mod" "$work/go/one" server/
commit
echo 'func Broken() int { return "" }' >> server/one/one.go
expect 1 "in server" "a change below a package.json in another language is checked" ""
commit
expect 1 "in server" "and with --all, though nothing changed"
git reset -q --hard HEAD~ && mkdir -p native/src && printf '[package]\nname = "n"\n[package]\n' > native/Cargo.toml && echo > native/src/lib.rs && echo 1 > a.js
expect 1 "duplicate key" "a Cargo.toml that cargo rejects is a failure, though the page's tests pass" ""

mkdir -p "$work/two"/{page/src,server/one} && cd "$work/two" && git init -q .
printf 'module example.org/x\n\ngo 1.21\n' > server/go.mod
printf 'package one\n\nfunc One() int { return 1 }\n' > server/one/one.go
printf 'node_modules\n' > .gitignore
printf '{"scripts":{"typecheck":"tsc --noEmit"},"devDependencies":{"typescript":"5"}}\n' > page/package.json
echo '{}' > page/package-lock.json
echo '{"compilerOptions":{"strict":true},"include":["src"]}' > page/tsconfig.json
echo 'export const a: number = 1' > page/src/a.ts
commit
echo 'export const a: number = "wrong"' > page/src/a.ts
printf '\n// changed\n' >> server/one/one.go
expect 2 "not checked: JavaScript in page (its packages aren't installed: run " "a page beside a server that can't be checked is named" ""
ln -s "$work/tools/node_modules" page/node_modules
expect 1 TS2322 "and checked if it can be" ""
(cd server && expect 1 TS2322 "from the server's folder, too" "")
expect 1 TS2322 "and with --all"

# --- Long output: the start, the names, the end, and a file with all of it ---
assert() { # <what> <condition, on $got and $out>: prints the output if it fails
  if eval "$2"; then echo "ok      $1"; else echo "FAILED  $1 (exit code $got, $(wc -c <<< "$out") characters): $out"; exit 1; fi
}
run_all() { got=0; out="$("$check" --all 2>&1)" || got=$?; }
project limit '{"test":"node fail.js"}'
cat > fail.js <<'JS'
// FAILS tests fail; GIANT adds a 1.2 MB line after the first failure.
const n = Number(process.env.FAILS || 0); let out = ''
for (let i = 1; i <= 300; i++) out += `ok ${i} - passes\n`
for (let i = 1; i <= n; i++) out += `not ok ${300 + i} - handles input ${i}\n  error: expected ${i}\n${'    at handler (node_modules/runner/lib/run.js:1:1)\n'.repeat(6)}`
if (process.env.GIANT) out += `${'x'.repeat(1200000)}\n`
process.stdout.write(`${out}# fail ${n}\n`); process.exitCode = n ? 1 : 0
JS
git -C "$work/limit" add -A && git -C "$work/limit" -c user.name=t -c user.email=t@t commit -qm fail-js
FAILS=1 run_all
assert "a small output comes out as before: no path, no cut" '[ "$got" = 1 ] && grep -qF "not ok 301 - handles input 1" <<< "$out" && ! grep -q "left out\|full output" <<< "$out"'
FAILS=50 run_all
assert "50 failures: the first in full, the others named, the file named" '[ "$got" = 1 ] && grep -qF "not ok 301 - handles input 1" <<< "$out" && grep -qF "not ok 350 - handles input 50" <<< "$out" && grep -q "^full output: " <<< "$out" && [ "${#out}" -lt 12000 ]'
FAILS=1 GIANT=1 run_all
assert "a 1.2 MB line after the first failure: the failure survives, the output is bounded" '[ "$got" = 1 ] && grep -qF "not ok 301 - handles input 1" <<< "$out" && [ "${#out}" -lt 12000 ] && grep -q "^full output: " <<< "$out"'
# shellcheck disable=SC2034 # used by the assertion below
file="$(grep '^full output: ' <<< "$out" | sed 's/^full output: //')"
assert "the file has all of it, private to the user (0600 in a 0700 folder)" 'test -f "$file" && [ "$(wc -c < "$file")" -gt 1200000 ] && [ "$(node -e "console.log((require(\"fs\").statSync(process.argv[1]).mode & 0o777).toString(8))" "$file")" = 600 ] && [ "$(node -e "console.log((require(\"fs\").statSync(require(\"path\").dirname(process.argv[1])).mode & 0o777).toString(8))" "$file")" = 700 ]'
assert "and nothing is left in the project's git status" '[ -z "$(git -C "$work/limit" status --porcelain)" ]'
project types '{"build":"tsc"}'
echo '{"compilerOptions":{"noEmit":true,"strict":true},"include":["src"]}' > tsconfig.json
for i in $(seq 200); do echo "export const a$i: number = 'wrong';" >> src/a.ts; done
run_all
assert "200 type errors: the first in full, the others counted by file, the file named" '[ "$got" = 1 ] && grep -qF "src/a.ts(1,"  <<< "$out" && grep -q "more errors in 1 files" <<< "$out" && grep -q "^full output: " <<< "$out" && [ "${#out}" -lt 12000 ]'
project warn '{"test":"node warn.js"}'
cat > warn.js <<'JS'
for (let i = 1; i <= 300; i++) console.log(`warning: deprecated call ${i}`)
console.log('error: missing thing in src/last.ts(7,3)')
for (let i = 1; i <= 300; i++) console.log(`  note ${i}`)
process.exitCode = 1
JS
run_all
assert "an error after 300 warnings is found and shown" '[ "$got" = 1 ] && grep -qF "error: missing thing in src/last.ts(7,3)" <<< "$out" && grep -q "300 lines left out" <<< "$out"'
cd "$work/limit"
mkdir "$work/kept"
got=0; out="$(TMPDIR="$work/kept" FAILS=0 GIANT=1 "$check" --all 2>&1)" || got=$?
assert "a long output of tests that pass leaves no file" '[ "$got" = 0 ] && [ -z "$(find "$work/kept" -path "*winfer-check-*" -type f)" ]'
mkdir "$work/ro" && chmod 500 "$work/ro"
got=0; out="$(TMPDIR="$work/ro" FAILS=1 GIANT=1 "$check" --all 2>&1)" || got=$?
assert "an unwritable temp folder: the check still works and names no path" '[ "$got" = 1 ] && grep -qF "not ok 301 - handles input 1" <<< "$out" && ! grep -q "full output" <<< "$out"'
chmod 700 "$work/ro"
mkdir -p "$work/planted" && ln -s "$work/planted" "$work/tmp-link" && mkdir "$work/tmp-planted" && ln -s "$work/planted" "$work/tmp-planted/winfer-check-$(id -u)"
got=0; out="$(TMPDIR="$work/tmp-planted" FAILS=1 GIANT=1 "$check" --all 2>&1)" || got=$?
assert "a planted link in the temp folder is not followed: no path, nothing written there" '[ "$got" = 1 ] && ! grep -q "full output" <<< "$out" && [ -z "$(ls -A "$work/planted")" ]'
( cd "$work/limit" && FAILS=50 GIANT=1 "$check" --all > "$work/one.txt" 2>&1 ) &
( cd "$work/limit" && FAILS=50 GIANT=1 "$check" --all > "$work/two.txt" 2>&1 ) &
wait
# shellcheck disable=SC2034 # used by the assertion below
one="$(grep '^full output: ' "$work/one.txt" | sed 's/^full output: //')" two="$(grep '^full output: ' "$work/two.txt" | sed 's/^full output: //')"
assert "two at once: each names its own file, and both files exist" '[ -n "$one" ] && [ -n "$two" ] && [ "$one" != "$two" ] && test -f "$one" && test -f "$two" && grep -q "not ok 301" "$work/one.txt" && grep -q "not ok 301" "$work/two.txt"'

# --- Monorepos: each package's own tests run once; the root's tests only when they are not a placeholder ---
mono() { # <name> <root test script> <packages> [the one that fails]: npm workspaces, one lock file at the root
  local d="$work/$1" i want
  mkdir -p "$d/packages"; cd "$d" || exit 1
  printf '{"name":"root","private":true,"workspaces":["packages/*"],"scripts":{"test":"%s"}}\n' "$2" > package.json
  echo '{"name":"root","lockfileVersion":3,"requires":true,"packages":{"":{"name":"root"}}}' > package-lock.json
  printf 'node_modules\n' > .gitignore
  for i in $(seq "$3"); do
    mkdir -p "packages/p$i"; printf '{"name":"p%s","scripts":{"test":"node test.js"}}\n' "$i" > "packages/p$i/package.json"
    want=$i; [ "$i" = "${4:-0}" ] && want=0
    printf "require('node:assert').equal(%s, %s)\n" "$i" "$want" > "packages/p$i/test.js"
  done
  git init -q . && git add -A && git -c user.name=t -c user.email=t@t commit -qm 1
}
mono placeholder 'true' 3 2
expect 1 "FAILED tests" "a package's own failing tests are run when the root's test script is a placeholder"
expect 1 "(in packages/p2)" "and named by package" 
mono passing 'true' 3
expect 0 "ok     tests in 3 packages" "passing packages are one line, not one line each"
mono delegating 'npm test --workspaces --if-present' 3 2
got=0; out="$("$check" --all 2>&1)" || got=$?; [ "${got}" = 1 ] && grep -qF "(all): npm test --silent" <<< "$out" && ! grep -qF "(in packages/" <<< "$out" && echo "ok      a root that runs every package's tests is not run again per package" || { echo "FAILED  root that covers packages (exit ${got:-0}): $out"; exit 1; }
mono turbo 'turbo run test' 3 2
printf '{"pipeline":{"test":{}}}\n' > turbo.json; mkdir -p node_modules/.bin
printf '#!/bin/sh\nfor d in packages/*; do (cd "$d" && npm test --silent) || exit 1; done\n' > node_modules/.bin/turbo && chmod +x node_modules/.bin/turbo
got=0; out="$("$check" --all 2>&1)" || got=$?; [ "${got}" = 1 ] && grep -qF "(all): npm test" <<< "$out" && ! grep -qF "(in packages/" <<< "$out" && echo "ok      a turbo root with a test pipeline covers the packages" || { echo "FAILED  turbo root (exit ${got:-0}): $out"; exit 1; }
mono unknown 'node run-all.js' 3 2
printf "const { execSync } = require('child_process'); const fs = require('fs')\nfor (const p of fs.readdirSync('packages')) execSync('npm test --silent', { cwd: 'packages/' + p, stdio: 'inherit' })\n" > run-all.js
expect 1 "FAILED tests" "a root whose script can't be read: the root's script runs alone"
got=0; out="$("$check" --all 2>&1)" || got=$?; [ "$got" = 1 ] && ! grep -qF "(in packages/" <<< "$out" && grep -qF "weren't run separately" <<< "$out" && echo "ok      and the packages' own tests are said not to have run separately" || { echo "FAILED  unknown root: the note (exit $got): $out"; exit 1; }
mono unknown-pass "node -e 'process.exit(0)'" 3 2
got=0; out="$("$check" --all 2>&1)" || got=$?; [ "$got" = 0 ] && grep -qF "weren't run separately" <<< "$out" && echo "ok      the note on its own doesn't change the exit code" || { echo "FAILED  note is minor (exit $got): $out"; exit 1; }
mono via-script 'npm run test:all' 3 2
printf '{"name":"root","private":true,"workspaces":["packages/*"],"scripts":{"test":"npm run test:all","test:all":"npm test --workspaces --if-present"}}\n' > package.json; git add -A && git -c user.name=t -c user.email=t@t commit -qm via-script
got=0; out="$("$check" --all 2>&1)" || got=$?; [ "$got" = 1 ] && grep -qF "(all): npm test --silent" <<< "$out" && ! grep -qF "(in packages/" <<< "$out" && ! grep -qF "weren't run" <<< "$out" && echo "ok      a root that runs the packages through another script is followed" || { echo "FAILED  via a script (exit $got): $out"; exit 1; }
mono loop 'npm run test' 3 2
out="$(timeout 20 node -e "const l=require('$lib'); console.log(l.rootTestCoverage(process.cwd()))")" && [ "$out" = unknown ] && echo "ok      a script that names itself is followed once, and not again" || { echo "FAILED  loop: $out"; exit 1; }
mono examples 'true' 2
mkdir -p examples/demo fixtures/bad && printf '{"name":"demo","scripts":{"test":"exit 1"}}\n' > examples/demo/package.json && printf '{"name":"bad","scripts":{"test":"exit 1"}}\n' > fixtures/bad/package.json
printf 'node_modules\n' >> .gitignore; git add -A && git -c user.name=t -c user.email=t@t commit -qm examples
expect 0 "ok     tests in 2 packages" "examples and fixtures with failing tests of their own are not run"
mono placeholder-package 'true' 2
printf '{"name":"p2","scripts":{"test":"echo \\"Error: no test specified\\" && exit 1"}}\n' > packages/p2/package.json; git add -A && git -c user.name=t -c user.email=t@t commit -qm p2
expect 0 "ok     tests" "a package whose test script is npm's placeholder is not run"
mono changed 'true' 3
echo "require('node:assert').equal(2, 0)" > packages/p2/test.js
expect 1 "(in packages/p2)" "a changed package's failing test is found without --all" ""
mono many 'true' 50 25
expect 1 "(in packages/p25)" "50 packages: the failing one is named, the rest are one line" 
expect 1 "ok     tests in 49 packages" "and the 49 that pass are counted in one line"
# A package with a tsconfig.json of its own is checked by its own types, too; the root's script is a placeholder.
mono types 'true' 2
ln -s "$work/tools/node_modules" node_modules
echo '{"compilerOptions":{"noEmit":true,"strict":true},"include":["src"]}' > packages/p2/tsconfig.json
mkdir -p packages/p2/src && echo 'export const a: number = "wrong"' > packages/p2/src/index.ts && printf '{"name":"p2","version":"1.0.0","scripts":{"test":"true"}}\n' > packages/p2/package.json
git add -A && git -c user.name=t -c user.email=t@t commit -qm types
expect 1 "FAILED types" "a package's type errors are found when the root has no type check"
expect 1 "(in packages/p2)" "and named by package"
# A package that depends on a workspace package whose entry point isn't built yet is not checked, and says so.
mono unbuilt 'true' 2
ln -s "$work/tools/node_modules" node_modules
printf '{"name":"p1","main":"./dist/index.js","scripts":{"test":"true"}}\n' > packages/p1/package.json
printf '{"name":"p2","dependencies":{"p1":"*"},"scripts":{"test":"node test.js"}}\n' > packages/p2/package.json
echo "require('node:assert').equal(2, 2)" > packages/p2/test.js; git add -A && git -c user.name=t -c user.email=t@t commit -qm unbuilt
expect 2 "not checked: tests in packages/p2" "a package with an unbuilt workspace dependency is not checked, and says so"
mkdir -p packages/p1/dist && echo 'export {}' > packages/p1/dist/index.js && echo '' > packages/p1/dist/index.d.ts
echo "require('node:assert').equal(2, 0)" > packages/p2/test.js
expect 1 "(in packages/p2)" "and once it is built, its tests run"

# Points of the narrower rule, each its own check.
mono lintroot 'true' 2
printf '{"name":"root","private":true,"workspaces":["packages/*"],"scripts":{"test":"true"},"devDependencies":{"eslint":"9","prettier":"3"}}\n' > package.json
mkdir -p node_modules/.bin && printf '#!/bin/sh\nfor f in "$@"; do case "$f" in -*) continue;; esac; if grep -q LINT "$f" 2>/dev/null; then echo "eslint: $f"; exit 1; fi; done\n' > node_modules/.bin/eslint && printf '#!/bin/sh\nfor f in "$@"; do case "$f" in -*) continue;; esac; if grep -q FMT "$f" 2>/dev/null; then echo "[warn] $f"; exit 1; fi; done\n' > node_modules/.bin/prettier && chmod +x node_modules/.bin/*
mkdir -p packages/p1/src && echo 'export const a = 1' > packages/p1/src/a.js && git add -A && git -c user.name=t -c user.email=t@t commit -qm lintroot
echo 'export const b = 2 // LINT' > packages/p1/src/a.js; echo '// FMT' >> packages/p1/src/a.js
expect 1 "FAILED lint" "a lint error in a changed package is still found by the root's linter, without --all" ""
expect 1 "FAILED format" "and a format error by the root's formatter" ""
mono typesroot 'true' 2
mkdir -p packages/p2/src && echo '{"compilerOptions":{"noEmit":true,"strict":true},"include":["src"]}' > packages/p2/tsconfig.json && echo 'export const a: number = 1' > packages/p2/src/index.ts && ln -s "$work/tools/node_modules" node_modules && git add -A && git -c user.name=t -c user.email=t@t commit -qm types
echo 'export const a: number = "wrong"' > packages/p2/src/index.ts
expect 1 "(in packages/p2)" "a changed package with a type error is checked by its own types, without --all" ""
mono docsmanifest 'true' 2
mkdir -p packages/docs && echo '{"name":"docs","version":"1.0.0"}' > packages/docs/package.json && git add -A && git -c user.name=t -c user.email=t@t commit -qm docs
echo '{"name":"docs","version":"1.0.1"}' > packages/docs/package.json
got=0; out="$("$check" 2>&1)" || got=$?; ! grep -qF "(in packages/" <<< "$out" && ! grep -qF "ok     tests in" <<< "$out" && echo "ok      a package without tests whose manifest changed doesn't run every package" || { echo "FAILED  manifest (exit $got): $out"; exit 1; }
mono lockroot 'true' 2 2
echo '{"name":"root"}' > package-lock.json && git add -A && git -c user.name=t -c user.email=t@t commit -qm lock
echo '{"name":"root","lockfileVersion":3}' > package-lock.json
expect 1 "(in packages/p2)" "a change to the root's lock file runs the packages' tests" ""
mono watching 'true' 2
printf '{"name":"p2","scripts":{"test":"jest --watch"}}\n' > packages/p2/package.json && git add -A && git -c user.name=t -c user.email=t@t commit -qm watch
expect 2 "waits for changes" "a test script that watches for changes is not started; it's not checked, and says so"
mono cover-rule 'true' 2
got=0; out="$(node -e "const l=require('$lib'); console.log(l.rootTestCoverage(process.cwd()))")" || got=$?; [ "$out" = none ] && echo "ok      a root with a placeholder test script covers nothing" || { echo "FAILED  coverage rule: $out"; exit 1; }
printf '{"name":"root","workspaces":["p/*"],"scripts":{"test":"npm run test:all","test:all":"vitest run"}}\n' > package.json && printf 'export default { test: { projects: ["packages/*"] } }\n' > vitest.config.ts
out="$(node -e "const l=require('$lib'); console.log(l.rootTestCoverage(process.cwd()))")"; [ "$out" = covers ] && echo "ok      vitest projects in its config are followed through npm run" || { echo "FAILED  vitest projects: $out"; exit 1; }

# What the check before the packages' own tests found must still be found.
save_all() { git add -A && git -c user.name=t -c user.email=t@t commit -qm more; }
for root in 'npm test --workspaces' 'node all.js' true; do
  mono "deleted-${root//[^a-z]/}" "$root" 2
  echo 'require("child_process").execSync("npm test --workspaces", { stdio: "inherit" })' > all.js
  echo 'require("./x.js")' > packages/p1/test.js; echo > packages/p1/x.js; save_all; rm packages/p1/x.js
  expect 1 "FAILED tests" "a deleted file of a package breaks its tests, with the root's test script '$root'" ""
done
mono own-lock 'node all.js' 2; echo > all.js
mkdir -p site/node_modules && echo '{"name":"site","dependencies":{"p1":"1"},"scripts":{"test":"exit 3"}}' > site/package.json && echo '{}' > site/package-lock.json
echo '{"name":"p1","main":"dist/index.js"}' > packages/p1/package.json; save_all
expect 1 "(in site)" "a folder with its own lock file is checked whatever the root runs, and with its dependencies from the registry"
mono echoing 'x' 1; echo '{"name":"root","workspaces":["packages/*"],"scripts":{"test":"echo testing && exit 3"}}' > package.json; save_all
expect 1 "FAILED tests" "a test script that says something first is a test script"
mono not-watching 'npm test -w p2' 2 2; printf '{"name":"p1","scripts":{"test":"node test.js --watchAll=false"}}\n' > packages/p1/package.json; save_all
expect 1 "FAILED tests" "npm's -w names a workspace, it doesn't wait for changes"
sed -i.bak 's/npm test -w p2/true/' package.json; rm package.json.bak; echo 'process.exit(3)' > packages/p1/test.js; save_all
expect 1 "(in packages/p1)" "--watchAll=false doesn't wait for changes"
mono root-runner true 2; echo '{"name":"root","workspaces":["packages/*"],"devDependencies":{"vitest":"3"}}' > package.json
mkdir -p node_modules/.bin && printf '#!/bin/sh\nexit 0\n' > node_modules/.bin/vitest && chmod +x node_modules/.bin/vitest; save_all
expect 0 "weren't run separately" "the root's vitest runs without a test script, and the packages' tests not a second time"
# A package's own test with no root test script: the line says whose it is, and names a service the output asks for
mono package-note 'true' 2 2; printf 'console.error("connect ECONNREFUSED 127.0.0.1:5432"); process.exit(1)\n' > packages/p2/test.js; save_all
expect 1 "may need a service or setting (ECONNREFUSED)" "a package test that needs a service names it, and still fails"
mono plain-note 'true' 2 2
expect 1 "the package's own test script; the root has none" "a package test that fails without a clue still fails, and says whose it is"
# Default mode: only the packages with changes run, and a package that fails and has no change doesn't
mono changed-only 'true' 3 2; echo '// edited' >> packages/p1/test.js
got=0; out="$("$check" 2>&1)" || got=$?
assert "a change in one package runs only that package: the failing p2, with no change, is not run" '[ "$got" = 0 ] && ! grep -q "p2" <<< "$out"'
# A time limit ends the check with SIGTERM: what had ended is still reported, the rest is named, nothing is left running
mono time-limit 'true' 12
printf '{"name":"root","private":true,"workspaces":["packages/*"],"scripts":{"test":"true","typecheck":"node tc.js"}}\n' > package.json
echo 'console.log("TS9 root type error"); process.exit(1)' > tc.js; echo '{}' > tsconfig.json
for p in packages/p*; do printf '{"name":"%s","scripts":{"test":"node slow.js"}}\n' "$(basename "$p")" > "$p/package.json"; done
for p in packages/p*; do echo 'setTimeout(() => {}, 2000)' > "$p/slow.js"; done; save_all
got=0; out="$(timeout 4 "$check" --all 2>&1)" || got=$?
sleep 1
assert "a time limit keeps the check that ended and names the rest as not checked" '[ "$got" != 0 ] && grep -q "FAILED types" <<< "$out" && grep -q "TS9 root type error" <<< "$out" && grep -q "^not checked: the rest" <<< "$out" && ! grep -q "everything passes" <<< "$out" && [ "$(grep -c "^FAILED types" <<< "$out")" = 1 ]'
assert "a time limit ends the tests of the packages too" '! pgrep -f "node slow.js" > /dev/null'
# --budget=N (the hook's 12 seconds): what had ended is reported at N seconds, exit 124, and the children are ended
got=0; out="$("$check" --all --budget=3 2>&1)" || got=$?
sleep 1
assert "a budget ends the check at its time with what had ended, and the rest named as not checked" '[ "$got" = 124 ] && grep -q "FAILED types" <<< "$out" && grep -q "^not checked: the rest" <<< "$out"'
assert "a budget ends the packages' tests as well" '! pgrep -f "node slow.js" > /dev/null'
# The caller of the hook (spawnSync with its own limit) still gets what was reported: the report is written before its limit
got=0; out="$(node -e 'const r = require("node:child_process").spawnSync(process.argv[1], ["--all", "--budget=3"], { encoding: "utf8", timeout: 8000 }); process.stdout.write(String(r.stdout))' "$check" 2>&1)" || got=$?
assert "a caller that has its own limit gets the report of what had ended" 'grep -q "FAILED types" <<< "$out" && grep -q "^not checked: the rest" <<< "$out"'

# --- Tools that aren't installed, and runs that end by themselves: a runner that prints its summary and stays open ---
fresh() { # <name> <scripts JSON> <devDependencies JSON>: no node_modules, as in a fresh clone
  mkdir -p "$work/$1/src"; cd "$work/$1" || exit 1
  printf '{"name":"x","scripts":%s,"devDependencies":%s}\n' "$2" "$3" > package.json
  printf 'node_modules\n' > .gitignore; echo 'export const a = 1' > src/a.ts
  git init -q . && commit
}
fresh fresh-clone '{"lint":"eslint ."}' '{"eslint":"9"}'
run_all
assert "a fresh clone without its packages: lint isn't run, and it is not called FAILED" '[ "$got" = 2 ] && ! grep -q "FAILED" <<< "$out" && grep -q "not checked: JavaScript" <<< "$out" && grep -q "run .npm install. first" <<< "$out"'

project missing-named '{"lint":"eslint ."}'; commit
run_all
assert "a program that the script names and the shell does not have: not checked, with its name" '[ "$got" = 2 ] && grep -q "eslint isn.t installed here" <<< "$out" && ! grep -q "FAILED" <<< "$out"'

project missing-unnamed '{"test":"node check.js"}'; commit
echo 'console.error("sh: 1: nonexistent-tool-z: not found"); process.exit(127)' > check.js
expect 1 "FAILED tests" "a test whose own code misses a program it doesn't name is still FAILED"

project stall-fail '{"test":"node stall.js"}'; commit
echo 'console.log("  1 passing (3ms)"); console.log("  1 failing"); console.log("  1) broke"); setInterval(() => {}, 1000)' > stall.js
got=0; out="$(timeout 60 "$check" --all 2>&1)" || got=$?
assert "a runner that prints its failures and stays open is stopped after 10 seconds: FAILED, with its output" '[ "$got" = 1 ] && grep -q "1 failing" <<< "$out" && grep -q "doesn.t end by itself" <<< "$out"'

project stall-long '{"test":"node stall.js"}'; commit
echo 'process.on("SIGTERM", () => {}); console.log("  9 failing"); for (let i = 0; i < 300; i++) console.log(`  ${i}) expected this and got that in some place`); setInterval(() => {}, 1000)' > stall.js
got=0; out="$(timeout 60 "$check" --all 2>&1)" || got=$?
assert "also when much comes after the summary, and when the run doesn't heed the signal" '[ "$got" = 1 ] && grep -q "9 failing" <<< "$out" && ! pgrep -f "node stall.js" > /dev/null'

project quiet-pass '{"test":"node quiet.js"}'; commit
echo 'console.log("  2 passing (3ms)\ntest result: ok. 3 passed"); setTimeout(() => console.log("  1 passing (14s)"), 14000)' > quiet.js
got=0; out="$(timeout 60 "$check" --all 2>&1)" || got=$?
assert "a run where all passed so far is never stopped, however quiet the next tests are" '[ "$got" = 0 ] && grep -q "^ok     tests" <<< "$out"'

project busy-summaries '{"test":"node busy.js"}'; commit
echo 'console.log("Tests:       1 failed, 2 passed, 3 total"); const t = Date.now(); while (Date.now() - t < 12000) {}; console.log("Tests:       1 failed, 2 passed, 3 total"); process.exit(1)' > busy.js
got=0; out="$(timeout 60 "$check" --all 2>&1)" || got=$?
assert "a run that prints a summary and then works (CPU) is not stopped" '[ "$got" = 1 ] && grep -q "FAILED tests" <<< "$out" && ! grep -q "doesn.t end by itself" <<< "$out"'

project silent-suite '{"test":"node silent.js"}'; commit
echo 'setTimeout(() => { console.log("Tests:       1 failed, 2 passed, 3 total"); process.exit(1) }, 15000)' > silent.js
got=0; out="$(timeout 120 "$check" --all 2>&1)" || got=$?
assert "a suite silent for 15 seconds before its summary is not stopped" '[ "$got" = 1 ] && grep -q "FAILED tests" <<< "$out" && ! grep -q "doesn.t end by itself" <<< "$out"'

project group-limit '{"test":"node slow.js"}'; commit
echo 'console.log("started"); setTimeout(() => {}, 60000)' > slow.js
for _ in 1 2 3 4 5; do
  got=0; out="$(timeout 2 "$check" --all 2>&1)" || got=$?
  [ "$(grep -c "^not checked: the rest" <<< "$out")" = 1 ] && ! grep -q "^FAILED" <<< "$out" || { echo "FAILED  a limit for the whole group: $out"; exit 1; }
done
echo "ok      a limit that ends the whole group at once: one report, and no FAILED for tests that it ended"

project running-fail '{"test":"node slow-fail.js"}'; commit
echo 'console.log("not ok 1 - broke"); setTimeout(() => {}, 60000)' > slow-fail.js
got=0; out="$("$check" --all --budget=3 2>&1)" || got=$?
assert "a time limit shows the first failure of a check still running, marked as incomplete" '[ "$got" = 124 ] && grep -q "incomplete: still running" <<< "$out" && grep -q "not ok 1 - broke" <<< "$out"'

# --- Java, PHP, Ruby, C and C++: stand-in tools print what the test leaves for them. CI has none of these, and nothing
# here downloads: a check that finds no tool says so, and a stand-in says what the tool would print.
stand="$work/stand"; mkdir -p "$stand" "$work/stand-out"
export STAND_OUT="$work/stand-out" PATH="$stand:$PATH"
for t in mvn javac php bundle ruby cmake ctest gradle make; do
  cat > "$stand/$t" <<'STAND'
#!/bin/sh
# a stand-in: prints what the test left for this command, and exits with the code it left
n="${0##*/}"
if [ "$n" = bundle ] && [ "$1" = check ]; then exit 0; fi
cat "$STAND_OUT/$n.out" 2>/dev/null
exit "$(cat "$STAND_OUT/$n.rc" 2>/dev/null || echo 0)"
STAND
  chmod +x "$stand/$t"
done
said() { printf '%s' "$2" > "$STAND_OUT/$1.out"; echo "${3:-0}" > "$STAND_OUT/$1.rc"; }
blank() { rm -f "$STAND_OUT"/*; }
fixture() { # <name>: an empty git project, and goes there
  mkdir -p "$work/$1"; cd "$work/$1" || exit 1; git init -q .
}
save() { git add -A && git -c user.name=t -c user.email=t@t commit -qm 1; }
maven() { # <name> [extra inside <project>]: a Maven project with one class and one test class
  fixture "$1"; mkdir -p src/main/java/a src/test/java/a
  printf '<project><modelVersion>4.0.0</modelVersion><groupId>a</groupId><artifactId>a</artifactId><version>1</version>%s</project>\n' "${2:-}" > pom.xml
  echo 'package a; public class A {}' > src/main/java/a/A.java; echo 'package a; public class ATest {}' > src/test/java/a/ATest.java; save
}
say() { printf '%s' "$1"; }

blank; maven mvn-pass; said mvn "$(say '[INFO] Tests run: 3, Failures: 0, Errors: 0, Skipped: 0
[INFO] BUILD SUCCESS')"
expect 0 "ok     tests" "Maven: a build that ran its tests and passed is ok"
blank; maven mvn-none; said mvn "$(say '[INFO] BUILD SUCCESS')"
expect 2 "no tests ran" "Maven: a build that ran no tests is not ok"
blank; maven mvn-allskip; said mvn "$(say '[INFO] Tests run: 2, Failures: 0, Errors: 0, Skipped: 2
[INFO] BUILD SUCCESS')"
expect 2 "no tests ran" "Maven: all tests skipped is not ok"
blank; maven mvn-skip '<properties><skipTests>true</skipTests></properties>'; said mvn "$(say '[INFO] BUILD SUCCESS')"
expect 2 "skip its tests" "Maven: skipTests in the build's own settings is not ok, whatever it prints"
blank; maven mvn-profile '<profiles><profile><id>bench</id><properties><skipTests>true</skipTests></properties></profile></profiles>'; said mvn "$(say '[INFO] Tests run: 3, Failures: 0, Errors: 0, Skipped: 0
[INFO] BUILD SUCCESS')"
expect 0 "ok     tests" "Maven: skipTests in a profile that is off is not the project's skip"
blank; maven mvn-compile; said mvn "$(say '[ERROR] /p/src/main/java/a/A.java:[3,5] cannot find symbol
[ERROR] BUILD FAILURE')" 1
expect 1 "A.java:[3,5]" "Maven: a compile error is FAILED, with its file and line"
blank; maven mvn-offline; said mvn "$(say '[ERROR] Cannot access central (https://repo.maven.apache.org/maven2) in offline mode')" 1
expect 2 "run \`mvn test\` once online" "Maven: packages missing for an offline run are not checked, and the command that gets them is named"

fixture gradle-skip; printf 'rootProject.name = "g"\n' > settings.gradle; printf 'tasks.test { enabled = false }\n' > build.gradle; save; blank; said gradle "$(say 'BUILD SUCCESSFUL')"
expect 2 "skip its tests" "Gradle: a test task switched off in the build is not ok"
fixture gradle-none; printf 'rootProject.name = "g"\n' > settings.gradle; save; blank; said gradle "$(say 'BUILD SUCCESSFUL')"
expect 2 "no tests ran" "Gradle: a build with no JUnit reports is not ok"

php_project() { # <name> [vendor]: a composer project with PHPUnit's runner in vendor/bin
  fixture "$1"; mkdir -p vendor/bin tests; printf '{"name":"p/p"}\n' > composer.json; echo '<?php' > vendor/autoload.php
  cp "$stand/mvn" vendor/bin/phpunit; echo '<?php' > tests/ATest.php; save
}
blank; php_project php-pass; said phpunit "$(say 'OK (3 tests, 3 assertions)')"
expect 0 "ok     tests" "PHP: PHPUnit's OK with tests counted is ok"
blank; php_project php-none; said phpunit "$(say 'No tests executed!')" 1
expect 2 "no tests were found" "PHP: No tests executed is not checked, not FAILED"
blank; php_project php-skip; said phpunit "$(say 'OK, but incomplete, skipped, or risky tests!
Tests: 2, Assertions: 2, Skipped: 2.')"
expect 2 "no passing tests" "PHP: when every test is skipped, it is not ok"
fixture php-novendor; printf '{"name":"p/p"}\n' > composer.json; echo '<?php' > tests.php; save; blank
expect 2 "composer install" "PHP: packages not installed are not checked, and the command that gets them is named"

ruby_project() { # <name> <Gemfile.lock lines>: a gem with a Rakefile of Rake::TestTask
  fixture "$1"; printf 'source "https://rubygems.org"\n' > Gemfile; printf 'GEM\n  specs:\n%s\n' "$2" > Gemfile.lock
  printf 'require "rake/testtask"\nRake::TestTask.new(:test) { |t| t.test_files = FileList["test/**/*_test.rb"] }\n' > Rakefile
  mkdir -p test; echo 'x' > test/a_test.rb; save
}
blank; ruby_project rb-pass '    rake (13.0)'; said bundle "$(say '3 runs, 3 assertions, 0 failures, 0 errors, 0 skips')"
expect 0 "ok     tests" "Ruby: a rake test run with runs and no failures is ok"
blank; ruby_project rb-none '    rake (13.0)'; said bundle "$(say '0 runs, 0 assertions, 0 failures, 0 errors, 0 skips')"
expect 2 "no tests ran" "Ruby: a rake test run with 0 runs is not ok"
blank; ruby_project rb-nocmd '    rake (13.0)
    rubocop (1.0)'; printf 'x\n' > .rubocop.yml; printf 'task :lint do\n  sh "rubocop"\nend\n' >> Rakefile; save; said bundle "$(say 'bundler: command not found: rubocop
Install missing gem executables with `bundle install`')" 127
expect 2 "not in the bundle" "Ruby: a missing command in the bundle is not checked"
blank; ruby_project rb-nolint '    rake (13.0)
    rubocop (1.0)'; printf 'x\n' > .rubocop.yml; save; said bundle "$(say 'bundler: command not found: rubocop')" 127
got=0; out="$("$check" --all 2>&1)" || got=$?
assert "a rubocop the project doesn't run (no CI or Rakefile line) is not run, even when its command is missing" '! grep -q rubocop <<< "$out"'

c_project() { # <name> [the build folder's source]: CMake with a configured build folder
  fixture "$1"; echo 'cmake_minimum_required(VERSION 3.20)' > CMakeLists.txt; mkdir -p build
  printf 'CMAKE_HOME_DIRECTORY:INTERNAL=%s\n' "${2:-$(pwd -P)}" > build/CMakeCache.txt; save
}
blank; c_project c-pass; said cmake ''; said ctest "$(say '100% tests passed, 0 tests failed out of 2')"
expect 0 "ok     tests" "C: ctest with tests passed is ok"
blank; c_project c-none; said ctest "$(say 'No tests were found!!!')"
expect 2 "ctest found no tests" "C: ctest with no tests is not ok"
fixture c-nobuild; echo 'cmake_minimum_required(VERSION 3.20)' > CMakeLists.txt; save; blank
expect 2 "no configured build folder" "C: no build folder is not checked, and the command that makes one is named"
blank; c_project c-other /elsewhere/src; said cmake ''; said ctest "$(say '100% tests passed, 0 tests failed out of 2')"
expect 2 "made for another source folder" "C: a build folder of another source is not checked"
fixture c-make; echo 'int x;' > x.c; printf 'test:\n\t@true\n' > Makefile; save; blank; said make '12 of 12 passed'
expect 0 "its last line: 12 of 12 passed" "C: a make test target passes by its exit code, with its last line beside it"
fixture c-makenone; echo 'int x;' > x.c; printf 'test:\n' > Makefile; save; blank; said make "make: Nothing to be done for 'test'."
expect 2 "no tests ran" "C: a make test target that does nothing is not ok"
fixture c-makefail; echo 'int x;' > x.c; printf 'test:\n\t@exit 1\n' > Makefile; save; blank; said make 'x failed' 1
expect 1 "FAILED tests" "C: a failing make test target is FAILED"

# Projects of several languages, and builds of several modules.
blank; maven both-langs; printf '{"name":"p/p"}\n' > composer.json; save; said mvn "$(say '[INFO] Tests run: 3, Failures: 0, Errors: 0, Skipped: 0
[INFO] BUILD SUCCESS')"
expect 2 "composer install" "two languages in one folder: the second is looked at too"
blank; maven mvn-ignore; said mvn "$(say '[ERROR] Tests run: 3, Failures: 1, Errors: 0, Skipped: 0
[INFO] BUILD SUCCESS')"
expect 1 "FAILED tests" "Maven: failures that the build ignores are FAILED"
blank; fixture mvn-modules; printf '<project><modules><module>a</module><module>b</module></modules></project>\n' > pom.xml
for m in a b extra; do mkdir -p $m/src/main/java $m/src/test/java; echo '<project/>' > $m/pom.xml; echo 'class M {}' > $m/src/main/java/M.java; echo 'class MTest {}' > $m/src/test/java/MTest.java; done; save
said mvn "$(say '[INFO] Tests run: 3, Failures: 0, Errors: 0, Skipped: 0
[INFO] BUILD SUCCESS')"
echo '// x' >> a/src/test/java/MTest.java
expect 0 "-Dtest=MTest" "Maven: a change in one test class runs that class" " "
echo '// x' >> b/src/main/java/M.java
expect 0 "ok     tests" "Maven: changes in two modules are one run" " "
assert "and it runs all tests, as one change is in the code" '! grep -q Dtest <<< "$out"'
git checkout -q .; echo '// x' >> extra/src/main/java/M.java
expect 0 "(in extra)" "Maven: a project that the one above doesn't list is checked by itself" " "

blank; c_project c-order; said ctest "$(say '100% tests passed, 0 tests failed out of 2')"; said cmake 'x.c:3:5: error: expected expression' 1
expect 1 "x.c:3:5" "C: a failed build is FAILED"
assert "and the tests, which would be the old ones, don't run" '! grep -q "tests passed" <<< "$out"'
blank; c_project c-message; said cmake ''; said ctest "$(say 'Test project /p
    Start 1: good
1/2 Test #1: good .......   Passed    0.01 sec
    Start 2: bad
2/2 Test #2: bad ........***Failed    0.01 sec
t.c:9: expected 2, got 1

50% tests passed, 1 tests failed out of 2')" 8
expect 1 "t.c:9: expected 2, got 1" "C: a failed test is shown with what it printed"
assert "and the passing ones aren't" '! grep -q "#1: good" <<< "$out"'
mkdir -p example; echo 'project(e)' > example/CMakeLists.txt; echo 'int x;' > example/e.c; said ctest "$(say '100% tests passed, 0 tests failed out of 2')"
expect 2 "doesn't have example" "C: a folder that the build doesn't have isn't ok" " "

blank; project js-docs '{"test":"node -e 0"}'; git init -q . 2>/dev/null; mkdir -p docs android; echo 'source "x"' > docs/Gemfile; echo > android/settings.gradle
printf 'test:\n\tnpm test\n' > Makefile; said gradle 'SDK location not found' 1; save
expect 0 "ok     tests" "JavaScript with a Gemfile for its docs, an android folder and a Makefile is as ok as before"
assert "and only the android folder is named" 'grep -q "Android SDK" <<< "$out" && ! grep -q "Ruby\|gems\|make test" <<< "$out"'
blank; c_project c-side; mkdir -p support; echo > support/build.gradle; said cmake ''; said ctest "$(say '100% tests passed, 0 tests failed out of 2')"; said gradle 'SDK location not found' 1; save
expect 0 "ok     tests" "a C project with a Gradle folder below is ok by its own tests"
blank; fixture gradle-why; echo > settings.gradle; mkdir -p build/test-results/test; echo build > .gitignore; save; said gradle '> Task :test FAILED
ATest > t FAILED' 1
echo '<testsuite name="ATest" tests="1" skipped="0" failures="1" errors="0"><testcase name="t" classname="ATest" time="0.1"><failure message="expected:&lt;1&gt; but was:&lt;7&gt;" type="x">' > build/test-results/test/a.xml
expect 1 "ATest > t: expected:<1> but was:<7>" "Gradle: a failed test is shown with what was expected"

project empty-lines '{"test":"node empty-lines.js"}'; commit
echo 'process.stdout.write("\n".repeat(200000) + "  Tests: 3 passed\n")' > empty-lines.js
got=0; out="$(timeout 10 "$check" --all 2>&1)" || got=$?
assert "a run that prints 200,000 empty lines takes no longer for it" '[ "$got" = 0 ] && grep -q "ok     tests.*3 passed" <<< "$out"'

# --- The right tests, and the right changes ---
project other-runner '{"test":"npm run unit","unit":"node --test"}'; rm node_modules; mkdir -p node_modules/.bin node_modules/jest
printf '{"name":"x","scripts":{"test":"npm run unit","unit":"node --test"},"devDependencies":{"jest":"30"}}\n' > package.json
printf '#!/bin/sh\necho "No tests found, exiting with code 0"\n' > node_modules/.bin/jest; chmod +x node_modules/.bin/jest
echo 'exports.f = () => 1' > f.js; echo 'require("node:test")("adds", () => require("node:assert").equal(require("./f.js").f(), 1))' > f.test.js; commit
echo 'exports.f = () => 2' > f.js
expect 1 "FAILED tests" "a jest that's installed but isn't what the test script runs doesn't say ok" " "
printf '{"name":"x","scripts":{"test":"jest && npm run unit","unit":"node --test"},"devDependencies":{"jest":"30"}}\n' > package.json
expect 1 "FAILED tests" "a test script with jest and another runner is run whole" " "
printf '{"name":"x","scripts":{"test":"react-scripts test","unit":"node --test"},"devDependencies":{"jest":"30"}}\n' > package.json; commit; echo '// x' >> f.js
expect 0 "findRelatedTests" "a jest behind a wrapper (react-scripts) still runs only the related tests" " "

project committed '{"test":"node --test"}'; echo 'exports.f = () => 1' > f.js; cp "$work/other-runner/f.test.js" .; commit; git branch -M main
expect 2 "nothing differs from HEAD" "a clean tree on main has nothing to check" " "
git checkout -qb feature; echo 'exports.f = () => 2' > f.js; commit
expect 1 "1 commit(s) since main" "on a branch where all is committed, its commits are checked" " "
echo 'exports.f = () => 1' > f.js
expect 0 "ok     tests" "what isn't committed yet goes first" " "
assert "and nothing is said about commits then" '! grep -q "commit(s) since" <<< "$out"'

mkdir -p "$work/nogit"; cd "$work/nogit"; export GIT_CEILING_DIRECTORIES="$work"
printf '{"name":"x","scripts":{"test":"node --test"}}\n' > package.json; echo 'exports.f = () => 2' > f.js; cp "$work/other-runner/f.test.js" .
expect 1 "this isn't a git repository" "a project without git is checked whole, and says so" " "
expect 2 "would rewrite the whole project" "but --fix doesn't rewrite all of it" "--fix"
git init -q .
expect 1 "there is no commit yet" "so is one without a commit" " "
unset GIT_CEILING_DIRECTORIES
project bad-json '{}'; echo '{"name": "x",}' > package.json
expect 1 "package.json isn't valid JSON" "a broken package.json is named in one line"
assert "without a stack trace" '[ "$(wc -l <<< "$out")" = 1 ]'
