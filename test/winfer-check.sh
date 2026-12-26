#!/bin/bash
# Checks that winfer-check finds what the project's own commands find, in small projects of the usual layouts.
# Needs Node, npm, git, Rust, Go and Python; downloads TypeScript, twice, pytest and ruff.
set -euo pipefail
check="$(cd "$(dirname "$0")/.." && pwd)/os/rootfs/usr/local/bin/winfer-check"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export XDG_CACHE_HOME="$work/cache" npm_config_fund=false npm_config_audit=false
mkdir "$work/tools" "$work/native"
(cd "$work/tools" && npm init -y >/dev/null && npm install --silent typescript@5.9)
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
project compared '{"typecheck":"tsc --noEmit"}'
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

# --- Rust ---

mkdir -p "$work/rust"/{a,b,c}/src && cd "$work/rust" && git init -q .
printf '[workspace]\nmembers = ["a", "b", "c"]\nresolver = "2"\n' > Cargo.toml
for p in a b c; do printf '[package]\nname = "%s"\nversion = "0.1.0"\nedition = "2021"\n' $p > $p/Cargo.toml; done
printf '\n[dependencies]\na = { path = "../a" }\n' >> b/Cargo.toml
echo target > .gitignore
printf 'pub fn one() -> u32 {\n    1\n}\n\n#[test]\nfn is_one() {\n    assert_eq!(one(), 1);\n}\n' > a/src/lib.rs
printf 'pub fn two() -> u32 {\n    a::one() + 1\n}\n' > b/src/lib.rs
printf 'pub fn three()->u32 { 3 }\n' > c/src/lib.rs
cargo generate-lockfile --quiet
commit
echo '// changed' >> a/src/lib.rs
expect 0 "1 passed" "Rust: the changed package's tests run" ""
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

# --- Side by side ---

mkdir -p "$work/mixed/server" && cd "$work/mixed" && git init -q .
echo '{"name":"x","scripts":{"test":"echo the tests of the page"}}' > package.json
cp -R "$work/go/go.mod" "$work/go/one" server/
commit
echo 'func Broken() int { return "" }' >> server/one/one.go
expect 1 "in server" "a change below a package.json in another language is checked" ""
