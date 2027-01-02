#!/usr/bin/env python3
"""The part of wow.sh that runs on the computer itself: makes the VMs, keeps the systems apart, shows and saves the results."""
import argparse, base64, fcntl, io, json, os, queue, re, shlex, shutil, signal, subprocess, sys, tarfile, threading, time, urllib.request
import guard, show

HERE = os.path.dirname(os.path.abspath(__file__))
CONF = json.load(open(f"{HERE}/tests.json"))
TESTS = {t["id"]: t for t in CONF["tests"]}
MAC = sys.platform == "darwin"
WORK = os.path.expanduser("~/Library/Caches/wow-bench") if MAC else "/var/tmp/wow-bench"
DEBIAN = ("https://cloud.debian.org/images/cloud/trixie/20261103-2651/debian-13-genericcloud-arm64-20261103-2651.qcow2",
          "5d3ecec46fd29605db4084388a1e2eb82fd19a80202898f962840ea73793261de721e505e3877c829ae86c37fdd2f6c205b0b3b1337a89d0d4b98d9081adc0c2")
LABEL = {"winferos": "WinferOS", "macos": "macOS", "debian": "Debian 13", "windows": "Windows 11"}

p = argparse.ArgumentParser(prog="wow.sh", add_help=True)
p.add_argument("--nobody-here", metavar="WHY", help="you vouch that nobody uses the computer: keyboard and mouse aren't looked at. WHY goes into the results")
p.add_argument("--ps", default="/bin/ps"); p.add_argument("--prlctl", default=shutil.which("prlctl")); p.add_argument("--prlsrvctl", default=shutil.which("prlsrvctl"))
p.add_argument("--osascript", default="/usr/bin/osascript"); p.add_argument("--system"); p.add_argument("--why", help="for set-aside")
p.add_argument("what", nargs="?", default="all" if MAC else "here", choices=["all", "here", "macos", "winferos", "debian", "windows", "windows-programs", "windows-restart", "windows-end", "parallels-off", "set-aside", "compare", "clean"])
p.add_argument("--rounds", type=int, default=2); p.add_argument("--cpus", type=int, default=4); p.add_argument("--memory", type=int, default=8)
p.add_argument("--tag"); p.add_argument("--image"); p.add_argument("--installer"); p.add_argument("--only"); p.add_argument("--ssh", default="winfer-vm"); p.add_argument("--pvm"); p.add_argument("--windows-end", choices=["suspend", "shutdown"], default="suspend", help="how Windows makes room for the next system")
p.add_argument("--windows-last", action="store_true", help="all rounds of Windows at the end, after the other systems")
p.add_argument("--close", help="programs in Windows that may be asked to quit, by name: steam"); p.add_argument("--settle", type=int, default=60)
# The programs it uses, as settings: nothing that stands in for one of them ever belongs on PATH.
p.add_argument("--ssh-command", default="/usr/bin/ssh"); p.add_argument("--limactl", default=shutil.which("limactl")); p.add_argument("--stand-in", help="for tests: a wow-... Lima VM that plays the Windows one")
for flag in ("trial", "quick", "no-windows", "keep", "fresh"): p.add_argument("--" + flag, action="store_true")
o = p.parse_args()
if o.nobody_here is not None and not o.nobody_here.strip(): p.error("--nobody-here needs the reason, as it goes into the results")
TRIAL = o.trial or o.quick or bool(o.only) or bool(o.stand_in)
SSH = shlex.split(o.ssh_command) + ["-o", "BatchMode=yes", "-o", "ConnectTimeout=5"]
OUT = os.environ.get("WOW_OUT") or (f"{HERE}/results/trial/stand-in" if o.stand_in else f"{HERE}/results/trial" if TRIAL else f"{HERE}/results")


def stop(text): show.error(text); sys.exit(1)
def run(*a, timeout=120, **k): return subprocess.run(a, capture_output=True, text=True, timeout=timeout, **k)
def now(): return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


# --- The guard: a process of its own that stops us if the computer gets short of memory, swap, disk or patience ---

GUARD, TASK = None, None
LOAD_WAIT = 15 * 60   # seconds for the load to settle before a system starts
def task(what, minutes):
    """Tells the guard what we're doing, and how long that may take."""
    global TASK
    TASK = (what, minutes)
    if not GUARD: return
    if GUARD[0].poll() is not None: stop("the guard has ended, so nothing goes on without it; see " + GUARD[1].replace(os.path.expanduser("~"), "~"))
    with open(f"{WORK}/task.new", "w") as f: json.dump({"what": what, "until": time.time() + 60 * minutes}, f)
    os.replace(f"{WORK}/task.new", f"{WORK}/task")


def fit(vm_gb, vm_names):
    """Is there room for this? Then the guard starts, and only after it the rest."""
    global GUARD
    if not MAC: return
    os.makedirs(WORK, exist_ok=True)
    limit, began = guard.limits(vm_gb), time.time()
    while True:
        r = guard.reading(); why = guard.unfit(r, limit)
        if not why: break
        # The load is an average, which still has the last system's tests in it for a minute or two. Nothing else gets better by waiting.
        if guard.unfit({**r, "load": 0}, limit): stop("not started: " + "; ".join(why))
        if time.time() - began > LOAD_WAIT: stop(f"not started: {'; '.join(why)}, and that for {LOAD_WAIT / 60:.0f} minutes. See what's running")
        show.status(f"waiting: {'; '.join(why)}"); time.sleep(5)
    if GUARD: end_guard()
    try: os.remove(f"{WORK}/task")
    except OSError: pass
    GUARD = guard.start(os.getpid(), vm_names, vm_gb, f"{WORK}/task", o.limactl, ["--keep-vm"] if o.keep else [])
    show.line(f"  guard: {GUARD[1].replace(os.path.expanduser('~'), '~')}")


def end_guard():
    """After a round: our own guard, by its number."""
    global GUARD
    if GUARD and GUARD[0].poll() is None:
        GUARD[0].terminate()
        try: GUARD[0].wait(10)
        except subprocess.TimeoutExpired: GUARD[0].kill()
    GUARD = None


# --- One system at a time, on a quiet computer ---

VM_PROGRAMS = {"com.apple.Virtualization.VirtualMachine": "a VM of Apple's Virtualization framework (Lima, Docker, UTM ...)", "prl_vm_app": "a Parallels VM", "vmware-vmx": "a VMware VM",
             "VBoxHeadless": "a VirtualBox VM", "VirtualBoxVM": "a VirtualBox VM"}


def programs():
    """[(pid, name)] of everything that runs."""
    return [(int(f[0]), os.path.basename(f[1].strip())) for l in run(*shlex.split(o.ps), "-axo", "pid=,comm=").stdout.splitlines() for f in [l.split(None, 1)] if len(f) == 2]


# Parallels' service and its network helper. The helper may get stuck when networks change, as they do with each new Lima VM, and then keeps a
# core busy until root ends it. So both are off whenever Windows isn't what's measured.
PARALLELS_SERVICE = ("prl_disp_service", "Parallels Service", "prl_naptd")
def parallels_service(): return [(pid, name) for pid, name in programs() if name in PARALLELS_SERVICE]


def parallels_vms():
    """[(state, name)] by Parallels' own word, or None if it doesn't answer. Only asked if its service runs, as asking would start it. Right after
    Parallels Desktop was quit it says "shutting down, try again later", so it's asked again for a while. Whether a VM runs is never decided by
    this, but by its process: see vms()."""
    until = time.time() + 60
    while o.prlctl and parallels_service():
        try: r = run(*shlex.split(o.prlctl), "list", "-a", timeout=30)
        except subprocess.TimeoutExpired: return None
        if r.returncode == 0 and "UUID" in r.stdout: return [(f[1], f[3].strip()) for l in r.stdout.splitlines()[1:] for f in [l.split(None, 3)] if len(f) > 3]
        if time.time() > until: return None
        time.sleep(2)
    return []


def vms():
    """The programs that run a VM right now, by name. Only looks."""
    names, found = VM_PROGRAMS, []
    for _, name in programs():
        if name in names: found.append(names[name])
        elif name.startswith("qemu-system"): found.append("a QEMU VM")
    return found


def named_vms():
    """Those that Parallels and Lima say are running, by their own word."""
    found = []
    n = vms().count("a Parallels VM")
    if n:   # asked only for their names
        names = [name for state, name in parallels_vms() or [] if state not in ("stopped", "suspended")]
        found += [f"parallels: {name}" for name in (names if len(names) >= n else ["a VM"] * n)]
    if o.limactl: found += ["lima: " + l.split()[0] for l in run(o.limactl, "list", "-f", "{{.Name}} {{.Status}}").stdout.splitlines() if l.endswith(" Running")]
    return found


def untouched():
    """Seconds since somebody last used the keyboard, mouse or trackpad."""
    m = re.search(r'"HIDIdleTime" = (\d+)', run("/usr/sbin/ioreg", "-c", "IOHIDSystem", "-r", "-d", "4").stdout) if MAC else None
    return int(m[1]) / 1e9 if m else 1e9


def hands():
    """The same, unless whoever started this vouches that nobody is there. Then it isn't looked at, and the results say so."""
    return 1e9 if o.nobody_here else untouched()
def in_use_since(began): return None if o.nobody_here else untouched() < time.time() - began


def idle():
    """Percent of the processor that did nothing in the last second."""
    if MAC: return float(run("iostat", "-n", "0", "-w", "1", "-c", "2").stdout.split("\n")[3].split()[2])
    def read(): v = list(map(int, open("/proc/stat").readline().split()[1:])); return v[3] + v[4], sum(v[:8])
    a = read(); time.sleep(1); b = read()
    return round(100 * (b[0] - a[0]) / max(1, b[1] - a[1]), 1)


def cpu_times():
    """{pid: (parent, seconds of processor time so far, name)} of all processes, root's as well: ps may read those, we may not."""
    r = {}
    for l in run(*(shlex.split(o.ps) if MAC else ["ps"]), "-A", "-o", "pid=,ppid=,time=,comm=").stdout.splitlines():
        f = l.split(None, 3)
        if len(f) < 4: continue
        days, _, clock = f[2].rpartition("-"); t = 0.0
        for x in clock.split(":"): t = t * 60 + float(x)
        r[int(f[0])] = (int(f[1]), t + 86400 * int(days or 0), os.path.basename(f[3]))
    return r


def busiest(before, after, seconds):
    """[(cores, pid, name)] of processes that aren't ours, the busiest first. Ours: what we started, and the VM that's being measured."""
    def ours(pid):
        seen = set()
        while pid in after and pid not in seen:
            if pid == os.getpid() or after[pid][2] in VM_PROGRAMS or after[pid][2] == "limactl": return True
            seen.add(pid); pid = after[pid][0]
        return False
    return sorted(((t - before[pid][1]) / seconds, pid, name) for pid, (_, t, name) in after.items() if pid in before and before[pid][2] == name and not ours(pid))[::-1]


HOG = .5          # cores: a process that isn't ours and takes more than this isn't measured beside
HOG_SECONDS = 30  # for this long, and it's named and the run pauses; anything shorter is only waited for
PAUSE = 30 * 60   # so long a real run waits for quiet. Then it stops; it never measures instead.

def look():
    """One second: (how idle the computer is, the busiest process that isn't ours)."""
    a, t = cpu_times(), time.time(); i = idle(); b = cpu_times()
    top = busiest(a, b, max(.1, time.time() - t))
    return i, (top[0] if top else (0, 0, ""))


def quiet(at_least=85, row=1, watch=0, limit=None):
    """Waits until the computer has nothing else to do and nobody has used it for half a minute. Returns what belongs into the test's
    result. A trial goes on after 30 s all the same, and the test is marked; a real run pauses, and stops after half an hour.
    row: so many good looks one after another. watch: looks for at least so many seconds."""
    began, good, spin, told_, before = time.time(), 0, {}, None, TASK
    limit = limit or (30 if TRIAL else PAUSE)
    task("waiting for a quiet computer", limit / 60 + 10)
    while True:
        i, (cores, pid, name) = look(); touched, t = hands(), time.time(); why = None
        spin = {pid: spin.get(pid, t)} if cores > HOG else {}
        hog = bool(spin) and t - spin[pid] >= HOG_SECONDS
        by = f"{name} (pid {pid}) takes {cores:.1f} cores" if cores > .1 else "no single process stands out"
        if hog: why = f"paused: {name} (pid {pid}) isn't ours and has taken about {cores:.1f} cores for {t - spin[pid]:.0f} s"
        elif spin or i < at_least: why = f"waiting: the processor is {100 - i:.0f}% busy; {by}"
        elif touched <= 30 and not o.quick: why = f"waiting: keyboard or mouse were used {touched:.0f} s ago"
        good = 0 if why else good + 1
        if hog and told_ != pid: told_ = pid; show.line(f"  {why}. Going on when it's gone.")
        if good >= row and t - began >= watch: break
        if why and t - began > limit:
            if TRIAL: show.line(f"  not quiet, measuring anyway as it's a trial ({why})"); break
            stop(f"{why}. The computer didn't get quiet in {limit / 60:.0f} minutes, and nothing is measured under load. "
                 + ("End that process, or restart the computer if you can't" if hog else "See what it's doing") + "; then start the same command again, and it goes on from here")
        if why: show.status(why)
    if before: task(*before)
    return {"idle_before": i, "quiet": not why, "waited_s": round(time.time() - began), **({"not_quiet": why} if why else {})}


def undisturbed():
    """After a test: None, or the process that isn't ours and is still keeping a core busy, half a minute long. It was probably there
    during the test."""
    _, (cores, pid, name) = look()
    if cores <= HOG: return None
    began = time.time(); show.status(f"checking whether {name} (pid {pid}) goes on taking {cores:.1f} cores")
    while time.time() - began < (3 if o.quick else HOG_SECONDS):
        _, (cores, now_, name_) = look()
        if cores <= HOG or now_ != pid: return None
    return f"{name} took {cores:.1f} cores"


def settle():
    """Between systems: some time to cool down, then three quiet looks in a row."""
    if o.quick: return
    for left in range(o.settle, 0, -1):
        show.status(f"letting the computer settle, {left} s"); time.sleep(1)
    quiet(at_least=88, row=3)


def conditions():
    c = {"at": now(), "load": round(os.getloadavg()[0], 2), "idle_percent": idle(), **({"untouched_for_s": round(untouched())} if MAC else {})}
    if MAC:
        batt, set_ = run("pmset", "-g", "batt").stdout, run("pmset", "-g").stdout
        c["power"] = "mains" if "AC Power" in batt else "battery"
        m = re.search(r"lowpowermode\s+(\d)", set_); c["low_power_mode"] = bool(m and m[1] == "1")
        m = re.search(r"CPU_Speed_Limit\s*=\s*(\d+)", run("pmset", "-g", "therm").stdout); c["cpu_speed_limit"] = int(m[1]) if m else 100
    return c


def alone(mine=None, vm=True):
    """Refuses to go on while a VM other than ours runs, or on battery. vm: we need one ourselves. mine: "lima: wow-..." or "parallels" for Windows."""
    names = [n for n in named_vms() if not (mine and n.startswith(mine))]
    programs = vms()
    if mine:  # ours is one of them
        own = "a Parallels VM" if mine == "parallels" else next((p for p in programs if "Apple" in p), None)
        if own in programs: programs.remove(own)
    c = conditions() if MAC else {}
    # Two VMs at once are too much for the computer, in a trial as well.
    lima_ = [n for n in names if n.startswith("lima: ")]
    if lima_ and (vm or not TRIAL): stop(f"{', '.join(lima_)} is running. Only one VM may run at a time: shut it down, or wait for it")
    problems = [f"{n} is running: shut it down first" for n in names] + ([] if names else [f"{v} is running: shut it down first" for v in sorted(set(programs))])
    if c.get("power") == "battery": problems.append("the computer runs on battery: plug it in")
    if c.get("low_power_mode"): problems.append("low power mode is on: turn it off")
    if problems and not TRIAL: stop("; ".join(problems) + ". (--trial goes on anyway and marks the numbers as a trial)")
    return len(names) or len(programs)


# --- Results ---

def computer():
    if not MAC: return {}
    get = lambda k: run("/usr/sbin/sysctl", "-n", k).stdout.strip()
    return {"cpu": get("machdep.cpu.brand_string"), "cores": int(get("hw.ncpu")), "memory_gb": round(int(get("hw.memsize")) / 2**30), "os": "macOS " + run("sw_vers", "-productVersion").stdout.strip()}


def part(system): return f"{OUT}/{system}.partial.json"
def write(path, text):
    """All or nothing, and really on the disk: a crash right after it loses nothing."""
    with open(path + ".new", "w") as f: f.write(text + "\n"); f.flush(); os.fsync(f.fileno())
    os.replace(path + ".new", path)


def same_work(round_): return [round_["computer"], round_.get("release"), round_.get("vm", {}).get("cpus"), round_.get("vm", {}).get("memory_gb"), o.quick, o.only]
def keep(system, round_):
    """After each test: the round so far, with the tests that are complete."""
    os.makedirs(OUT, exist_ok=True)
    write(part(system), json.dumps({"saved": time.time(), "work": same_work(round_), "round": {**round_, "tests": {t: x for t, x in round_["tests"].items() if x.get("complete")}}}))


def go_on(system, round_):
    """A round that was interrupted less than a day ago goes on after its last complete test."""
    if not os.path.exists(part(system)): return
    old = json.load(open(part(system)))
    if o.fresh or time.time() - old["saved"] > 86400 or old["work"] != json.loads(json.dumps(same_work(round_))): os.remove(part(system)); return
    before = old["round"]
    for k in ("started", "facts", "footprint", "repeated", "hands_not_checked"):
        if k in before: round_[k] = before[k]
    round_["tests"] = before["tests"]; round_["resumed"] = before.get("resumed", []) + [now()]
    show.line(f"  going on with an interrupted round: {len(round_['tests'])} tests are done already (--fresh starts over)")


def complete(system, round_, t): round_["tests"][t]["complete"] = True; keep(system, round_)
def done(round_): return [t for t, x in round_["tests"].items() if x.get("complete")]


def save(system, round_):
    """Adds a round to the system's file. Nothing in it names a user, a computer or a path of theirs."""
    os.makedirs(OUT, exist_ok=True)
    for x in round_["tests"].values(): x.pop("complete", None)
    path = f"{OUT}/{system}.json"
    data = json.load(open(path)) if os.path.exists(path) else {"schema": 1, "system": system, "trial": TRIAL, "rounds": []}
    round_["round"] = len(data["rounds"]) + 1
    data["rounds"].append(round_)
    write(path, anonymous(json.dumps(data, indent=1, ensure_ascii=False)))
    if os.path.exists(part(system)): os.remove(part(system))
    show.saved(os.path.relpath(path))


def set_aside(system, why):
    """Moves an interrupted round out of the way, so that it's measured again from its start. It's kept, with the reason, and the page tells of it."""
    if system not in LABEL or not (why or "").strip(): stop("set what aside, and why? ./wow.sh set-aside --system winferos --why \"...\"")
    if not os.path.exists(part(system)): stop(f"there is no interrupted round of {LABEL[system]}")
    old = json.load(open(part(system))); os.makedirs(f"{OUT}/set-aside", exist_ok=True)
    path = f"{OUT}/set-aside/{system}-{time.strftime('%Y%m%d-%H%M%S')}.json"
    write(path, anonymous(json.dumps({"schema": 1, "system": system, "why": why.strip(), "set_aside": now(), "round": old["round"]}, indent=1, ensure_ascii=False)))
    os.remove(part(system)); show.saved(os.path.relpath(path)); show.line(f"  {LABEL[system]}'s round starts over; rounds that are saved stay as they are")


def anonymous(text):
    """Without the name of a user or a computer."""
    import getpass, socket
    for private in {getpass.getuser(), os.path.expanduser("~"), socket.gethostname(), socket.gethostname().split(".")[0]}:
        if len(private) > 2 and re.search(rf"(?<![A-Za-z]){re.escape(private)}(?![A-Za-z])", text): 
            text = re.sub(rf"(?<![A-Za-z]){re.escape(private)}(?![A-Za-z])", "<private>", text)
    return text


def others(system):
    """What the other systems have measured so far, to compare with while it runs."""
    r = {}
    for s in LABEL:
        path = f"{OUT}/{s}.json"
        if s != system and os.path.exists(path): r[s] = json.load(open(path))
    return r


HEARD = 120    # seconds until the other side has to say that it got a word of ours
SILENT = 900   # and how long it may say nothing at all: a single command there is stopped after 600

def suite(system, cmd, round_, send=None):
    """Runs suite.py or wow.ps1 with cmd, and shows and keeps what it says. It waits before each test until the computer is quiet.
    send: how a word gets there, if not through stdin."""
    known = others(system); task(f"{system}: preparing", 30)
    if done(round_): cmd = [*cmd[:-1], cmd[-1] + f' -Skip "{",".join(done(round_))}"'] if system == "windows" else [*cmd, "--skip", ",".join(done(round_))]
    child = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1, encoding="utf-8")
    clock, tries = {"begun": 0}, {}
    heard = {"by": None}
    def answer(text):
        heard["by"] = time.time() + HEARD
        if send: return send(text)
        try: child.stdin.write(text + "\n"); child.stdin.flush()
        except OSError: stop(f"{LABEL[system]} ended in the middle. What was complete is kept: start the same command again, and it goes on from there")
    def judge(t):
        """After a test: was the computer left alone? If not, it's taken again, twice at most."""
        entry = round_["tests"][t]
        entry["in_use"] = in_use = in_use_since(clock["begun"])
        tries[t] = tries.get(t, 0) + 1
        other = undisturbed()
        if system == "windows":   # Steam may have started only now
            late = windows_clear("not measuring on", must=not TRIAL)
            if late: other = f"{', '.join(late)} started in Windows"; round_.setdefault("closed_later", []).extend(late)
        if other: entry["disturbed"] = other
        if not (in_use or other) or o.quick or tries[t] > 2: complete(system, round_, t); return answer("next")
        show.line(f"  {TESTS[t]['title']} again: {other or 'somebody used the computer'}")
        round_.setdefault("repeated", []).append(t); answer("again")
    try: ended = talk(said(child, system, heard), child, system, round_, known, answer, judge, clock)
    finally:   # without us it cleans up and ends by itself; not in Windows, where windows_clean does it
        try: child.stdin.close()
        except OSError: pass
        try: child.wait(1 if send else 60)
        except subprocess.TimeoutExpired: child.kill(); child.wait(10)
    if not ended: stop("the tests ended early. What was complete is kept: start the same command again, and it goes on from there")


def said(child, system, heard):
    """What the other side says, line by line, and never waits for ever."""
    q = queue.Queue()
    def read():
        for line in child.stdout: q.put(line)
        q.put(None)
    threading.Thread(target=read, daemon=True).start()
    last = time.time()
    while True:
        try: line = q.get(timeout=1)
        except queue.Empty:
            # While we wait for a quiet computer nobody reads here, so only the time since then counts.
            if heard["by"] and time.time() > heard["by"]: stop(f"{LABEL[system]} didn't react to our signal within {HEARD} s. Nothing was lost: what was complete is kept")
            if time.time() - last > SILENT: stop(f"{LABEL[system]} hasn't said anything for {SILENT / 60:.0f} minutes, so something hangs there ({TASK[0] if TASK else 'starting'}). What was complete is kept")
            continue
        if line is None: return
        if '"heard"' in line: heard["by"] = None
        yield line
        last = time.time()


def talk(lines, child, system, round_, known, answer, judge, clock):
    """What suite.py says, until its end. True if it got there."""
    for line in lines:
        try: e = json.loads(line)
        except ValueError: continue
        kind, t = e.pop("event"), e.get("test")
        if kind == "step": show.status(e["text"])
        elif kind == "facts":
            if round_.get("facts") and round_["facts"] != e["facts"]: child.kill(); stop("the system isn't the one the interrupted round ran on; start over with --fresh")
            round_["facts"] = e["facts"]; show.facts(e["facts"])
        elif kind == "ready":
            show.status(TESTS[t]["title"])
            round_["tests"][t] = {**quiet(), "at": now(), "variants": {}}
            task(f"{system}: {TESTS[t]['title']}", 45 if system == "windows" else 15); clock["begun"] = time.time(); answer("go")
        elif kind == "sample":
            v = round_["tests"][t]["variants"].setdefault(e["variant"], {"command": e["command"], "samples": []})
            v["samples"].append({k: e[k] for k in ("s", "at", "load", "extra") if k in e})
            show.sample(TESTS[t], e["variant"], v["samples"])
        elif kind == "skipped": round_["tests"][t]["skipped"] = e["why"]; show.skipped(TESTS[t], e["why"]); complete(system, round_, t); answer("next")
        elif kind == "done":
            round_["tests"][t].update({k: x for k, x in e.items() if k != "test"})
            show.result(system, TESTS[t], round_["tests"][t], known); judge(t)
        elif kind == "end": round_.update({k: x for k, x in e.items() if k != "test"}); return True   # ssh may not end by itself
    return False


# --- VMs ---

def lima(*a, check=True, timeout=900, **k):
    r = run(o.limactl, *a, timeout=timeout, **k)
    if check and r.returncode: raise RuntimeError(f"limactl {' '.join(a[:2])}: {(r.stderr or r.stdout)[-800:]}")
    return r


def download(url, to, sha=None, bits=256):
    if not os.path.exists(to):
        show.status(f"downloading {os.path.basename(to)}")
        if run("curl", "-fsSL", "--retry", "3", url, "-o", to + ".part", timeout=1800).returncode: stop(f"couldn't download {url}")
        if sha and run("shasum", "-a", str(bits), to + ".part").stdout.split()[0] != sha: stop(f"{os.path.basename(to)}: the checksum is wrong")
        os.replace(to + ".part", to)
    return to


def newest():
    r = json.load(urllib.request.urlopen(urllib.request.Request("https://api.github.com/repos/RickyDane/WinferOS/releases?per_page=20", headers={"User-Agent": "wow-bench"}), timeout=60))
    return next(x["tag_name"] for x in r if re.match(r"v[\d.]+-\d+$", x["tag_name"]))


def run_steps(*a, timeout, **k):
    """Runs the installer and notes when each of its steps began ("==> ..."), in seconds, so that a slow run can be explained."""
    began, steps, err = time.perf_counter(), [], []
    child = subprocess.Popen(a, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, errors="replace", **k)
    def read():
        for line in child.stderr:
            err.append(line); text = re.sub(r"\x1b\[[0-9;]*m", "", line).strip()
            if text.startswith("==>"): steps.append([round(time.perf_counter() - began, 2), text[3:].strip()[:80]])
    reader = threading.Thread(target=read, daemon=True); reader.start(); out = []
    other = threading.Thread(target=lambda: out.append(child.stdout.read()), daemon=True); other.start()
    try: child.wait(timeout)
    except subprocess.TimeoutExpired: child.kill(); raise
    reader.join(10); other.join(10)
    return subprocess.CompletedProcess(a, child.returncode, "".join(out), "".join(err)), steps


class VM:
    """A Lima VM for one of the two, as big as the other one. vm_ready makes it several times; the last one runs the tests."""
    def __init__(self, system):
        self.system, self.name = system, f"wow-{system}"
        if not o.limactl: stop("Lima is missing (limactl). Nothing gets installed here by itself: see https://lima-vm.io")
        os.makedirs(f"{WORK}/images", exist_ok=True)
        if system == "winferos" and o.image:   # a build of one's own
            import hashlib
            self.image, self.installer = os.path.abspath(o.image), os.path.abspath(o.installer or f"{HERE}/../../install.sh")
            self.tag = "own build, sha256 " + hashlib.sha256(open(self.image, "rb").read()).hexdigest()[:12]
        elif system == "winferos":
            pin = f"{WORK}/images/tag"   # the same build in each round
            self.tag = o.tag or (open(pin).read() if os.path.exists(pin) else newest())
            open(pin, "w").write(self.tag)
            base = f"https://github.com/RickyDane/WinferOS/releases/download/{self.tag}"
            sums = f"{WORK}/images/{self.tag}.sha256"
            download(f"{base}/winfer-os-arm64.qcow2.sha256", sums)
            self.image = download(f"{base}/winfer-os-arm64.qcow2", f"{WORK}/images/winfer-os-{self.tag}.qcow2", open(sums).read().split()[0])
            self.installer = download(f"{base}/install.sh", f"{WORK}/images/install-{self.tag}.sh")
        else:
            self.image = download(DEBIAN[0], f"{WORK}/images/debian-13.qcow2", DEBIAN[1], 512)

    def exists(self): return self.name in lima("list", "-q").stdout.split()
    def delete(self):
        if self.exists(): lima("delete", "-f", self.name)
    def shell(self, *a, **k): return lima("shell", "--workdir", "/", self.name, *a, **k)
    def user(self):  # the one agents run as
        return ["sudo", "-iu", "agent"] if self.system == "winferos" else []

    def make(self):
        """From nothing to ready. The disk image is here already; packages and agents come from the network, for both."""
        parts, t = {}, time.perf_counter()
        def part(name):
            nonlocal t; parts[name] = round(time.perf_counter() - t, 2); t = time.perf_counter()
        start = t
        if self.system == "winferos":
            r, steps = run_steps("sh", self.installer, "--vm", "--yes", "--json", "--name", self.name, "--cpus", str(o.cpus), "--memory", str(o.memory), "--disk", "40", "--agents", "claude,codex", "--image", self.image, timeout=900, env={**os.environ, "PATH": f"{os.path.dirname(o.limactl)}:{os.environ['PATH']}"})
            if r.returncode: raise RuntimeError(r.stdout[-300:] + r.stderr[-900:])
            part("installer"); parts["steps"] = steps
        else:
            with open(f"{WORK}/debian.yaml", "w") as f:
                f.write(f"""minimumLimaVersion: 2.0.0
vmType: vz
arch: aarch64
images:
- location: "{self.image}"
  arch: aarch64
cpus: {o.cpus}
memory: {o.memory}GiB
disk: 40GiB
plain: true
mounts: []
containerd: {{system: false, user: false}}
networks:
- vzNAT: true
""")
            lima("start", "--tty=false", "--log-level=warn", "--name", self.name, f"{WORK}/debian.yaml"); part("vm")
            self.shell("sudo", "bash", "-c", open(f"{HERE}/debian-setup.sh").read()); part("packages")
            self.shell("bash", "-c", "curl -fsSL https://claude.ai/install.sh | bash & curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh & wait"); part("agents")
        v = self.shell(*self.user(), "bash", "-s", input="export PATH=$HOME/.local/bin:$PATH; set -e; claude --version; codex --version; git --version; node --version; rg --version | head -1").stdout.split("\n")
        part("check"); took = time.perf_counter() - start
        self.shell("sudo", "sync")   # not in the time: a VM that's stopped hard soon after its setup may lose files otherwise (WinferOS before #28)
        return took, {"parts": parts, "answers": [x for x in v if x]}

    def off(self):
        """From inside, which is clean on both. WinferOS 2.3 doesn't hear limactl stop, which then pulls the plug after 30 s."""
        self.shell("sudo", "systemctl", "poweroff", check=False)
        for _ in range(120):
            if lima("list", "-f", "{{.Status}}", self.name).stdout.strip() == "Stopped": return
            time.sleep(.5)
        raise RuntimeError("the VM doesn't shut down")

    def start_again(self):
        self.off()
        t = time.perf_counter()
        lima("start", "--tty=false", "--log-level=warn", self.name); self.shell("true")
        return time.perf_counter() - t, {}

    def footprint(self):
        """Right after the setup, before anything else is on it."""
        time.sleep(5 if o.quick else 60)
        out = self.shell("sh", "-c", "df -B1 --output=used / | tail -1; dpkg-query -W -f '.' | wc -c; awk '/MemTotal|MemAvailable/ {print $2}' /proc/meminfo; ps -e --no-headers | wc -l; sudo du -xsb /home | cut -f1").stdout.split()
        used, packages, total, available, processes, home = map(int, out)
        return {"disk_mb": round(used / 1e6), "disk_home_mb": round(home / 1e6), "packages": packages, "memory_used_mb": round((total - available) / 1000), "processes": processes}

    def put(self, to):
        """Copies this folder in, for the agents' user."""
        files = [f for f in ("suite.py", "tests.json")]
        for f in files:
            self.shell(*(["sudo"] if self.user() else []), "sh", "-c", f"mkdir -p {to} && cat > {to}/{f} && chmod 755 {to} && chmod 644 {to}/{f}", input=open(f"{HERE}/{f}").read())


def host_test(round_, known, system, id_, n, go):
    if o.only and id_ not in o.only.split(","): n = 1 if id_ == "vm_ready" else 0
    if not n or id_ in done(round_): return
    show.status(TESTS[id_]["title"]); task(f"{system}: {TESTS[id_]['title']}", 45)
    for attempt in range(3):
        begun = time.time()
        host_samples(round_, system, id_, n, go)
        e = round_["tests"][id_]
        e["in_use"] = in_use_since(begun)
        other = undisturbed()
        if other: e["disturbed"] = other
        if not (e["in_use"] or other) or o.quick: break
        if attempt < 2: round_.setdefault("repeated", []).append(id_)
    show.result(system, TESTS[id_], e, known); complete(system, round_, id_)


def host_samples(round_, system, id_, n, go):
    e = round_["tests"][id_] = {**quiet(), "at": now(), "variants": {"limactl": {"command": "install.sh" if (system, id_) == ("winferos", "vm_ready") else "limactl start" + (", apt-get, the agents' installers" if id_ == "vm_ready" else ""), "samples": []}}}
    for i in range(n):
        at = now(); s, extra = go(i)
        e["variants"]["limactl"]["samples"].append({"s": round(s, 3), "at": at, "load": round(os.getloadavg()[0], 2), **({"extra": extra} if extra else {})})
        show.sample(TESTS[id_], "", e["variants"]["limactl"]["samples"])


def start_round(system, others_):
    return {"started": now(), "trial": TRIAL, **({"hands_not_checked": o.nobody_here.strip()} if o.nobody_here else {}), "computer": computer(), "before": conditions(), "other_vms": others_, "parallels_service": bool(parallels_service()) if MAC else False, "tests": {},
            "where": {"winferos": "VM", "debian": "VM"}.get(system, "VM" if system == "windows" else "native"), **({"vm": {"program": "Lima " + lima("--version").stdout.split()[-1] + ", Apple's Virtualization framework", "cpus": o.cpus, "memory_gb": o.memory}} if system in ("winferos", "debian") else {})}


def vm_round(system):
    parallels_off(); seen = alone(); fit(o.memory, [f"wow-{system}"]); task(f"{system}: disk images", 45); vm = VM(system)
    if vm.exists(): stop(f"a VM named {vm.name} is there already; delete it with: limactl delete -f {vm.name}")
    settle()
    show.title(LABEL[system], f"{getattr(vm, 'tag', '')} in a VM with {o.cpus} CPUs and {o.memory} GB".strip(), TRIAL)
    round_, known = start_round(system, seen), others(system)
    if system == "winferos": round_["release"] = vm.tag
    go_on(system, round_)
    try:
        def again(i):
            vm.delete(); return vm.make()
        host_test(round_, known, system, "vm_ready", 1 if o.quick else TESTS["vm_ready"]["n"], again)
        if not vm.exists(): task(f"{system}: making the VM", 15); vm.make()
        if "footprint" not in round_: task(f"{system}: size", 5); round_["footprint"] = vm.footprint()
        host_test(round_, known, system, "vm_start", 2 if o.quick else TESTS["vm_start"]["n"], lambda i: vm.start_again())
        vm.put("/var/tmp/wow-suite")
        args = ["/var/tmp/wow-suite/suite.py", system, "/var/tmp/wow"] + (["--quick"] if o.quick else []) + (["--only", o.only] if o.only else [])
        if system == "winferos": vm.shell("sudo", "install", "-d", "-o", "agent", "/var/tmp/wow")
        suite(system, [o.limactl, "shell", "--workdir", "/", vm.name, *vm.user(), "python3", *args], round_)
        round_["after"] = conditions(); round_["other_vms_after"] = alone(f"lima: {vm.name}")
    finally:
        if not o.keep: show.status("deleting the VM"); task(f"{system}: cleaning up", 5); vm.delete()
    end_guard()
    save(system, round_)


def native_round(system):
    if MAC: parallels_off()
    seen = alone(vm=False) if MAC else 0
    fit(0, []); settle()
    show.title(LABEL[system], "on the computer itself", TRIAL)
    round_, work = start_round(system, seen), f"{WORK}/{system}"
    go_on(system, round_); shutil.rmtree(work, ignore_errors=True); os.makedirs(work)
    open(f"{WORK}/.metadata_never_index", "w").close()   # Spotlight stays out
    try:
        suite(system, [sys.executable, "-B", f"{HERE}/suite.py", system, work] + (["--quick"] if o.quick else []) + (["--only", o.only] if o.only else []), round_)
        round_["after"] = conditions(); round_["other_vms_after"] = alone(vm=False) if MAC else 0
    finally:
        show.status("cleaning up"); task(f"{system}: cleaning up", 5); shutil.rmtree(work, ignore_errors=True)
    end_guard()
    save(system, round_)


# --- Windows: in a Parallels VM that's reached over SSH. Times are taken inside, never of the ssh call. ---

def ssh(script, **k):
    """Runs PowerShell in the VM. Encoded, so that no shell on the way changes it."""
    return run(*SSH, o.ssh, "powershell -NoProfile -NonInteractive -EncodedCommand " + base64.b64encode(("$ProgressPreference='SilentlyContinue';" + script).encode("utf-16-le")).decode(), **k)


# What Windows itself keeps running for somebody who's logged in, by exact name. Anything else may hold unsaved work. Left out on purpose, as they
# may: msedge (Windows may start it ahead, but it may have tabs, too), ms-teams, Notepad, and powershell, cmd and WindowsTerminal (ours run in
# SSH's session, which isn't looked at).
# The first group was seen on a Windows 11 on ARM; the second is what else Windows 11 is known to start, not seen there.
WINDOWS_OWN = """ApplicationFrameHost backgroundTaskHost copilotapp copilotapphost CrossDeviceResume CrossDeviceService csrss ctfmon DefenderSessionHelper dwm explorer fontdrvhost
MicrosoftStartFeedProvider msedgewebview2 PhoneExperienceHost RuntimeBroker SearchHost SecurityHealthSystray ShellHost sihost smartscreen StartMenuExperienceHost svchost SystemSettings
taskhostw WidgetBoard WidgetService winlogon coherence prl_cc prl_tools
AggregatorHost AppActions audiodg CHXSmartScreen CompPkgSrv conhost Copilot DataExchangeHost dllhost FileCoAuth GameBar GameBarFTServer GameBarPresenceWriter LocationNotificationWindows
LockApp LogonUI Microsoft.SharePoint MoUsoCoreWorker mscopilot MusNotification MusNotificationUx MusNotifyIcon OneDrive OneDrive.Sync.Service OneDriveStandaloneUpdater
PushNotificationsLongRunningTask rundll32 SearchApp SearchFilterHost SearchProtocolHost SecHealthUI SecurityHealthHost ShellExperienceHost StoreDesktopExtension SystemSettingsBroker TabTip
SoftLandingTask TextInputHost unsecapp userinit UserOOBEBroker Widgets WmiPrvSE WorkloadsSessionHost prl_tg prl_tools_service prl_vshadow ssh-agent winferd""".lower().split()


# Each has to stay short: a command line for Windows ends at 8191 characters.
PROGRAMS = """$p = @(Get-CimInstance Win32_Process | Where-Object { $_.SessionId -ne 0 } | ForEach-Object { @{ id = $_.ProcessId; parent = $_.ParentProcessId
  name = ($_.Name -replace '[.]exe$', ''); mb = [int]($_.WorkingSetSize / 1MB) } })
ConvertTo-Json -Compress -InputObject $p"""
# Calm: under 10% of the processor in ten looks in a row, 2 s apart. Looks for 10 minutes at most.
CALM = """$row = 0; $n = 0; $seen = @()
while ($row -lt 10 -and $n -lt 300) {
  $n++; $busy = 100 - (Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'").PercentIdleTime
  $seen += [int]$busy; if ($busy -lt 10) { $row++ } else { $row = 0 }; Start-Sleep 2
}
$last = @($seen | Select-Object -Last 10)
ConvertTo-Json -Compress -InputObject @{ calm = ($row -ge 10); seconds = $n * 2; busy_percent = [Math]::Round(($last | Measure-Object -Average).Average, 1) }"""
# Asks a program to quit, and never more than that: taskkill without /F is what its window's X does.
ASK = "$null | taskkill /PID @@ID@@ 2>&1 | Out-Null"
# Programs that don't hear that from SSH's session, and how they're asked instead: by a task that runs once on the user's desktop and is removed
# right after, whatever happens in between. A leftover one from an earlier run goes first. Says no names: only what went wrong, and what's left.
QUIT = {"steam": "-shutdown"}
NO_TASK = """Get-ScheduledTask -TaskName 'wow-@@NAME@@-quit' -ErrorAction SilentlyContinue | Unregister-ScheduledTask -Confirm:$false
ConvertTo-Json -Compress -InputObject @{ task_left = [bool](Get-ScheduledTask -TaskName 'wow-@@NAME@@-quit' -ErrorAction SilentlyContinue) }"""
BY_TASK = """$ErrorActionPreference = 'Stop'; $t = 'wow-@@NAME@@-quit'; $why = ''
function Clear-Task { Get-ScheduledTask -TaskName $t -ErrorAction SilentlyContinue | Unregister-ScheduledTask -Confirm:$false }
try {
  Clear-Task
  $x = (Get-CimInstance Win32_Process -Filter 'ProcessId=@@ID@@').ExecutablePath; $u = (Get-CimInstance Win32_ComputerSystem).UserName
  if (-not $x) { throw 'it has gone already' }; if (-not $u) { throw 'nobody is logged in' }
  $a = New-ScheduledTaskAction -Execute $x -Argument '@@ARGUMENT@@'; $r = New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive
  $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries
  [void](Register-ScheduledTask -TaskName $t -Action $a -Principal $r -Settings $s); Start-ScheduledTask -TaskName $t
  for ($i = 0; $i -lt 30 -and (Get-Process -Id @@ID@@ -ErrorAction SilentlyContinue); $i++) { Start-Sleep 1 }
} catch { $why = $_.FullyQualifiedErrorId } finally { Clear-Task }
ConvertTo-Json -Compress -InputObject @{ why = $why }"""
# Seconds since the user's desktop started; -1 without one.
DESKTOP = """$e = Get-CimInstance Win32_Process -Filter "Name='explorer.exe'" | Where-Object { $_.SessionId -ne 0 } | Sort-Object CreationDate | Select-Object -First 1
if ($e) { [int]((Get-Date) - $e.CreationDate).TotalSeconds } else { -1 }"""


def quit_by_task(p):
    name = p["name"].lower()
    fill = lambda script: script.replace("@@NAME@@", name).replace("@@ID@@", str(int(p["id"]))).replace("@@ARGUMENT@@", QUIT[name])
    try:
        r = ssh(fill(BY_TASK))
        try: why = json.loads(r.stdout)["why"]
        except (ValueError, KeyError): why = "no answer"
        if why: show.line(f"  asking {name} by a task on the desktop: {why}")
    finally:   # once more from here, in case the connection broke in the middle
        if windows_json(fill(NO_TASK))["task_left"]: stop(f"the task wow-{name}-quit couldn't be removed from Windows' task scheduler; please remove it there")


def windows_json(script, **k):
    r = ssh(script, **k)
    try: return json.loads(r.stdout)
    except ValueError: stop(f"Windows runs but doesn't give a proper answer to 'ssh {o.ssh}': {(r.stderr or r.stdout)[-200:]}")


def windows_programs():
    """What runs in the user's session: (Windows' own, the user's)."""
    all_ = windows_json(PROGRAMS)
    mine = [p for p in all_ if p["name"].lower() not in WINDOWS_OWN]
    return [p for p in all_ if p not in mine], mine


def summary(programs):
    """By name, for the results."""
    names = sorted({p["name"] for p in programs}, key=str.lower)
    return [{"name": n, "processes": sum(p["name"] == n for p in programs), "mb": sum(p["mb"] for p in programs if p["name"] == n)} for n in names]
def told(programs): return ", ".join(f"{x['name']} ({x['processes']}, {x['mb']} MB)" for x in summary(programs))


def belongs(p, programs, names):
    """Is p one of the named programs, or started by one (steamwebhelper by steam)?"""
    by = {x["id"]: x for x in programs}; seen = set()
    while p and p["id"] not in seen:
        if p["name"].lower() in names: return True
        seen.add(p["id"]); p = by.get(p["parent"])
    return False


def windows_clear(why, must=True):
    """Programs of the user's that are open in Windows: asks those named with --close to quit, and stops if any is left. Returns what was closed."""
    _, open_ = windows_programs()
    if not open_: return []
    names = {re.sub(r"[.]exe$", "", n.strip().lower()) for n in (o.close or "").split(",") if n.strip()}
    closing = [p for p in open_ if belongs(p, open_, names)]; others_ = [p for p in open_ if p not in closing]
    if closing or must: show.line(f"  open in Windows: {told(open_)}")
    # First the ones that may not be closed: if we have to stop anyway, nothing gets closed.
    if others_ and must:
        stop(f"{why}: {told(others_)} is open in Windows, maybe with unsaved work. Close it there, or allow it with --close <name,name>. Nothing was closed or shut down.")
    asked = sorted({p["name"].lower() for p in closing} & names)
    for name in asked:
        p = next(p for p in closing if p["name"].lower() == name); show.status(f"asking {name} to quit")
        if name in QUIT: quit_by_task(p)   # once for all of its processes
        else:
            for p in [p for p in closing if p["name"].lower() == name]: ssh(ASK.replace("@@ID@@", str(int(p["id"]))))
    until = time.time() + 30
    while closing:
        _, open_ = windows_programs(); closing = [p for p in open_ if belongs(p, open_, names)]
        if closing and time.time() > until: stop(f"{told(closing)} didn't quit when asked. It wasn't forced. Quit it in Windows, then start this again.")
        if closing: time.sleep(2)
    if asked: show.line("  closed: " + ", ".join(asked))
    return asked


def quit_parallels():
    """Asks Parallels Desktop to quit, as its menu does. Returns what it said, if anything."""
    try: return run(*shlex.split(o.osascript), "-e", 'tell application "Parallels Desktop" to quit', timeout=180).stderr.strip()[-200:]
    except subprocess.TimeoutExpired: return "no answer"


def parallels_off():
    """Turns Parallels' service off, so that its network helper can't disturb what's measured next. Never while one of its VMs runs, and never
    by force. Opening Parallels Desktop starts it again, as always."""
    if not parallels_service(): return
    def refuse(text):
        if not TRIAL or o.what == "parallels-off": stop(text)
        show.error(text + ". Going on, as it's a trial")
    def safe():
        if "a Parallels VM" in vms(): return "a Parallels VM is running"
        busy = [f"{name} is {state}" for state, name in parallels_vms() or [] if state not in ("stopped", "suspended")]
        return ", ".join(busy)
    if "a Parallels VM" in vms(): return refuse("Parallels' service stays on, as a Parallels VM is running: suspend it or shut it down first")
    # After Parallels Desktop was quit it ends by itself, in some 15 s.
    show.status("waiting for Parallels' service to end"); task("turning Parallels' service off", 10); until = time.time() + 30
    while parallels_service() and time.time() < until: time.sleep(1)
    if not parallels_service(): return show.line("  Parallels' service is off; it ended by itself")
    why = safe()
    if why: return refuse(f"Parallels' service stays on, as {why}: suspend it or shut it down first")
    if not o.prlsrvctl: return refuse("Parallels' service is running, but prlsrvctl wasn't found to turn it off")
    show.status("turning Parallels' service off")
    if any(name == "prl_client_app" for _, name in programs()):   # its window is open, without a VM running
        quit_parallels(); until = time.time() + 60
        while any(name == "prl_client_app" for _, name in programs()):
            if time.time() > until: return refuse("Parallels Desktop is open and doesn't quit when asked. Quit it, then start this again")
            time.sleep(1)
        why = safe()
        if why: return refuse(f"Parallels' service stays on, as {why}")
    try: r = run(*shlex.split(o.prlsrvctl), "shutdown", timeout=120); said_ = (r.stderr or r.stdout).strip()[-200:] if r.returncode else ""
    except subprocess.TimeoutExpired: said_ = "prlsrvctl didn't answer"
    # Gone, and still gone ten seconds later: something may start it again.
    until, since = time.time() + 60, None
    while since is None or time.time() - since < 10:
        left = parallels_service()
        since = None if left else since or time.time()
        if left and time.time() > until: break
        time.sleep(1)
    if left:
        names = ", ".join(f"{name} (pid {pid})" for pid, name in left)
        return refuse(f"{names} still runs after Parallels' service was shut down{': ' + said_ if said_ else ''}. A stuck prl_naptd only ends with admin rights "
                      f"(sudo kill -9 {' '.join(str(pid) for pid, name in left if name == 'prl_naptd') or '<pid>'}) or a restart of the computer. Nothing is measured beside it")
    show.line("  Parallels' service is off")


def parallels_usable():
    """After the whole run: asking it starts the service again, and shows that Parallels answers."""
    if not o.prlctl or parallels_service(): return
    try: ok = run(*shlex.split(o.prlctl), "list", "-a", timeout=120).returncode == 0
    except subprocess.TimeoutExpired: ok = False
    if ok: show.line("  Parallels answers as usual again")
    else: show.error("Parallels doesn't answer yet; opening Parallels Desktop starts it again")


def windows_end(more=True):
    """Windows makes room for the next system. more: another system follows, so Parallels has to be quiet."""
    if o.windows_end == "shutdown": windows_off()
    else: windows_suspend()
    if not more: return
    parallels_off()
    show.status("checking that Parallels is quiet, too"); quiet(row=3, watch=45)


def windows_suspend():
    """Quits Parallels Desktop as its menu does, which suspends the VM: nothing of Windows runs then or takes memory, and nothing in it is lost."""
    running = [n for n in named_vms() if n.startswith("parallels: ")]
    if not running: return
    if len(running) > 1: stop(f"more than one Parallels VM is running ({', '.join(running)}), and quitting Parallels would suspend them all. Nothing was done")
    show.status("suspending Windows"); task("windows: suspending", 15)
    said_ = quit_parallels(); until = time.time() + 300
    while "a Parallels VM" in vms():
        if time.time() > until: stop(f"Windows isn't suspended after 5 minutes{': ' + said_ if said_ else ''}. Look at its window: Parallels may be asking something")
        time.sleep(2)


UPTIME = "[int]((Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime).TotalSeconds"
BOOT = "(Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToUniversalTime().ToString('s')"
def windows_restart():
    """Restarts Windows from inside, so that each round finds it as fresh as the first one did."""
    def boot():
        try: r = ssh(BOOT, timeout=30)
        except subprocess.TimeoutExpired: return ""
        return r.stdout.strip() if r.returncode == 0 else ""
    windows_clear("not restarting Windows"); before, began = boot(), time.time()
    if not before: stop(f"Windows doesn't answer to 'ssh {o.ssh}'")
    show.status("restarting Windows"); task("windows: restarting", 30); ssh("shutdown.exe /r /t 0")
    while boot() in ("", before):
        if time.time() - began > 900: stop("Windows didn't come back within 15 minutes after its restart, or didn't restart. Look at its window")
        time.sleep(5)
    show.line(f"  Windows restarted in {time.time() - began:.0f} s"); show.status("checking that Parallels is quiet, too"); quiet(row=3, watch=45)


def windows_off():
    """Shuts Windows down from inside, but only if no program of its user's is open there."""
    windows_clear("not shutting Windows down")
    show.status("shutting Windows down"); ssh("shutdown.exe /s /t 0")
    for _ in range(90):
        if "a Parallels VM" not in vms(): break
        time.sleep(2)
    else: stop("Windows doesn't shut down; look at its window")


def windows_desktop():
    """Waits until the user's desktop has been there for 3 minutes: what starts at login starts late, and has to be seen before we measure."""
    began = time.time()
    while True:
        if time.time() - began > 900: stop("Windows' desktop doesn't get ready")
        r = ssh(DESKTOP)
        try: up = int(r.stdout.strip())
        except ValueError: up = -1
        if up >= 180: return
        if up < 0 and time.time() - began > 300: stop("nobody is logged in to Windows, so what starts with the desktop can't be seen. Log in there, then start this again")
        show.status("waiting until " + (f"Windows' desktop has been there for 3 minutes ({up} s)" if up >= 0 else "somebody is logged in to Windows")); time.sleep(5)


def windows_calm():
    """Waits until what Windows starts at login has settled. That stays on, as on any normal PC; it's only written down."""
    show.status("waiting until Windows is calm"); task("windows: waiting until it's calm", 20)
    c = windows_json(CALM, timeout=900)
    if not c["calm"]:
        text = f"Windows didn't get calm in 10 minutes (the processor was {c['busy_percent']}% busy at the end)"
        if not TRIAL: stop(text + ". Nothing was measured; look at what it's doing, and start this again")
        show.error(text)
    return c


def windows_on():
    if "a Parallels VM" not in vms():
        pvm = o.pvm
        if not pvm:
            places = [os.path.expanduser("~/Parallels"), "/Users/Shared/Parallels"]
            found = [f"{p}/{f}" for p in places if os.path.isdir(p) for f in os.listdir(p) if f.endswith(".pvm")]
            if len(found) != 1: stop("which Parallels VM? Pass --pvm <path of its .pvm file>")
            pvm = found[0]
        show.status("starting Windows"); run("open", pvm)
    until = time.time() + 600   # Parallels' service may have to start first
    while ssh("exit 0").returncode:
        if time.time() > until: stop(f"Windows doesn't answer to 'ssh {o.ssh}'")
        time.sleep(3)


# What an earlier run of ours left: its processes, which don't end when ssh does, known by their command line or by lying in our folder, with
# what they started; and its two folders. By process number, and never this script itself.
LEFT = """$all = @(Get-CimInstance Win32_Process); $ids = @{}
foreach ($p in $all) { if ($p.ProcessId -ne $PID -and ($p.ExecutablePath -match '\\\\Temp\\\\wow-bench\\\\' -or ($p.Name -match '^(powershell|pwsh)[.]exe$' -and
  $p.CommandLine -match '\\\\Temp\\\\wow-(suite|bench)\\\\[^"]*[.]ps1'))) { $ids[[int]$p.ProcessId] = $p.CreationDate } }
do { $n = $ids.Count; foreach ($p in $all) { $up = [int]$p.ParentProcessId
  if ($ids.ContainsKey($up) -and -not $ids.ContainsKey([int]$p.ProcessId) -and $p.ProcessId -ne $PID -and $p.CreationDate -ge $ids[$up]) { $ids[[int]$p.ProcessId] = $p.CreationDate } } } while ($ids.Count -gt $n)
foreach ($i in $ids.Keys) { Stop-Process -Id $i -Force -ErrorAction SilentlyContinue }
if ($ids.Count) { Start-Sleep 2 }
$left = @(foreach ($f in 'wow-bench', 'wow-suite') { $d = Join-Path ([IO.Path]::GetTempPath()) $f
  for ($i = 0; $i -lt 5 -and [IO.Directory]::Exists($d); $i++) { if ($i) { Start-Sleep 2 }; $null | cmd /c rd /s /q "\\\\?\\$d" 2>$null | Out-Null }
  if ([IO.Directory]::Exists($d)) { $f } })
ConvertTo-Json -Compress -InputObject @{ ended = $ids.Count; left = $left }"""


def windows_clean(what, must=True):
    show.status(what); task(what, 20)
    try: r = windows_json(LEFT, timeout=900)
    except (SystemExit, subprocess.TimeoutExpired):
        if must: raise
        return show.error("couldn't clean up in Windows; the next start does it")
    if r["ended"]: show.line(f"  ended {r['ended']} processes that a run of ours had left in Windows")
    if r["left"]:
        text = f"couldn't remove {' and '.join(r['left'])} from Windows' temp folder"
        stop(text + ": something there is still using it") if must else show.error(text)


def windows_signal():
    """A word for wow.ps1, in a file with a number, as ssh's stdin doesn't arrive there. Written beside and renamed, so that it's never half
    there. It has the writer's process number, as wow.ps1 measures only after that one has ended."""
    count = [0]
    def send(word):
        count[0] += 1
        script = f"""$f = Join-Path ([IO.Path]::GetTempPath()) 'wow-suite'; $f = Join-Path $f 'signal-{count[0]}'
if (-not [IO.File]::Exists($f)) {{ [IO.File]::WriteAllText("$f.new", "{word} $PID"); [IO.File]::Move("$f.new", $f) }}; 'sent'"""
        for _ in range(3):   # the same number again is no second signal
            try:
                if "sent" in ssh(script, timeout=30).stdout: return
            except subprocess.TimeoutExpired: pass
            time.sleep(2)
        stop(f"a signal couldn't be sent to Windows by 'ssh {o.ssh}'. What was complete is kept")
    return send


def windows_round():
    mine = f"lima: {o.stand_in}" if o.stand_in else "parallels"
    seen = alone(mine); fit(0 if mine in " ".join(named_vms()) or "a Parallels VM" in vms() else o.memory, []); task("windows: starting", 15)
    fresh = "started"
    if not o.stand_in:
        cold, opened = "a Parallels VM" not in vms(), time.time()
        windows_on()
        # Started or only woken up? Parallels can't be asked before, as its service was off. Windows knows since when it runs.
        try: cold = cold and int(ssh(UPTIME).stdout.strip()) < time.time() - opened + 5
        except ValueError: cold = False
        # Was it running or suspended? Then it isn't as fresh as after a start. A single quick trial doesn't mind.
        if not cold: fresh = "as it was" if o.quick and o.what == "windows" else "restarted"
        if fresh == "restarted": windows_restart()
    seen = alone(mine)
    settle()
    # What starts at login may come late, so first calm, then look, and calm again if something was closed.
    windows_desktop(); closed = []
    for _ in range(5):
        calm = windows_calm(); new = windows_clear("not measuring", must=not TRIAL); closed += new
        if not new: break
    else: stop(f"{', '.join(sorted(set(closed)))} comes back again and again in Windows. Nothing was measured")
    show.title(LABEL["windows"], "in a Parallels VM", TRIAL)
    round_, known = start_round("windows", seen), others("windows")
    own, open_ = windows_programs(); session = {"windows": fresh, "calm": calm, "closed": closed, "windows_own": summary(own), "others": summary(open_)}
    windows_clean("windows: removing what an earlier run left")
    folder = ssh("$d = Join-Path ([IO.Path]::GetTempPath()) 'wow-suite'; [void](New-Item -ItemType Directory -Force $d); $d").stdout.strip()
    if not folder: stop("couldn't make a folder in Windows")
    # tests.json and the script go in with tar.
    pack = io.BytesIO()
    with tarfile.open(fileobj=pack, mode="w") as t:
        for f in ("wow.ps1", "tests.json"):
            i = tarfile.TarInfo(f); data = open(f"{HERE}/{f}", "rb").read(); i.size = len(data); t.addfile(i, io.BytesIO(data))
    subprocess.run([*SSH, o.ssh, f'tar -xf - -C "{folder}"'], input=pack.getvalue(), check=True, stdout=subprocess.DEVNULL, timeout=120)
    go_on("windows", round_); round_["session"] = session
    try:
        suite("windows", [*SSH, "-o", "ServerAliveInterval=15", o.ssh, f'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "{folder}\\wow.ps1" -Hosted' + (" -Quick" if o.quick else "") + (f' -Only "{o.only}"' if o.only else "")], round_, windows_signal())
        round_["vm"] = {"program": "stand-in: PowerShell on Linux, not Windows" if o.stand_in else "Parallels Desktop", "cpus": round_["facts"]["cpus"], "memory_gb": round_["facts"]["memory_gb"]}
        round_["after"] = conditions(); round_["other_vms_after"] = alone(mine)
        # Did a program start meanwhile? check.py doesn't accept the round then.
        session["others_after"] = summary(windows_programs()[1])
        if session["others_after"]: show.error(f"open in Windows at the end: {', '.join(x['name'] for x in session['others_after'])}")
    finally: windows_clean("windows: cleaning up", must=False)
    end_guard(); save("windows", round_)


def one(system):
    if system == "windows": windows_round()
    elif system == "macos": native_round(system)
    else: vm_round(system)


def clean():
    shutil.rmtree(WORK, ignore_errors=True)


def main():
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    if o.what == "clean": return clean()
    if o.what == "windows-programs":   # only looks; with --close it tries that as well. Windows has to run already.
        own, open_ = windows_programs(); show.line(f"  Windows' own: {told(own)}"); show.line(f"  others: {told(open_) or 'none'}")
        if o.close: windows_clear("stopping here")
        return
    if o.what == "compare": return show.compare(OUT)
    if o.what == "here": one_ = "winferos" if os.path.exists("/usr/local/bin/winfer-os") else "debian"; native_round(one_); return show.compare(OUT)
    if not MAC: stop("the VMs are made on a Mac; on Linux, run it without a system")
    os.makedirs(WORK, exist_ok=True); lock = open(f"{WORK}.lock", "w")   # a second one would clean up under the first
    try: fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError: stop("the suite is running already")
    # Awake until we end, without pretending that somebody uses the computer. The display may turn off.
    if MAC: subprocess.Popen(["/usr/bin/caffeinate", "-i", "-s", "-w", str(os.getpid())], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if o.what == "windows-restart": return windows_restart()
    if o.what == "windows-end": return windows_end()
    if o.what == "parallels-off":   # tries it, and shows what of Parallels runs before and after
        mine = lambda: ", ".join(f"{name} ({pid})" for pid, name in programs() if name.startswith("prl_") or "Parallels" in name) or "nothing"
        show.line(f"  before: {mine()}"); parallels_off(); return show.line(f"  after: {mine()}")
    if o.what == "set-aside": return set_aside(o.system, o.why)
    if o.what != "all": one(o.what); return show.compare(OUT)
    # A B C D, D C B A, A B C D: heat and background work don't favour one system.
    row = ["macos", "winferos", "debian"] + ([] if o.no_windows else ["windows"])
    # With --windows-last, if Parallels can't make room in the middle: A B C, C B A, and then all of D. That's less fair, and the page says so.
    last = [s for s in row if s == "windows"] * o.rounds if o.windows_last else []
    if last: row.remove("windows")
    plan = [s for r in range(o.rounds) for s in (row if r % 2 == 0 else row[::-1])] + last
    # Where it stopped, if it did: after a restart of the computer the same command goes on there.
    state, at = f"{OUT}/plan.state", 0
    if os.path.exists(state) and not o.fresh:
        old = json.load(open(state))
        if old["plan"] == plan and old["options"] == [o.cpus, o.memory, o.quick, o.only]: at = old["done"]; show.line(f"  going on with the plan: {at} of {len(plan)} are done (--fresh starts over)")
    if at == 0 and not TRIAL and any(os.path.exists(f"{OUT}/{s}.json") for s in plan): stop(f"there are results already in {os.path.relpath(OUT)}: move that folder away first, so that two runs don't get mixed")
    os.makedirs(OUT, exist_ok=True)
    if "a Parallels VM" in vms() and plan[at:at + 1] != ["windows"]: windows_end()
    for i, system in enumerate(plan):
        if i < at: continue
        show.plan(plan, i)
        one(system); write(state, json.dumps({"plan": plan, "options": [o.cpus, o.memory, o.quick, o.only], "done": i + 1}))
        if system == "windows" and plan[i + 1:i + 2] != ["windows"]: windows_end(more=i + 1 < len(plan))
    os.remove(state); clean(); parallels_usable(); show.compare(OUT)


if __name__ == "__main__":
    # The guard isn't ended here: it sees that we're gone, stops what may be left, and ends by itself.
    try: main()
    except (RuntimeError, subprocess.SubprocessError) as e:
        text = f"{os.path.basename(e.cmd[0])} didn't answer within {e.timeout:.0f} s" if isinstance(e, subprocess.TimeoutExpired) else str(e)
        show.error(text[:900].replace(os.path.expanduser("~"), "~") + "\n    What was complete is kept: start the same command again, and it goes on from there."); sys.exit(1)
    except KeyboardInterrupt: show.error("stopped. What was complete is kept: start the same command again, and it goes on from there"); sys.exit(130)
