#!/usr/bin/env python3
"""Tests agents.py and what it uses in ../osbench.py on this computer: both systems are folders here, and a stand-in plays the agent. No VM, no
model, no account. Needs the first benchmark's folder (only read). About two minutes, as one test waits for a limit to pass."""
import concurrent.futures, glob, gzip, json, os, re, signal, socket, subprocess, sys, tempfile, threading, time

HERE = os.path.dirname(os.path.abspath(__file__)); T = tempfile.mkdtemp(prefix="wow-agents-test-"); bad = []
PY = "/usr/bin/python3" if os.path.exists("/usr/bin/python3") else sys.executable   # the one that agents.sh takes
SOME = ["background/01-dev-server", "coding/01-bugfix", "coding/05-bigfile", "coding/12-sqlite-migration", "discipline/d03-exact-format", "understanding/u01-predict-output", "understanding/u06-mro-resolution", "coding/06-js-lru"]


def must(ok, what):
    if not ok: bad.append(what); print("  ✗", what, flush=True)


def lines(p): return [json.loads(l) for l in open(p)] if os.path.exists(p) else []
class Place:
    """A state, results and two "systems" of its own for each test, so that they can run side by side."""
    def __init__(self, name, tasks=SOME[:4]):
        self.d = f"{T}/{name}"; os.makedirs(f"{self.d}/state")
        for s in ("debian", "windows"): os.makedirs(f"{self.d}/local/{s}"); subprocess.run(["tar", "-xzf", PACK, "-C", f"{self.d}/local/{s}"], check=True)
        if tasks: json.dump({"tasks": tasks, "dropped": {}}, open(f"{self.d}/state/tasks-frozen.json", "w"))
    def args(self, *a): return [PY, "-B", f"{HERE}/agents.py", *a, "--local", f"{self.d}/local", "--state", f"{self.d}/state", "--results", f"{self.d}/results"]
    def go(self, *a, do=None, **k): return subprocess.run(self.args(*a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, stdin=subprocess.DEVNULL, env={**os.environ, "STANDIN": json.dumps(do or {})}, timeout=900, **k)
    def start(self, *a, do=None): return subprocess.Popen(self.args(*a), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, stdin=subprocess.DEVNULL, env={**os.environ, "STANDIN": json.dumps(do or {})}, start_new_session=True)
    def runs(self, s, f="runs"): return lines(f"{self.d}/results/{s}/{f}.jsonl")
    def whole(self, n=12):
        for s in ("debian", "windows"):
            r = self.runs(s); keys = {(x["task"], x["round"]) for x in r}; must(len(r) == len(keys) == n, f"{self.d}: {s} has {len(r)} runs of {len(keys)} jobs, not {n}")
            raw = glob.glob(f"{self.d}/results/{s}/raw/*.r?.jsonl.gz"); must(len(raw) == n, f"{self.d}: {s} has {len(raw)} event streams"); must(all(gzip.open(x).read() for x in raw), "an empty event stream")


def normal():
    """All of it, started apart from the terminal, with the signal at the end; then a second start has nothing to do."""
    x = Place("normal"); server = socket.create_server(("127.0.0.1", 0)); server.settimeout(300); got = []
    def listen():
        c, _ = server.accept(); got.append(c.makefile().readline())
    t = threading.Thread(target=listen); t.start()
    r = x.go("run", "--detach", "--signal", f"127.0.0.1:{server.getsockname()[1]}"); must(r.returncode == 0 and "started" in r.stdout, "detach: " + r.stdout); t.join(300)
    log = open(f"{x.d}/state/run.log").read(); must(got == ["WOW-SIGNAL exit 0\n"], f"the signal: {got} {log[-500:]}"); x.whole()
    turns = [json.loads(l) for l in open(f"{x.d}/state/turns")]; must(turns == ["debian", "windows"] * 6 + ["debian"], f"the turns: {turns}")
    plan = json.load(open(f"{x.d}/results/plan.json")); must(len(plan["rows"]) == 12 and all(a[0][1] == a[1][1] for a in plan["rows"]), "the plan: both do the same parts")
    must("$0.24 spent" in log, "the sum of the costs: " + log[-200:]); must(all(r["pass"] for r in x.runs("debian") if r["task"] != "background/01-dev-server"), "a solution didn't pass")
    r = x.go("run"); must(r.returncode == 0 and len(x.runs("debian")) == 12, "a second start: " + r.stdout[-300:])
    r = x.go("status"); must("12 of 12" in r.stdout and "nothing is running" in r.stdout and "pass" not in r.stdout, "status: " + r.stdout)


def killed():
    """The Mac restarts in the middle: the same command goes on, and nothing is there twice or missing."""
    x = Place("killed"); p = x.start("run", do={"sleep": 1}); until = time.time() + 120
    while len(x.runs("debian")) < 2 and time.time() < until: time.sleep(.2)
    r = x.go("run"); must(r.returncode == 1 and "running already" in r.stdout, "two at once")
    os.killpg(p.pid, signal.SIGKILL); p.wait(); n = len(x.runs("debian")); must(0 < n < 12, "it was killed too late for this test")
    r = x.go("run"); must(r.returncode == 0, "going on: " + r.stdout[-500:]); x.whole()


def lost():
    """The connection ends in the middle of a block, and the harness in the system goes on for a moment."""
    x = Place("lost", SOME); p = x.start("run", do={"sleep": 1}); until = time.time() + 120; pid = f"{x.d}/local/debian/out/pid"
    while not x.runs("debian") and time.time() < until: time.sleep(.1)
    os.kill(int(open(pid).read()), signal.SIGKILL); out = p.communicate(timeout=300)[0]
    must(p.returncode == 0 and "the connection ended in the middle" in out, "lost: " + out[-600:]); x.whole(24); must(len(x.runs("debian", "lost")) == 1, "the lost run isn't counted"); must("$0.83 spent" in out, "the lost run isn't paid for: " + out[-200:])


def money():
    """It stops before the limit, and when it's heading beyond it."""
    x = Place("money"); r = x.go("run", "--max-cost", "3", do={"cost": 1}); n = sum(len(x.runs(s)) for s in ("debian", "windows")); must(r.returncode == 1 and "heading for $24" in r.stdout and n == 2, f"the projection: {n} runs, {r.stdout[-400:]}")
    y = Place("money2"); r = y.go("run", "--max-cost", "1.5", do={"cost": 1}); n = sum(len(y.runs(s)) for s in ("debian", "windows")); must(r.returncode == 1 and n <= 2, f"the limit: {n} runs, {r.stdout[-400:]}")
    z = Place("money3"); r = z.go("run", "--max-week", ".3", do={"week": .4}); must(r.returncode == 1 and "weekly limit" in r.stdout, "the week: " + r.stdout[-300:])


def login():
    x = Place("login"); r = x.go("run", do={"login": True}); must(r.returncode == 1 and "can't work" in r.stdout and not x.runs("debian") and len(x.runs("debian", "void")) == 1, "a wrong sign-in: " + r.stdout[-400:])


def paused():
    """At the limit it waits, and the wait isn't in any run's time."""
    x = Place("paused", SOME[1:2]); began = time.time(); r = x.go("run", do={"used": .9, "resets_in": -86}); took = time.time() - began
    must(r.returncode == 0 and "paused until" in r.stdout and took > 20, f"the pause: {took:.0f} s {r.stdout[-300:]}"); x.whole(3); must(max(y["seconds"] for y in x.runs("debian")) < 10, "the pause is in the time")


def leftovers():
    """What the agent leaves running is ended, the sign-in's file is gone, and the token is in no result."""
    x = Place("left"); d = f"{x.d}/local/debian"; json.dump([["coding/01-bugfix", 1]], open(f"{d}/jobs.json", "w")); open(f"{d}/token", "w").write("sk-ant-oat01-secret")
    r = subprocess.run([sys.executable, f"{d}/harness/osbench.py", "run", "--machine", "debian", "--jobs", f"{d}/jobs.json", "--emit", "--out", f"{d}/out", "--token-file", f"{d}/token", "--stand-in"], capture_output=True, text=True, env={**os.environ, "STANDIN": '{"leave": true}'}, timeout=120)
    must(r.returncode == 0 and not os.path.exists(f"{d}/token"), "the token's file stays: " + r.stderr[-300:]); raw = "".join(gzip.open(f, "rt").read() for f in glob.glob(f"{d}/out/raw/*")); must("secret" not in r.stdout + raw, "the token is in the results")
    left = re.search(r"left running: (\d+)", raw); must(left and not subprocess.run(["ps", "-p", left[1]], capture_output=True).returncode == 0, "a process of the agent's stays")


def verified():
    """Every task's check with its known solution, in both "systems"; a task that doesn't pass stops it unless it's to be dropped."""
    x = Place("verified", None); r = x.go("verify"); f = f"{x.d}/state/tasks-frozen.json"
    must(r.returncode == 0 and os.path.exists(f), "verify: " + r.stdout[-900:])
    if os.path.exists(f): t = json.load(open(f)); must(len(t["tasks"]) == 55 and len(t["dropped"]) == 2, f"{len(t['tasks'])} tasks")


def small():
    """Answers that only the shell made different, and the clock of Visual Studio's updater."""
    code = f"""import sys, types, pathlib, tempfile; sys.path.insert(0, {json.dumps(T + '/small/local/debian/harness')}); import osbench as b, time
d = pathlib.Path(tempfile.mkdtemp()); (d/'answer.txt').write_bytes('42\\r\\n'.encode('utf-16')); (d/'answer.json').write_bytes(b'\\xef\\xbb\\xbfa\\r\\nb'); (d/'report.csv').write_bytes(b'a\\r\\n'); (d/'REPORT.txt').write_bytes(b'same\\n')
assert sorted(x.lower() for x in b.tidy(d)) == ['answer.json', 'answer.txt']; assert (d/'answer.txt').read_bytes() == b'42\\n'; assert (d/'answer.json').read_bytes() == b'a\\nb'; assert (d/'report.csv').read_bytes() == b'a\\r\\n'
b.time.localtime = lambda *a: types.SimpleNamespace(tm_hour=7, tm_min=24, tm_sec=46); assert b.due_in('01:25:46/3') == (10740, 60), b.due_in('01:25:46/3')
b.time.localtime = lambda *a: types.SimpleNamespace(tm_hour=0, tm_min=25, tm_sec=46); assert b.due_in('01:25:46/3') == (7200, 3600), b.due_in('01:25:46/3')"""
    Place("small"); r = subprocess.run([sys.executable, "-B", "-c", code], capture_output=True, text=True); must(r.returncode == 0, "small: " + r.stderr[-500:])


PACK = f"{T}/pack.tgz"
r = subprocess.run([PY, "-B", f"{HERE}/pack.py", os.path.expanduser("~/winferos-bench"), PACK], capture_output=True, text=True); must(r.stdout.split()[1:2] == open(f"{HERE}/pack.id").read().split(), "the tasks aren't the first benchmark's: " + r.stdout + r.stderr)
tests = [normal, killed, lost, money, login, paused, leftovers, verified, small]; want = sys.argv[1:]
with concurrent.futures.ThreadPoolExecutor(9) as pool:
    for t, f in [(t, pool.submit(t)) for t in tests if not want or t.__name__ in want]:
        try: f.result(); print(f"  {t.__name__}", flush=True)
        except Exception as e: must(False, f"{t.__name__}: {type(e).__name__}: {e}")
print("all passed" if not bad else f"{len(bad)} failed; see {T}"); sys.exit(bool(bad))
