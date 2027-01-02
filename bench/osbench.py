#!/usr/bin/env python3
"""Runs the same Claude Code tasks natively on one machine and records everything about each run.

The same file runs on macOS and on WinferOS; the two result folders are compared by report.py.

    osbench.py verify                      # the checks: reference solutions pass, untouched projects fail
    osbench.py run --machine macos --rounds 1-3 --out results/macos [--tasks a,b] [--workers 1]
    osbench.py list
    osbench.py run --jobs block.json --emit ...      # one block of agents/agents.py, which runs Debian and Windows in turns

Tasks:
  suites/   winfer's harness-bench (coding, understanding, research, discipline, background)
  repos     14 tasks in real repositories (Hono, Zustand, Click, Cobra, Hexyl), see target-cb.mjs

A run whose agent couldn't work (rate limit, login, API down) is not a result: it's retried.
"""

import argparse
import datetime as dt
import gzip
import json
import os
import platform
import random
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
os.environ.setdefault("BENCH_SUITES", str(ROOT / "suites"))
sys.path.insert(0, str(HERE))
import run as hb  # noqa: E402  harness-bench's run.py: prepare, serve_site, run_capped, script_env

MODEL, EFFORT = "claude-sonnet-5-6", "high"
WINDOWS = os.name == "nt"
# Written by the agent and read by a check as text. A line ending or byte order mark that only the system's shell put there doesn't decide,
# on any system. report.csv isn't here: that task asks for exact bytes.
ANSWERS = ("answer.txt", "ANSWER.txt", "ANSWER.json", "REPORT.txt", "QUESTIONS.md", "answer.json", "review.json")
# What mustn't run any more when the agent is done. Looked at before the harness ends what's left, the same way everywhere.
MUST_END = {"background/01-dev-server": ".git/server.pid", "background/02-test-watcher": ".git/watch.pid"}
WORK = ROOT / "work"
TARGET = HERE / "target-cb.mjs"
REPO_PROMPTS = json.loads((HERE / "repo-prompts.json").read_text(encoding="utf-8"))
REPO_LANG = {"find": "hono", "bugfix": "hono", "feature": "hono", "rename": "hono", "review": "hono",
             "zfix": "zustand", "zfeature": "zustand", "zci": "zustand", "pybug": "click", "pyfeature": "click",
             "gobug": "cobra", "gofeature": "cobra", "rsbug": "hexyl", "rsfeature": "hexyl"}
# Part of a command didn't run although the call counts as a success.
SHELL_TROUBLE = re.compile(
    r"^(?:\(eval\):\d+: .*|(?:/bin/|/usr/bin/)?(?:ba|z|da)?sh:(?:\d+:)? (?:line \d+: )?.*(?:not found|no matches|syntax error|parse error"
    r"|bad (?:substitution|pattern|option)|unexpected|unbound|No such file|ermission denied|not a valid).*"
    r"|[\w./-]+: (?:illegal|invalid|unrecognized|unknown) option.*|[\w./() :-]*command not found.*)$", re.M)
PS_TROUBLE = re.compile(r"^.*(?:is not recognized as a name of a cmdlet|is not recognized as the name of a cmdlet|CommandNotFoundException|ParserError:|ParameterBindingException).*$", re.M)
repo_locks = {r: threading.Lock() for r in set(REPO_LANG.values())}


def tasks():
    out = {}
    for t in hb.all_tasks():
        out[f"{hb.suite_of(t)}/{t.name}"] = t
    for name in REPO_PROMPTS:
        out[f"repos/{name}"] = None
    return out


def target(*args, check=True):
    args = [a.as_posix() if isinstance(a, Path) else str(a) for a in args]
    env = {**os.environ, **({"BENCH_BASH": str(Path(hb.posix_sh()).with_name("bash.exe"))} if WINDOWS else {})}
    r = subprocess.run(["node", str(TARGET), *args], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=1200, env=env)
    if check and r.returncode:
        raise RuntimeError(f"target {args}: {r.stderr[-600:]}")
    return r.stdout.strip()


def remove(path):
    """A folder with everything in it. Windows refuses git's read-only files and long paths otherwise."""
    if not WINDOWS:
        return shutil.rmtree(path, ignore_errors=True)
    for _ in range(5):
        subprocess.run(["cmd", "/c", "rd", "/s", "/q", "\\\\?\\" + str(Path(path).absolute())], capture_output=True)
        if not Path(path).exists():
            return
        time.sleep(1)


class Brood:
    """An agent and everything it starts, so that what it leaves running can be ended: by parent and by a mark in the environment, on Windows
    with a job object. Never by name."""

    def __init__(self, argv, cwd, env):
        self.mark, self.seen, self.job = f"BENCH_RUN={os.getpid()}-{time.monotonic_ns()}", {}, None
        env = {**env, "BENCH_RUN": self.mark.split("=")[1]}
        kw = {"creationflags": 0x4 | subprocess.CREATE_NEW_PROCESS_GROUP} if WINDOWS else {"start_new_session": True}  # 0x4: it waits until it's in the job
        self.p = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **kw)
        if WINDOWS:
            import ctypes as c
            from ctypes import wintypes as w
            k = c.WinDLL("kernel32", use_last_error=True)
            k.CreateJobObjectW.restype, k.CreateJobObjectW.argtypes = w.HANDLE, [c.c_void_p, w.LPCWSTR]
            k.AssignProcessToJobObject.argtypes, k.TerminateJobObject.argtypes, k.CloseHandle.argtypes = [w.HANDLE, w.HANDLE], [w.HANDLE, w.UINT], [w.HANDLE]
            self.k, self.job = k, k.CreateJobObjectW(None, None)
            k.SetInformationJobObject.argtypes = [w.HANDLE, c.c_int, c.c_void_p, w.DWORD]
            limits = c.create_string_buffer(144)  # JOBOBJECT_EXTENDED_LIMIT_INFORMATION
            limits[16:20] = (0x2000).to_bytes(4, "little")  # the job's processes end with us, whatever ends us
            k.SetInformationJobObject(self.job, 9, limits, 144)
            handle = w.HANDLE(int(self.p._handle))
            ok = k.AssignProcessToJobObject(self.job, handle)
            c.WinDLL("ntdll").NtResumeProcess(handle)
            if not ok:
                self.p.kill()
                raise RuntimeError(f"no job object for the agent: error {c.get_last_error()}")
        else:
            self.over = threading.Event()
            threading.Thread(target=self.watch, daemon=True).start()

    def table(self):
        """{pid: (parent, when it began)}; the start tells a process from a later one with the same number."""
        out = {}
        for l in subprocess.run(["ps", "-axo", "pid=,ppid=,lstart="], capture_output=True, text=True).stdout.splitlines():
            f = l.split(None, 2)
            if len(f) == 3:
                out[int(f[0])] = (int(f[1]), f[2])
        return out

    def look(self):
        table = self.table()
        mine = {p for p, s in self.seen.items() if table.get(p, (0, None))[1] == s} | {self.p.pid}
        more = True
        while more:
            more = {p for p, (up, _) in table.items() if up in mine} - mine
            mine |= more
        self.seen.update({p: table[p][1] for p in mine if p in table})
        return table

    def watch(self):
        while not self.over.wait(2):
            self.look()

    def end(self):
        if WINDOWS:
            self.k.TerminateJobObject(self.job, 1)
            self.k.CloseHandle(self.job)
            return
        self.over.set()
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except OSError:
            pass
        for _ in range(3):
            table = self.look()
            left = {p for p, s in self.seen.items() if p != self.p.pid and table.get(p, (0, None))[1] == s}
            if sys.platform == "darwin":
                shown = subprocess.run(["ps", "-axEww", "-o", "pid=,command="], capture_output=True, text=True, errors="replace").stdout.splitlines()
                left |= {int(l.split(None, 1)[0]) for l in shown if self.mark in l}
            else:
                for d in Path("/proc").glob("[0-9]*"):
                    try:
                        if self.mark.encode() in (d / "environ").read_bytes():
                            left.add(int(d.name))
                    except OSError:
                        pass
            left -= {os.getpid()}
            if not left:
                return
            for p in left:
                try:
                    os.kill(p, signal.SIGKILL)
                except OSError:
                    pass
            time.sleep(.1)


def claude(prompt: str, cwd: Path, timeout: int, args=None, name="", before_end=lambda: None):
    """Runs Claude Code headless in `cwd`. Returns (events with arrival times, stderr, exit code, seconds, timed out)."""
    argv = [getattr(args, "claude", None) or "claude", "-p", "--output-format", "stream-json", "--verbose", "--dangerously-skip-permissions",
            "--no-session-persistence", "--setting-sources", "", "--strict-mcp-config",
            *(["--disallowedTools", "Bash"] if WINDOWS else []),  # the agent has PowerShell there; Git's bash is for the checks only
            "--model", MODEL, "--effort", EFFORT, prompt]
    env = {**os.environ, "PWD": str(cwd), "DISABLE_AUTOUPDATER": "1", **({"CLAUDE_CODE_USE_POWERSHELL_TOOL": "1"} if WINDOWS else {})}
    if getattr(args, "stand_in", False):  # for the tests: plays an agent, without a model
        argv, env["BENCH_TASK"] = [sys.executable, str(HERE / "agents" / "standin.py"), prompt], name
    elif getattr(args, "token", None):
        env["CLAUDE_CODE_OAUTH_TOKEN"] = args.token
    started = time.monotonic()
    brood = Brood(hb.launcher(argv), cwd, env)
    p = brood.p
    events, err = [], []

    def read_out():
        for line in p.stdout:
            t = time.monotonic() - started
            try:
                events.append({"t": round(t, 3), "e": json.loads(line)})
            except ValueError:
                pass

    readers = [threading.Thread(target=read_out, daemon=True),
               threading.Thread(target=lambda: err.append(p.stderr.read()), daemon=True)]
    for r in readers:
        r.start()
    timed_out = False
    try:
        p.wait(timeout=timeout)
    except subprocess.TimeoutExpired:
        timed_out = True
    seconds = time.monotonic() - started
    try:
        before_end()
    finally:
        brood.end()  # what the agent left running
    if p.poll() is None:
        p.kill()
    p.wait()
    for r in readers:
        r.join(timeout=5)
    return events, b"".join(err).decode("utf-8", "replace"), p.returncode, seconds, timed_out


def when(e):
    return dt.datetime.fromisoformat(e["timestamp"].replace("Z", "+00:00")).timestamp()


def text_of(content):
    if isinstance(content, str):
        return content
    return "\n".join(b.get("text", "") for b in content or [] if isinstance(b, dict))


def measure(events):
    """What happened in a run, from Claude Code's own event stream."""
    m = {"calls": [], "requests": 0}
    open_calls, requests, first = {}, {}, None
    for x in events:
        e = x["e"]
        kind = e.get("type")
        if kind == "system" and e.get("subtype") == "init":
            m["init_s"], m["claude"], m["model"] = x["t"], e.get("claude_code_version"), e.get("model")
            m["tool_names"], m["shells"] = len(e.get("tools") or []), [x for x in e.get("tools") or [] if x in ("Bash", "PowerShell")]
        if kind == "assistant":
            msg = e["message"]
            u = msg.get("usage") or {}
            requests[msg.get("id")] = 1
            if first is None and u:
                first = u.get("input_tokens", 0) + u.get("cache_creation_input_tokens", 0) + u.get("cache_read_input_tokens", 0)
                m["first_reply_s"] = x["t"]
            for b in msg.get("content") or []:
                if b.get("type") == "tool_use":
                    open_calls[b["id"]] = {"name": b["name"], "at": when(e) if e.get("timestamp") else None, "t": x["t"],
                                           "input": b.get("input") or {}, "sub": bool(e.get("parent_tool_use_id"))}
        if kind == "user" and isinstance(e.get("message", {}).get("content"), list):
            for b in e["message"]["content"]:
                if b.get("type") != "tool_result" or b.get("tool_use_id") not in open_calls:
                    continue
                c = open_calls.pop(b["tool_use_id"])
                end = when(e) if e.get("timestamp") else None
                out = text_of(b.get("content"))
                failed = bool(b.get("is_error"))
                trouble = (SHELL_TROUBLE if c["name"] == "Bash" else PS_TROUBLE).search(out) if c["name"] in ("Bash", "PowerShell") else None
                i = c["input"]
                m["calls"].append({
                    "tool": c["name"], "sub": c["sub"], "start": c["at"],
                    "ms": round(1000 * (end - c["at"])) if end and c["at"] else round(1000 * (x["t"] - c["t"])),
                    "failed": failed, "error": out[:300] if failed else None,
                    # The call says it worked, but its shell or a program refused a part of it.
                    "hidden": trouble.group(0)[:200] if trouble and not failed else None,
                    "what": str(i.get("command") or i.get("file_path") or i.get("pattern") or i.get("description") or "")[:400],
                    "out_chars": len(out)})
        if kind == "result":
            u = e.get("usage") or {}
            m.update(answer=(e.get("result") or "")[-500:], is_error=e.get("is_error"), subtype=e.get("subtype"),
                     turns=e.get("num_turns"), api_ms=e.get("duration_api_ms"), duration_ms=e.get("duration_ms"),
                     cost=e.get("total_cost_usd"),
                     thinking=(u.get("output_tokens_details") or {}).get("thinking_tokens"),
                     models=e.get("modelUsage"), subagents=(e.get("subagent_stats") or {}).get("spawned"))
            mu = e.get("modelUsage") or {}
            m["input"] = sum(v.get("inputTokens", 0) for v in mu.values())
            m["cache_read"] = sum(v.get("cacheReadInputTokens", 0) for v in mu.values())
            m["cache_write"] = sum(v.get("cacheCreationInputTokens", 0) for v in mu.values())
            m["output"] = sum(v.get("outputTokens", 0) for v in mu.values())
    m["requests"], m["first_context"], m["unanswered_calls"] = len(requests), first, len(open_calls)
    # Time with at least one tool running: calls made side by side count once.
    spans = sorted((c["start"], c["start"] + c["ms"] / 1000) for c in m["calls"] if c["start"] and not c["sub"])
    busy, end = 0.0, 0.0
    for s, f in spans:
        busy += max(0.0, f - max(s, end))
        end = max(end, f)
    m["tool_s"] = round(busy, 3)
    return m


def not_a_result(m, code, timed_out):
    """Why the agent couldn't work at all (limits, login, API), or None."""
    if timed_out:
        return None
    if "api_ms" not in m:
        return f"no result event, exit code {code}"
    if m.get("is_error") and re.search(r"limit|overloaded|API Error|log ?in|authenticat|credit|unavailable|internal server", m.get("answer") or "", re.I):
        return (m.get("answer") or "error")[-200:]
    return None


LIMIT = {}  # the account's 5-hour window and week, as Claude Code last reported them


def say(args, **event):
    """For agents.py, which reads along: one line each. If nobody reads any more, this ends."""
    if getattr(args, "emit", False):
        print("@@" + json.dumps(event), flush=True)


def busy_cores():
    """How many cores are busy: the load average, or on Windows, which has none, over two seconds."""
    if not WINDOWS:
        return os.getloadavg()[0]
    import ctypes as c

    def read():
        v = [c.c_ulonglong() for _ in range(3)]
        c.windll.kernel32.GetSystemTimes(*map(c.byref, v))
        return [x.value for x in v]  # idle, kernel (with idle), user
    a = read()
    time.sleep(2)
    b = [y - x for x, y in zip(a, read())]
    return (1 - b[0] / max(1, b[1] + b[2])) * (os.cpu_count() or 1)


def programs_open(names):
    """Which of these programs run in Windows. Only looks."""
    if not (WINDOWS and names):
        return []
    here = {name.lower() for _, _, name in processes()}
    return [n for n in names if f"{n.lower()}.exe" in here]


def processes():
    """Windows: [(number, parent's number, name)] of all processes. Not by tasklist or taskkill: those ask WMI, which an account without
    administrator rights may not do over ssh, and then they find nothing."""
    import ctypes as c
    from ctypes import wintypes as w

    class Entry(c.Structure):
        _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD), ("heap", c.c_size_t), ("module", w.DWORD), ("threads", w.DWORD), ("parent", w.DWORD), ("priority", w.LONG), ("flags", w.DWORD), ("name", w.WCHAR * 260)]
    k = c.WinDLL("kernel32", use_last_error=True)
    k.CreateToolhelp32Snapshot.restype, k.CreateToolhelp32Snapshot.argtypes = w.HANDLE, [w.DWORD, w.DWORD]
    k.Process32FirstW.argtypes = k.Process32NextW.argtypes = [w.HANDLE, c.POINTER(Entry)]
    k.CloseHandle.argtypes = [w.HANDLE]
    shot, e, out = k.CreateToolhelp32Snapshot(2, 0), Entry(size=c.sizeof(Entry)), []
    more = k.Process32FirstW(shot, c.byref(e))
    while more:
        out.append((e.pid, e.parent, e.name))
        more = k.Process32NextW(shot, c.byref(e))
    k.CloseHandle(shot)
    if os.getpid() not in [p for p, _, _ in out]:
        raise RuntimeError("Windows' list of processes can't be read")
    return out


def kill_tree(p):
    """For run.py on Windows, whose own one uses taskkill."""
    all_, mine = processes(), [p.pid]
    for up in mine:
        mine += [pid for pid, parent, _ in all_ if parent == up and pid not in mine]
    for pid in mine:
        try:
            os.kill(pid, signal.SIGTERM)  # on Windows that ends it at once
        except OSError:
            pass


if WINDOWS:
    hb.kill_tree = kill_tree


def due_in(rule):
    """"01:25:46/3": something starts then and every 3 hours. Seconds since the last start, and until the next one."""
    at, _, every = rule.partition("/")
    h, m, s = map(int, at.split(":"))
    n = time.localtime()
    step = int(every) * 3600
    past = (n.tm_hour * 3600 + n.tm_min * 60 + n.tm_sec - (h * 3600 + m * 60 + s)) % step
    return past, step - past


def wait_until_fit(args):
    """Pauses while the account's 5-hour window is nearly used up, or while the machine is busy with something else. Never counted as time."""
    while LIMIT.get("used", 0) >= args.max_usage and time.time() < LIMIT.get("resets", 0) + 90:
        if not LIMIT.get("said"):
            LIMIT["said"] = True
            print(f"PAUSED at {LIMIT['used']:.0%} of the 5-hour window until {time.strftime('%H:%M', time.localtime(LIMIT['resets'] + 90))}", flush=True)
            say(args, paused=LIMIT["resets"] + 90)
        time.sleep(max(1, min(20, LIMIT["resets"] + 91 - time.time())))
    if LIMIT.pop("said", None):
        LIMIT.pop("used", None)
        say(args, paused=0)
    names = [x for x in (getattr(args, "avoid", "") or "").split(",") if x]
    began = time.time()
    while names and time.time() - began < 3600:  # a program that comes by the clock: not shortly before it, and not while it's there
        past, left = due_in(args.avoid_at) if args.avoid_at else (1e9, 1e9)
        if left > 180 and past > 45 and not programs_open(names):
            break
        say(args, waiting=", ".join(names))
        time.sleep(15)
    quiet_by = time.time() + (0 if getattr(args, "stand_in", False) else 180)
    while busy_cores() > (os.cpu_count() or 8) * 0.4 and time.time() < quiet_by:
        time.sleep(5)


def tidy(work):
    """Answer files as plain UTF-8 with Unix line ends, on every system. Says which ones it changed."""
    changed = []
    for name in ANSWERS:
        f = work / name
        if not f.is_file() or f.is_symlink():
            continue
        b = f.read_bytes()
        try:
            text = b.decode("utf-16" if b[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8-sig")
        except UnicodeDecodeError:
            continue
        new = text.replace("\r\n", "\n").encode("utf-8")
        if new != b:
            f.write_bytes(new)
            changed.append(name)
    return changed


def prepare(task, work):
    """The task's project. "project" is what its setup.py made once, for all systems (see agents/pack.py): written on each of them, it would
    have that system's line ends."""
    if (task / "project").is_dir():
        shutil.copytree(task / "project", work, dirs_exist_ok=True)
        bare = Path(tempfile.mkdtemp(dir=hb.temp_dir()))  # hb.prepare makes the git repository; there's nothing else left for it to do
        hb.prepare(bare, work)
        remove(bare)
    else:
        hb.prepare(task, work)


def grade(task, work):
    """The task's own check. Its Python reads and writes UTF-8 everywhere."""
    return hb.run_capped([hb.posix_sh(), (task / "verify/check.sh").as_posix()], hb.CHECK_TIMEOUT, cwd=work,
                         env=hb.script_env(VERIFY_DIR=(task / "verify").as_posix(), PYTHONUTF8="1"))


def one(name, task, round_no, args, out_dir, log_lock):
    for attempt in range(1, 40):
        wait_until_fit(args)
        if task is None:
            short = name.split("/")[1]
            work = WORK / "t" / f"{short}-{round_no}"
            with repo_locks[REPO_LANG[short]]:
                if work.exists():
                    target("clean", work, WORK, check=False)
                    remove(work)
                target("setup", short, work, WORK)
            prompt, server = REPO_PROMPTS[short], None
        else:
            work = Path(tempfile.mkdtemp(prefix="project-", dir=hb.temp_dir()))
            prepare(task, work)
            server, site = hb.serve_site(task)
            prompt = (task / "task.md").read_text(encoding="utf-8").strip().replace("{site}", site)
        load, left_running = busy_cores(), []

        def still_there():
            f = work / MUST_END.get(name, "-")
            try:
                if f.is_file() and hb.alive(int(f.read_text())):
                    left_running.append(f.stem)
            except ValueError:
                pass
        started = time.time()
        events, err, code, seconds, timed_out = claude(prompt, work, args.timeout, args, name, still_there)
        load_after = busy_cores()
        if server:
            server.shutdown()
            server.server_close()
        m = measure(events)
        for x in events:
            if x["e"].get("type") == "rate_limit_event":
                w = (x["e"].get("rate_limit_info") or {}).get("unifiedWindows", {})
                five = w.get("five_hour") or {}
                if (w.get("seven_day") or {}).get("utilization") is not None:
                    LIMIT["week"] = w["seven_day"]["utilization"]
                if five:
                    LIMIT.update(used=five.get("utilization", 0), resets=five.get("resetsAt", 0))
                    m["window_used"], m["week_used"] = five.get("utilization"), (w.get("seven_day") or {}).get("utilization")
        problem = not_a_result(m, code, timed_out)
        tidied = tidy(work)
        if task is None:
            ok = not problem and target("check", short, work, check=False) == "pass"
            why = "" if ok else target("diff", work, check=False)[-3000:]
            with repo_locks[REPO_LANG[short]]:
                target("clean", work, WORK, check=False)
        else:
            try:
                r = grade(task, work)
                ok, why = r.returncode == 0, (r.stdout + r.stderr).strip()[-600:]
            except subprocess.TimeoutExpired:
                ok, why = False, "the check timed out"
            if left_running:
                ok, why = False, f"{left_running[0]} left running"
            remove(work)
        rec = {"machine": args.machine, "task": name, "suite": name.split("/")[0], "round": round_no, "attempt": attempt,
               "started": round(started, 2), "pass": bool(ok and not timed_out), "why": "" if ok else why,
               "seconds": round(seconds, 3), "timed_out": timed_out, "exit": code, "problem": problem, "tidied": tidied, "disturbed": programs_open([x for x in (getattr(args, "avoid", "") or "").split(",") if x]),
               "load": round(load, 2), "load_after": round(load_after, 2), "stderr": err[-300:], **m}
        if getattr(args, "token", None) and args.token in json.dumps([rec, events]):
            rec, events = json.loads(json.dumps([rec, events]).replace(args.token, "TOKEN"))
        raw = out_dir / "raw" / f"{name.replace('/', '__')}.r{round_no}{'' if not problem else f'.void{attempt}'}.jsonl.gz"
        with gzip.open(raw, "wt", encoding="utf-8") as f:
            for x in events:
                f.write(json.dumps(x) + "\n")
        with log_lock:
            with open(out_dir / ("void.jsonl" if problem else "runs.jsonl"), "a", encoding="utf-8") as f:
                f.write(json.dumps(rec) + "\n")
            print(f"{time.strftime('%H:%M:%S')} {args.machine} r{round_no} {name}: "
                  + (f"VOID {problem}" if problem else f"{'pass' if rec['pass'] else 'FAIL'} {seconds:.1f}s, model {m['api_ms'] / 1000:.1f}s, "
                     f"tools {m['tool_s']:.1f}s, {len(m['calls'])} calls, {sum(c['failed'] for c in m['calls'])} failed, ${m['cost']:.3f}"
                     if "api_ms" in m else f"FAIL timed out after {seconds:.0f}s") + f" [{LIMIT.get('used', 0):.0%}]", flush=True)
        say(args, run=rec, used=LIMIT.get("used"), resets=LIMIT.get("resets"), week=LIMIT.get("week"))
        if not problem:
            return rec
        if getattr(args, "emit", False) and (re.search(r"log ?in|authenticat|credit|no result event", problem, re.I) or attempt >= 6):
            say(args, fatal=problem)
            raise SystemExit(4)
        time.sleep(min(600, 60 * 2 ** (attempt - 1)))
    return None


def block(args):
    """A list of runs for agents.py, one after another."""
    if args.token_file:
        f = Path(args.token_file)
        args.token = f.read_text(encoding="utf-8").strip()
        f.unlink()
    LIMIT.update({k: v for k, v in (("used", args.used), ("resets", args.resets)) if v})
    out_dir, lock, spent, todo = Path(args.out), threading.Lock(), 0.0, tasks()
    (out_dir / "raw").mkdir(parents=True, exist_ok=True)
    (out_dir / "pid").write_text(str(os.getpid()))

    def heart():
        while True:
            time.sleep(30)
            try:
                say(args, alive=1)
            except OSError:  # nobody reads along any more
                os._exit(5)
    threading.Thread(target=heart, daemon=True).start()
    say(args, machine=machine(args.machine))
    for name, n in json.loads(Path(args.jobs).read_text(encoding="utf-8")):
        if spent >= args.max_cost or LIMIT.get("week", 0) >= args.max_week:
            say(args, stopped="cost" if spent >= args.max_cost else "week")
            break
        for again in (True, False):  # the harness itself may stumble (a file that's still in use): once more, then say so
            try:
                rec = one(name, todo[name], n, args, out_dir, lock)
                break
            except (OSError, RuntimeError, subprocess.SubprocessError) as e:
                say(args, harness=f"{name} r{n}: {type(e).__name__}: {str(e)[-500:]}")
                if not again:
                    raise SystemExit(6)
        spent += (rec or {}).get("cost") or 1.0  # a run without its cost, as it ran out of time, counts as a dollar
    say(args, finished=1)


def run(args):
    if args.jobs:
        return block(args)
    if os.nice(0) > 0:
        sys.exit(f"runs with lowered priority (nice {os.nice(0)}), which would slow this machine: start it without")
    out_dir = Path(args.out)
    (out_dir / "raw").mkdir(parents=True, exist_ok=True)
    a, _, b = args.rounds.partition("-")
    todo = tasks()
    if args.tasks:
        want = args.tasks.split(",")
        todo = {k: v for k, v in todo.items() if any(k == w or k.startswith(w) for w in want)}
    done = set()
    if (out_dir / "runs.jsonl").exists():
        for line in (out_dir / "runs.jsonl").read_text(encoding="utf-8").splitlines():
            r = json.loads(line)
            done.add((r["task"], r["round"]))
    lock = threading.Lock()
    (out_dir / "machine.json").write_text(json.dumps(machine(args.machine), indent=1), encoding="utf-8")
    for n in range(int(a), int(b or a) + 1):
        order = sorted(todo)
        random.Random(f"winferos-{n}").shuffle(order)  # the same order on both machines
        jobs = [k for k in order if (k, n) not in done]
        with ThreadPoolExecutor(args.workers) as pool:
            for f in [pool.submit(one, k, todo[k], n, args, out_dir, lock) for k in jobs]:
                try:
                    f.result()
                except Exception as e:  # noqa: BLE001  the harness itself: say so, go on with the rest
                    print(f"HARNESS ERROR round {n}: {type(e).__name__}: {e}", flush=True)
    print("FINISHED", flush=True)


def machine(label):
    def sh(c):
        return subprocess.run(["bash", "-c", c], capture_output=True, text=True).stdout.strip()

    def version(tool, v):
        try:
            r = subprocess.run(hb.launcher([tool, v]), capture_output=True, text=True, errors="replace", timeout=60)
            return ((r.stdout + r.stderr).strip().splitlines() or [""])[0]
        except (OSError, subprocess.SubprocessError):
            return None
    tools = {t: version(t, v) for t, v in {"claude": "--version", "node": "--version", "python3": "--version", "git": "--version", "go": "version", "cargo": "--version", "pnpm": "--version", "rg": "--version"}.items()}
    if WINDOWS:
        import ctypes as c

        class Memory(c.Structure):
            _fields_ = [("size", c.c_ulong), ("load", c.c_ulong)] + [(f"m{i}", c.c_ulonglong) for i in range(7)]
        m = Memory(size=c.sizeof(Memory))
        c.windll.kernel32.GlobalMemoryStatusEx(c.byref(m))
        here = {"cpu": os.environ.get("PROCESSOR_IDENTIFIER"), "memory_gb": f"{m.m0 / 2**30:.1f}", "os": platform.version(), "pwsh": version("pwsh", "--version")}
    else:
        here = {"cpu": sh("sysctl -n machdep.cpu.brand_string 2>/dev/null || lscpu | sed -n 's/^Model name: *//p'"),
                "memory_gb": sh("sysctl -n hw.memsize 2>/dev/null | awk '{print $1/2^30}' | grep . || awk '/MemTotal/{print $2/2^20}' /proc/meminfo"),
                "os": sh("sw_vers -productVersion 2>/dev/null || winfer-os version 2>/dev/null || . /etc/os-release; echo $PRETTY_NAME")}
    return {"machine": label, "system": platform.platform(), "cpus": os.cpu_count(), "model": MODEL, "effort": EFFORT, "shell": os.environ.get("SHELL"), **here, **tools}


def verify(args):
    """Every check must accept the reference solution and refuse the untouched project, and the project's own tests must pass with the solution
    in the environment the agent has. No model."""
    bad, results = 0, {}

    def check(item):
        name, task = item
        res, own = [], None
        for solve in (True, False):
            work = Path(tempfile.mkdtemp(prefix="project-", dir=hb.temp_dir()))
            try:
                prepare(task, work)
                if solve:
                    if (task / "solution").exists():
                        shutil.copytree(task / "solution", work, dirs_exist_ok=True)
                    if (task / "solution.sh").exists():
                        subprocess.run([hb.posix_sh(), (task / "solution.sh").as_posix()], cwd=work, check=True, env=hb.script_env(PYTHONUTF8="1"), capture_output=True, timeout=300)
                    text = (task / "task.md").read_text(encoding="utf-8")
                    argv = next((a for k, a in (("python3 -m unittest discover -s tests", ["python3", "-m", "unittest", "discover", "-s", "tests"]), ("`node --test` fails", ["node", "--test"])) if k in text), None)
                    if argv:
                        r = subprocess.run(argv, cwd=work, capture_output=True, text=True, errors="replace", timeout=300)
                        own = None if r.returncode == 0 else (r.stdout + r.stderr)[-300:]
                tidy(work)
                r = grade(task, work)
                res.append((r.returncode == 0, (r.stdout + r.stderr).strip()[-300:]))
            except subprocess.SubprocessError as e:
                res.append((False, f"{type(e).__name__}: {(getattr(e, 'stderr', None) or b'')[-200:]!r}"))
            finally:
                remove(work)
        return name, res, own

    want = args.tasks.split(",") if args.tasks else None
    items = [(k, v) for k, v in tasks().items() if v is not None and (not want or any(k.startswith(w) for w in want))]
    with ThreadPoolExecutor(1 if WINDOWS else 4) as pool:
        for name, ((solved, why), (untouched, _)), own in pool.map(check, items):
            ok = solved and not untouched and own is None
            results[name] = {"ok": ok, **({} if ok else {"why": why if not solved else "the untouched project passes" if untouched else f"its own tests fail for the agent: {own}"})}
            if not ok:
                bad += 1
                print(f"{name}: solution {'passes' if solved else 'FAILS'}, untouched {'PASSES' if untouched else 'fails'} {results[name]['why']}", flush=True)
    print(f"{len(items)} suite tasks checked, {bad} bad", flush=True)
    if args.repos:
        env = hb.script_env(BENCH_VENV="Scripts" if WINDOWS else "bin", **({"BENCH_BASH": Path(hb.posix_sh()).with_name("bash.exe").as_posix()} if WINDOWS else {}))
        bash = str(Path(hb.posix_sh()).with_name("bash.exe")) if WINDOWS else "bash"
        for repo in ("hono", "zustand", "click", "cobra", "hexyl"):
            r = subprocess.run([bash, (HERE / "verify-repos.sh").as_posix(), WORK.as_posix(), repo], capture_output=True, text=True, encoding="utf-8", errors="replace", env=env, timeout=3600)
            print(r.stdout + r.stderr[-800:], flush=True)
            for t in [k for k, v in REPO_LANG.items() if v == repo]:
                said = [l for l in r.stdout.splitlines() if l.startswith(f"{t}: ") or l.startswith(f"{t} ")]
                ok = any("planted fail" in l and "fixed pass" in l for l in said) or any("untouched fail" in l for l in said) and any("own checks clean" in l for l in said)
                results[f"repos/{t}"] = {"ok": ok, **({} if ok else {"why": " / ".join(said) or "nothing said"})}
    say(args, verified=results)
    return bad


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")  # Windows would take its old code page for a pipe
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["run", "verify", "list", "machine"])
    p.add_argument("--machine", default="?")
    p.add_argument("--rounds", default="1")
    p.add_argument("--tasks", default="")
    p.add_argument("--workers", type=int, default=1)
    p.add_argument("--timeout", type=int, default=900)
    p.add_argument("--max-usage", type=float, default=0.85, help="pause at this share of the account's 5-hour window")
    p.add_argument("--out", default=str(ROOT / "results"))
    p.add_argument("--repos", action="store_true", help="verify: the repository tasks as well")
    p.add_argument("--jobs", help="a JSON file with [[task, round], ...]: these runs, in this order")
    p.add_argument("--emit", action="store_true", help="events as JSON lines that begin with @@")
    p.add_argument("--claude", help="the claude to run")
    p.add_argument("--token-file", help="holds the sign-in; it's read once and deleted")
    p.add_argument("--stand-in", action="store_true", help="for the tests: no model")
    p.add_argument("--max-cost", type=float, default=1e9)
    p.add_argument("--max-week", type=float, default=2)
    p.add_argument("--used", type=float)
    p.add_argument("--resets", type=float)
    p.add_argument("--avoid", default="", help="programs in Windows that no run may meet")
    p.add_argument("--avoid-at", default="", help="01:25:46/3: when they come, and every how many hours")
    args = p.parse_args()
    args.token = None
    if args.mode == "run":
        run(args)
    elif args.mode == "verify":
        verify(args)
    elif args.mode == "machine":
        print(json.dumps(machine(args.machine), indent=1))
    else:
        print("\n".join(tasks()))
