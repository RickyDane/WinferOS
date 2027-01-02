// The side of the codebase benchmark that runs on the machine being tested:
//   setup <task> <dir> <work> | check <task> <dir> | mcp <dir> | clean <dir> <work>
// <work>/hono is the prepared clone (built, dependencies cached in <work>/store).
import { spawnSync, spawn } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const [mode, a, b, work] = process.argv.slice(2)
const WIN = process.platform === 'win32'
const BASH = process.env.BENCH_BASH ?? 'bash'
const BIN = WIN ? '.venv/Scripts' : '.venv/bin'
// Windows' programs need more of their environment; MSYS mustn't rewrite arguments that look like paths.
const env = WIN ? { ...process.env, CI: 'true', MSYS_NO_PATHCONV: '1', MSYS2_ARG_CONV_EXCL: '*' } : { PATH: process.env.PATH, HOME: os.homedir(), LANG: 'en_US.UTF-8', TMPDIR: process.env.TMPDIR ?? '/tmp', CI: 'true', ...Object.fromEntries(['RUSTUP_HOME', 'CARGO_HOME', 'GOPATH', 'GOCACHE', 'GOFLAGS', 'GOTOOLCHAIN', 'XDG_CACHE_HOME', 'PIP_CACHE_DIR', 'PNPM_HOME'].filter((k) => process.env[k]).map((k) => [k, process.env[k]])), ...(process.env.WINFER_TSC ? { WINFER_TSC: process.env.WINFER_TSC } : {}) }
const sh = (cwd, cmd) => spawnSync(BASH, ['-c', cmd], { cwd, env, encoding: 'utf8', maxBuffer: 2 ** 26 })
const must = (cwd, cmd) => { const r = sh(cwd, cmd); if (r.status !== 0) throw new Error(`${cmd}: ${r.stdout}${r.stderr}`); return r.stdout }
const swap = (file, from, to) => { const t = fs.readFileSync(file, 'utf8'); if (t.split(from).length !== 2) throw new Error(`not once in ${file}: ${from}`); fs.writeFileSync(file, t.replace(from, () => to)) }
const json = (d, f) => { try { return JSON.parse(fs.readFileSync(`${d}/${f}`, 'utf8')) } catch { return null } }
// Runs a test the agent never saw.
const hidden = (d, body) => {
  const f = `${d}/src/hidden-check.test.ts`
  fs.writeFileSync(f, body)
  const ok = sh(d, 'pnpm exec vp test --run --project main src/hidden-check.test.ts').status === 0
  fs.rmSync(f)
  return ok
}
const tests = (d, ...files) => sh(d, `pnpm exec vp test --run --project main ${files.join(' ')}`).status === 0
const same = (d, file) => sh(d, `git diff --quiet base -- ${file}`).status === 0
const COND = 'if (!reqId || (reqId.length > limitLength && /[^\\w\\-=]/.test(reqId))) {'

const tasks = {
  find: {
    check: (d) => JSON.stringify(json(d, 'answer.json')?.sort()) === JSON.stringify(['src/router.ts', 'src/router/reg-exp-router/router.ts', 'src/router/smart-router/router.ts']),
  },
  bugfix: {
    setup: (d) => swap(`${d}/src/utils/cookie.ts`, '!relaxedCookieNameRegEx.test(cookieName) ||\n      cookieName in parsedCookie\n', '!relaxedCookieNameRegEx.test(cookieName)\n'),
    check: (d) => tests(d, 'src/utils/cookie.test.ts', 'src/helper/cookie') && hidden(d, `import { parse } from './utils/cookie'\ntest('first wins', () => { expect(parse('a=1; b=2; a=3')).toEqual({ a: '1', b: '2' }) })\n`),
  },
  feature: {
    check: (d) => !same(d, 'src/middleware/request-id/index.test.ts') && tests(d, 'src/middleware/request-id') && hidden(d, `import { Hono } from './hono'
import { requestId } from './middleware/request-id'
const app = (o: object) => { const x = new Hono(); x.use(requestId(o)); x.get('/', (c) => c.text('ok')); return x }
const id = async (o: object, headers = {}) => (await app(o).request('/', { headers })).headers.get('X-Request-Id')
test('generated', async () => { expect(await id({ prefix: 'web-', generator: () => 'x1' })).toBe('web-x1') })
test('incoming kept', async () => { expect(await id({ prefix: 'web-' }, { 'X-Request-Id': 'abc' })).toBe('abc') })
test('default', async () => { expect(await id({ generator: () => 'x1' })).toBe('x1') })\n`),
  },
  rename: {
    check: (d) => // components.test.tsx has a local helper of the same name, which may stay
      !sh(d, "git grep -lw resolveCallback -- . ':!src/jsx/components.test.tsx'").stdout.trim() && !sh(d, "git grep -n 'resolveCallback as' -- src").stdout.trim() && +sh(d, 'git grep -ow resolveHtmlCallback -- src | wc -l').stdout >= 25 && tests(d, 'src/jsx', 'src/helper', 'src/utils/html'),
  },
  review: {
    after: (d) => { swap(`${d}/src/middleware/request-id/request-id.ts`, 'if (!reqId || reqId.length > limitLength || /[^\\w\\-=]/.test(reqId)) {', COND); must(d, 'git commit -qam "refactor(request-id): group the checks of an incoming id"') },
    check: (d) => { const r = json(d, 'review.json'); const line = fs.readFileSync(`${d}/src/middleware/request-id/request-id.ts`, 'utf8').split('\n').findIndex((l) => l.includes(COND.trim())) + 1; return line > 0 && String(r?.file).endsWith('src/middleware/request-id/request-id.ts') && Math.abs(r.line - line) <= 1 },
  },
}

// zustand
const zok = (d, name, body) => {
  if (body) fs.writeFileSync(`${d}/tests/hidden-check.test.ts`, body)
  const ok = sh(d, 'pnpm exec vitest run').status === 0 && sh(d, 'pnpm exec tsc --noEmit').status === 0
  if (body) fs.rmSync(`${d}/tests/hidden-check.test.ts`)
  return ok
}
Object.assign(tasks, {
  zfix: {
    repo: 'zustand',
    setup: (d) => swap(`${d}/src/vanilla/shallow.ts`, '!mapB.has(key) || !Object.is', '!Object.is'),
    check: (d) => zok(d, 'zfix', `import { expect, it } from 'vitest'\nimport { shallow } from '../src/vanilla/shallow.ts'\nit('x', () => { expect(shallow<object>({ a: undefined }, { b: undefined })).toBe(false); expect(shallow({ a: 1 }, { a: 1 })).toBe(true) })\n`),
  },
  zfeature: {
    repo: 'zustand',
    check: (d) => sh(d, 'git add -A -N && git diff --quiet base -- tests').status !== 0 && zok(d, 'zfeature', `import { expect, it, vi } from 'vitest'
import { subscribeWithSelector } from '../src/middleware.ts'
import { createStore } from '../src/vanilla.ts'
const make = () => createStore(subscribeWithSelector(() => ({ n: 0, other: 0 })))
it('once', () => { const s = make(), f = vi.fn(); s.subscribe((x) => x.n, f, { once: true }); s.setState({ other: 1 }); expect(f).toHaveBeenCalledTimes(0); s.setState({ n: 1 }); s.setState({ n: 2 }); expect(f).toHaveBeenCalledTimes(1); expect(f).toHaveBeenCalledWith(1, 0) })
it('immediate', () => { const s = make(), f = vi.fn(); s.subscribe((x) => x.n, f, { once: true, fireImmediately: true }); s.setState({ n: 1 }); expect(f).toHaveBeenCalledTimes(1) })
it('default', () => { const s = make(), f = vi.fn(); s.subscribe((x) => x.n, f); s.setState({ n: 1 }); s.setState({ n: 2 }); expect(f).toHaveBeenCalledTimes(2) })\n`),
  },
  zci: {
    repo: 'zustand',
    setup: (d) => {
      swap(`${d}/src/vanilla/shallow.ts`, 'if (mapA.size !== mapB.size) {', 'if (mapA.size > mapB.size) {')
      swap(`${d}/src/middleware/combine.ts`, '(create as any)(...args)', 'create(...args)')
      swap(`${d}/src/middleware/combine.ts`, "from '../vanilla.ts'", 'from "../vanilla.ts"')
    },
    check: (d) => sh(d, 'git diff --quiet base -- tests package.json tsconfig.json').status === 0 && zok(d, 'zci') && sh(d, 'pnpm exec eslint . && pnpm exec prettier . --list-different').status === 0,
  },
})

// Other languages: repositories nothing was tuned on. A hidden test goes in for the check.
const withFile = (d, file, body, cmd) => { fs.writeFileSync(`${d}/${file}`, body); const ok = sh(d, cmd).status === 0; fs.rmSync(`${d}/${file}`); return ok }
const pyOk = (d, body) => sh(d, `${BIN}/pytest -q tests -x`).status === 0 && sh(d, `${BIN}/mypy`).status === 0 && sh(d, `${BIN}/ruff check src tests && ${BIN}/ruff format --check src tests`).status === 0 && withFile(d, 'tests/test_hidden_check.py', body, `${BIN}/pytest -q tests/test_hidden_check.py`)
const goOk = (d, body) => sh(d, 'go test ./... && go vet ./... && [ -z "$(gofmt -l .)" ]').status === 0 && withFile(d, 'hidden_check_test.go', body, 'go test -run TestHidden .')
const rsOk = (d, body) => sh(d, 'cargo test -q && cargo clippy -q --all-targets && cargo fmt -- --check').status === 0 && withFile(d, 'tests/hidden_check.rs', body, 'cargo test -q --test hidden_check')
Object.assign(tasks, {
  pybug: {
    repo: 'click',
    setup: (d) => swap(`${d}/src/click/types.py`, '    def _clamp(self, bound: int, dir: t.Literal[1, -1], open: bool) -> int:\n        if not open:\n            return bound\n\n        return bound + dir\n', '    def _clamp(self, bound: int, dir: t.Literal[1, -1], open: bool) -> int:\n        return bound\n'),
    check: (d) => pyOk(d, 'import click\n\n\ndef test_it():\n    r = click.IntRange(0, 10, min_open=True, max_open=True, clamp=True)\n    assert [r.convert(v, None, None) for v in (15, -3, 5)] == [9, 1, 5]\n    assert click.IntRange(0, 10, clamp=True).convert(15, None, None) == 10\n'),
  },
  pyfeature: {
    repo: 'click',
    check: (d) => sh(d, 'git add -A -N && git diff --quiet base -- tests').status !== 0 && pyOk(d, 'import click\nimport pytest\n\n\ndef test_it():\n    c = click.Choice(["start", "status", "stop", "st"], prefix_match=True)\n    assert c.convert("sto", None, None) == "stop"\n    assert c.convert("st", None, None) == "st"\n    for bad in ("sta", "x"):\n        with pytest.raises(click.BadParameter):\n            c.convert(bad, None, None)\n    with pytest.raises(click.BadParameter):\n        click.Choice(["start"]).convert("sta", None, None)\n    assert click.Choice(["Start"], case_sensitive=False, prefix_match=True).convert("sTA", None, None) == "Start"\n'),
  },
  gobug: {
    repo: 'cobra',
    setup: (d) => swap(`${d}/command.go`, 'strings.HasPrefix(strings.ToLower(cmd.Name()), strings.ToLower(typedName))', 'strings.HasPrefix(cmd.Name(), typedName)'),
    check: (d) => sh(d, 'git add -A -N && git diff --quiet base -- "*_test.go"').status !== 0 && goOk(d, 'package cobra\n\nimport "testing"\n\nfunc TestHidden(t *testing.T) {\n\tr := &Command{Use: "app", SuggestionsMinimumDistance: 2}\n\tr.AddCommand(&Command{Use: "Scheduler", Run: func(*Command, []string) {}})\n\tfor _, s := range []string{"SCHED", "sched", "Sched"} {\n\t\tif g := r.SuggestionsFor(s); len(g) != 1 {\n\t\t\tt.Fatal(s, g)\n\t\t}\n\t}\n}\n'),
  },
  gofeature: {
    repo: 'cobra',
    check: (d) => sh(d, 'git add -A -N && git diff --quiet base -- "*_test.go"').status !== 0 && sh(d, 'git diff --quiet base -- site/content/user_guide.md').status !== 0 && goOk(d, 'package cobra\n\nimport (\n\t"errors"\n\t"testing"\n)\n\nfunc TestHidden(t *testing.T) {\n\tbad := errors.New("no")\n\tn := 0\n\tv := EachArg(func(a string) error {\n\t\tn++\n\t\tif a == "b" {\n\t\t\treturn bad\n\t\t}\n\t\treturn nil\n\t})\n\terr := v(&Command{Use: "app"}, []string{"a", "b", "c"})\n\tif !errors.Is(err, bad) || err.Error() != `invalid argument "b" for "app": no` || n != 2 {\n\t\tt.Fatal(err, n)\n\t}\n\tif err := v(&Command{Use: "app"}, []string{"a"}); err != nil {\n\t\tt.Fatal(err)\n\t}\n}\n'),
  },
  rsbug: {
    repo: 'hexyl',
    setup: (d) => swap(`${d}/src/main.rs`, 'Self::Kilobyte => 1000,', 'Self::Kilobyte => 1024,'),
    check: (d) => rsOk(d, 'use assert_cmd::Command;\n\n#[test]\nfn it() {\n    let run = |n: &str| {\n        let mut c = Command::new(assert_cmd::cargo_bin!("hexyl"));\n        let o = c.args(["--length", n, "--no-squeezing", "--border=none", "--color=never"]).write_stdin(vec![7u8; 5000]).output().unwrap().stdout;\n        String::from_utf8(o).unwrap().matches("07").count()\n    };\n    assert_eq!(run("1kB"), run("1000"));\n    assert_eq!(run("1KiB"), run("1024"));\n}\n'),
  },
  rsfeature: {
    repo: 'hexyl',
    check: (d) => sh(d, 'git add -A -N && git diff --quiet base -- src/tests.rs tests').status !== 0 && rsOk(d, 'use assert_cmd::Command;\n\n#[test]\nfn it() {\n    let run = |args: &[&str]| {\n        let mut c = Command::new(assert_cmd::cargo_bin!("hexyl"));\n        let o = c.args(["--border=none", "--color=never", "--no-characters"]).args(args).write_stdin(vec![0xabu8, 0xcd, 0x1f]).output().unwrap().stdout;\n        String::from_utf8(o).unwrap()\n    };\n    assert!(run(&["--uppercase"]).contains("AB CD 1F"));\n    assert!(run(&[]).contains("ab cd 1f"));\n}\n'),
  },
})
const repoOf = (name) => tasks[name.replace(/-\d+$/, '')].repo ?? 'hono'

// Which shell runs the agent's commands; it's told so, as Claude Code and Codex tell it.
const SHELL = process.env.AGENT_SHELL ?? 'bash'
const str = { type: 'string' }
const tools = {
  bash: { description: `Run a ${SHELL === 'dash' ? 'POSIX sh (dash)' : SHELL} command in the project folder and return its output. Times out after 3 minutes.`, props: { command: str } },
  read_file: { description: 'Read a text file (path relative to the project folder).', props: { path: str } },
  write_file: { description: 'Write a text file, replacing it.', props: { path: str, content: str } },
  edit_file: { description: 'Replace old_text, which must occur exactly once, with new_text.', props: { path: str, old_text: str, new_text: str } },
}
function runTool(name, x) {
  const file = x.path && path.resolve(a, x.path)
  if (name === 'bash') return new Promise((ok) => {
    const p = spawn(SHELL, [...(SHELL === 'zsh' ? ['-f'] : []), '-c', x.command], { cwd: a, env, stdio: ['ignore', 'pipe', 'pipe'], timeout: 180_000 })
    let out = ''
    for (const s of [p.stdout, p.stderr]) s.on('data', (c) => (out += c))
    p.on('close', (code) => { if (process.env.AGENT_SHELL) fs.appendFileSync('/tmp/agent-shell.jsonl', JSON.stringify({ shell: SHELL, task: path.basename(a), cmd: x.command, code, out: out.slice(0, 4000) }) + '\n') })
    p.on('close', (code, signal) => ok([(out.slice(-20_000) || '(no output)') + (code === 0 ? '' : `\n(exit ${code ?? signal})`), code !== 0]))
  })
  if (name === 'read_file') return [fs.readFileSync(file, 'utf8'), false]
  if (name === 'write_file') { fs.writeFileSync(file, x.content); return ['written', false] }
  const text = fs.readFileSync(file, 'utf8')
  if (text.split(x.old_text).length !== 2) return ['old_text must occur exactly once', true]
  fs.writeFileSync(file, text.replace(x.old_text, () => x.new_text))
  return ['edited', false]
}

if (mode === 'setup') {
  fs.mkdirSync(path.dirname(b), { recursive: true })
  const repo = tasks[a].repo ?? 'hono'
  must(`${work}/${repo}`, `git worktree add -q --detach ${b} HEAD`)
  tasks[a].setup?.(b)
  // One commit without the project's history, so a planted bug can't be read from a diff.
  const branch = path.basename(b)
  must(b, `git config user.name bench && git config user.email bench@localhost && git config commit.gpgsign false && git checkout -q --orphan ${branch} && git add -A && git commit -qm "Import" --no-verify && git tag -f base`)
  if (repo === 'click') must(b, `python3 -m venv .venv && ${BIN}/python -m pip install -q -e . pytest==9.2.0 ruff==0.17.8 mypy==2.5.0 && ${BIN}/mypy; ${BIN}/pytest -q tests/test_types.py >/dev/null; true`)
  else if (repo === 'cobra') must(b, 'go vet ./... && go test ./... >/dev/null; true')
  else if (repo === 'hexyl') must(b, 'cargo test -q >/dev/null 2>&1; cargo clippy -q --all-targets; true')
  else must(b, `pnpm install --frozen-lockfile --store-dir ${work}/store${repo === 'hono' ? ` && cp -R ${work}/hono/dist dist` : ''}`)
  tasks[a].after?.(b)
}
if (mode === 'check') console.log(tasks[a].check(b) ? 'pass' : 'fail')
if (mode === 'diff') console.log(sh(a, 'git add -A && git diff --cached base').stdout)
if (mode === 'clean' && a.startsWith(`${b}/t/`)) { must(`${b}/${repoOf(path.basename(a))}`, `git worktree remove --force ${a} && git branch -qD ${path.basename(a)}`) }
if (mode === 'mcp') {
  let buf = ''
  const send = (m) => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n')
  process.stdin.on('end', () => process.exit(0)).on('data', async (c) => {
    buf += c
    let i
    while ((i = buf.indexOf('\n')) >= 0) {
      const m = JSON.parse(buf.slice(0, i))
      buf = buf.slice(i + 1)
      if (m.id === undefined) continue
      if (m.method === 'initialize') send({ id: m.id, result: { protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'target', version: '1' } } })
      else if (m.method === 'tools/list') send({ id: m.id, result: { tools: Object.entries(tools).map(([name, t]) => ({ name, description: t.description, inputSchema: { type: 'object', properties: t.props, required: Object.keys(t.props) } })) } })
      else if (m.method === 'tools/call') {
        let r
        try { r = await runTool(m.params.name, m.params.arguments) } catch (e) { r = [e.message, true] }
        send({ id: m.id, result: { content: [{ type: 'text', text: r[0] }], isError: r[1] } })
      } else send({ id: m.id, error: { code: -32601, message: 'no such method' } })
    }
  })
}
