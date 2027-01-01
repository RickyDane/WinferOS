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

project empty-lines '{"test":"node empty-lines.js"}'; commit
echo 'process.stdout.write("\n".repeat(200000) + "  Tests: 3 passed\n")' > empty-lines.js
got=0; out="$(timeout 10 "$check" --all 2>&1)" || got=$?
assert "a run that prints 200,000 empty lines takes no longer for it" '[ "$got" = 0 ] && grep -q "ok     tests.*3 passed" <<< "$out"'
