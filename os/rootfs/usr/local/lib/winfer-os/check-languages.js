// winfer-check's part for Rust, Go and Python, and for telling the projects in a repository apart. It runs what a
// project uses itself, going by its settings, CI and task files: a formatter nobody uses there would rewrite all
// of it. What a project uses and isn't here is reported, never passed over.
'use strict'
const { spawnSync } = require('node:child_process')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')

const read = (f) => { try { return fs.readFileSync(f, 'utf8') } catch { return '' } }
const has = (...p) => fs.existsSync(path.join(...p))
const unique = (l) => [...new Set(l)]
const output = (cwd, cmd, ...args) => spawnSync(cmd, args, { cwd, encoding: 'utf8', maxBuffer: 2 ** 28 }).stdout ?? ''
const inside = (dir, f) => f === dir || f.startsWith(dir.endsWith('/') ? dir : `${dir}/`)
const escape = (s) => s.replace(/[\\^$.*+?()[\]{}|/-]/g, '\\$&')

const MARKERS = { rust: ['Cargo.toml'], go: ['go.mod'], python: ['pyproject.toml', 'setup.py', 'setup.cfg', 'pytest.ini', 'tox.ini', 'requirements.txt'] }
const FILES = { rust: /\.rs$|(^|\/)Cargo\.(toml|lock)$/, go: /\.go$|(^|\/)go\.(mod|sum|work)$/, python: /\.pyi?$|(^|\/)(pyproject\.toml|setup\.cfg|pytest\.ini)$/ }
const LOCKS = ['package-lock.json', 'npm-shrinkwrap.json', 'pnpm-lock.yaml', 'yarn.lock', 'bun.lock', 'bun.lockb']
// Projects that are what a test or a generator works on, and those somebody else maintains.
const MATERIAL = /(^|\/)(test-?data|__fixtures__|fixtures?|templates?|vendor|third_party|node_modules)(\/|$)/i
const EXAMPLE = /(^|\/)(examples?|samples?|demos?|bench(marks?)?)(\/|$)/i
const languagesIn = (dir) => Object.keys(MARKERS).filter((l) => MARKERS[l].some((m) => has(dir, m)))
const above = (dir, top) => { const out = []; for (let d = dir; inside(top, d); d = path.dirname(d)) { out.push(d); if (path.dirname(d) === d) break } return out }
// The files of these names that git knows or would add.
const named = (dir, names) => output(dir, 'git', 'ls-files', '-z', '-co', '--exclude-standard', '--', ...names.flatMap((n) => [n, `*/${n}`])).split('\0').filter((f) => f && has(dir, f) && !MATERIAL.test(path.dirname(f)))

// The folder of the project a file belongs to, at most the repository's. A list of packages alone makes none
// if there's a project around it.
function projectOf(language, file, top) {
  let weak = null
  for (const d of above(path.dirname(file), top)) {
    if (MATERIAL.test(path.relative(top, d))) continue
    const found = MARKERS[language].filter((m) => has(d, m))
    if (found.some((m) => m !== 'requirements.txt') || (found.length && (has(d, '.venv') || has(d, 'venv')))) return d
    if (found.length) weak ??= d
  }
  return weak ?? (language === 'python' ? top : null)
}

// A package.json script that really checks something: not missing, `true`, `exit 0`, `echo ...`, npm's placeholder.
const ownTest = (script) => !!script && !/no test specified|^\s*(true|:|exit 0|echo\b[^&|;]*)(\s*(&&|;)\s*(true|exit 0))?\s*$/.test(script)
const pkgJson = (dir) => { try { return JSON.parse(read(path.join(dir, 'package.json'))) } catch { return {} } }
// What a package of a workspace is checked with, without a lock file of its own: its own tests, its own types.
const packageChecks = (dir) => ({ tests: ownTest(pkgJson(dir).scripts?.test), types: has(dir, 'tsconfig.json') })
// The folder of the package a file is in, below the top: not the top itself, nor examples or fixtures.
function packageDirOf(file, top) {
  for (const d of above(path.dirname(file), top)) {
    if (d === top) break
    if (has(d, 'package.json') && !MATERIAL.test(path.relative(top, d)) && !EXAMPLE.test(path.relative(top, d))) return d
  }
  return null
}
// Every package folder below the top: examples and fixtures left out.
const packageDirsBelow = (top) => unique(named(top, ['package.json']).filter((f) => !EXAMPLE.test(f) && !MATERIAL.test(f)).map((f) => path.join(top, path.dirname(f))).filter((d) => d !== top))
// What the root's test script does with the packages' tests: 'none' (no real script: the packages run their own),
// 'covers' (it runs every package's tests), or 'unknown' (a real script not known to run them: the root only).
const hasLock = (d) => LOCKS.some((l) => has(d, l))
const WORKSPACE_FILES = ['vitest.workspace', 'vitest.projects', 'vitest.config', 'vite.config', 'jest.config']
const RUNS = { recursive: [/\bnpm\b.*\s(--workspaces|-ws)\b/, /\bpnpm\b.*\s(-r|--recursive)\b/, /\byarn\s+workspaces\s+run\b/, /\bbun\b.*--workspaces\b/], turbo: /\bturbo\b/, nx: /\bnx\s+(run-many|affected)\b/, lerna: /\blerna\s+run\b/ }
// `npm run X` (and pnpm, yarn, bun) followed through the root's scripts: a depth limit, and no script twice.
function resolvedTest(pkg) {
  let text = pkg.scripts?.test ?? '', seen = new Set(['test'])
  for (let depth = 0; depth < 5; depth++) {
    const m = text.trim().match(/^(?:npm run|pnpm run|pnpm|yarn run|yarn|bun run) ([\w:.-]+)$/)
    if (!m || seen.has(m[1]) || pkg.scripts?.[m[1]] === undefined) break
    seen.add(m[1]); text = pkg.scripts[m[1]]
  }
  return text
}
function rootTestCoverage(dir) {
  const pkg = pkgJson(dir), text = resolvedTest(pkg)
  if (!ownTest(text)) return 'none'
  const covers = text.split(/&&|\|\||;/).some((seg) => /\btest\b/.test(seg) && !/--(filter|projects)\b|\s-F\s/.test(seg) && (
    (RUNS.recursive.some((re) => re.test(seg)) && !!pkg.workspaces) || (/\bpnpm\b.*\s(-r|--recursive)\b/.test(seg) && has(dir, 'pnpm-workspace.yaml')) ||
    (RUNS.turbo.test(seg) && has(dir, 'turbo.json') && /"(test|tests)"\s*:/.test(read(path.join(dir, 'turbo.json')))) ||
    (RUNS.nx.test(seg) && has(dir, 'nx.json')) || (RUNS.lerna.test(seg) && has(dir, 'lerna.json'))))
  // A vitest or jest that finds the packages itself: a workspace file, or `projects` in its config (vitest 3+ keeps them there).
  const direct = /\b(vitest|jest)\b/.test(text) && ['.ts', '.js', '.mjs', '.cjs', '.mts', '.json'].some((e) => WORKSPACE_FILES.some((f) => has(dir, f + e) && /\bprojects\b|\bworkspace\b/.test(read(path.join(dir, f + e)))))
  return covers || direct ? 'covers' : 'unknown'
}
// A test script that waits for changes, so it would never end here.
const watches = (script) => /\s--watch(All)?(=true)?(\s|$)|\b(jest|vitest|mocha|ava)\b[^&|;]*\s-w(\s|$)|\bvitest\s+watch\b/.test(script ?? '')
// The JavaScript project of a file: the nearest folder that has its packages for itself, else the outermost one.
function jsProjectOf(file, top) {
  let outermost = null
  for (const d of above(path.dirname(file), top)) {
    if (!has(d, 'package.json') || MATERIAL.test(path.relative(top, d))) continue
    if (LOCKS.some((l) => has(d, l))) return d
    outermost = d
  }
  return outermost
}
const jsProjectsBelow = (top) => unique(named(top, ['package.json']).filter((f) => !EXAMPLE.test(f)).map((f) => jsProjectOf(path.join(top, f), top)).filter(Boolean))

// The workspace's packages by name, and whether a package's own entry points are built: a package that depends on one
// that isn't (say, the root of a monorepo before its build) can't be checked, and says so instead of failing.
const workspacePackages = (top) => new Map(named(top, ['package.json']).filter((f) => !EXAMPLE.test(f) && !MATERIAL.test(path.dirname(f)))
  .map((f) => ({ dir: path.join(top, path.dirname(f)), name: pkgJson(path.join(top, path.dirname(f))).name })).filter((p) => p.name).map((p) => [p.name, p.dir]))
// The runtime entry point of a package: `main`, `module`, and `exports` ("." or the whole, if it has no subpaths).
// Types are not runtime. A package with none declared is taken as built.
function runtimeEntries(p) {
  const exp = p.exports, root = typeof exp === 'string' || Array.isArray(exp) ? exp : exp && typeof exp === 'object' ? ('.' in exp ? exp['.'] : Object.keys(exp).some((k) => k.startsWith('.')) ? undefined : exp) : undefined
  const out = []
  const walk = (x, key) => { if (typeof x === 'string') { if (!/types|typings/.test(key)) out.push(x) } else if (Array.isArray(x)) x.forEach((y) => walk(y, key)); else if (x && typeof x === 'object') for (const [k, v] of Object.entries(x)) walk(v, k) }
  walk(p.main, 'main'); walk(p.module, 'module'); walk(root, 'exports')
  return out.filter((e) => !e.includes('*')).map((e) => path.normalize(e))
}
// A dependency on a workspace package whose runtime entry isn't built: its name, else null.
function unbuiltDependency(dir, workspace) {
  const { dependencies, devDependencies } = pkgJson(dir)
  for (const name of Object.keys({ ...dependencies, ...devDependencies })) {
    const at = workspace.get(name)
    if (!at || at === dir) continue
    const entries = runtimeEntries(pkgJson(at))
    if (entries.length && !entries.some((e) => has(at, e))) return name
  }
  return null
}

// The lines in which a project writes down what it's checked with, without comments, titles and messages.
function commandsOf(top, dir) {
  const files = unique([top, dir]).flatMap((d) => ['Makefile', 'makefile', 'justfile', 'Justfile', '.justfile', 'Taskfile.yml', 'tox.ini', 'noxfile.py', '.pre-commit-config.yaml', '.gitlab-ci.yml', 'lefthook.yml', '.cargo/config.toml'].map((f) => path.join(d, f)))
  try { files.push(...fs.readdirSync(path.join(top, '.github/workflows')).map((f) => path.join(top, '.github/workflows', f))) } catch {}
  return unique(files.map((f) => fs.existsSync(f) && fs.realpathSync(f)).filter(Boolean)).map(read).join('\n').replace(/\\\n\s*/g, ' ').split('\n')
    .map((l) => l.replace(/(^|\s)#.*$/, '').trim())
    .filter((l) => l && !/^(-\s+)?["']?(name|description|desc|title|summary|help)["']?\s*[:=]/.test(l) && !/^[@-]*\s*(echo|printf)\b/.test(l))
}
// How these lines call a command: the arguments of each call. `open` are those that only a shell or CI can fill in.
function callsOf(lines, command) {
  const out = []
  for (const line of lines) {
    for (const m of line.matchAll(new RegExp(`(?:^|[\\s"'\`(@/=])(?:${command})(?=$|[\\s"'\`;&|),\\]])`, 'g'))) {
      const word = /\s+(?!\d*[<>])((?:[^\s"'`;&|()<>]|"[^"]*"|'[^']*')+)/y, args = []
      word.lastIndex = m.index + m[0].length
      for (let w; (w = word.exec(line));) args.push(w[1].replace(/["']/g, ''))
      const open = [m[1] ?? '', ...args].some((a) => /[$`{}]/.test(a))
      out.push({ args: open ? [] : args, toolchain: m[1], open })
    }
  }
  return out
}

// --- Rust ---

const cargo = (command) => `(?:cargo|\\$\\(CARGO\\))(?:\\s+\\+([^\\s]+))?\\s+(?:${command})`
const option = (args, ...names) => args.flatMap((a, i) => names.flatMap((n) => (a === n ? [args[i + 1] ?? ''] : a.startsWith(`${n}=`) ? [a.slice(n.length + 1)] : [])))

function rust({ dir, top, jobs, all, fix }) {
  let meta
  // If cargo can't make sense of the project, what it says about that is the result.
  try { meta = JSON.parse(output(dir, 'cargo', 'metadata', '--no-deps', '--format-version', '1')) } catch { return { covers: jobs.map((j) => j.dir), tests: { cwd: dir, cmd: 'cargo', args: ['metadata', '--no-deps', '--format-version', '1'] } } }
  const cwd = meta.workspace_root, lines = commandsOf(top, cwd), missing = []
  const packages = meta.packages.map((p) => ({ name: p.name, dir: path.dirname(p.manifest_path), features: Object.keys(p.features ?? {}), uses: p.dependencies.filter((d) => d.path).map((d) => d.path) }))
  const covers = unique([cwd, ...packages.map((p) => p.dir)])
  const changed = unique(jobs.filter((j) => covers.includes(j.dir)).flatMap((j) => j.changed))
  const of = (f) => packages.filter((p) => inside(p.dir, f)).sort((a, b) => b.dir.length - a.dir.length)[0]
  const mine = unique(changed.map(of))
  // The workspace's own files concern every package.
  const every = all || !mine.length || changed.some((f) => path.dirname(f) === cwd && /Cargo\.(toml|lock)$/.test(f) && packages.length > 1) || mine.includes(undefined)
  // What uses the changed ones is tested with them.
  const users = new Set(every ? packages : mine)
  for (const p of users) for (const q of packages) if (q.uses.includes(p.dir)) users.add(q)

  // As the project's own call has it: which features, and what to leave out.
  const calls = callsOf(lines, cargo('test|nextest\\s+run|llvm-cov(?:\\s+nextest)?')).map((c) => c.args.slice(0, c.args.includes('--') ? c.args.indexOf('--') : undefined))
  const left = unique(calls.flatMap((a) => option(a, '--exclude')))
  const wants = calls.filter((a) => !a.some((x) => /^(-p|--package|--manifest-path|--target)\b/.test(x)))
    .map((a) => ({ all: a.includes('--all-features'), none: a.includes('--no-default-features'), names: option(a, '--features', '-F').flatMap((s) => s.split(/[\s,]+/)).filter(Boolean) }))
    .sort((a, b) => b.all - a.all || a.none - b.none || b.names.length - a.names.length)[0]
  const tested = [...users].filter((p) => !left.includes(p.name))
  const names = (wants?.names ?? []).filter((n) => (n.includes('/') ? tested.some((p) => n.startsWith(`${p.name}/`)) : tested.some((p) => p.features.includes(n))))
  const features = wants?.all ? ['--all-features'] : [...(wants?.none ? ['--no-default-features'] : []), ...(names.length ? ['--features', names.join(',')] : [])]

  // Warnings that fail the project's build fail here; cargo's own switch for it builds nothing again.
  const env = lines.some((l) => /RUSTFLAGS\b.*-D\s*warnings/.test(l)) ? { CARGO_BUILD_WARNINGS: 'deny' } : {}
  const out = { missing, covers }
  if (tested.length) out.tests = { cwd, env, cmd: 'cargo', args: ['test', '--quiet', ...(every ? ['--workspace', ...left.flatMap((n) => ['--exclude', n])] : tested.flatMap((p) => ['-p', p.name])), ...features], all: every, count: (o) => sum(o, /^test result: \w+\. (\d+) passed/gm, 'passed') }
  else missing.push({ name: 'tests', why: `the project leaves ${left.join(', ')} out of its own` })

  const denies = (a) => /-D\s*warnings|--deny[= ]warnings/.test(a.join(' '))
  const clippy = callsOf(lines, cargo('clippy')).filter((c) => !c.args.includes('--fix') && (!c.args.length || c.args[0].startsWith('-')))
  if (clippy.length || has(cwd, 'clippy.toml') || has(cwd, '.clippy.toml') || /^\[(workspace\.)?lints\.clippy\]/m.test(read(path.join(cwd, 'Cargo.toml')))) {
    // The strictest of its calls, unless that's for another machine or compiler.
    const call = clippy.filter((c) => !c.open && !c.toolchain && !c.args.some((a) => /^--(target|manifest-path)\b/.test(a)))
      .sort((a, b) => denies(b.args) - denies(a.args) || b.args.includes('--all-features') - a.args.includes('--all-features') || b.args.length - a.args.length)[0]
    const args = (call?.args ?? ['--workspace', '--all-targets', ...features]).filter((a) => a !== '--quiet' && a !== '-q')
    const strict = lines.some((l) => /-D\s*warnings/.test(l) && !/RUSTDOCFLAGS|cargo\s+(\+\S+\s+)?doc\b/.test(l))
    if (strict && !denies(args)) args.push(...(args.includes('--') ? [] : ['--']), '-D', 'warnings')
    out.lint = { cwd, env, cmd: 'cargo', args: ['clippy', '--quiet', ...args] }
  }
  const formats = callsOf(lines, cargo('fmt'))
  if (formats.length || lines.some((l) => /rustfmt/.test(l)) || has(cwd, 'rustfmt.toml') || has(cwd, '.rustfmt.toml')) {
    // Another compiler's formatter knows other rules.
    const toolchain = formats.length && formats.every((c) => c.toolchain) ? (formats.find((c) => !c.open) ?? formats[0]).toolchain : null
    if (toolchain && !output(cwd, 'rustup', 'toolchain', 'list').split('\n').some((l) => l.startsWith(toolchain))) missing.push({ name: 'format', why: `the project uses \`cargo +${toolchain} fmt\`, and that toolchain isn't installed`, minor: true })
    else out.format = { cwd, cmd: 'cargo', args: [...(toolchain ? [`+${toolchain}`] : []), 'fmt', ...(every ? ['--all'] : mine.flatMap((p) => ['-p', p.name])), ...(fix ? [] : ['--', '--check'])] }
  }
  return out
}

// --- Go ---

// The modules of this repository that use the one in `dir` as it is on the disk, by go.work or a replace.
function goUsers(dir, top) {
  const modules = named(top, ['go.mod']).map((f) => path.join(top, path.dirname(f)))
  if (modules.length < 2) return []
  const at = above(dir, top).find((d) => has(d, 'go.work'))
  const work = at ? [...read(path.join(at, 'go.work')).replace(/\/\/.*$/gm, '').matchAll(/^\s*(?:use\s+)?(\.{1,2}(?:\/\S*)?)\s*$/gm)].map((m) => path.resolve(at, m[1])) : []
  const text = (d) => read(path.join(d, 'go.mod')).replace(/\/\/.*$/gm, '')
  const uses = (user, used) => {
    if ([...text(user).matchAll(/=>\s*(\.{1,2}(?:\/\S*)?)\s*$/gm)].some((m) => path.resolve(user, m[1]) === used)) return true
    const name = text(used).match(/^module\s+"?([^\s"]+)/m)?.[1]
    return Boolean(name) && work.includes(user) && work.includes(used) && new RegExp(`(^|\\s)${escape(name)}\\s+v`, 'm').test(text(user))
  }
  const found = new Set([dir])
  for (const d of found) for (const m of modules) if (uses(m, d)) found.add(m)
  found.delete(dir)
  return [...found]
}

function go({ dir, top, changed, all, fix }) {
  // go itself leaves these folders out, too.
  const files = (all ? output(dir, 'git', 'ls-files', '-z', '-co', '--exclude-standard', '*.go').split('\0') : changed.filter((f) => f.endsWith('.go')).map((f) => path.relative(dir, f))).filter((f) => f && has(dir, f) && !/(^|\/)(vendor|testdata)\//.test(f))
  const missing = []
  // go runs only the tests whose package or its imports changed, and knows the results of the others.
  const test = (cwd) => ({ cwd, cmd: 'go', args: ['test', './...'], all: true, count: (o) => `${(o.match(/^ok\s/gm) ?? []).length} packages`, trim: (o) => o.split('\n').filter((l) => !/^(ok|\?)\s/.test(l)).join('\n') })
  const out = { missing, tests: [dir, ...(all ? [] : goUsers(dir, top))].map(test) }
  const setUp = ['.golangci.yml', '.golangci.yaml', '.golangci.toml', '.golangci.json'].some((f) => has(top, f) || has(dir, f)), linter = setUp && onPath('golangci-lint')
  if (setUp && !linter) missing.push({ name: 'lint', why: "golangci-lint is set up here and not installed; `go vet` ran instead", minor: true })
  out.lint = linter ? { cwd: dir, cmd: linter, args: ['run', ...(fix ? ['--fix'] : [])] } : { cwd: dir, cmd: 'go', args: ['vet', './...'] }
  if (files.length) out.format = fix ? { cwd: dir, cmd: 'gofmt', args: ['-w', ...files] } : { cwd: dir, cmd: 'sh', args: ['-c', 'l="$(gofmt -l "$@")" && [ -z "$l" ] || { echo "not formatted (gofmt): $l"; exit 1; }', 'sh', ...files], shown: `gofmt -l ${files.join(' ')}` }
  return out
}

// --- Python ---

function python({ dir, top, changed, all, fix }) {
  const lines = commandsOf(top, dir), missing = [], out = { missing }
  const settings = ['pyproject.toml', 'setup.cfg', 'tox.ini', 'pytest.ini', 'mypy.ini', '.mypy.ini', '.flake8'].map((f) => read(path.join(dir, f))).join('\n').split(/^(?=\[)/m)
  // The settings of a tool, null without any.
  const section = (name) => { const s = settings.filter((s) => new RegExp(`^\\[(tool[.:])?(${name})\\]`).test(s)); return s.length ? s.join('\n') : null }
  const venv = [process.env.VIRTUAL_ENV, path.join(dir, '.venv'), path.join(dir, 'venv'), path.join(top, '.venv')].find((v) => v && has(v, 'bin/python'))
  const env = venv ? { VIRTUAL_ENV: venv, PATH: `${venv}/bin:${process.env.PATH}` } : {}
  // Not one that would install itself now, in whatever version.
  const tool = (name) => (venv && has(venv, 'bin', name) ? path.join(venv, 'bin', name) : onPath(name)?.startsWith('/usr/games/') ? null : onPath(name))
  const step = (cmd, ...args) => ({ cwd: dir, env, cmd, args })
  const lacks = (name, cmd) => { missing.push({ name, why: `the project uses ${cmd}, which isn't in a .venv here or in PATH`, minor: name === 'lint' || name === 'format' }) }
  const place = (a) => !a.startsWith('-') && (a.endsWith('.py') ? has(dir, a) : has(dir, a) && fs.statSync(path.join(dir, a)).isDirectory())

  const files = output(dir, 'git', 'ls-files', '-z', '-co', '--exclude-standard', '*.py', '*.pyi').split('\0').filter((f) => f && has(dir, f))
  const mine = changed.filter((f) => /\.pyi?$/.test(f)).map((f) => path.relative(dir, f)), there = mine.filter((f) => has(dir, f))

  const pytest = section('pytest(\\.ini_options)?'), names = pytest?.match(/^\s*python_files\s*=\s*(\[[^\]]*\]|.*(?:\n[ \t]+\S.*)*)/m)?.[1]
  const patterns = names ? names.match(/[^\s[\]"',]+/g)?.map((g) => new RegExp(`${g.includes('/') ? '(^|/)' : '^'}${escape(g).replaceAll('\\*', '.*').replaceAll('\\?', '.')}$`)) ?? [] : [/^test_.*\.py$/, /^.*_test\.py$/]
  const isTest = (f) => patterns.some((p) => p.test(p.source.startsWith('^') ? path.basename(f) : f))
  const usesPytest = pytest !== null || lines.some((l) => /\bpytest\b/.test(l)) || files.some((f) => path.basename(f) === 'conftest.py')
  // The project's own command, unless it names only some of the tests.
  const other = lines.map((l) => l.match(/\bpython[\d.]*\s+((?:-m\s+unittest|manage\.py\s+test)\b[^"'`;&|${]*)/)?.[1].trim().split(/\s+/)).find((a) => a && (!a[2] || a[2][0] === '-' || (a[0] === '-m' && a[2] === 'discover')) && (a[0] === '-m' || has(dir, a[0])))
  if (other && !usesPytest) out.tests = { ...step(venv ? path.join(venv, 'bin/python') : 'python3', ...other), all: true, count: (o) => o.match(/^Ran (\d+ tests?)/m)?.[1] }
  else if (files.some(isTest)) {
    const cmd = tool('pytest'), setUp = changed.some((f) => !/\.pyi?$/.test(f) || !has(f))
    if (cmd) {
      const related = all || setUp ? [] : importers(dir, files, mine).filter(isTest)
      const args = ['-q', '--tb=short', ...(settings.some((s) => /--cov\b/.test(s)) ? ['--no-cov'] : []), ...related]
      // As a module it also finds what's in this folder, so only if the project doesn't call it by its name.
      const byName = lines.some((l) => /(^|[;&|@]\s*|\brun:?\s+|=\s*|\brun\(["'])pytest\b/.test(l)) && !lines.some((l) => /-m\s+pytest\b/.test(l))
      const run = byName ? step(cmd, ...args) : venv && cmd.startsWith(venv) ? step(path.join(venv, 'bin/python'), '-m', 'pytest', ...args) : { ...step(cmd, ...args), env: { ...env, PYTHONPATH: [dir, process.env.PYTHONPATH].filter(Boolean).join(':') } }
      out.tests = { ...run, all: !related.length, count: (o) => o.match(/(\d+ (?:passed|failed|error)[^\n]*?) in [\d.]+s/)?.[1] }
      // 5: the changed files have no tests in them, such as one with helpers.
      if (related.length) Object.assign(out.tests, { passes: [5], shown: `pytest -q ${related.join(' ')}` })
    } else if (usesPytest) lacks('tests', 'pytest')
    else {
      // Without pytest and with no sign of it, unittest runs what pytest would, or the reason is said here.
      const plain = plainTests({ dir, top, files, mine, all: all || setUp, isTest, python: venv ? path.join(venv, 'bin/python') : 'python3', env })
      if (plain.why) missing.push({ name: 'tests', why: plain.why })
      else out.tests = { ...step(plain.cmd, ...plain.args), env: plain.env, all: plain.all, judge: plain.judge, shown: plain.shown, count: (o) => o.match(/^Ran (\d+ tests?)/m)?.[1] }
    }
  } else if (languagesIn(dir).includes('python') && files.some((f) => /(^|\/)tests?(\.py$|\/)/.test(f) && !/__init__\.pyi?$/.test(f))) missing.push({ name: 'tests', why: "they aren't pytest's: run the project's own command for them" })

  // mypy follows what a file imports, not who imports it.
  const mypy = section('mypy'), mypyCalls = callsOf(lines, 'mypy')
  const pyright = section('(based)?pyright') !== null || has(dir, 'pyrightconfig.json') || callsOf(lines, '(?:based)?pyright').length > 0
  if (mypy !== null || mypyCalls.length) {
    const own = mypyCalls.find((c) => c.args.some(place) || c.args.some((a) => /^(-[pm]|--(package|module))$/.test(a)))?.args.filter((a) => !/^--(install-types|non-interactive)$/.test(a))
    const configured = /^\s*(files|packages|modules)\s*=/m.test(mypy ?? '')
    const args = configured ? [] : own ?? (all ? ['.'] : unique([...there, ...importers(dir, [...files, ...mine], mine).filter((f) => has(dir, f))]))
    if (!tool('mypy')) lacks('types', 'mypy')
    else if (configured || args.length) out.types = step(tool('mypy'), ...args)
  } else if (pyright) {
    const cmd = tool('basedpyright') ?? tool('pyright')
    if (cmd) out.types = step(cmd)
    else lacks('types', 'pyright')
  } else if (settings.some((s) => /^\[tool\.ty[.\]]/.test(s)) || has(dir, 'ty.toml') || callsOf(lines, 'ty\\s+check').length) {
    if (tool('ty')) out.types = step(tool('ty'), 'check')
    else lacks('types', 'ty')
  }

  // The changed files, less those the project's own calls don't look at.
  const looked = (command) => {
    const calls = callsOf(lines, command).map((c) => c.args.filter(place)), scope = calls.length && calls.every((c) => c.length) ? unique(calls.flat()) : ['.']
    return all ? scope : there.filter((f) => scope.some((p) => inside(path.join(dir, p), path.join(dir, f))))
  }
  const checked = looked('ruff\\s+check|flake8'), formatted = looked('ruff\\s+format|black')
  const usesRuff = settings.some((s) => /^\[tool\.ruff[.\]]/.test(s)) || has(dir, 'ruff.toml') || has(dir, '.ruff.toml') || lines.some((l) => /\bruff\b/.test(l))
  const ruffFormats = section('ruff\\.format') !== null || lines.some((l) => /\bruff[ -]format\b/.test(l)), black = section('black')
  // A file that's named gets checked even if the settings exclude it, but for this.
  if (usesRuff && checked.length) {
    if (tool('ruff')) out.lint = step(tool('ruff'), 'check', '--quiet', '--force-exclude', ...(fix ? ['--fix'] : []), ...checked)
    else lacks('lint', 'ruff')
  } else if ((section('flake8') !== null || callsOf(lines, 'flake8').length) && checked.length) {
    if (tool('flake8')) out.lint = step(tool('flake8'), ...checked)
    else lacks('lint', 'flake8')
  }
  if (ruffFormats && formatted.length) {
    if (tool('ruff')) out.format = step(tool('ruff'), 'format', '--quiet', '--force-exclude', ...(fix ? [] : ['--check']), ...formatted)
    else lacks('format', 'ruff')
  } else if ((black !== null || lines.some((l) => /\bblack\b/.test(l))) && formatted.length) {
    const excluded = [...(black ?? '').matchAll(/^(?:extend-|force-)?exclude\s*=\s*('''|"""|'|")([^]*?)\1/gm)].map((m) => (m[1][0] === '"' ? m[2].replaceAll('\\\\', '\\') : m[2]))
    if (tool('black')) out.format = step(tool('black'), '--quiet', ...(fix ? [] : ['--check']), ...(excluded.length ? ['--force-exclude', excluded.length > 1 ? excluded.map((e) => `(?:${e})`).join('|') : excluded[0]] : []), ...formatted)
    else lacks('format', 'black')
  }
  return out
}

// What pytest would run as unittest's tests: the same files, each named as pytest names it (from the first folder
// above it without __init__.py, as its default import mode does). One Python process imports them, judges what
// pytest would collect or run differently, and runs them only if that is all unittest's: a hang on import is
// bounded by the alarm, a test run is not, and it is killed like any other check. Its verdict comes in a file, as
// the modules print what they like. (winfer-probe)
const UNITTEST_RUN = `import ast, importlib, inspect, json, signal, sys, unittest  # winfer-probe
verdict, pairs = sys.argv[1], sys.argv[2:]
def say(why, count=0, done=False):
    with open(verdict, 'w') as f: json.dump({'why': why, 'count': count, 'done': done}, f)
def stop(why):
    say(why)
    sys.exit(0)
def source(file):  # what pytest does that unittest doesn't, as the source has it
    tree = ast.parse(open(file, 'rb').read(), file)
    for n in ast.walk(tree):
        if isinstance(n, (ast.Import, ast.ImportFrom)) and any('pytest' in (getattr(n, 'module', None) or '') + a.name for a in n.names): return 'imports pytest'
        if isinstance(n, ast.Name) and n.id == 'pytest': return 'uses pytest'
    return None
SETUP = ('setup', 'teardown', 'setup_module', 'teardown_module', 'setup_function', 'teardown_function', 'setup_class', 'teardown_class', 'setup_method', 'teardown_method', 'load_tests', '__test__', 'pytestmark', 'pytest_plugins')
def inside(cls):  # what a TestCase class has that pytest would collect or run differently
    if getattr(cls, '__test__', None) is not None: return f'{cls.__name__} sets __test__'
    for attr in dir(cls):
        try: val = getattr(cls, attr)
        except Exception: return f'{cls.__name__}.{attr} can not be read'
        if attr in SETUP or attr.startswith('pytest_'): return f'{cls.__name__} has {attr}'
        if attr.startswith('test') and inspect.iscoroutinefunction(val): return f'{cls.__name__}.{attr} is async'
        if inspect.isclass(val) and attr.startswith(('Test', 'test')): return f'{cls.__name__} has a nested test class {attr}'
    return None
def live(mod):  # what the module's namespace has: a name here is collected by pytest whatever it is bound to
    for name, obj in vars(mod).items():
        if name in SETUP or name.startswith('pytest_'): return f'has {name}'
        if inspect.isclass(obj) and issubclass(obj, unittest.TestCase):
            r = inside(obj)
            if r: return r
        elif name.startswith(('Test', 'test')) and inspect.isclass(obj) and not obj.__module__.startswith('unittest'): return f'{name} is a test-named class that is not a TestCase'
        elif name.startswith('test') and callable(obj): return f'{name} is a test-named function, which unittest does not run'
    return None
signal.alarm(5)  # the imports and the judging, only
names = []
for pair in pairs:
    file, name = pair.split('=', 1)
    try: r = source(file)
    except SyntaxError: r = "doesn't parse"
    if r: stop(f'{file} {r}')
    names.append((file, name))
for file, name in names:
    try: mod = importlib.import_module(name)
    except SystemExit: stop(f'{file} exits when it is imported')
    except BaseException: stop(f'{file} does not import')
    r = live(mod)
    if r: stop(f'{file} {r}')
count = unittest.defaultTestLoader.loadTestsFromNames([n for _, n in names]).countTestCases()
if not count: stop('unittest finds no tests in these files')
signal.alarm(0)
say('', count)
result = unittest.main(module=None, argv=['python -m unittest', *[n for _, n in names]], exit=False).result
say('', count, True)  # a test can end the process, with 0 as well
sys.exit(0 if result.wasSuccessful() else 1)
`
function plainTests({ dir, top, files, mine, all, isTest, python, env }) {
  const skip = ['.*', '_darcs', 'build', 'CVS', 'dist', 'node_modules', 'venv', '*.egg']
  // What pytest collects here, less the folders it skips; each must be one git knows of, or it's not what's checked.
  const found = output(dir, 'find', '.', '-mindepth', '1', '(', ...skip.flatMap((s, i) => (i ? ['-o'] : []).concat(['-name', s])), ')', '-prune', '-o', '-type', 'f', '(', '-name', 'test_*.py', '-o', '-name', '*_test.py', ')', '-print').split('\n').filter(Boolean).map((f) => f.slice(2))
  const unlisted = found.find((f) => !files.includes(f))
  if (unlisted) return { why: `${unlisted} isn't in git's list of files` }
  const picked = all ? [] : importers(dir, files, mine).filter(isTest)
  // As pytest does: what the change concerns, else all of them.
  const use = picked.length ? picked : found
  if (!use.length) return { why: 'no test files are found here' }
  if (has(dir, '__init__.py')) return { why: "the project's folder is a package itself" }
  // Settings pytest reads, from the folders above and from anywhere below that pytest would collect from, git-ignored or not.
  if (Object.keys(process.env).some((k) => /^PYTEST_/.test(k))) return { why: 'pytest is set up in the environment' }
  if (above(dir, top).some((d) => ['pytest.ini', '.pytest.ini', 'conftest.py'].some((f) => has(d, f)) || /^\[(tool[.:])?pytest/m.test(['setup.cfg', 'tox.ini', 'pyproject.toml'].map((f) => read(path.join(d, f))).join('\n')))) return { why: 'pytest is set up in a folder above it' }
  const settings = output(dir, 'find', '.', '-mindepth', '1', '(', ...skip.flatMap((s, i) => (i ? ['-o'] : []).concat(['-name', s])), ')', '-prune', '-o', '-type', 'f', '(', '-name', 'conftest.py', '-o', '-name', 'pytest.ini', '-o', '-name', '.pytest.ini', '-o', '-name', 'tox.ini', '-o', '-name', 'setup.cfg', '-o', '-name', 'pyproject.toml', ')', '-print').split('\n').filter(Boolean)
  const set = settings.find((f) => !/\/(tox\.ini|setup\.cfg|pyproject\.toml)$/.test(f) || /^\[(tool[.:])?pytest/m.test(read(path.join(dir, f))))
  if (set) return { why: `pytest is set up in ${set.slice(2)}` }
  const roots = new Set(), named = []
  for (const f of use) {
    let root = path.dirname(f)
    while (root !== '.' && has(dir, root, '__init__.py')) root = path.dirname(root)
    const name = path.relative(root, f).replace(/\.py$/, '').replaceAll('/', '.')
    if (!name.split('.').every((p) => /^[A-Za-z_]\w*$/.test(p))) return { why: `${f} has a name that Python can't import` }
    if (root !== '.') roots.add(root)
    named.push({ f, name })
  }
  if (new Set(named.map((n) => n.name)).size !== named.length) return { why: 'two of the test files have the same name' }
  const pathed = { ...env, PYTHONPATH: [...[...roots].map((r) => path.join(dir, r)), process.env.PYTHONPATH].filter(Boolean).join(path.delimiter) }
  // The verdict file is read when the process ends; a process that ends before it is written was stopped by the alarm.
  const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'winfer-probe-')), verdict = path.join(scratch, 'verdict.json')
  return { cmd: python, args: ['-c', UNITTEST_RUN, verdict, ...named.map((n) => `${n.f}=${n.name}`)], all: !picked.length, env: pathed, judge: verdict, shown: `python -m unittest ${named.map((n) => n.name).join(' ')}` }
}

// The files that import one of these, directly or through others. A name that fits several files stands for all of them.
function importers(dir, files, changed) {
  const byName = new Map(), known = new Set(files), users = new Map()
  const add = (map, key, value) => { if (!map.has(key)) map.set(key, []); map.get(key).push(value) }
  for (const f of files) {
    const parts = f.replace(/(\/__init__)?\.pyi?$/, '').split('/')
    parts.forEach((_, i) => add(byName, parts.slice(i).join('.'), f))
  }
  const link = (from, to) => { if (from !== to) add(users, to, from) }
  for (const f of files) {
    const text = read(path.join(dir, f)), here = path.dirname(f)
    // Importing a.b.c also runs a and a.b.
    const absolute = (name) => name.split('.').forEach((_, i, p) => { for (const t of byName.get(p.slice(0, i + 1).join('.')) ?? []) if (i || p.length === 1 || t.endsWith('/__init__.py')) link(f, t) })
    const at = (p) => { for (const t of [`${p}.py`, `${p}.pyi`, `${p}/__init__.py`]) if (known.has(path.normalize(t))) link(f, path.normalize(t)) }
    for (const m of text.matchAll(/^[ \t]*import[ \t]+([\w., \t]+)/gm)) for (const n of m[1].split(',')) absolute(n.trim().split(/\s/)[0])
    for (const m of text.matchAll(/^[ \t]*from[ \t]+(\.*)([\w.]*)[ \t]+import[ \t]+(\([^)]*\)|[^\n#]+)/gm)) {
      const names = m[3].replace(/[()]|#[^\n]*/g, ' ').split(',').map((n) => n.trim().split(/\s/)[0]).filter((n) => /^\w+$/.test(n))
      if (!m[1]) for (const n of [m[2], ...names.map((n) => `${m[2]}.${n}`)]) absolute(n)
      else {
        const base = path.join(here, '../'.repeat(m[1].length - 1), m[2].replaceAll('.', '/'))
        for (const p of [base, ...names.map((n) => path.join(base, n))]) at(p)
      }
    }
    for (let d = here; ; d = path.dirname(d)) { const c = path.normalize(`${d}/conftest.py`); if (known.has(c)) link(f, c); if (d === '.' || d === '/') break }
  }
  const found = new Set(changed)
  for (const f of found) for (const u of users.get(f) ?? []) found.add(u)
  return [...found].filter((f) => known.has(f))
}

const onPath = (name) => (process.env.PATH ?? '').split(':').map((d) => path.join(d, name)).find((f) => fs.existsSync(f)) ?? null
const sum = (text, re, unit) => `${[...text.matchAll(re)].reduce((n, m) => n + Number(m[1]), 0)} ${unit}`

// What to run for the changed files, or for all projects from `base` on: { types, tests, lint, format }, each a
// list of steps, and what's missing: { name, why, dir, minor }.
function plan({ top, base, here, changed, all, fix }) {
  const jobs = new Map(), out = { types: [], tests: [], lint: [], format: [], missing: [] }
  const job = (language, dir) => { const key = `${language} ${dir}`; if (!jobs.has(key)) jobs.set(key, { language, dir, top, all, fix, changed: [] }); return jobs.get(key) }
  if (all) {
    for (const l of here ? languagesIn(here) : []) job(l, here)
    const examples = new Set()
    for (const l of Object.keys(MARKERS)) {
      for (const f of named(base, MARKERS[l])) {
        const dir = projectOf(l, path.join(base, f), base)
        if (EXAMPLE.test(path.relative(base, dir))) examples.add(dir)
        else job(l, dir)
      }
    }
    out.examples = [...examples]
  }
  for (const f of changed) for (const l of Object.keys(FILES)) if (FILES[l].test(f)) { const dir = projectOf(l, f, top); if (dir) job(l, dir).changed.push(f) }
  const covered = new Set(), rustJobs = [...jobs.values()].filter((j) => j.language === 'rust')
  for (const j of [...jobs.values()].sort((a, b) => a.dir.length - b.dir.length)) {
    // The packages of a Rust workspace are one project.
    if (j.language === 'rust' && covered.has(j.dir)) continue
    const steps = { rust, go, python }[j.language]({ ...j, jobs: rustJobs })
    for (const d of steps.covers ?? []) covered.add(d)
    for (const m of steps.missing ?? []) out.missing.push({ ...m, dir: j.dir })
    for (const n of ['types', 'tests', 'lint', 'format']) out[n].push(...[steps[n]].flat().filter(Boolean))
  }
  out.examples = (out.examples ?? []).filter((d) => !covered.has(d))
  return out
}

module.exports = { plan, languagesIn, jsProjectOf, jsProjectsBelow, ownTest, hasLock, rootTestCoverage, packageChecks, packageDirOf, packageDirsBelow, watches, workspacePackages, unbuiltDependency, isOurs: (f) => Object.values(FILES).some((re) => re.test(f)) }
