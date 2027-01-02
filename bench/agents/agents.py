#!/usr/bin/env python3
"""The paid agent benchmark on Debian 13 and Windows 11, in turns, on a Mac that has Lima and a Windows 11 in Parallels. See README.md for the
order of the steps and PLAN.md for what was decided before. Everything is measured by ../osbench.py inside the systems; this file starts and
ends them, one at a time, hands out the tasks, keeps every result at once, and watches the time, the limits and the money."""
import argparse, base64, fcntl, io, json, os, queue, random, re, select, shlex, shutil, signal, socket, subprocess, sys, tarfile, termios, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
PINS, DROPPED = json.load(open(f"{HERE}/pins.json")), json.load(open(f"{HERE}/tasks.json"))["dropped"]
SYSTEMS, ROUNDS, PARTS = ["debian", "windows"], 3, 4
TRIAL = ["coding/01-bugfix", "background/01-dev-server", "repos/pybug", "research/r02-docs-site-versions"]
VM, ACCOUNT = "wow-agents-debian", "wow-agent"
LOST = .35   # dollars that a run may have cost whose result got lost; the most expensive of the first benchmark was $0.32
UPDATER = "BackgroundDownload"

p = argparse.ArgumentParser(prog="agents.sh", description=__doc__.split("\n")[0])
p.add_argument("what", choices=["check", "pack", "windows-size", "account", "prepare", "verify", "rehearse", "sign-in", "trial", "run", "supervise", "status", "remove"])
p.add_argument("--on", choices=SYSTEMS, help="prepare, verify, rehearse, trial: only this system")
p.add_argument("--cpus", type=int, default=4); p.add_argument("--memory", type=int, default=8, help="GB, of each of the two systems")
p.add_argument("--first", default=os.path.expanduser("~/winferos-bench"), help="the first benchmark's folder; only read")
p.add_argument("--max-cost", type=float, default=55, help="dollars at list prices, trials and lost runs included"); p.add_argument("--max-week", type=float, default=.9); p.add_argument("--max-usage", type=float, default=.85)
p.add_argument("--nobody-here", metavar="WHY", default="", help="you vouch that nobody uses the computer; keyboard and mouse aren't looked at")
p.add_argument("--signal", metavar="HOST:PORT", help="who's told when it ends, by one line: WOW-SIGNAL exit N"); p.add_argument("--detach", action="store_true", help="run: goes on without this terminal")
p.add_argument("--avoid-at", default="01:25:46/3", help="when Visual Studio's updater comes in Windows, and every how many hours")
p.add_argument("--close", help="programs in Windows that may be asked to quit: steam"); p.add_argument("--ssh", default="winfer-vm"); p.add_argument("--pvm"); p.add_argument("--vm-name", help="the Parallels VM's name, if there are several")
p.add_argument("--state", default=os.path.expanduser("~/Library/Caches/wow-agents")); p.add_argument("--results", default=f"{HERE}/results")
p.add_argument("--yes-drop", action="store_true", help="verify: leave out the tasks that don't pass the check, for all four systems")
p.add_argument("--local", help=argparse.SUPPRESS)   # for the tests: both systems are this computer, without a VM or a model
o = p.parse_args()
S, R = os.path.abspath(o.state), os.path.abspath(o.results)
if o.signal and not re.fullmatch(r"[\w.-]+:\d+", o.signal): p.error("--signal is host:port")

sys.path.insert(0, f"{HERE}/../wow"); mine, sys.argv = sys.argv, ["wow.sh", "here", "--cpus", str(o.cpus), "--memory", str(o.memory), "--keep", "--settle", "60", "--ssh", o.ssh, *(["--nobody-here", o.nobody_here] if o.nobody_here else []), *(["--close", o.close] if o.close else []), *(["--pvm", o.pvm] if o.pvm else [])]
import host  # noqa: E402  the free benchmark's: VMs, Windows, the guard, waiting for quiet
sys.argv = mine
say, stop = host.show.line, host.stop


def load(path, otherwise=None):
    try: return json.load(open(path))
    except FileNotFoundError: return otherwise
def lines(path):
    try: return [json.loads(l) for l in open(path, encoding="utf-8") if l.strip()]
    except FileNotFoundError: return []
def add(path, x):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "a", encoding="utf-8") as f: f.write(json.dumps(x) + "\n"); f.flush(); os.fsync(f.fileno())
def keep(path, x): os.makedirs(os.path.dirname(path), exist_ok=True); host.write(path, json.dumps(x, indent=1))
def parcel(files):
    """{name: bytes} as a tar."""
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w") as t:
        for n, data in files.items(): i = tarfile.TarInfo(n); i.size, i.mode = len(data), 0o600; t.addfile(i, io.BytesIO(data))
    return b.getvalue()


# --- The two systems ---

class Debian:
    name, root, python = "debian", "/home/agent/bench", "python3"
    def there(self): return VM in host.lima("list", "-q").stdout.split()
    def on(self):
        if not self.there(): stop("the Debian VM isn't there: run prepare first")
        host.alone(f"lima: {VM}"); host.parallels_off(); host.fit(o.memory, [VM]); host.task("debian: starting", 15)
        host.lima("start", "--tty=false", "--log-level=warn", VM, timeout=600)
    def off(self):
        if host.lima("list", "-f", "{{.Status}}", VM, check=False).stdout.strip() != "Running": return
        host.task("debian: shutting down", 10); host.lima("shell", "--workdir", "/", VM, "sudo", "sync", check=False)
        v = host.VM.__new__(host.VM); v.system, v.name = "debian", VM; v.off()
    def command(self, script): return [host.o.limactl, "shell", "--workdir", "/", VM, "sudo", "-iu", "agent", "bash", "-lc", script]
    def put(self, files, packed=False): subprocess.run(self.command(f"mkdir -p {self.root} && tar -x{'z' if packed else ''}f - -C {self.root}"), input=files if packed else parcel(files), check=True, timeout=300)
    def quote(self, args): return " ".join(shlex.quote(a) for a in args)
    def run(self, script, timeout=600): return host.run(*self.command(script), timeout=timeout, stdin=subprocess.DEVNULL)


class Windows:
    name, root, python = "windows", r"C:\wow-agents\bench", "python3.exe"
    def there(self): return os.path.exists(f"{S}/key")
    def on(self):
        host.alone("parallels"); host.fit(0 if "a Parallels VM" in host.vms() else o.memory, []); host.task("windows: starting", 30); host.windows_on(); host.windows_desktop()
        updater_gone(); host.windows_calm(); updater_gone(); host.windows_clear("not starting")
    def off(self): host.windows_end()
    def ssh(self, command):
        return [*host.SSH, "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=8", "-o", "IdentitiesOnly=yes", "-o", "ControlPath=none", "-i", f"{S}/key", "-l", ACCOUNT, o.ssh, command]
    def command(self, script, env=True):
        script = "$ProgressPreference='SilentlyContinue'; " + (r". C:\wow-agents\env.ps1; " if env else "") + script + "; exit $LASTEXITCODE"
        return self.ssh("powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand " + base64.b64encode(script.encode("utf-16-le")).decode())
    def put(self, files, packed=False):   # what's sent by ssh's stdin reaches tar, but no script
        self.run(rf"[void](New-Item -ItemType Directory -Force '{self.root}')", env=False)
        subprocess.run(self.ssh(f'tar -x{"z" if packed else ""}f - -C "{self.root}"'), input=files if packed else parcel(files), check=True, stdout=subprocess.DEVNULL, timeout=300)
    def quote(self, args): return "& " + " ".join("'" + a.replace("'", "''") + "'" for a in args)
    def run(self, script, timeout=600, env=True): return host.run(*self.command(script, env), timeout=timeout, stdin=subprocess.DEVNULL, errors="replace")


class Local:
    """For the tests."""
    python = sys.executable
    def __init__(self, name): self.name, self.root = name, f"{os.path.abspath(o.local)}/{name}"
    def there(self): return True
    def on(self): add(f"{S}/turns", self.name)
    def off(self): pass
    def command(self, script): return ["/bin/bash", "-c", script]
    def put(self, files, packed=False): os.makedirs(self.root, exist_ok=True); subprocess.run(["tar", f"-x{'z' if packed else ''}f", "-", "-C", self.root], input=files if packed else parcel(files), check=True)
    def quote(self, args): return " ".join(shlex.quote(a) for a in args)
    def run(self, script, timeout=600): return host.run(*self.command(script), timeout=timeout, stdin=subprocess.DEVNULL)


GUESTS = {s: Local(s) for s in SYSTEMS} if o.local else {"debian": Debian(), "windows": Windows()}


def updater_gone():
    """Visual Studio's updater comes every few hours for a few minutes. It's waited for, never closed."""
    until = time.time() + 3600
    while True:
        open_ = host.windows_programs()[1]
        if not open_ or not all(host.belongs(x, open_, {UPDATER.lower()}) for x in open_): return
        if time.time() > until: stop(f"{UPDATER} has been open in Windows for an hour")
        host.task("windows: waiting for Visual Studio's updater", 90); host.show.status("waiting until Visual Studio's updater has ended"); time.sleep(20)


NOW = None   # the system that's on
def switch(to):
    """One system at a time: the other one ends first, then the computer settles. What doesn't get ready is tried three times, ten minutes apart."""
    global NOW
    if NOW == to: return
    for n in range(3):
        try:
            if NOW: GUESTS[NOW].off(); NOW = None
            if to:
                GUESTS[to].on(); NOW = to
                if not o.local: host.settle()
            return
        except (SystemExit, RuntimeError, subprocess.SubprocessError) as e:
            if isinstance(e, SystemExit) and e.code not in (1, None): raise   # somebody ended us
            if n == 2 or o.local: raise
            say(f"  {to or 'ending'}: that didn't work ({str(e)[:300]}); trying again in ten minutes"); host.end_guard(); time.sleep(600)


def must(r, what):
    if r.returncode: stop(f"{what}: exit code {r.returncode}\n{(r.stdout + r.stderr)[-1500:]}")
    return r.stdout


# --- Money, and what's done ---

def spent():
    """Everything that was paid for, whatever it was for: the results, runs that didn't count, trials, and a guess for what got lost."""
    total = 0.0
    for d in (R, f"{R}/trial"):
        for s in SYSTEMS:
            for f in ("runs", "void"): total += sum(1.0 if r.get("timed_out") and not r.get("cost") else r.get("cost") or 0 for r in lines(f"{d}/{s}/{f}.jsonl"))
            total += LOST * len(lines(f"{d}/{s}/lost.jsonl"))
    return total


def merge(out, name, rec):
    """Keeps a result unless it's here already: each one arrives by itself, and again with the block's."""
    f = f"{out}/{name}/{'void' if rec['problem'] else 'runs'}.jsonl"
    if any((r["task"], r["round"], r["started"]) == (rec["task"], rec["round"], rec["started"]) for r in lines(f)): return
    if not rec["problem"] and any((r["task"], r["round"]) == (rec["task"], rec["round"]) for r in lines(f)): raise RuntimeError(f"two results for {rec['task']} round {rec['round']}")
    add(f, rec)


def fetch(g, out, theirs):
    """The records and the full event streams of every run."""
    text = g.run(g.quote([g.python, inside(g, "inside.py"), "fetch", theirs])).stdout
    if "-BEGIN-" not in text or "-END-" not in text: return say(f"  {g.name}: the event streams couldn't be fetched now; the next block does it")
    with tarfile.open(fileobj=io.BytesIO(base64.b64decode(text.split("-BEGIN-")[1].split("-END-")[0]))) as t:
        for i in t:
            if not i.isfile(): continue
            data = t.extractfile(i).read()
            if re.fullmatch(r"raw/[\w.-]+\.jsonl\.gz", i.name):
                os.makedirs(f"{out}/{g.name}/raw", exist_ok=True); open(f"{out}/{g.name}/{i.name}", "wb").write(data)
            elif i.name in ("runs.jsonl", "void.jsonl"):
                for l in data.decode("utf-8").splitlines(): merge(out, g.name, json.loads(l))


def inside(g, f): return g.root + ("\\harness\\agents\\" if g.name == "windows" and not o.local else "/harness/agents/") + f
def at(g, *path): return ("\\" if g.name == "windows" and not o.local else "/").join([g.root, *path])


LIMIT = {}
def block(g, jobs, out, where, model=True):
    """Lets the system do these runs. Returns "finished", "cost", "week" or "lost"; stops for what needs a person."""
    theirs = at(g, where); host.task(f"{g.name}: preparing", 15)
    must(g.run(g.quote([g.python, inside(g, "inside.py"), "stop", theirs])), f"{g.name}: ending what an earlier connection left")
    files = {f"jobs-{where}.json": json.dumps(jobs).encode()}
    if model: files["token"] = open(f"{S}/token", "rb").read()
    g.put(files)
    args = [g.python, "-u", at(g, "harness", "osbench.py"), "run", "--machine", g.name, "--jobs", at(g, f"jobs-{where}.json"), "--emit", "--out", theirs, "--max-cost", f"{o.max_cost - spent():.2f}", "--max-week", str(o.max_week), "--max-usage", str(o.max_usage)]
    args += ["--token-file", at(g, "token")] if model else ["--stand-in"]
    if LIMIT.get("used") is not None: args += ["--used", str(LIMIT["used"]), "--resets", str(LIMIT["resets"])]
    if g.name == "windows" and not o.local: args += ["--avoid", UPDATER, "--avoid-at", o.avoid_at]
    child = subprocess.Popen(g.command(g.quote(args)), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace", bufsize=1)
    q = queue.Queue()
    def read():
        for l in child.stdout: q.put(l)
        q.put(None)
    threading.Thread(target=read, daemon=True).start()
    end, other, open_ = "lost", [], {tuple(j) for j in jobs}; until = 0
    try:
        while True:
            try: l = q.get(timeout=300)
            except queue.Empty: say(f"  {g.name}: nothing heard for 5 minutes"); break
            if l is None: break
            if not l.startswith("@@"): other = (other + [l.rstrip()])[-15:]; say("  " + l.rstrip()[:230]) if re.match(r"\d\d:\d\d:\d\d |PAUSED", l) else None; continue
            e = json.loads(l[2:]); LIMIT.update({k: e[k] for k in ("used", "resets", "week") if e.get(k) is not None})
            if e.get("paused"): until = e["paused"]; say(f"  paused until {time.strftime('%H:%M', time.localtime(until))}: the 5-hour limit is {LIMIT.get('used', 0):.0%} used. This isn't counted as time")
            elif "paused" in e: until = 0
            host.task(f"{g.name}: {'waiting for the 5-hour limit' if until else 'agents at work'}", max(0, until - time.time()) / 60 + 45)
            if "machine" in e: add(f"{out}/{g.name}/machine.jsonl", {"at": host.now(), **e["machine"], "host": host.conditions() if not o.local else None})
            if "harness" in e: add(f"{out}/{g.name}/harness.jsonl", {"at": host.now(), "what": e["harness"]}); say("  harness: " + e["harness"][:300])
            if "run" in e: merge(out, g.name, e["run"]); open_.discard((e["run"]["task"], e["run"]["round"])) if not e["run"]["problem"] else None; right(g, e["run"], model)
            if "fatal" in e: fetch(g, out, theirs); stop(f"{g.name}: the agent can't work: {e['fatal']}")
            if "stopped" in e: end = e["stopped"]
            if "finished" in e: end = "finished" if end == "lost" else end; break
    finally:
        try: child.wait(20 if end != "lost" else 1)
        except subprocess.TimeoutExpired: child.kill()
    if end == "lost":
        say(f"  {g.name}: the connection ended in the middle. " + " | ".join(other[-3:])[:600])
        if model or o.local: add(f"{out}/{g.name}/lost.jsonl", {"at": host.now(), "open": sorted(open_)[:1], "said": other[-3:]})
    else: fetch(g, out, theirs)
    return end


def right(g, r, model):
    """Is it the agent that was agreed on? Looked at after each run, so that nothing wrong goes on for long."""
    if not model or r["problem"] or r["timed_out"]: return
    shell = ["PowerShell"] if g.name == "windows" else ["Bash"]; wrong = []
    if r.get("shells") != shell: wrong.append(f"its shells are {r.get('shells')}, not {shell}")
    if r.get("claude") != PINS["claude"]: wrong.append(f"it's Claude Code {r.get('claude')}, not {PINS['claude']}")
    if not str(r.get("model")).startswith("claude-sonnet-5-6"): wrong.append(f"the model is {r.get('model')}")
    if wrong and not o.local: stop(f"{g.name}: {'; '.join(wrong)}")


def work(g, jobs, out, where, model=True):
    """A block until it's done: after a lost connection it goes on with what's missing."""
    for n in range(6):
        done = {(r["task"], r["round"]) for r in lines(f"{out}/{g.name}/runs.jsonl")}; left = [j for j in jobs if tuple(j) not in done]
        if not left: return "finished"
        if LIMIT.get("week", 0) >= o.max_week: return "week"
        end = block(g, left, out, where, model)
        if end in ("cost", "week"): return end
        if end == "lost":
            time.sleep(0 if o.local else 30)
            for _ in range(20):   # is it there again?
                try:
                    if g.run("echo here", timeout=60).stdout.strip().endswith("here"): break
                except subprocess.TimeoutExpired: pass
                time.sleep(15)
            else: stop(f"{g.name} doesn't answer any more")
            fetch(g, out, at(g, where))
    stop(f"{g.name}: this block didn't get done in six tries")


# --- The steps ---

def prl(*a, timeout=120):
    if not host.o.prlctl: stop("prlctl is missing")
    return host.run(host.o.prlctl, *a, timeout=timeout)
def windows_vm():
    """(name, processors, GB) by Parallels' own word. Asking starts its service, if it's off."""
    names = [f[3].strip() for l in must(prl("list", "-a"), "prlctl list").splitlines()[1:] for f in [l.split(None, 3)] if len(f) > 3]
    name = o.vm_name or (names[0] if len(names) == 1 else stop("which Parallels VM? --vm-name <name>"))
    i = must(prl("list", "-i", name), "prlctl list -i"); cpus, mb = re.search(r"\bcpu (?:cpus=)?(\d+)", i), re.search(r"\bmemory (?:size=)?(\d+)\s*Mb", i, re.I)
    if not cpus or not mb: stop("Parallels says the VM's size in a way that isn't known here:\n" + "\n".join(l for l in i.splitlines() if re.match(r"\s*(cpu|memory)", l)))
    return name, int(cpus[1]), int(mb[1]) / 1024


def check():
    """Only looks."""
    r = host.guard.reading(); limit = host.guard.limits(o.memory); why = host.guard.unfit(r, limit); ok = True
    def tell(good, text):
        nonlocal ok; ok = ok and good; say(f"  {'✓' if good else '✗'} {text}")
    tell(not why, f"room for a VM of {o.memory} GB: {r['available_gb']:.1f} GB of memory available, {limit['start']['available_gb']:.1f} needed; {r['disk_gb']:.0f} GB of disk free" + (f". {'; '.join(why)}" if why else ""))
    tell(r["disk_gb"] > 45, "disk for the Debian VM and the tools in Windows, about 30 GB")
    tell(bool(host.o.limactl), "Lima"); running = host.named_vms(); tell(not running, f"no VM is running{': ' + ', '.join(running) if running else ''}")
    c = host.conditions(); tell(c["power"] == "mains" and not c["low_power_mode"], "on mains, no low power mode")
    size = load(f"{S}/windows-size.json"); tell(bool(size) and size["now"] == [o.cpus, o.memory], f"Windows' size was set to {o.cpus} CPUs, {o.memory} GB (windows-size)")
    tell(GUESTS["windows"].there(), "the account in Windows (account)"); tell(GUESTS["debian"].there(), "the Debian VM (prepare)")
    v = load(f"{S}/verified.json", {}); tell(all(s in v for s in SYSTEMS) and bool(load(f"{S}/tasks-frozen.json")), "the tasks were checked on both (verify)")
    tell(os.path.exists(f"{S}/token"), "signed in (sign-in)"); say(f"  spent so far: ${spent():.2f} of ${o.max_cost:.0f}")
    return ok


def pack():
    os.makedirs(S, exist_ok=True); import pack as packer
    tasks, whole = packer.main(o.first, f"{S}/pack.tgz"); known = open(f"{HERE}/pack.id").read().split()[0]
    if tasks != known: stop(f"the tasks in {o.first.replace(os.path.expanduser('~'), '~')} aren't those of the first benchmark: {tasks}, not {known}")
    return f"{S}/pack.tgz", whole


def windows_size():
    """Gives Windows as many processors and as much memory as Debian. For that it has to be shut down, which is refused while a program is open there. If it has that size already, nothing is touched."""
    name, cpus, gb = windows_vm()
    if [cpus, gb] == [o.cpus, o.memory]:
        old = load(f"{S}/windows-size.json", {"before": [cpus, gb]}); keep(f"{S}/windows-size.json", {"vm": name, **old, "now": [o.cpus, o.memory]}); return say(f"  Windows has {cpus} CPUs and {gb:g} GB already: nothing was changed")
    host.alone("parallels"); host.fit(0 if "a Parallels VM" in host.vms() else o.memory, []); host.windows_on(); host.windows_desktop(); updater_gone(); host.windows_off()
    name, cpus, gb = windows_vm(); old = load(f"{S}/windows-size.json", {"before": [cpus, gb]})
    resize(name, o.cpus, o.memory); now = windows_vm()[1:]
    if list(now) != [o.cpus, o.memory]: resize(name, *old["before"]); stop(f"Parallels made it {now[0]} CPUs and {now[1]:g} GB, not {o.cpus} and {o.memory}: its edition may not allow more than 4 and 8. It was set back. Use --cpus 4 --memory 8 in every step, for both systems")
    keep(f"{S}/windows-size.json", {"vm": name, **old, "now": [o.cpus, o.memory]}); say(f"  Windows has {o.cpus} CPUs and {o.memory} GB now; before {old['before'][0]} and {old['before'][1]:g}. remove sets it back")
def resize(name, cpus, gb):
    r = prl("set", name, "--cpus", str(int(cpus)), "--memsize", str(int(gb * 1024)))
    if r.returncode: say("  prlctl: " + (r.stderr or r.stdout).strip()[-300:])


def as_owner(script, *args):
    """A script of ours in Windows as the VM's user."""
    text = open(f"{HERE}/{script}", encoding="utf-8").read(); quoted = " ".join("'" + a + "'" for a in args)
    r = host.ssh(f"& {{ {text} }} {quoted}", timeout=600) if len(text) < 2500 else through_file(text, quoted)
    return must(r, script).strip().splitlines()[-1:] or [""]
def through_file(text, quoted):
    """An encoded command may have 32,000 characters at most, and through cmd 8,000: longer scripts go in as a file."""
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w") as t: data = text.encode("utf-8-sig"); i = tarfile.TarInfo("wow-account.ps1"); i.size = len(data); t.addfile(i, io.BytesIO(data))
    folder = host.ssh("[IO.Path]::GetTempPath()").stdout.strip().rstrip("\\")
    subprocess.run([*host.SSH, o.ssh, f'tar -xf - -C "{folder}"'], input=b.getvalue(), check=True, stdout=subprocess.DEVNULL, timeout=120)
    return host.ssh(f"$f = Join-Path ([IO.Path]::GetTempPath()) 'wow-account.ps1'; try {{ & powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $f {quoted}; $r = $LASTEXITCODE }} finally {{ Remove-Item $f }}; exit $r", timeout=600)


def account():
    """Makes the account, lets itself in with a key made only for this, and looks at what it can reach."""
    switch("windows"); os.makedirs(S, mode=0o700, exist_ok=True); os.chmod(S, 0o700)
    if not os.path.exists(f"{S}/key"): must(host.run("/usr/bin/ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "wow-agents", "-f", f"{S}/key.new"), "ssh-keygen"); os.rename(f"{S}/key.new.pub", f"{S}/key.pub"); os.rename(f"{S}/key.new", f"{S}/key")
    say("  account: " + as_owner("account.ps1", "create", base64.b64encode(open(f"{S}/key.pub", "rb").read()).decode())[0]); doctor()


def doctor():
    g = GUESTS["windows"]; g.put({"doctor.ps1": open(f"{HERE}/doctor.ps1", "rb").read()})
    d = json.loads(must(g.run(rf"& '{g.root}\doctor.ps1'", env=False), "looking as the new account")); bad = []
    say(f"  the account: {'an administrator' if d['admin'] else 'no administrator rights'}; folders on C: it can write in: {', '.join(d['can_write']) or 'none'}; Windows has {d['cpus']} CPUs, {d['memory_gb']:g} GB")
    if d["admin"]: bad.append("it has administrator rights")
    if d["shared"]: bad.append(f"it can reach {', '.join(d['shared'])}, which is the Mac or another disk. Turn off Parallels' shared folders for the run (the user has to agree), then run account again")
    if d["profiles_it_can_read"]: bad.append("it can read another user's folder")
    if not d["memory_gb"]: bad.append("Windows' memory can't be read")
    elif (d["cpus"], round(d["memory_gb"])) != (o.cpus, o.memory): bad.append(f"Windows doesn't have {o.cpus} CPUs and {o.memory} GB: run windows-size")
    if bad: stop("not safe or not equal: " + "; ".join(bad))


def chosen(): return [o.on] if o.on else SYSTEMS


def prepare():
    archive, whole = pack(); h = PINS["sha256"]
    for s in chosen():
        g = GUESTS[s]
        if s == "debian" and not g.there():
            host.windows_end() if "a Parallels VM" in host.vms() else None
            host.alone(f"lima: {VM}"); host.fit(o.memory, [VM]); host.task("debian: making the VM", 60); os.makedirs(f"{host.WORK}/images", exist_ok=True); global NOW
            image = host.download(host.DEBIAN[0], f"{host.WORK}/images/debian-13.qcow2", host.DEBIAN[1], 512)
            with open(f"{S}/debian.yaml", "w") as f: f.write(f'minimumLimaVersion: 2.0.0\nvmType: vz\narch: aarch64\nimages:\n- location: "{image}"\n  arch: aarch64\ncpus: {o.cpus}\nmemory: {o.memory}GiB\ndisk: 40GiB\nplain: true\nmounts: []\ncontainerd: {{system: false, user: false}}\nnetworks:\n- vzNAT: true\n')
            host.lima("start", "--tty=false", "--log-level=warn", "--name", VM, f"{S}/debian.yaml"); NOW = "debian"
        switch(s); host.task(f"{s}: installing the tools", 90); say(f"  {s}: installing the tools")
        if s == "debian":
            a = [PINS["node"], h["node-debian"], PINS["claude"], h["claude-debian"], PINS["rustup"], h["rustup-debian"], PINS["rust"], PINS["pnpm"]]
            say(must(host.lima("shell", "--workdir", "/", VM, "sudo", "bash", "-c", open(f"{HERE}/setup-debian.sh").read(), "setup", *a, check=False, timeout=3600), "setup-debian.sh")[-700:])
        elif s == "windows":
            doctor(); g.put({"setup.ps1": open(f"{HERE}/setup-windows.ps1", encoding="utf-8").read().encode("utf-8-sig"), "pins.json": json.dumps(PINS).encode()})
            say(must(g.run(rf"& '{g.root}\setup.ps1' '{g.root}\pins.json'", env=False, timeout=5000), "setup-windows.ps1")[-900:])
        g.put(open(archive, "rb").read(), packed=True); host.task(f"{s}: cloning the five projects", 90); say(f"  {s}: cloning and building the five projects")
        prep = at(g, "harness", "prep.sh"); say(must(g.run(f"bash {prep} {g.root}/work" if s == "debian" else rf"$env:MSYS_NO_PATHCONV = '1'; & 'C:\wow-agents\tools\git\bin\bash.exe' '{prep.replace(chr(92), '/')}' '{g.root.replace(chr(92), '/')}/work'", timeout=5000), "prep.sh")[-300:])
        keep(f"{S}/prepared-{s}.json", {"at": host.now(), "pack": whole, "cpus": o.cpus, "memory_gb": o.memory})
    switch(None)


def verify():
    """Every task on both systems with its known solution, without a model. Only what passes everywhere stays."""
    seen = load(f"{S}/verified.json", {})
    for s in chosen():
        g = GUESTS[s]; switch(s); host.task(f"{s}: checking the tasks", 150); say(f"  {s}: checking every task with its known solution")
        r = g.run(g.quote([g.python, "-u", at(g, "harness", "osbench.py"), "verify", "--emit", *(["--repos"] if not o.local else [])]), timeout=8000)
        e = [json.loads(l[2:])["verified"] for l in r.stdout.splitlines() if l.startswith("@@") and "verified" in l]
        if not e: stop(f"{s}: no answer from the check\n{(r.stdout + r.stderr)[-1500:]}")
        seen[s] = e[0]; keep(f"{S}/verified.json", seen)
    switch(None); bad = {t: f"{s}: {x['why'][:300]}" for s in seen for t, x in seen[s].items() if not x["ok"]}
    for t, why in sorted(bad.items()): say(f"  ✗ {t} on {why}")
    if any(s not in seen for s in SYSTEMS): return say("  the other system is still to be checked")
    if set(seen["debian"]) != set(seen["windows"]): stop("the two systems have different tasks")
    if bad and not o.yes_drop: stop(f"{len(bad)} tasks don't pass. Look whether that's the setup's fault, repair it and check again. If it's Windows' nature, verify --yes-drop leaves them out, for all four systems, before anything was measured")
    if lines(f"{R}/debian/runs.jsonl") or lines(f"{R}/windows/runs.jsonl"): stop("there are results already: the tasks can't change any more")
    good = sorted(t for t in seen["debian"] if t not in bad); keep(f"{S}/tasks-frozen.json", {"at": host.now(), "tasks": good, "dropped": {**DROPPED, **bad}})
    if bad: now = json.load(open(f"{HERE}/tasks.json")); now["dropped"].update({t: "Didn't pass the check without a model. " + w for t, w in bad.items()}); host.write(f"{HERE}/tasks.json", json.dumps(now, indent=1) + "\n")
    say(f"  ✓ {len(good)} tasks pass on both systems. The list is fixed now")


def rehearse():
    """The whole way with a stand-in for the agent: no model, no sign-in, no cost."""
    shutil.rmtree(f"{R}/rehearsal", ignore_errors=True)
    for s in chosen():
        switch(s); end = work(GUESTS[s], [[t, 1] for t in TRIAL if not t.startswith("repos/")], f"{R}/rehearsal", "rehearsal", model=False)
        r = lines(f"{R}/rehearsal/{s}/runs.jsonl"); say(f"  {s}: {end}, {sum(x['pass'] for x in r)} of {len(r)} passed (the dev server and the docs task can't pass without an agent)")
        if not any(x["pass"] for x in r): stop(f"{s}: the rehearsal failed: {r and r[0]['why']}")
    switch(None)


def sign_in():
    say("  In another window of the Terminal, run:   claude setup-token\n  It opens the browser. Choose the account there whose plan is to be used. It then shows a long token that begins with sk-ant-oat.\n  Copy it, paste it here and press Return. It isn't shown.")
    fd = os.open("/dev/tty", os.O_RDWR); old = termios.tcgetattr(fd); new = termios.tcgetattr(fd); new[3] &= ~termios.ECHO; text = b""
    try:
        termios.tcsetattr(fd, termios.TCSAFLUSH, new); text = os.read(fd, 4096)
        while select.select([fd], [], [], 1)[0]: text += os.read(fd, 4096)   # copied from a narrow window, it has line breaks
    finally: termios.tcsetattr(fd, termios.TCSAFLUSH, old); os.close(fd)
    token = re.sub(r"\s", "", text.decode("ascii", "replace"))
    if not re.fullmatch(r"sk-ant-oat[\w-]{60,}", token): stop("that isn't such a token. Nothing was kept")
    os.makedirs(S, mode=0o700, exist_ok=True)
    with open(os.open(f"{S}/token", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f: f.write(token)
    say("  ✓ kept, readable only for you, until remove. It goes only into the two systems, while they work")


def ready():
    if not os.path.exists(f"{S}/token") and not o.local: stop("not signed in yet: sign-in")
    if not load(f"{S}/tasks-frozen.json"): stop("the tasks weren't checked yet: verify")
    for s in SYSTEMS:
        x = load(f"{S}/prepared-{s}.json")
        if not o.local and (not x or (x["cpus"], x["memory_gb"]) != (o.cpus, o.memory)): stop(f"{s} wasn't prepared with {o.cpus} CPUs and {o.memory} GB")


def trial():
    """A few paid runs per system, kept apart: does the real agent work there as agreed?"""
    ready(); n = 1 + max([r["round"] for s in SYSTEMS for r in lines(f"{R}/trial/{s}/runs.jsonl")] or [0]); ok = True
    for s in chosen():
        switch(s); end = work(GUESTS[s], [[t, n] for t in TRIAL], f"{R}/trial", "trial", model=not o.local)
        r = [x for x in lines(f"{R}/trial/{s}/runs.jsonl") if x["round"] == n]; calls = [c for x in r for c in x["calls"]]
        say(f"  {s}: {end}, {sum(x['pass'] for x in r)} of {len(r)} passed, ${sum(x.get('cost') or 0 for x in r):.2f}, shells {r and r[0].get('shells')}, {len(calls)} calls, {sum(bool(c['failed']) for c in calls)} failed, first context {[x.get('first_context') for x in r]}")
        if end != "finished" or not any("window_used" in x for x in r): ok = False; say(f"  ✗ {s}: {'the runs did not finish' if end != 'finished' else 'Claude Code does not report the 5-hour limit with this sign-in, so the run could not pause for it'}")
    switch(None); say(f"  spent so far: ${spent():.2f} of ${o.max_cost:.0f}"); sys.exit(0 if ok else 1)


def plan(tasks):
    """12 rows: 3 rounds of 4 parts. Debian and Windows do the same part one after the other, and who's first changes from row to row, so that
    neither is always earlier. The order of the tasks is the first benchmark's."""
    rows = []
    for n in range(1, ROUNDS + 1):
        order = sorted([*tasks, *(t for t in load(f"{S}/tasks-frozen.json")["dropped"])]); random.Random(f"winferos-{n}").shuffle(order); order = [t for t in order if t in tasks]
        for i in range(PARTS):
            part = order[i * len(order) // PARTS:(i + 1) * len(order) // PARTS]; r = len(rows)
            rows.append([[s, [[t, n] for t in part]] for s in (SYSTEMS if r % 2 == 0 else SYSTEMS[::-1])])
    return rows


def run():
    ready(); tasks = load(f"{S}/tasks-frozen.json")["tasks"]; old = load(f"{R}/plan.json")
    if old and old["tasks"] != tasks: stop("the results here are of other tasks")
    rows = old["rows"] if old else plan(tasks)
    if not old: keep(f"{R}/plan.json", {"at": host.now(), "tasks": tasks, "pins": PINS, "cpus": o.cpus, "memory_gb": o.memory, "keyboard_and_mouse": o.nobody_here or "looked at", "rows": rows})
    whole = len(tasks) * ROUNDS * len(SYSTEMS)
    for n, row in enumerate(rows, 1):
        for s, jobs in row:
            done = {(r["task"], r["round"]) for r in lines(f"{R}/{s}/runs.jsonl")}
            if all(tuple(j) in done for j in jobs): continue
            say(f"  row {n} of {len(rows)}, {s}: {len([j for j in jobs if tuple(j) not in done])} runs; ${spent():.2f} spent"); switch(s)
            end = work(GUESTS[s], jobs, R, "out", model=not o.local)
            if end != "finished": stop({"cost": f"${spent():.2f} are spent, and ${o.max_cost:.0f} is the limit", "week": f"the account's weekly limit is {LIMIT.get('week', 0):.0%} used"}[end] + ". What's done is kept")
        got = [r for s in SYSTEMS for r in lines(f"{R}/{s}/runs.jsonl")]; rest = whole - len(got)
        # What the rest will cost, by what the same tasks have cost here so far.
        if got and rest:
            per = {}; [per.setdefault((r["machine"], r["task"]), []).append(r.get("cost") or 1.0) for r in got]; mean = sum(r.get("cost") or 1.0 for r in got) / len(got)
            todo = [(s, t) for row_ in rows for s, jobs in row_ for t, k in jobs if not any(r["machine"] == s and r["task"] == t and r["round"] == k for r in got)]
            will = spent() + sum(sum(per[x]) / len(per[x]) if x in per else mean for x in todo); say(f"  {len(got)} of {whole} runs, ${spent():.2f} spent, about ${will:.0f} at the end")
            if will > o.max_cost: stop(f"this is heading for ${will:.0f}, and ${o.max_cost:.0f} is the limit. What's done is kept")
    switch(None); say(f"  ✓ all {whole} runs are done, ${spent():.2f} spent")


def tell(code):
    """One line to whoever waits for it. Tried for an hour, as the network may be away."""
    if not o.signal: return
    name, port = o.signal.rsplit(":", 1)
    for _ in range(60):
        try:
            with socket.create_connection((name, int(port)), 10) as c: c.sendall(f"WOW-SIGNAL exit {code}\n".encode())
            return say("  signal sent")
        except OSError as e: say(f"  the signal didn't get through ({type(e).__name__}); once more in a minute"); time.sleep(60)


def supervise(rest):
    """Starts the run and says how it ended, even if it was killed."""
    code = subprocess.Popen([sys.executable, "-B", os.path.abspath(__file__), "run", *rest], stdin=subprocess.DEVNULL).wait(); code = 128 - code if code < 0 else code
    say(f"  ended with {code} at {time.strftime('%Y-%m-%d %H:%M')}"); keep(f"{S}/ended.json", {"code": code, "at": host.now()}); tell(code); sys.exit(code)


def detach(rest):
    os.makedirs(S, exist_ok=True); log = f"{S}/run.log"
    with open(log, "a") as f: c = subprocess.Popen([sys.executable, "-B", os.path.abspath(__file__), "supervise", *rest], stdin=subprocess.DEVNULL, stdout=f, stderr=f, start_new_session=True)
    say(f"  started, process {c.pid}. Log: {log.replace(os.path.expanduser('~'), '~')}; see agents.sh status")


def status():
    frozen = load(f"{S}/tasks-frozen.json"); whole = len(frozen["tasks"]) * ROUNDS if frozen else 0
    os.makedirs(S, exist_ok=True)
    try: lock = open(f"{S}/lock", "a"); fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB); going = False
    except OSError: going = True
    say("  a step is running" if going else f"  nothing is running; the last run ended with {(load(f'{S}/ended.json') or {}).get('code', '(none yet)')}")
    for s in SYSTEMS:
        r, v = lines(f"{R}/{s}/runs.jsonl"), lines(f"{R}/{s}/void.jsonl"); last = max([x["started"] for x in r] or [0])
        say(f"  {s}: {len(r)} of {whole} runs, {len(v)} that don't count, {len(lines(f'{R}/{s}/lost.jsonl'))} lost" + (f", the last at {time.strftime('%d %b %H:%M', time.localtime(last))}" if last else ""))   # no passes or times: nobody looks at results on the way
    say(f"  ${spent():.2f} of ${o.max_cost:.0f} spent")


def remove():
    """Takes away what was made for this: the account in Windows, the Debian VM, the key and the sign-in; and Windows gets its size back."""
    if os.path.exists(f"{S}/token"): os.remove(f"{S}/token")
    if GUESTS["debian"].there(): host.lima("delete", "-f", VM); say("  the Debian VM is deleted")
    if GUESTS["windows"].there():
        switch("windows"); said = as_owner("account.ps1", "remove")[0]; say("  Windows: " + said)
        if said != "removed": stop("look at that folder in Windows; the rest is kept until it's gone")
        for f in ("key", "key.pub"): os.remove(f"{S}/{f}")
    size = load(f"{S}/windows-size.json")
    if size and size["before"] == size["now"]: os.remove(f"{S}/windows-size.json")
    elif size:
        if NOW != "windows": switch("windows")
        host.windows_off(); resize(size["vm"], *size["before"]); now = list(windows_vm()[1:])
        if now != size["before"]: stop(f"Windows has {now}, it had {size['before']} before: set it back in Parallels")
        os.remove(f"{S}/windows-size.json"); say(f"  Windows has {size['before'][0]} CPUs and {size['before'][1]:g} GB again, and is shut down")
    say("  The token stays valid at Anthropic for a year: the user can end it in claude.ai's settings, under Claude Code")


def main():
    rest = [a for a in sys.argv[2:] if a != "--detach"]
    if o.what == "check": sys.exit(0 if check() else 1)
    if o.what == "status": return status()
    if o.what == "sign-in": return sign_in()
    if o.what == "pack": return say("  " + " ".join(pack()))
    if o.what == "supervise": return supervise(rest)
    if o.what == "run" and o.detach: return detach(rest)
    os.makedirs(S, mode=0o700, exist_ok=True); lock = open(f"{S}/lock", "a")
    try: fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError: stop("another step is running already")
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    if host.MAC and not o.local: subprocess.Popen(["/usr/bin/caffeinate", "-i", "-s", "-w", str(os.getpid())], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try: {"windows-size": windows_size, "account": account, "prepare": prepare, "verify": verify, "rehearse": rehearse, "trial": trial, "run": run, "remove": remove}[o.what]()
    finally:
        if NOW:   # nothing stays on, however it ended
            try: GUESTS[NOW].off()
            except (SystemExit, RuntimeError, subprocess.SubprocessError) as e: say(f"  {NOW} couldn't be ended: {str(e)[:200]}")
        if not o.local: host.end_guard(); host.parallels_usable()


if __name__ == "__main__":
    try: main()
    except (RuntimeError, subprocess.SubprocessError) as e: host.show.error(str(e)[:900].replace(os.path.expanduser("~"), "~") + "\n    What's done is kept: start the same command again, and it goes on from there."); sys.exit(1)
    except KeyboardInterrupt: host.show.error("stopped. What's done is kept"); sys.exit(130)
