#!/usr/bin/env python3
"""The tests that run inside a system: suite.py <macos|winferos|debian> <work folder> [--only a,b] [--skip a,b] [--quick].
host.py starts it, here or in a VM. It prints one JSON object per line. Before each test it waits for a line on stdin, which host.py sends
once the computer is quiet, and after it for another: "again" if somebody used the computer meanwhile. Needs Python 3.9 and nothing else. Everything it makes is in the work folder."""
import hashlib, json, os, platform, re, shutil, signal, stat, subprocess, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
CONF = json.load(open(f"{HERE}/tests.json"))
PINS = CONF["pins"]
SYSTEM, W = sys.argv[1], os.path.abspath(sys.argv[2])
ONLY = set(sys.argv[sys.argv.index("--only") + 1].split(",")) if "--only" in sys.argv else None
QUICK = "--quick" in sys.argv
SKIP = set(sys.argv[sys.argv.index("--skip") + 1].split(",")) if "--skip" in sys.argv else set()
LIMIT = 600   # seconds for a single command
MAC, OS = SYSTEM == "macos", SYSTEM == "winferos"
WARM = "/usr/local/lib/winfer-os/warm-worktree"
# The shell an agent's commands run in there, without anybody's start-up files.
SHELL = ["/bin/zsh", "-f", "-c"] if MAC else ["/bin/bash", "-c"]


def say(**event): print(json.dumps(event), flush=True)


def environment():
    path = [f"{W}/tools/node/bin", f"{W}/tools/pnpm/node_modules/.bin", f"{W}/tools/bin"]
    path += ["/usr/bin", "/bin", "/usr/sbin", "/sbin"] if MAC else os.environ["PATH"].split(":") + ["/usr/games"]
    env = {"HOME": os.environ["HOME"], "PATH": ":".join(path), "LANG": "en_US.UTF-8" if MAC else "C.UTF-8", "CI": "true", "TMPDIR": f"{W}/tmp",
           "npm_config_cache": f"{W}/cache/npm", "npm_config_audit": "false", "npm_config_fund": "false", "npm_config_update_notifier": "false",
           "npm_config_prefer_offline": "true", "pnpm_config_store_dir": f"{W}/cache/pnpm",
           "UV_CACHE_DIR": f"{W}/cache/uv", "UV_PYTHON": PINS["python"], "UV_PYTHON_INSTALL_DIR": f"{W}/tools/python", "UV_NO_PROGRESS": "1",
           "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "advice.detachedHead", "GIT_CONFIG_VALUE_0": "false"}
    if MAC: env["UV_PYTHON_PREFERENCE"] = "only-managed"
    return env


ENV = environment()


def sh(cmd, cwd=W, ok=True):
    p = subprocess.Popen([*SHELL, cmd], cwd=cwd, env=ENV, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, errors="replace", start_new_session=True)
    try: out, err = p.communicate(timeout=LIMIT)
    except subprocess.TimeoutExpired:
        os.killpg(p.pid, signal.SIGKILL); p.communicate()   # its own group: the command and what it started
        raise RuntimeError(f"{cmd}: stopped after {LIMIT} s")
    r = subprocess.CompletedProcess(cmd, p.returncode, out, err)
    if ok and r.returncode:
        raise RuntimeError(f"{cmd}: exit {r.returncode}: {(r.stderr or r.stdout)[-600:]}")
    return r


def timed(cmd, cwd=W, ok=True):
    """Seconds from starting the shell to its end."""
    t = time.perf_counter()
    r = sh(cmd, cwd, ok)
    return time.perf_counter() - t, r


def fetch(url, to):
    with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "wow-bench"}), timeout=60) as r, open(to, "wb") as f: shutil.copyfileobj(r, f)


def unpack(url, to, sha):
    """An official build, unpacked into the work folder; nothing is installed."""
    os.makedirs(to, exist_ok=True)
    fetch(url, f"{W}/tmp/dl.tgz")
    with open(f"{W}/tmp/dl.tgz", "rb") as f: assert hashlib.sha256(f.read()).hexdigest() == PINS["sha256"][sha], f"the checksum of {url} is wrong"
    subprocess.run(["tar", "-xzf", f"{W}/tmp/dl.tgz", "-C", to, "--strip-components", "1"], check=True, timeout=300)
    os.remove(f"{W}/tmp/dl.tgz")


def prepare():
    for d in ("tmp", "cache", "tools/bin", "wt"): os.makedirs(f"{W}/{d}", exist_ok=True)
    assert platform.machine() in ("arm64", "aarch64"), "tests.json has the checksums of the ARM64 tools only, so far"
    if MAC:
        say(event="step", text="Node, ripgrep and uv (official builds, in the work folder)")
        unpack(f"https://nodejs.org/dist/v{PINS['node']}/node-v{PINS['node']}-darwin-arm64.tar.gz", f"{W}/tools/node", "node-macos")
        unpack(f"https://github.com/BurntSushi/ripgrep/releases/download/{PINS['ripgrep']}/ripgrep-{PINS['ripgrep']}-aarch64-apple-darwin.tar.gz", f"{W}/tools/rg", "ripgrep-macos")
        os.symlink(f"{W}/tools/rg/rg", f"{W}/tools/bin/rg")
    if MAC or SYSTEM == "debian":
        unpack(f"https://github.com/astral-sh/uv/releases/download/{PINS['uv']}/uv-aarch64-{'apple-darwin' if MAC else 'unknown-linux-gnu'}.tar.gz", f"{W}/tools/uv", f"uv-{SYSTEM}")
        os.symlink(f"{W}/tools/uv/uv", f"{W}/tools/bin/uv")
    sh(f"npm install --silent --prefix {W}/tools/pnpm pnpm@{PINS['pnpm']}")
    for name, r in PINS["repos"].items():
        say(event="step", text=f"{name} {r['tag']} and its packages")
        sh(f"git init -q -b main {name} && cd {name} && git fetch -q --depth 1 {r['url']} tag {r['tag']} && git reset -q --hard {r['tag']}")
    sh("npm ci", f"{W}/axios")
    sh("pnpm install --frozen-lockfile", f"{W}/jotai")
    sh("uv sync --frozen", f"{W}/flask")
    if OS: sh("winfer-check --prepare", f"{W}/jotai", ok=False)


def first(cmd):
    r = sh(cmd, ok=False)
    return next((l.strip() for l in (r.stdout + r.stderr).splitlines() if l.strip()), None) if r.returncode == 0 else None


def facts():
    tools = {"git": "git --version", "node": "node --version", "npm": "npm --version", "pnpm": "pnpm --version", "uv": "uv --version", "rg": "rg --version", "shell": f"{SHELL[0]} --version",
             "tsc (jotai's)": f"{W}/jotai/node_modules/.bin/tsc --version", "grep": "grep --version", "cp": None if MAC else "cp --version"}
    f = {"arch": platform.machine(), "cpus": os.cpu_count(), "tools": {k: {"version": first(c), "runs": "native"} for k, c in tools.items() if c}}
    if MAC:
        get = lambda k: subprocess.run(["/usr/sbin/sysctl", "-n", k], capture_output=True, text=True).stdout.strip()
        f.update(os="macOS " + subprocess.run(["sw_vers", "-productVersion"], capture_output=True, text=True).stdout.strip(), kernel="Darwin " + platform.release(),
                 memory_gb=round(int(get("hw.memsize")) / 2**30), filesystem="APFS", cpu=get("machdep.cpu.brand_string"))
    else:
        rel = dict(l.rstrip().split("=", 1) for l in open("/etc/os-release") if "=" in l)
        f.update(os=rel["PRETTY_NAME"].strip('"'), kernel="Linux " + platform.release(), filesystem=sh(f"stat -f -c %T {W}").stdout.strip(), page_size=os.sysconf("SC_PAGE_SIZE"),
                 memory_gb=round(os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") / 2**30))
        if OS: f["winferos"] = json.loads(sh("winfer-os", ok=False).stdout or "{}").get("version")
        if f["filesystem"] == "ext2/ext3": f["filesystem"] = "ext4"
    return f


# --- What is measured ---

def files(folder):
    """Files and the space they say they take."""
    n = size = 0
    todo = [folder]
    while todo:
        with os.scandir(todo.pop()) as entries:
            for e in entries:
                s = e.stat(follow_symlinks=False)
                size += s.st_blocks * 512
                if stat.S_ISDIR(s.st_mode): todo.append(e.path)
                else: n += 1
    return n, size


def free():
    os.sync()
    v = os.statvfs(W)
    return v.f_bavail * v.f_frsize


def drop(project, *names):
    for n in names:
        shutil.rmtree(f"{W}/wt/{n}", ignore_errors=True)
    sh("git worktree prune", f"{W}/{project}")


ADD = "git worktree add -q --detach {wt}"
INSTALL = {"axios": "npm ci", "jotai": "pnpm install --offline --frozen-lockfile", "flask": "uv sync --offline --frozen"}
DEPS = {"axios": "node_modules", "jotai": "node_modules", "flask": ".venv"}
DONE = {"axios": "node_modules/.package-lock.json", "jotai": "node_modules/.modules.yaml", "flask": ".venv/pyvenv.cfg"}


def worktree(project, how):
    """The command that makes worktree {wt} of a project and its packages."""
    add = ADD + " && cd {wt} && "
    if how == "warm":
        wait = " && timeout 60 sh -c 'while [ ! -e .venv ]; do sleep 0.005; done'" if project == "flask" else ""
        return add + WARM + " > /dev/null" + wait
    if how == "install": return add + INSTALL[project]
    return add + f"{how} {W}/{project}/{DEPS[project]} ."


def one_worktree(project, how):
    wt = f"{W}/wt/one"
    drop(project, "one")
    s, _ = timed(worktree(project, how).format(wt=wt), f"{W}/{project}")
    assert os.path.exists(f"{wt}/{DONE[project]}"), "the worktree has no packages"
    want, got = files(f"{W}/{project}/{DEPS[project]}")[0], files(f"{wt}/{DEPS[project]}")[0]
    assert got > want * .97 or project == "flask", f"only {got} of {want} files"
    return s, {"files": got}


def after_worktree(project):
    """Ready means that a test really runs there."""
    wt = f"{W}/wt/one"
    test = {"axios": "node_modules/.bin/vitest run --project unit tests/unit/axios.test.js || node_modules/.bin/vitest run --project unit", "jotai": "node_modules/.bin/vitest run tests/vanilla/basic.test.tsx", "flask": ".venv/bin/python -m pytest -q tests/test_config.py"}[project]
    r = sh(test, wt, ok=False)
    drop(project, "one")
    return {"test_ran": r.returncode == 0, **({} if r.returncode == 0 else {"test_output": (r.stdout + r.stderr)[-300:].replace(W, "")})}


def five_worktrees(how):
    names = [f"five{i}" for i in range(5)]
    drop("axios", *names)
    before = free()
    # Git itself can't make two worktrees at the same moment ("failed to read .git/worktrees/.../commondir", once in twelve times on macOS).
    # So they're made in a row, which takes some ms each, and filled side by side.
    add = " && ".join(ADD.format(wt=f"{W}/wt/{n}") for n in names)
    fill = worktree("axios", how).split(" && ", 1)[1]
    cmd = f"{add} && " + "{ " + " ".join(f"({fill.format(wt=f'{W}/wt/{n}')}) > {W}/tmp/{n}.log 2>&1 &" for n in names) + " wait; }"
    s, _ = timed(cmd, f"{W}/axios")
    for n in names: assert os.path.exists(f"{W}/wt/{n}/{DONE['axios']}"), f"{n} has no packages: " + open(f"{W}/tmp/{n}.log").read()[-500:]
    used = before - free()
    extra = {"disk_mb": round(used / 1e6), "apparent_mb": round(sum(files(f"{W}/wt/{n}")[1] for n in names) / 1e6)}
    drop("axios", *names)
    return s, extra


def copy(cmd):
    shutil.rmtree(f"{W}/wt/copy", ignore_errors=True)
    s, _ = timed(f"{cmd} {W}/axios/node_modules {W}/wt/copy")
    return s, {"files": files(f"{W}/wt/copy")[0]}


def delete():
    if not os.path.exists(f"{W}/wt/copy"): sh(f"cp -R {W}/axios/node_modules {W}/wt/copy")
    return timed(f"rm -rf {W}/wt/copy")[0], {}


def lines(cmd, cwd):
    s, r = timed(cmd, cwd)
    return s, {"lines": r.stdout.count("\n")}


edits = 0
def check(cmd):
    """Each time another edit, so that no cache knows the file already."""
    global edits
    edits += 1
    f = f"{W}/jotai/{PINS['edit']}"
    sh(f"git checkout -q -- {PINS['edit']}", f"{W}/jotai")
    text = open(f).read()
    with open(f, "w") as out: out.write(f"// Edit {edits}\n{text}")
    s, r = timed(cmd, f"{W}/jotai", ok=False)
    out = re.sub(r"\x1b\[[0-9;]*m", "", r.stdout + r.stderr)
    sh(f"git checkout -q -- {PINS['edit']}", f"{W}/jotai")
    assert r.returncode == 0, f"the check failed: {out[-500:]}"
    tests = re.findall(r"Tests\s+(\d+) passed", out)
    return s, {"output_chars": len(out), **({"tests_passed": int(tests[-1])} if tests else {})}


def installed(): return set(subprocess.run(["dpkg-query", "-W", "-f", "${Package}\n"], capture_output=True, text=True, timeout=60).stdout.split())


AT_FIRST = set() if MAC else installed()
def purge(packages):
    if packages: sh("sudo env DEBIAN_FRONTEND=noninteractive apt-get purge -y -qq " + " ".join(sorted(packages)) + " > /dev/null 2>&1; sudo apt-get clean")


def first_use(command, packages):
    """The command isn't there. On WinferOS it's just called; on Debian it fails, its package gets installed, and it's called again."""
    # From the state after the setup. On WinferOS, pip's look for a rustc brings Rust and gcc while uv is set up, which would make these
    # tests look faster than they are.
    purge(installed() - AT_FIRST)
    before = installed()
    if os.path.exists(f"/usr/bin/{command.split()[0]}"):   # says since when and by which call
        raise RuntimeError("it's installed already: " + " | ".join(re.findall(r"Start-Date: .*|Commandline: .*", sh("sudo cat /var/log/apt/history.log", ok=False).stdout)[-6:]))
    if OS: s, r = timed(command)
    else: s, r = timed(f"{command} 2>/dev/null || {{ sudo apt-get install -y -qq {packages} > /dev/null 2>&1 && {command}; }}")
    new = sorted(installed() - before)
    purge(new)
    return s, {"answer": r.stdout.splitlines()[0][:80], "packages": len(new)}


F, TOOLS = PINS["edit"], "node_modules/.bin"
BY_HAND = "pnpm test"
SCOPED = f"{TOOLS}/prettier --check {F} && {TOOLS}/eslint {F} && {TOOLS}/tsc --noEmit && {TOOLS}/vitest related --run {F}"
WORD, NAME = PINS["search_for"], PINS["find_name"]
# test -> variant -> (how it's shown, the function for one run). The first variant is the usual way on that system.
CLONE = ("cp -cR", "git worktree add, cp -cR (APFS clones, by hand)") if MAC else ("cp -a", "git worktree add, cp -a from the main checkout, by hand")
def worktree_variants(project, tool):
    v = {"install": (f"git worktree add && {tool}", lambda: one_worktree(project, "install"))}
    if OS: v = {"warm": ("git worktree add, which WinferOS fills by itself", lambda: one_worktree(project, "warm")), **v}
    elif project == "axios": v["copy"] = (CLONE[1], lambda: one_worktree(project, CLONE[0]))
    return v
five = {"install": ("5 × git worktree add && npm ci", lambda: five_worktrees("install"))}
if OS: five = {"warm": ("5 × git worktree add, which WinferOS fills by itself", lambda: five_worktrees("warm"))}
else: five["copy"] = ("5 × " + CLONE[1], lambda: five_worktrees(CLONE[0]))
checks = {"all": ("pnpm test", lambda: check(BY_HAND)), "scoped": ("prettier, eslint, tsc and the related tests, by hand", lambda: check(SCOPED))}
if OS: checks = {"winfer-check": ("winfer-check", lambda: check("winfer-check")), **checks}
RUNS = {
    "worktree_npm": worktree_variants("axios", INSTALL["axios"]), "worktree_five": five,
    "worktree_pnpm": worktree_variants("jotai", INSTALL["jotai"]), "worktree_python": worktree_variants("flask", INSTALL["flask"]),
    "copy": {"cp": ("cp -R", lambda: copy("cp -R")), **({"clone": ("cp -cR (APFS clones)", lambda: copy("cp -cR"))} if MAC else {})},
    "delete": {"rm": ("rm -rf", delete)},
    "search": {"grep": (f"grep -rnI {WORD} node_modules", lambda: lines(f"grep -rnI {WORD} node_modules", f"{W}/axios"))},
    "search_rg": {"rg": (f"rg -uu -n {WORD} node_modules", lambda: lines(f"rg -uu -n {WORD} node_modules", f"{W}/axios"))},
    "find": {"find": (f"find . -name {NAME}", lambda: lines(f"find . -name {NAME}", f"{W}/axios"))},
    "check": checks,
    "types": {"tsc": ("tsc --noEmit", lambda: (timed(f"{TOOLS}/tsc --noEmit", f"{W}/jotai")[0], {}))},
    "unit": {"vitest": ("vitest run", lambda: (timed(f"{TOOLS}/vitest run", f"{W}/jotai")[0], {}))},
    "git_status": {"git": ("git status --short", lambda: (timed("git status --short", f"{W}/axios")[0], {}))},
    "node_start": {"node": ("node -e 0", lambda: (timed("node -e 0")[0], {}))},
    "shell_start": {"shell": ("zsh -f -c true" if MAC else "bash -c true", lambda: (timed("true")[0], {}))},
}
if not MAC:
    for c, p in (("sqlite3 --version", "sqlite3"), ("gcc --version", "gcc"), ("go version", "golang-go")):
        RUNS["first_" + c.split()[0]] = {"call": (c if OS else f"{c} (not found), sudo apt-get install -y {p}, {c}", lambda c=c, p=p: first_use(c, p))}


def hear():
    """The next word from host.py. Not for ever: longer than it ever waits for a quiet computer, and it's gone."""
    def gone(*_): sys.exit("host.py is gone")
    signal.signal(signal.SIGALRM, gone); signal.alarm(45 * 60)
    line = sys.stdin.readline(); signal.alarm(0)
    if not line: gone()
    say(event="heard"); return line.strip()


PROJECT = {"worktree_npm": "axios", "worktree_pnpm": "jotai", "worktree_python": "flask"}
def measure(t, variants):
    try:
        # One unmeasured run each, so that all systems have the files in memory; not where it's about the first time.
        if not t["id"].startswith("first_"):
            for _, go in variants.values(): go(); say(event="alive")
        # The variants take turns as well.
        for i in range(2 if QUICK else t["n"]):
            for v, (command, go) in variants.items():
                at = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
                s, extra = go()
                say(event="sample", test=t["id"], variant=v, command=command, s=round(s, 5), at=at, load=round(os.getloadavg()[0], 2), **({"extra": extra} if extra else {}))
        say(event="done", test=t["id"], **(after_worktree(PROJECT[t["id"]]) if t["id"] in PROJECT else {}))
    except Exception as e:
        say(event="skipped", test=t["id"], why=str(e).replace(W, "<work>").replace(os.environ["HOME"], "~")[:700])


def main():
    prepare()
    say(event="facts", facts=facts())
    for t in CONF["tests"]:
        if t.get("host") or t["id"] not in RUNS or (ONLY and t["id"] not in ONLY) or t["id"] in SKIP: continue
        while True:
            say(event="ready", test=t["id"])
            hear()
            measure(t, RUNS[t["id"]])
            if hear() != "again": break
    say(event="end")


main()
