#!/bin/bash
# Checks that winfer-check finds the type errors the project's own commands find, in small projects of the
# usual layouts. Needs Node, npm and git; downloads TypeScript.
set -euo pipefail
check="$(cd "$(dirname "$0")/.." && pwd)/os/rootfs/usr/local/bin/winfer-check"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export XDG_CACHE_HOME="$work/cache" npm_config_fund=false npm_config_audit=false
mkdir "$work/tools"
(cd "$work/tools" && npm init -y >/dev/null && npm install --silent typescript@5.9)

project() { # <name> <scripts as JSON>: an empty one, and goes there
  mkdir -p "$work/$1/src"
  cd "$work/$1"
  ln -s "$work/tools/node_modules" node_modules
  printf '{"name":"x","scripts":%s,"devDependencies":{"typescript":"5"}}\n' "$2" > package.json
  printf 'node_modules\ndist\n' > .gitignore
  git init -q .
}
commit() { git add -A && git -c user.name=t -c user.email=t@t commit -qm 1; }
expect() { # <exit code> <text in the output> <what>
  local got=0 out
  out="$("$check" --all 2>&1)" || got=$?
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
