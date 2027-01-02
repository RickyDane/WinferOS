#!/usr/bin/env python3
"""Tests what host.py does with programs that are open in Windows, without a Windows: --ssh-command is a setting, and here it's a script
that gives the answers of a made-up one."""
import base64, json, os, shutil, subprocess, sys, time
H = os.path.dirname(os.path.abspath(__file__)); D = os.path.expanduser("~/Library/Caches/wow-session-test"); shutil.rmtree(D, ignore_errors=True); os.makedirs(D)
open(f"{D}/ssh.py", "w").write('''import base64, json, os, re, sys
D = %r; s = json.load(open(D + "/state")); c = base64.b64decode(sys.argv[-1].split()[-1]).decode("utf-16-le")
assert len(sys.argv[-1]) < 8000, "too long for Windows"
open(D + "/asked", "a").write(c.split(";", 1)[1][:75].replace(chr(10), " ") + chr(10))
def save(): json.dump(s, open(D + "/state", "w"))
if "'sent'" in c:
    if s["lost"]: s["lost"] -= 1; save(); sys.exit(255)
    f = D + "/wow-suite/" + re.search("'(signal-[0-9]+)'", c)[1]; open(f + ".new", "w").write(re.search('new", "([a-z]+) ', c)[1] + " 1"); os.rename(f + ".new", f); print("sent")
elif "WorkingSetSize" in c: print(json.dumps(s["programs"]))
elif "task_left" in c: s["task"] = s["listens"] == "stuck"; save(); print(json.dumps({"task_left": s["task"]}))
elif "Register-ScheduledTask" in c and s["listens"] == "broken": s["task"] = True; save(); sys.exit(255)
elif "Register-ScheduledTask" in c: print(json.dumps({"why": ""}))
if "taskkill" in c and s["listens"] == "ask" or "Register-ScheduledTask" in c and s["listens"] == "task": s["programs"] = [p for p in s["programs"] if not p["name"].startswith(("steam", "other"))]; save()
''' % D)
P = lambda i, parent, name: {"id": i, "parent": parent, "name": name, "mb": 100}
WIN = [P(1, 0, "explorer"), P(2, 0, "Widgets"), P(3, 0, "msedgewebview2"), P(4, 0, "Copilot"), P(5, 0, "PhoneExperienceHost")]; STEAM = [P(10, 1, "steam"), P(11, 10, "steamwebhelper"), P(12, 11, "steamwebhelper")]
bad = 0
def case(what, programs, listens, close, code, words, shut=False, short=True):
    global bad
    json.dump({"programs": programs, "listens": listens}, open(f"{D}/state", "w")); open(f"{D}/asked", "w").close()
    src = f"import sys; sys.path.insert(0, {H!r}); sys.argv = ['host.py', 'windows-programs', '--ssh-command', {sys.executable + ' ' + D.replace(' ', chr(92) + ' ') + '/ssh.py'!r}] + {(['--close', close] if close else [])!r}\n"
    src += "import host, time\nreal = time.sleep; clock = [0.0]; now = time.time\ntime.sleep = lambda s: clock.__setitem__(0, clock[0] + s); time.time = lambda: now() + clock[0]\n"   # waits take no time
    src += ("host.vms = lambda: []; host.quiet = lambda **k: print('looks for quiet', k); host.o.windows_end = 'shutdown'; host.windows_end()" if shut else "host.main()")
    r = subprocess.run([sys.executable, "-B", "-c", src], capture_output=True, text=True); asked = open(f"{D}/asked").read(); out = r.stdout + r.stderr
    ok = r.returncode == code and all(w in out + asked if w[0] != "!" else w[1:] not in out + asked for w in words); bad += not ok; print("ok      " if ok else "FAILED  ", what, "" if ok else out + asked)
case("only Windows' own programs: nothing to do", WIN, "", None, 0, ["others: none", "!taskkill", "!Scheduled"])
case("looking changes nothing", WIN + STEAM, "ask", None, 0, ["steam (1, 100 MB), steamwebhelper (2, 200 MB)", "!taskkill", "!-shutdown"])
case("Steam quits by a task on the desktop, its helpers with it", WIN + STEAM, "task", "Steam.exe", 0, ["closed: steam", "$t = 'wow-steam-quit'", "!taskkill"])
case("another program is asked as its window's X does", WIN + [P(10, 1, "other")], "ask", "other", 0, ["closed: other", "taskkill /PID 10", "!/F", "!wow-"])
case("the connection breaks in the middle: the task is removed all the same", WIN + STEAM, "broken", "steam", 1, ["no answer", "didn't quit", "Get-ScheduledTask -TaskName 'wow-steam-quit'"])
assert json.load(open(f"{D}/state"))["task"] is False
case("the task can't be removed: says so and stops", WIN + STEAM, "stuck", "steam", 1, ["couldn't be removed"])
case("Steam doesn't go: stop, no force", WIN + STEAM, "never", "steam", 1, ["didn't quit when asked", "!/F", "!Stop-Process"])
case("another program is open: nothing gets closed, Steam neither", WIN + STEAM + [P(20, 1, "WINWORD")], "ask", "steam", 1, ["WINWORD", "Nothing was closed", "!taskkill", "!Scheduled"])
case("a name that only begins the same isn't meant", WIN + [P(30, 1, "steamtool")], "ask", "steam", 1, ["steamtool", "!taskkill", "!Scheduled"])
case("shutting down without --close: refused", WIN + STEAM, "ask", None, 1, ["not shutting Windows down", "!shutdown.exe", "!taskkill", "!Scheduled"], shut=True)
case("shutting down with --close: Steam first, then Windows", WIN + STEAM, "task", "steam", 0, ["closed: steam", "shutdown.exe /s", "looks for quiet {'row': 3, 'watch': 45}"], shut=True)
# The list of a real Windows 11 on ARM, 1 January 2027
REAL = "ApplicationFrameHost backgroundTaskHost coherence CrossDeviceResume CrossDeviceService csrss ctfmon dwm explorer fontdrvhost msedgewebview2 PhoneExperienceHost prl_cc prl_tools RuntimeBroker SearchHost SecurityHealthSystray ShellHost sihost smartscreen StartMenuExperienceHost svchost SystemSettings taskhostw WidgetBoard WidgetService winlogon copilotapp copilotapphost DefenderSessionHelper MicrosoftStartFeedProvider"
real = [P(100 + i, 0, n) for i, n in enumerate(REAL.split())]
case("a real Windows 11: all its own", real, "", None, 0, ["others: none"])
case("a real Windows 11 with Steam: only Steam is asked", real + STEAM, "task", "steam", 0, ["closed: steam", "!taskkill"])
for n in ("powershell", "WindowsTerminal", "msedge", "Notepad", "copilotapp2"): case(f"{n} may hold work: not shutting down", real + [P(50, 1, n)], "ask", "steam", 1, [n, "!shutdown.exe", "!taskkill", "!Scheduled"], shut=True)
# The talk with wow.ps1: signals go through files, what it says comes through ssh. Here a script plays its part, and the made-up ssh writes the files.
os.makedirs(f"{D}/wow-suite")
open(f"{D}/child.py", "w").write("""import json, os, sys, time
how = sys.argv[1]; n = 0
say = lambda **e: print(json.dumps(e), flush=True)
def ask():
    global n
    n += 1; f = %r + "/wow-suite/signal-" + str(n)
    while how == "deaf" or not os.path.exists(f): time.sleep(.02)
    say(event="heard"); return open(f).read().split()[0]
say(event="facts", facts={"os": "x", "cpus": 4, "memory_gb": 8, "filesystem": "NTFS", "tools": {"node": {"version": "v1"}}})
while True:
    say(event="ready", test="copy"); words = [ask()]
    if how == "silent": time.sleep(600)
    say(event="sample", test="copy", variant="ps7", command="x", s=1.0, at=""); say(event="done", test="copy"); words.append(ask())
    if words != ["go", "again"]: break
say(event="end", last=words)
if how == "stays": time.sleep(600)
""" % D)
def talk(what, how, want, late="[[], []]", lost=0):
    global bad
    for f in os.listdir(f"{D}/wow-suite"): os.remove(f"{D}/wow-suite/{f}")
    json.dump({"programs": [], "listens": "", "lost": lost}, open(f"{D}/state", "w"))
    src = f"""import sys; sys.path.insert(0, {H!r}); sys.argv = ['host.py', 'windows', '--ssh-command', {sys.executable + ' ' + D.replace(' ', chr(92) + ' ') + '/ssh.py'!r}]
import host, time
host.OUT = {D!r}; host.quiet = lambda **k: {{"idle_before": 95, "quiet": True}}; host.undisturbed = lambda: None; host.untouched = lambda: 1e9; late = {late}
host.HEARD = host.SILENT = 3; host.windows_clear = lambda *a, **k: late.pop(0); r = {{"tests": {{}}, "computer": {{}}}}; began = time.time()
host.suite("windows", [sys.executable, {D + '/child.py'!r}, {how!r}], r, host.windows_signal()); print(r.get("repeated"), r.get("closed_later"), r["last"], "disturbed" in r["tests"]["copy"], len(r["tests"]["copy"]["variants"]["ps7"]["samples"]))"""
    t = time.time(); r = subprocess.run([sys.executable, "-B", "-c", src], capture_output=True, text=True); out = r.stdout + r.stderr; ok = want in out and time.time() - t < 20 and (r.returncode == 0) == want.startswith(("None", "["))
    bad += not ok; print("ok      " if ok else "FAILED  ", what, "" if ok else out[-900:])
talk("signals arrive, in order", "fine", "None None ['go', 'next'] False 1")
talk("Steam starts during a test: closed, and the test is taken again, with only the new runs", "fine", "['copy'] ['steam'] ['go', 'next'] False 1", late="[['steam'], []]")
talk("a signal that gets lost is sent again, with the same number", "fine", "None None ['go', 'next'] False 1", lost=1)
talk("no signal gets through: says so and stops", "fine", "a signal couldn't be sent to Windows", lost=99)
talk("Windows doesn't hear: says so and stops", "deaf", "Windows 11 didn't react to our signal within 3 s")
talk("Windows hangs in a test: says so and stops", "silent", "hasn't said anything for")
talk("Windows is done, but ssh doesn't end: that's fine", "stays", "None None ['go', 'next'] False 1")
shutil.rmtree(D); print("\nall passed" if not bad else f"\n{bad} FAILED"); sys.exit(bool(bad))
