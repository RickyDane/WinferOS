// winfer-check's part for Rust, Go and Python. It runs what a project uses itself, going by its settings, CI and
// task files: a formatter nobody uses there would rewrite all of it.
'use strict'
const { spawnSync } = require('node:child_process')
const fs = require('node:fs')
const path = require('node:path')

const read = (f) => { try { return fs.readFileSync(f, 'utf8') } catch { return '' } }
const has = (...p) => fs.existsSync(path.join(...p))
const unique = (l) => [...new Set(l)]
const output = (cwd, cmd, ...args) => spawnSync(cmd, args, { cwd, encoding: 'utf8', maxBuffer: 2 ** 28 }).stdout ?? ''
const inside = (dir, f) => f === dir || f.startsWith(dir.endsWith('/') ? dir : `${dir}/`)

const MARKERS = { rust: ['Cargo.toml'], go: ['go.mod'], python: ['pyproject.toml', 'setup.py', 'setup.cfg', 'pytest.ini', 'tox.ini', 'requirements.txt'] }
const FILES = { rust: /\.rs$|(^|\/)Cargo\.(toml|lock)$/, go: /\.go$|(^|\/)go\.(mod|sum)$/, python: /\.pyi?$|(^|\/)(pyproject\.toml|setup\.cfg|pytest\.ini)$/ }
const languagesIn = (dir) => Object.keys(MARKERS).filter((l) => MARKERS[l].some((m) => has(dir, m)))

// The folder of the project a file belongs to, at most the repository's.
function projectOf(language, file, top) {
  for (let d = path.dirname(file); inside(top, d); d = path.dirname(d)) {
    if (MARKERS[language].some((m) => has(d, m))) return d
    if (path.dirname(d) === d) break
  }
  return language === 'python' ? top : null
}

// Where a project writes down the commands it's checked with.
function commandsOf(top, dir) {
  const files = unique([top, dir]).flatMap((d) => ['Makefile', 'makefile', 'justfile', 'Justfile', 'Taskfile.yml', 'tox.ini', 'noxfile.py', '.pre-commit-config.yaml', '.gitlab-ci.yml', 'lefthook.yml', '.cargo/config.toml'].map((f) => path.join(d, f)))
  try { files.push(...fs.readdirSync(path.join(top, '.github/workflows')).map((f) => path.join(top, '.github/workflows', f))) } catch {}
  return files.map(read).join('\n').replace(/\\\n\s*/g, ' ')
}

function rust({ dir, top, changed, all, fix }) {
  let meta
  try { meta = JSON.parse(output(dir, 'cargo', 'metadata', '--no-deps', '--format-version', '1')) } catch { return { why: 'cargo metadata failed' } }
  const cwd = meta.workspace_root, own = commandsOf(top, cwd)
  const packages = meta.packages.map((p) => ({ name: p.name, dir: path.dirname(p.manifest_path), uses: p.dependencies.filter((d) => d.path).map((d) => d.path) }))
  const of = (f) => packages.filter((p) => inside(p.dir, f)).sort((a, b) => b.dir.length - a.dir.length)[0]
  const mine = unique(changed.map(of))
  // The workspace's own files concern every package.
  const every = all || !mine.length || changed.some((f) => path.dirname(f) === cwd && /Cargo\.(toml|lock)$/.test(f) && packages.length > 1) || mine.includes(undefined)
  const users = new Set(every ? [] : mine)
  for (const p of users) for (const q of packages) if (q.uses.includes(p.dir)) users.add(q)
  const flags = (l) => l.flatMap((p) => ['-p', p.name]), these = every ? ['--workspace'] : flags(mine)
  const out = { tests: { cwd, cmd: 'cargo', args: ['test', '--quiet', ...these], all: every, count: (o) => sum(o, /^test result: \w+\. (\d+) passed/gm, 'passed') } }
  const others = [...users].filter((p) => !mine.includes(p))
  if (others.length && !every) out.types = { cwd, cmd: 'cargo', args: ['check', '--quiet', '--all-targets', ...flags(others)] }
  const clippy = own.match(/cargo\s+(\+\S+\s+)?clippy([^\n"'`|;&#]*)/)
  if (clippy || has(cwd, 'clippy.toml') || has(cwd, '.clippy.toml') || /^\[(workspace\.)?lints\.clippy\]/m.test(read(path.join(cwd, 'Cargo.toml')))) {
    const given = (clippy?.[2] ?? '').trim().split(/\s+/).filter(Boolean)
    // As the project calls it, unless that's for another machine.
    const usable = clippy && !clippy[1] && !given.some((a) => /[${}]|^--(target|manifest-path)\b/.test(a))
    out.lint = { cwd, cmd: 'cargo', args: ['clippy', ...(usable ? given : ['--workspace', '--all-targets', ...(/-D\s*warnings/.test(own) ? ['--', '-D', 'warnings'] : [])])] }
    if (!out.lint.args.includes('--quiet')) out.lint.args.splice(1, 0, '--quiet')
  }
  if (/cargo\s+(\+\S+\s+)?fmt|rustfmt/.test(own) || has(cwd, 'rustfmt.toml') || has(cwd, '.rustfmt.toml')) {
    out.format = { cwd, cmd: 'cargo', args: ['fmt', ...(every ? ['--all'] : flags(mine)), ...(fix ? [] : ['--', '--check'])] }
  }
  return out
}

function go({ dir, top, changed, all, fix }) {
  const files = all ? output(dir, 'git', 'ls-files', '-z', '-co', '--exclude-standard', '*.go').split('\0').filter((f) => f && has(dir, f) && !/(^|\/)vendor\//.test(f)) : changed.filter((f) => f.endsWith('.go') && has(f)).map((f) => path.relative(dir, f))
  // go runs only the tests whose package or its imports changed, and knows the results of the others.
  const out = { tests: { cwd: dir, cmd: 'go', args: ['test', './...'], all: true, count: (o) => `${(o.match(/^ok\s/gm) ?? []).length} packages`, trim: (o) => o.split('\n').filter((l) => !/^(ok|\?)\s/.test(l)).join('\n') } }
  const linter = ['.golangci.yml', '.golangci.yaml', '.golangci.toml', '.golangci.json'].some((f) => has(top, f) || has(dir, f)) && onPath('golangci-lint')
  out.lint = linter ? { cwd: dir, cmd: linter, args: ['run', ...(fix ? ['--fix'] : [])] } : { cwd: dir, cmd: 'go', args: ['vet', './...'] }
  if (files.length) out.format = fix ? { cwd: dir, cmd: 'gofmt', args: ['-w', ...files] } : { cwd: dir, cmd: 'sh', args: ['-c', 'l="$(gofmt -l "$@")" && [ -z "$l" ] || { echo "not formatted (gofmt): $l"; exit 1; }', 'sh', ...files], shown: `gofmt -l ${files.join(' ')}` }
  return out
}

function python({ dir, top, changed, all, fix }) {
  const settings = ['pyproject.toml', 'setup.cfg', 'tox.ini', 'pytest.ini'].map((f) => read(path.join(dir, f))).join('\n'), own = commandsOf(top, dir)
  const venvs = [process.env.VIRTUAL_ENV, path.join(dir, '.venv'), path.join(dir, 'venv'), path.join(top, '.venv')].filter(Boolean)
  const tool = (name) => {
    for (const v of venvs) if (has(v, 'bin', name)) return [path.join(v, 'bin', name)]
    // Not one that would install itself now, in whatever version.
    return onPath(name) && !onPath(name).startsWith('/usr/games/') ? [onPath(name)] : null
  }
  const files = output(dir, 'git', 'ls-files', '-z', '-co', '--exclude-standard', '*.py').split('\0').filter((f) => f && has(dir, f))
  const mine = changed.filter((f) => /\.pyi?$/.test(f)).map((f) => path.relative(dir, f)), these = all ? ['.'] : mine.filter((f) => has(dir, f))
  const step = (cmd, ...args) => ({ cwd: dir, cmd: cmd[0], args: [...cmd.slice(1), ...args] })
  const out = {}
  const isTest = (f) => /(^|\/)(test_[^/]*|[^/]*_test)\.py$/.test(f)
  if (files.some(isTest)) {
    const pytest = tool('pytest')
    if (pytest) {
      const setUp = changed.some((f) => !/\.pyi?$/.test(f) || !has(f))
      const related = all || setUp ? [] : importers(dir, files, mine).filter(isTest)
      out.tests = { ...step(pytest, '-q', '--tb=short', ...(/--cov\b/.test(settings) ? ['--no-cov'] : []), ...related), all: !related.length, count: (o) => o.match(/(\d+ (?:passed|failed|error)[^\n]*?) in [\d.]+s/)?.[1] }
      if (related.length) out.tests.shown = `pytest -q ${related.join(' ')}`
    } else out.why = "pytest isn't in a .venv here or in PATH: install the project's development packages first"
  }
  if (these.length) {
    const mypy = (/^\[(tool\.)?mypy\]/m.test(settings) || has(dir, 'mypy.ini') || has(dir, '.mypy.ini')) && tool('mypy')
    const pyright = !mypy && (/^\[tool\.(based)?pyright\]/m.test(settings) || has(dir, 'pyrightconfig.json')) && tool('pyright')
    if (mypy) out.types = step(mypy, ...(/^\s*(files|packages|modules)\s*=/m.test(settings.split(/^\[(?:tool\.)?mypy\]/m)[1]?.split(/^\[/m)[0] ?? '') ? [] : these))
    else if (pyright) out.types = step(pyright)
    const ruff = (/^\[tool\.ruff/m.test(settings) || has(dir, 'ruff.toml') || has(dir, '.ruff.toml') || /\bruff\b/.test(own)) && tool('ruff')
    if (ruff) out.lint = step(ruff, 'check', '--quiet', ...(fix ? ['--fix'] : []), ...these)
    else if ((/^\[flake8\]/m.test(settings) || has(dir, '.flake8')) && tool('flake8')) out.lint = step(tool('flake8'), ...these)
    if (ruff && (/ruff[ -]format/.test(own) || /^\[tool\.ruff\.format\]/m.test(settings))) out.format = step(ruff, 'format', '--quiet', ...(fix ? [] : ['--check']), ...these)
    else if ((/^\[tool\.black\]/m.test(settings) || /\bblack\b/.test(own)) && tool('black')) out.format = step(tool('black'), '--quiet', ...(fix ? [] : ['--check']), ...these)
  }
  return out
}

// The files that import one of these, directly or through others. A name that fits several files stands for all of them.
function importers(dir, files, changed) {
  const byName = new Map(), known = new Set(files), users = new Map()
  const add = (map, key, value) => { if (!map.has(key)) map.set(key, []); map.get(key).push(value) }
  for (const f of files) {
    const parts = f.replace(/(\/__init__)?\.py$/, '').split('/')
    parts.forEach((_, i) => add(byName, parts.slice(i).join('.'), f))
  }
  const link = (from, to) => { if (from !== to) add(users, to, from) }
  for (const f of files) {
    const text = read(path.join(dir, f)), here = path.dirname(f)
    // Importing a.b.c also runs a and a.b.
    const absolute = (name) => name.split('.').forEach((_, i, p) => { for (const t of byName.get(p.slice(0, i + 1).join('.')) ?? []) if (i || p.length === 1 || t.endsWith('/__init__.py')) link(f, t) })
    const at = (p) => { for (const t of [`${p}.py`, `${p}/__init__.py`]) if (known.has(path.normalize(t))) link(f, path.normalize(t)) }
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

// What to run for the changed files, or for all of the project in `here`: { types, tests, lint, format }, each a list
// of steps, and why something can't run.
function plan({ top, here, changed, all, fix }) {
  const jobs = new Map(), out = { types: [], tests: [], lint: [], format: [], why: {} }
  const job = (language, dir) => { const key = `${language} ${dir}`; if (!jobs.has(key)) jobs.set(key, { language, dir, top, all, fix, changed: [] }); return jobs.get(key) }
  if (all && here) for (const l of languagesIn(here)) job(l, here)
  for (const f of changed) for (const l of Object.keys(FILES)) if (FILES[l].test(f)) { const dir = projectOf(l, f, top); if (dir) job(l, dir).changed.push(f) }
  const seen = new Set()
  for (const j of jobs.values()) {
    // The packages of a Rust workspace are one project.
    if (j.language === 'rust') {
      const at = path.dirname(output(j.dir, 'cargo', 'locate-project', '--workspace', '--message-format', 'plain').trim() || `${j.dir}/.`)
      if (seen.has(at)) continue
      seen.add(at)
      j.changed = unique([...jobs.values()].filter((o) => o.language === 'rust' && inside(at, o.dir)).flatMap((o) => o.changed))
    }
    const steps = { rust, go, python }[j.language](j)
    if (steps.why) out.why.tests = steps.why
    for (const n of ['types', 'tests', 'lint', 'format']) if (steps[n]) out[n].push(steps[n])
  }
  return out
}

module.exports = { plan, languagesIn, isOurs: (f) => Object.values(FILES).some((re) => re.test(f)) }
