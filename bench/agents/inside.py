"""Small jobs in the system that's measured. inside.py stop <out>: ends a run that an earlier connection left. inside.py fetch <out>: prints
its results as base64, which every shell on the way leaves alone."""
import base64, io, os, signal, subprocess, sys, tarfile, time


def stop(out):
    try: pid = int(open(f"{out}/pid").read())
    except (OSError, ValueError): return print("nothing was left")
    if os.name == "nt":   # this account has no processes but ours, and the agent's end with the harness, by its job object
        try: os.kill(pid, signal.SIGTERM); time.sleep(1)
        except OSError: pass
    else:
        try: ours = b"osbench" in open(f"/proc/{pid}/cmdline", "rb").read() if os.path.isdir("/proc") else "osbench" in subprocess.run(["ps", "-p", str(pid), "-o", "command="], capture_output=True, text=True).stdout
        except OSError: ours = False
        if ours:
            os.kill(pid, signal.SIGTERM); time.sleep(1)
            try: os.kill(pid, signal.SIGKILL)
            except ProcessLookupError: pass
            time.sleep(.5)
    os.remove(f"{out}/pid"); print("ended")


def fetch(out):
    b = io.BytesIO()
    with tarfile.open(fileobj=b, mode="w") as t:
        for f in ("runs.jsonl", "void.jsonl"):
            if os.path.exists(f"{out}/{f}"): t.add(f"{out}/{f}", f)
        for f in sorted(os.listdir(f"{out}/raw")) if os.path.isdir(f"{out}/raw") else []: t.add(f"{out}/raw/{f}", f"raw/{f}")
    print("-BEGIN-"); print(base64.encodebytes(b.getvalue()).decode(), end=""); print("-END-")


{"stop": stop, "fetch": fetch}[sys.argv[1]](sys.argv[2])
