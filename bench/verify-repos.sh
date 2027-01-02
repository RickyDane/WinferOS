#!/bin/bash
# Do the checks of the repository tasks tell the planted bug from its fix, and are the untouched projects clean here?
# verify-repos.sh <work folder> <repo>
W=$1 T="node $(cd "$(dirname "$0")" && pwd)/target-cb.mjs"
V=${BENCH_VENV:-bin}
py() { python3 - "$@" <<'X'
import sys
p,a,b=sys.argv[1:4]; t=open(p).read(); assert t.count(a)==1,(p,a,t.count(a)); open(p,'w').write(t.replace(a,b))
X
}
one() { # <task> <fix> 
  local d="$W/t/$1-900"; $T setup "$1" "$d" "$W" >/dev/null || { echo "$1 SETUP FAILED"; return; }
  local before; before=$($T check "$1" "$d")
  (cd "$d" && eval "$2") || echo "$1 fix not applied"
  echo "$1: planted $before (want fail), fixed $($T check "$1" "$d") (want pass)"
  $T clean "$d" "$W"
}
gates() { # <task> <the project's own checks>
  local d="$W/t/$1-901"; $T setup "$1" "$d" "$W" >/dev/null || { echo "$1 SETUP FAILED"; return; }
  echo "$1: untouched $($T check "$1" "$d") (want fail)"; (cd "$d" && eval "$2" >/tmp/gates-$1.log 2>&1 && echo "$1: project's own checks clean" || { echo "$1: PROJECT'S OWN CHECKS FAIL"; tail -5 /tmp/gates-$1.log; }); $T clean "$d" "$W"
}
export CI=true
case $2 in
hono)
  one bugfix "py src/utils/cookie.ts \$'!relaxedCookieNameRegEx.test(cookieName)\n' \$'!relaxedCookieNameRegEx.test(cookieName) ||\n      cookieName in parsedCookie\n'"
  one find "echo '[\"src/router.ts\",\"src/router/reg-exp-router/router.ts\",\"src/router/smart-router/router.ts\"]' > answer.json"
  one rename "git grep -lw resolveCallback -- . | xargs perl -pi -e 's/\\bresolveCallback\\b/resolveHtmlCallback/g'"
  gates feature "pnpm exec vp test --run --project main src/middleware/request-id && pnpm exec tsc -p tsconfig.spec.json --noEmit"
  gates review true ;;
zustand)
  one zfix "py src/vanilla/shallow.ts '!Object.is(value, mapB' '!mapB.has(key) || !Object.is(value, mapB'"
  one zci "py src/vanilla/shallow.ts 'if (mapA.size > mapB.size) {' 'if (mapA.size !== mapB.size) {'; py src/middleware/combine.ts 'create(...args)' '(create as any)(...args)'; py src/middleware/combine.ts 'from \"../vanilla.ts\"' \"from '../vanilla.ts'\""
  gates zfeature "pnpm exec vitest run && pnpm exec tsc --noEmit && pnpm exec eslint . && pnpm exec prettier . --list-different" ;;
click)
  one pybug "py src/click/types.py \$'open: bool) -> int:\n        return bound\n' \$'open: bool) -> int:\n        if not open:\n            return bound\n\n        return bound + dir\n'"
  gates pyfeature ".venv/$V/pytest -q tests -x && .venv/$V/mypy && .venv/$V/ruff check src tests && .venv/$V/ruff format --check src tests" ;;
cobra)
  one gobug "py command.go 'strings.HasPrefix(cmd.Name(), typedName)' 'strings.HasPrefix(strings.ToLower(cmd.Name()), strings.ToLower(typedName))'; echo '// x' >> command_test.go; gofmt -w command_test.go"
  gates gofeature 'go test ./... && go vet ./... && [ -z "$(gofmt -l .)" ]' ;;
hexyl)
  one rsbug "py src/main.rs 'Self::Kilobyte => 1024,' 'Self::Kilobyte => 1000,'"
  gates rsfeature "cargo test -q && cargo clippy -q --all-targets && cargo fmt -- --check" ;;
esac
