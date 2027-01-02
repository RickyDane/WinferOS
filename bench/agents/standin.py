"""Plays Claude Code without a model, for the rehearsal: applies the task's reference solution and prints the events of a run. STANDIN, a JSON
object in the environment, makes trouble: {"cost": 1.5}, {"fail": "coding/01-bugfix"}, {"used": .9, "resets_in": 20}, {"leave": true} (a
process that stays), {"login": true}, {"sleep": 5}."""
import datetime, json, os, shutil, subprocess, sys, time
from pathlib import Path

task, do = os.environ["BENCH_TASK"], json.loads(os.environ.get("STANDIN", "{}"))
shell = "PowerShell" if os.name == "nt" else "Bash"
def now(): return datetime.datetime.now(datetime.timezone.utc).isoformat().replace("+00:00", "Z")
def say(**e): print(json.dumps({"timestamp": now(), **e}), flush=True)


say(type="system", subtype="init", claude_code_version="stand-in", model="stand-in", tools=[shell, "Read", "Edit"])
if do.get("login"): say(type="result", subtype="success", is_error=True, result="Invalid API key · Please run /login", duration_api_ms=1, modelUsage={}, usage={}); sys.exit(1)
say(type="rate_limit_event", rate_limit_info={"unifiedWindows": {"five_hour": {"utilization": do.get("used", .1), "resetsAt": time.time() + do.get("resets_in", 3600)}, "seven_day": {"utilization": do.get("week", .1)}}})
say(type="assistant", message={"id": "m1", "usage": {"input_tokens": 10, "cache_read_input_tokens": 1000}, "content": [{"type": "tool_use", "id": "t1", "name": shell, "input": {"command": "stand-in"}}]})
suite, name = task.split("/"); folder = Path(__file__).resolve().parents[2] / "suites" / suite / "tasks" / name
time.sleep(do.get("sleep", 0))
if do.get("fail") != task and folder.exists():
    sys.path.insert(0, str(folder.parents[3] / "harness")); import run as hb
    if (folder / "solution").exists(): shutil.copytree(folder / "solution", ".", dirs_exist_ok=True)
    if (folder / "solution.sh").exists(): subprocess.run([hb.posix_sh(), (folder / "solution.sh").as_posix()], check=True, env=hb.script_env(PYTHONUTF8="1"), capture_output=True)
left = ""
if do.get("leave"): left = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(600)"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **({} if os.name == "nt" else {"start_new_session": True})).pid
say(type="user", message={"content": [{"type": "tool_result", "tool_use_id": "t1", "content": f"left running: {left}"}]})
say(type="result", subtype="success", is_error=False, result="done", num_turns=2, duration_api_ms=100, duration_ms=200, total_cost_usd=do.get("cost", .01), usage={}, modelUsage={"stand-in": {"inputTokens": 10, "cacheReadInputTokens": 1000, "cacheCreationInputTokens": 0, "outputTokens": 5}})
