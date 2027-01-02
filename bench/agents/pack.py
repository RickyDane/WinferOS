#!/usr/bin/env python3
"""Packs what both systems need into one archive: pack.py <folder of the first benchmark> <out.tar.gz>. No model, nothing installed.

From the first benchmark's folder (~/winferos-bench) it only reads: its copy of winfer's run.py and the tasks. The harness comes from here.
Projects that a setup.py writes are made once, here, so that both systems get the same bytes. Prints the archive's content id, which has to
be the one in pack.id: then the tasks are those of the first benchmark."""
import hashlib, io, json, os, shutil, sqlite3, subprocess, sys, tarfile, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
HARNESS = ["osbench.py", "target-cb.mjs", "verify-repos.sh", "prep.sh", "repo-prompts.json"]


def read(path):
    with open(path, "rb") as f: return f.read()


def files(root):
    for d, dirs, names in os.walk(root):
        dirs[:] = sorted(x for x in dirs if x != "__pycache__")
        for n in sorted(names):
            if n != ".DS_Store" and not n.endswith(".pyc"): yield os.path.relpath(os.path.join(d, n), root)


def build(old, tmp):
    dropped = json.loads(read(f"{HERE}/tasks.json"))["dropped"]
    for suite in sorted(os.listdir(f"{old}/suites")):
        if not os.path.isdir(f"{old}/suites/{suite}/tasks"): continue
        for task in sorted(os.listdir(f"{old}/suites/{suite}/tasks")):
            a, b = f"{old}/suites/{suite}/tasks/{task}", f"{tmp}/suites/{suite}/tasks/{task}"
            if f"{suite}/{task}" in dropped or not os.path.exists(f"{a}/task.md"): continue
            shutil.copytree(a, b, ignore=shutil.ignore_patterns("__pycache__", ".DS_Store"))
            if os.path.exists(f"{b}/setup.py"):
                if os.path.exists(f"{b}/repo"): os.rename(f"{b}/repo", f"{b}/project")
                else: os.mkdir(f"{b}/project")
                subprocess.run([sys.executable, "-B", f"{b}/setup.py", f"{b}/project"], check=True); os.remove(f"{b}/setup.py")
                if os.path.exists(f"{b}/project/.git"): sys.exit(f"{suite}/{task}: its setup makes a git repository, which isn't the same everywhere")
        if os.path.exists(f"{old}/suites/{suite}/suite.json"): shutil.copy(f"{old}/suites/{suite}/suite.json", f"{tmp}/suites/{suite}/")
    # The one check that reads what an agent's program prints: Windows' Python ends lines with \r\n, which isn't the agent's doing.
    check = f"{tmp}/suites/coding/tasks/05-bigfile/verify/check.sh"; t = read(check).decode(); assert t.count("python3 report.py |") == 1
    with open(check, "w", newline="\n") as f: f.write(t.replace("python3 report.py |", "python3 report.py | tr -d '\\r' |"))
    os.makedirs(f"{tmp}/harness/agents")
    for f in HARNESS: shutil.copy(f"{HERE}/../{f}", f"{tmp}/harness/")
    for f in ("run.py", "harnesses.json"): shutil.copy(f"{old}/harness/{f}", f"{tmp}/harness/")
    for f in ("standin.py", "inside.py"): shutil.copy(f"{HERE}/{f}", f"{tmp}/harness/agents/")


def main(old, out):
    with tempfile.TemporaryDirectory() as tmp:
        build(old, tmp); whole, tasks = hashlib.sha256(), hashlib.sha256()
        with tarfile.open(out + ".new", "w:gz") as t:
            for f in files(tmp):
                data = read(f"{tmp}/{f}"); i = tarfile.TarInfo(f); i.size, i.mode = len(data), 0o755 if os.access(f"{tmp}/{f}", os.X_OK) else 0o644; t.addfile(i, io.BytesIO(data))
                if f.endswith(".db"):   # what's in it: SQLite writes its own version into the file
                    with sqlite3.connect(f"{tmp}/{f}") as db: data = "\n".join(db.iterdump()).encode()
                whole.update(f"{f}\0{len(data)}\0".encode() + data)
                if f.startswith("suites/") or f in ("harness/run.py", "harness/repo-prompts.json"): tasks.update(f"{f}\0{len(data)}\0".encode() + data)
    os.replace(out + ".new", out); return tasks.hexdigest()[:16], whole.hexdigest()[:16]


if __name__ == "__main__":
    if len(sys.argv) != 3: sys.exit(__doc__)
    tasks, whole = main(os.path.expanduser(sys.argv[1]), sys.argv[2]); print(f"tasks {tasks}\nall {whole}")
