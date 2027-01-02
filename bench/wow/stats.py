"""Reads results/*.json and works out every number that is shown anywhere. Nothing here is typed in by hand."""
import glob, json, os, random, statistics

HERE = os.path.dirname(os.path.abspath(__file__))
CONF = json.load(open(f"{HERE}/tests.json"))
TESTS = CONF["tests"]
SYSTEMS = ("winferos", "macos", "debian", "windows")
LABEL = {"winferos": "WinferOS", "macos": "macOS", "debian": "Debian 13", "windows": "Windows 11"}
# Rounds whose medians are further apart than this don't agree.
APART = 1.25
FASTEST = ("copy", "delete", "search", "find", "shell_start")


def load(folder):
    data = {s: json.load(open(f"{folder}/{s}.json")) for s in SYSTEMS if os.path.exists(f"{folder}/{s}.json")}
    # A test that was finished soundly counts, whatever became of its round: a round can't be set aside to get rid of a bad value.
    for p in sorted(glob.glob(f"{folder}/set-aside/*.json")):
        a = json.load(open(p)); r = a["round"]
        if a["system"] not in data: continue
        ok = {t: x for t, x in r["tests"].items() if x.get("complete") and x.get("quiet") and not x.get("disturbed") and x.get("in_use") is False and r.get("release") == data[a["system"]]["rounds"][0].get("release")}
        data[a["system"]].setdefault("aside", []).append({"why": a["why"], "started": r["started"], "tests": r["tests"], "counted": ok})
    return data


def windows_last(data):
    """Were all rounds of Windows measured after all of the others? Then the order wasn't fair to all alike, and that's said."""
    start = lambda s: [r["started"] for r in data[s]["rounds"]]
    rest = [x for s in data if s != "windows" for x in start(s)]
    return "windows" in data and bool(rest) and min(start("windows")) > max(rest)


def hands(data):
    """Where was it checked that nobody used keyboard and mouse? (rounds with the check, rounds without it, the reasons)."""
    named = lambda s, r: f"{LABEL[s]} round {r.get('round', 1)}"
    off = [(s, r) for s, d in data.items() for r in d["rounds"] if r.get("hands_not_checked")]
    return [named(s, r) for s, d in data.items() for r in d["rounds"] if not r.get("hands_not_checked")], [named(*x) for x in off], list(dict.fromkeys(r["hands_not_checked"].rstrip(".") for _, r in off))


def hands_said(data):
    """The sentence about it for the page and ADVERTISING.md; empty if it was checked everywhere."""
    on, off, why = hands(data)
    if not off: return ""
    return (f"Whether somebody used keyboard or mouse was checked before and after each test in {', '.join(on) or 'no round'}. In {', '.join(off)} that check was switched off ({'; '.join(why)}). "
            "There it rests on the word of the person who ran it, and on the checks of processor load and other processes, which stayed on for every test.")


def unsound(data):
    """Tests that weren't measured on a quiet computer that nobody used. Results with any of them aren't for showing."""
    bad = []
    for s, d in data.items():
        for r in d["rounds"]:
            for t, x in r["tests"].items():
                why = x.get("not_quiet") or x.get("disturbed") or ("somebody used the computer" if x.get("in_use") else None) or ("nobody checked whether somebody used the computer, and nothing says why" if x.get("in_use") is None and not r.get("hands_not_checked") else None) or (None if x.get("quiet") else "nobody checked that the computer was quiet")
                if why: bad.append(f"{s}, round {r['round']}, {t}: {why}")
    return bad


def cell(system, data, test, variant=None):
    """One test on one system: the usual way there, or a certain variant. None if it wasn't measured."""
    rounds = [t[test] for t in [r["counted"] for r in data.get("aside", [])] + [r["tests"] for r in data["rounds"]] if t.get(test, {}).get("variants")]
    names = list(dict.fromkeys(v for r in rounds for v, x in r["variants"].items() if x["samples"]))
    if not names or (variant and variant not in names): return None
    def make(v):
        per = [[s["s"] for s in r["variants"][v]["samples"]] for r in rounds if r["variants"].get(v, {}).get("samples")]
        all_ = [s for p in per for s in p]
        mids = [statistics.median(p) for p in per]
        command = next(r["variants"][v]["command"] for r in rounds if v in r["variants"])
        extras = [s.get("extra", {}) for r in rounds for s in r["variants"].get(v, {}).get("samples", [])]
        return {"system": system, "test": test, "variant": v, "command": command, "n": len(all_), "median": statistics.median(all_), "min": min(all_), "max": max(all_), "per_round": per,
                "round_medians": mids, "rounds_agree": max(mids) <= APART * min(mids), "extras": extras}
    if variant: return make(variant)
    # Where there are several ways to do the very same thing, the others' fastest one counts (robocopy, findstr, cp -c, either PowerShell), so
    # that nobody can say we took a slow one. Elsewhere it's the usual way, and the others are named beside it.
    if system != "winferos" and test in FASTEST: return min((make(v) for v in names), key=lambda c: c["median"])
    return make(names[0])


def variants(system, data, test):
    names = dict.fromkeys(v for r in data["rounds"] for v in r["tests"].get(test, {}).get("variants", {}))
    return [c for c in (cell(system, data, test, v) for v in names) if c]


def median_extra(c, key):
    v = [e[key] for e in c["extras"] if key in e]
    return statistics.median(v) if v else None


def compare(ours, theirs, draws=4000):
    """How many times as fast ours is, with a 95% interval (runs drawn again within each round). "clear" is a gain or loss that isn't noise."""
    rnd = random.Random(7)
    def again(c): return statistics.median([rnd.choice(p) for p in c["per_round"] for _ in p])
    r = sorted(again(theirs) / again(ours) for _ in range(draws))
    lo, hi = r[int(draws * .025)], r[int(draws * .975)]
    return {"times": theirs["median"] / ours["median"], "low": lo, "high": hi, "clear": lo > 1.1 or hi < 1 / 1.1, "rounds_agree": ours["rounds_agree"] and theirs["rounds_agree"]}


def footprint(data, key):
    v = [r["footprint"][key] for r in data["rounds"] if "footprint" in r]
    return {"median": statistics.median(v), "min": min(v), "max": max(v), "n": len(v)} if v else None


def seconds(s):
    if s < .0995: return f"{s * 1000:.0f} ms" if s >= .00995 else f"{s * 1000:.1f} ms"
    return f"{s:.2f} s" if s < 9.95 else f"{s:.0f} s" if s >= 99.5 else f"{s:.1f} s"


def times(x):
    """How many times: two digits are enough, and rounded down, never up."""
    import math
    return f"{math.floor(x)}" if x >= 10 else f"{math.floor(x * 10) / 10:.1f}"
