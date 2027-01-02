"""What wow.sh shows in the terminal. On stderr, so that it can be watched while something else reads the rest."""
import os, shutil, statistics, sys, threading, time
import stats

TTY = sys.stderr.isatty() and os.environ.get("TERM") != "dumb"
COLOR = TTY or bool(os.environ.get("FORCE_COLOR"))
def c(code): return f"\033[{code}m" if COLOR else ""
R, B, D = c(0), c(1), c("38;5;245")
OURS, BRIGHT, GOOD, BAD = c("38;5;105"), c("38;5;147"), c("38;5;114"), c("38;5;209")
INK = {"winferos": OURS, "macos": c("38;5;250"), "debian": c("38;5;174"), "windows": c("38;5;74")}
def columns():
    try: return os.get_terminal_size(sys.stderr.fileno()).columns or 100
    except (OSError, ValueError): return 100
WIDTH = max(70, min(columns(), 104))
DIGITS = {"0": ("█▀█", "█ █", "▀▀▀"), "1": ("▄█ ", " █ ", "▀▀▀"), "2": ("▀▀█", "█▀▀", "▀▀▀"), "3": ("▀▀█", " ▀█", "▀▀▀"), "4": ("█ █", "▀▀█", "  ▀"), "5": ("█▀▀", "▀▀█", "▀▀▀"),
          "6": ("█▀▀", "█▀█", "▀▀▀"), "7": ("▀▀█", "  █", "  ▀"), "8": ("█▀█", "█▀█", "▀▀▀"), "9": ("█▀█", "▀▀█", "▀▀▀"), ".": (" ", " ", "▄"), "×": ("   ", "▀▄▀", "▀ ▀")}

_lock, _text, _spin, _said = threading.Lock(), "", None, 0


def out(line=""):
    with _lock:
        if TTY: sys.stderr.write("\r\033[K")
        sys.stderr.write(line + "\n"); sys.stderr.flush()


def cut(text):
    """To the window as it is now: a longer line would wrap, and each tick would leave one behind."""
    room = max(10, columns() - 6)
    return text if len(text) <= room else text[:room - 1] + "…"


def _turn():
    n = 0
    while True:
        time.sleep(.08); n += 1
        with _lock:
            if _text: sys.stderr.write(f"\r\033[K  {OURS}{'⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏'[n % 10]}{R} {D}{cut(_text)}{R}"); sys.stderr.flush()


def status(text):
    global _text, _spin
    if not TTY:
        # Not a terminal: waiting is said once in half a minute, with its reason.
        global _said
        if not text or text.startswith("letting") or (text.startswith("waiting: ") and time.time() - _said < 30): return
        if text.startswith("waiting: "): _said = time.time()
        print(f"  ... {text}", file=sys.stderr, flush=True)
        return
    _text = text
    if not text: out_clear()
    if _spin is None: _spin = threading.Thread(target=_turn, daemon=True); _spin.start()


def out_clear():
    with _lock: sys.stderr.write("\r\033[K"); sys.stderr.flush()


def line(text=""):
    status("") if TTY else None
    out(text)


def error(text): line(f"  {BAD}{B}✗{R} {text}")
def saved(path): line(); line(f"  {GOOD}✓{R} saved in {path}"); line()


def title(name, about, trial=False):
    line(); line(f"  {OURS}╭────╮{R}"); line(f"  {OURS}│ ❯_ │{R}  {B}{name}{R}  {D}{about}{R}"); line(f"  {OURS}╰────╯{R}  {BAD + 'TRIAL: these numbers are not for showing' + R if trial else D + 'real runs, nothing else running' + R}"); line()


def facts(f):
    line(f"  {D}{f['os']} · {f['cpus']} CPUs · {f['memory_gb']} GB · {f['filesystem']} · Node {f['tools']['node']['version']}{R}"); line()


def bar(value, longest, room, ink):
    eighths = max(1, round(value / longest * room * 8))
    return ink + "█" * (eighths // 8) + ("" if eighths % 8 == 0 else " ▏▎▍▌▋▊▉"[eighths % 8]) + R


def sample(test, variant, samples):
    status(f"{test['title']}  {'▪' * len(samples)}{'·' * max(0, test['n'] - len(samples))}  {stats.seconds(samples[-1]['s'])}{'  ' + variant if variant else ''}")


def skipped(test, why): line(f"  {BAD}–{R} {test['title']}: skipped. {D}{why[:300]}{R}"); line()


def rows(cells):
    """Bars of one test, one for each system, as long as its time."""
    longest = max(x["median"] for x in cells)
    ours = next((x for x in cells if x["system"] == "winferos"), None)
    for x in cells:
        who = x["system"]
        gap = ""
        if ours and x is not ours:
            k = stats.compare(ours, x, 400)
            t = k["times"]
            gap = f"{D}about the same{R}" if not k["clear"] else f"{BRIGHT}{B}WinferOS {stats.times(t)}× faster{R}" if t > 1 else f"{D}{stats.LABEL[who]} {stats.times(1 / t)}× faster{R}"
        name = f"{B if who == 'winferos' else ''}{stats.LABEL[who]:<11}{R}"
        line(f"    {name}{bar(x['median'], longest, WIDTH - 52, INK[who])} {B if who == 'winferos' else ''}{stats.seconds(x['median'])}{R}  {gap}")


def result(system, test, entry, known):
    """A test that's done: its time and, where the others were measured already, how it compares."""
    data = {**known, system: {"rounds": [{"tests": {test["id"]: entry}}]}}
    cells = [x for s in stats.SYSTEMS if s in data for x in [stats.cell(s, data[s], test["id"])] if x]
    mine = next(x for x in cells if x["system"] == system)
    line(f"  {B}{test['title']}{R}  {D}{test['what']}{R}")
    rows(cells)
    line(f"    {D}{mine['command'][:WIDTH - 40]} · {mine['n']} runs, {stats.seconds(mine['min'])} to {stats.seconds(mine['max'])}{R}"); line()


def plan(systems, at):
    line(); line("  " + f"{D} → {R}".join((f"{OURS}{B}[{stats.LABEL[s]}]{R}" if i == at else f"{GOOD if i < at else D}{stats.LABEL[s]}{R}") for i, s in enumerate(systems)))


def big(text): return ["".join(DIGITS[ch][row] + " " for ch in text) for row in range(3)]


def compare(folder):
    data = stats.load(folder)
    if "winferos" not in data: return error(f"no results of WinferOS in {os.path.relpath(folder)} yet")
    foes = [s for s in stats.SYSTEMS[1:] if s in data]
    if not foes: return error("only WinferOS has been measured so far")
    trial = any(d.get("trial") for d in data.values())
    table = {}
    for t in stats.TESTS:
        cells = [x for s in stats.SYSTEMS if s in data for x in [stats.cell(s, data[s], t["id"])] if x]
        if len(cells) > 1 and cells[0]["system"] == "winferos": table[t["id"]] = (t, cells)
    line(); line(f"  {OURS}{B}{'━' * (WIDTH - 4)}{R}")
    line(f"  {B}WinferOS{R} {D}against{R} {', '.join(stats.LABEL[s] for s in foes)}{'   ' + BAD + B + 'TRIAL, not for showing' + R if trial else ''}"); line()
    # The biggest gains on top, in numbers that can be read from across the room.
    gains = []
    for id_, (t, cells) in table.items():
        for x in cells[1:]:
            k = stats.compare(cells[0], x, 400)
            if k["clear"] and k["times"] > 1: gains.append((k["times"], t, x["system"]))
    best = {}
    for g in sorted(gains, key=lambda g: -g[0]): best.setdefault(g[1]["id"], g)
    top = list(best.values())[:3]
    wide = (WIDTH - 4) // 3
    for row in range(3): line("  " + "".join(f"{BRIGHT}{big(stats.times(g[0]) + '×')[row]:<{wide}}{R}" for g in top))
    line("  " + "".join(f"{B}{g[1]['title'][:wide - 2]:<{wide}}{R}" for g in top))
    line("  " + "".join(f"{D}{'faster than ' + stats.LABEL[g[2]]:<{wide}}{R}" for g in top)); line()
    for t, cells in table.values():
        line(f"  {B}{t['title']}{R}"); rows(cells)
    line()
    n = {s: len(data[s]["rounds"]) for s in data}
    line(f"  {D}Medians of {', '.join(f'{n[s]} round' + 's' * (n[s] > 1) + f' on {stats.LABEL[s]}' for s in n)}. Bars are time: shorter is better.{R}")
    bad = [f"{t['title']} on {stats.LABEL[x['system']]}" for t, cells in table.values() for x in cells if not x["rounds_agree"]]
    if bad: line(f"  {BAD}The rounds don't agree on: {'; '.join(bad)}.{R}")
    line(f"  {OURS}{B}{'━' * (WIDTH - 4)}{R}"); line()
