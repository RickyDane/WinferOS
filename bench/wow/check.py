#!/usr/bin/env python3
"""Checks that what's for showing matches the results: check.py [results folder] [out folder]. Exit code 0 if it does.

It works the numbers out again in its own way (nothing from stats.py or claims.py), makes everything a second time and compares, looks
for numbers that don't come from a result, and for private details. Trial results never pass without an out folder of their own."""
import hashlib, csv, filecmp, html, glob, json, math, os, re, statistics, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ARGS = [a for a in sys.argv[1:] if a != "-v"]
IN = os.path.abspath(ARGS[0]) if ARGS else f"{HERE}/results"
OUT = os.path.abspath(ARGS[1]) if len(ARGS) > 1 else f"{HERE}/share"
ADS = f"{OUT}/ADVERTISING.md" if len(ARGS) > 1 else os.path.abspath(f"{HERE}/../../ADVERTISING.md")
bad, good = [], 0


def must(ok, what):
    global good
    if ok: good += 1
    else: bad.append(what)


data = {os.path.basename(p)[:-5]: json.load(open(p)) for p in glob.glob(f"{IN}/*.json") if not p.endswith((".partial.json", "notes.json"))}
claims = json.load(open(f"{OUT}/claims.json"))["claims"]
ads, page = open(ADS).read(), open(f"{OUT}/index.html").read()
cards = {p: open(p).read() for p in sorted(glob.glob(f"{OUT}/card-*.svg"))}

# 1. Each claim again, from the raw samples.
aside = [json.load(open(p)) for p in sorted(glob.glob(f"{IN}/set-aside/*.json"))]
def runs(system, test, variant=None):
    found = {}
    for a in aside:   # sound tests of a round that was set aside count
        x = a["round"]["tests"].get(test, {})
        if a["system"] == system and x.get("complete") and x.get("quiet") and x.get("in_use") is False and not x.get("disturbed"):
            for v, y in x["variants"].items(): found.setdefault(v, []).extend(y["samples"])
    for r in data[system]["rounds"]:
        for v, x in r["tests"].get(test, {}).get("variants", {}).items(): found.setdefault(v, []).extend(x["samples"])
    if variant: return found[variant]
    if system != "winferos" and test in ("copy", "delete", "search", "find", "shell_start"): return min(found.values(), key=lambda s: statistics.median(x["s"] for x in s))
    return next(iter(found.values()))
def mid(samples): return statistics.median(x["s"] for x in samples)
def shown(s, text):
    """Is text the time s, to the digits it has?"""
    m = re.fullmatch(r"([\d.]+) (ms|s)", text); v = float(m[1]); unit = .001 if m[2] == "ms" else 1
    return abs(v * unit - s) <= .5001 * unit * 10 ** -len(m[1].partition(".")[2])
for c in claims:
    i = c["id"]
    if i.startswith("agent_"): continue
    of = {"worktree_disk": "worktree_five", "check_output": "check"}.get(i, i); a, b = runs("winferos", of), runs(c["foe"], of)
    if i == "worktree_disk":
        x, y = (statistics.median(s["extra"]["disk_mb"] for s in r) for r in (a, b))
        must(c["ours"] == f"{x:.0f} MB", f"{i}: {c['ours']} is {x} MB"); must(c["theirs"] in (f"{y:.0f} MB", f"{y / 1000:.1f} GB"), f"{i}: {c['theirs']} is {y} MB"); times = y / x
    elif i == "check_output":
        x, y = (statistics.median(s["extra"]["output_chars"] for s in r) for r in (a, b))
        must((c["ours"], c["theirs"]) == (f"{x:,.0f} characters", f"{y:,.0f} characters"), f"{i}: it's {x} and {y}"); times = y / x
    else:
        must(shown(mid(a), c["ours"]), f"{i}: {c['ours']} is {mid(a)}"); must(shown(mid(b), c["theirs"]), f"{i}: {c['theirs']} is {mid(b)}"); times = mid(b) / mid(a)
        must(f"of {len(a)} and {len(b)} runs" in c["note_en"], f"{i}: the number of runs in its footnote")
        late, early = sorted(x["s"] for x in a)[math.ceil(.9 * len(a)) - 1], sorted(x["s"] for x in b)[math.floor(.1 * len(b))]
        # Under ten runs, a tenth is less than one. Then a single slow run may overlap, but only if the footnotes name it with its time.
        over = [x["s"] for x in a if x["s"] >= early]
        named = len(a) < 10 and len(over) == 1 and all(re.search(rf"(?:took|dauerte) {over[0]:.0f} s", c[k]) for k in ("note_en", "note_de"))
        must(late < early or named, f"{i}: even without outliers, WinferOS's slow runs reach {c['foe']}'s fast ones")
    claimed = float(c["times"]); must(claimed <= times < claimed + (1 if claimed >= 10 else .1) + 1e-9, f"{i}: {claimed}x is {times}")
    for x in c["also"]:
        t = mid(runs(x["foe"], i)) / mid(a); must(float(x["times"]) <= t < float(x["times"]) + 1.0, f"{i}: {x['times']}x against {x['foe']} is {t}")
# 2. The agent numbers, from the run-by-run table.
rows = list(csv.DictReader(open(f"{HERE}/../results.csv")))
AGENTS = {r["machine"] for r in rows}; TASKS = set.intersection(*({r["task"] for r in rows if r["machine"] == m} for m in AGENTS))   # what every system did
how = {"agent_seconds": lambda r: float(r["seconds"]), "agent_calls": lambda r: float(r["calls"]), "agent_cost": lambda r: float(r["cost"]), "agent_tokens": lambda r: int(r["tokens_fresh"]) + int(r["tokens_cached"]) + int(r["tokens_out"])}
for c in claims:
    if c["id"] in how:
        total = {m: sum(statistics.median(how[c["id"]](r) for r in rows if r["machine"] == m and r["task"] == t) for t in TASKS) for m in ("macos", "winferos")}
        less = 100 * (1 - total["winferos"] / total["macos"]); must(round(less) == c["percent"], f"{c['id']}: {c['percent']}% is {less}%")
passed = {m: sum(r["passed"] == "1" for r in rows if r["machine"] == m) for m in ("macos", "winferos")}
must(f"{passed['winferos']} of 213 against {passed['macos']} of 213" in ads, "how many agent runs passed")
# 3. Nobody edited the results of make.py by hand, and the words are where they belong.
with tempfile.TemporaryDirectory() as d:
    r = subprocess.run([sys.executable, "-B", f"{HERE}/make.py", IN, d], capture_output=True, text=True); must(r.returncode == 0, "make.py: " + r.stderr[-300:])
    for f in ("index.html", "claims.json", "pictures.json", "ADVERTISING.md", *map(os.path.basename, cards)):
        must(os.path.exists(f"{d}/{f}") and filecmp.cmp(f"{d}/{f}", ADS if f == "ADVERTISING.md" else f"{OUT}/{f}", False), f"{f} isn't what make.py makes from these results")
for c in claims:
    for k in ("en", "de", "note_en", "note_de"): must(c[k] in ads, f"{c['id']}: {k} isn't in ADVERTISING.md")
# 4. Every number with a unit, a × or a % in the cards, the page and ADVERTISING.md is a result, or it's on this short list.
KNOWN = {"30 s": "the pause of Debian's apt", "1 GB": "an older test's name", "120 s": "how often Caffeine fakes input"}
agent = {f"{c['percent']}%" for c in claims if c["id"].startswith("agent_")} | {c[k] for c in claims if c["id"].startswith("agent_") for k in ("ours", "theirs")}
old = {"141 ms", "94 ms"} if {"141 ms", "94 ms"} <= set(re.findall(r"\d+ ms", open(f"{HERE}/../../BENCHMARKS.md").read())) else set()   # the median shell call there
tests = {t for s in data for r in data[s]["rounds"] for t in r["tests"]}
per = {}   # test -> [(system, way, all its seconds, medians of its rounds)]
for s in data:
    for t in tests:
        for v in {v for r in data[s]["rounds"] for v in r["tests"].get(t, {}).get("variants", {})}:
            per.setdefault(t, []).append((s, v, [x["s"] for x in runs(s, t, v)], [statistics.median(x["s"] for x in r["tests"][t]["variants"][v]["samples"]) for r in data[s]["rounds"] if v in r["tests"].get(t, {}).get("variants", {})]))
single = {x for a in aside for t in a["round"]["tests"].values() for v in t["variants"].values() for x in [q["s"] for q in v["samples"]]}
seconds = {m for w in per.values() for _, _, a, mids in w for m in (statistics.median(a), min(a), max(a), *mids)} | single
mb = {m for s in data for v in {v for r in data[s]["rounds"] for v in r["tests"].get("worktree_five", {}).get("variants", {})} for a in [[x["extra"]["disk_mb"] for x in runs(s, "worktree_five", v)]] for m in (statistics.median(a), min(a), max(a))}
mb |= {statistics.median(r["footprint"][k] for r in data[s]["rounds"]) for s in data if "footprint" in data[s]["rounds"][0] for k in ("disk_mb", "memory_used_mb")}
gb = {str(x) for d in data.values() for r in d["rounds"] for x in (r["facts"]["memory_gb"], r["computer"]["memory_gb"])}
mid_of = {t: [statistics.median(a) for _, _, a, _ in w] for t, w in per.items()}
printed = {(s, v): [x["extra"]["output_chars"] for x in runs(s, "check", v)] for s, v, *_ in per["check"]}
chars = {round(m) for a in printed.values() for m in (statistics.median(a), min(a), max(a))}
factors = {statistics.median(y) / statistics.median(x) for x in printed.values() for y in printed.values()} | {y / x for m in mid_of.values() for x in m for y in m if x} | {y / x for x in mb for y in mb if x}
intervals = {f"{x}×" for c in claims if c["interval"] for x in c["interval"]}
compiled = {"1.8×", "3.2×"}   # only as "1.8 to 3.2 times", without the sign
def number(w, where):
    if w in KNOWN or w in agent or w in old: return
    m = re.fullmatch(r"([\d.]+)\s?(ms|s|MB|GB|×|%)", w); v, u = float(m[1]), m[2]
    if u in ("ms", "s"): ok = any(shown(t, f"{m[1]} {u}") for t in seconds)
    elif u == "MB": ok = any(abs(x - v) <= .5 for x in mb)
    elif u == "GB": ok = m[1] in gb or any(abs(x / 1000 - v) <= .05001 for x in mb)
    elif u == "×": ok = w in intervals or any(v <= f + 1e-9 < v + (1 if v >= 10 else .1) for f in factors)
    else: ok = w in ("95%", "25%", "10%")   # how it's calculated
    must(ok, f"{where}: {w} isn't a result")
UNIT = r"(?<![\w.,-])\d+(?:\.\d+)?(?:\s(?:ms|s|MB|GB)\b|×|%)"
plain = html.unescape(re.sub(r"<[^>]+>", " ", re.sub(r"<(style|script)>.*?</\1>", " ", re.sub(r"base64,[A-Za-z0-9+/=]+", "", page), flags=re.S)))
tips = " ".join(html.unescape(x) for x in re.findall(r'data-tip="([^"]*)"', page))
pictures = json.load(open(f"{OUT}/pictures.json")); told = " ".join(t for x in pictures for t in (x["alt"]["en"], x["caption"]["en"], *x.get("note", {}).get("en", "").splitlines())); erzählt = re.sub(r"(\d),(\d)", r"\1.\2", re.sub(r"(\d) %", r"\1%", " ".join(t for x in pictures for t in (x["alt"]["de"], x["caption"]["de"], *x.get("note", {}).get("de", "").splitlines()))))
counted = {}
for where, text in (("the page", plain), ("the page's tips", tips), ("the web texts", told), ("the German web texts", erzählt), ("ADVERTISING.md", ads), *((os.path.basename(p), html.unescape(re.search(r"<desc>(.*?)</desc>", v)[1])) for p, v in cards.items())):
    for code in re.findall(r"[{}]|\['|\bNone\b|\bnan\b", text): must(False, f"{where}: {code!r}, a piece of code, is in the text")
    words = re.findall(UNIT, text)
    # German: commas, and a space before %. Brought to the English way first.
    if where == "ADVERTISING.md": words += re.findall(UNIT, re.sub(r"(\d),(\d)", r"\1.\2", re.sub(r"(\d) %", r"\1%", text))) + [x + "×" for x in re.findall(r"(\d+(?:\.\d+)?)-mal", re.sub(r"(\d),(\d)", r"\1.\2", text))]
    for w in re.findall(r"([\d,]+) characters", text) + [x.replace(".", "") for x in re.findall(r"(\d[\d.]*) Zeichen", text)] + [x for x in re.findall(r"\b(\d+) vs [\d,]+ characters", text)]: must(int(w.replace(",", "")) in chars, f"{where}: {w} characters isn't a result")
    counted[where] = len(words)
    for w in words: number(w, where)
for p, svg in cards.items():
    size = re.search(r'width="(\d+)" height="(\d+)"', svg)
    if not os.path.exists(p[:-3] + "png"): continue   # they aren't in the repository; make.py makes them
    png = open(p[:-3] + "png", "rb").read(24); must((int.from_bytes(png[16:20], "big"), int.from_bytes(png[20:24], "big")) == tuple(int(x) * (2 if "card-main" in p else 1) for x in size.groups()), f"{os.path.basename(p)}: the PNG has another size")
# What's said against a claim stands beside it, on the page as well, and who wins is right.
for c in claims:
    i = ads.index(c["en"]); must(c["fair_en"] in ads[i:i + 2500] and c["fair_de"] in ads[i:i + 3500], f"{c['id']}: \"In fairness\" isn't beside it in ADVERTISING.md")
    if f'id="{c["id"]}"' in page: must(html.escape(c["fair_en"]) in page, f"{c['id']}: \"In fairness\" isn't on the page")
    for w, unit in re.findall(r"([\d.]+) (ms|s) on ", c["fair_en"]): must(any(shown(t, f"{w} {unit}") for t in seconds), f"{c['id']}: {w} {unit} in its fairness")
# Every bar again from the samples: its value, its length, and that each chart goes from fastest to slowest, whoever that is.
def value(key):
    s, t, v, what = key.split("/")
    if t.startswith("agent_"): n = TASKS; return sum(statistics.median(how[t](r) for r in rows if r["machine"] == s and r["task"] == k) for k in n) / len(n)
    a = runs(s, t, v); return mid(a) if what == "s" else statistics.median(x["extra"][what] for x in a)
def says(v, key, text):
    what = key.split("/")[3]; kind = key.split("/")[1]
    if what == "agent": return text == {"agent_calls": f"{v:.1f}", "agent_seconds": f"{v:.1f} s", "agent_tokens": f"{v / 1000:.0f}k", "agent_cost": f"{100 * v:.1f}¢"}[kind]
    return shown(v, text) if what == "s" else text == (f"{v / 1000:.1f} GB" if v >= 1000 else f"{v:.0f} MB") if what == "disk_mb" else text in (f"{v:,.0f}", f"{v:,.0f} chars")
def charts(where, text, tag):
    """{chart: [attributes of its bars, in their order]}"""
    found = {}
    for b in re.findall(rf"<{tag} class=\"(?:bar|row)[^>]*>", text): a = dict(re.findall(r'([\w-]+)="([^"]*)"', b)); found.setdefault(a["data-c"], []).append(a)
    for c, bars in found.items():
        v = [value(b["data-k"]) for b in bars]
        must(v == sorted(v), f"{where}: {c} isn't ordered from fastest to slowest: {[b['data-k'] for b in bars]}")
        for b, x in zip(bars, v): must(says(x, b["data-k"], b["data-t"]), f"{where}: {b['data-k']} says {b['data-t']}, it's {x}")
        if tag == "rect":
            ys, ws = [float(b["y"]) for b in bars], [float(b["width"]) for b in bars]; must(ys == sorted(set(ys)), f"{where}: the bars of {c} don't stand one below the other")
            for w, x in zip(ws, v): must(abs(w - max(4, x / max(v) * max(ws))) < .2, f"{where}: a bar of {c} has the wrong length")
    return found
def ordered(where, text):
    """"Copied by hand: ..." and "With ripgrep: ..." go from fastest to slowest as well."""
    to = {"ms": .001, "s": 1, "MB": 1, "GB": 1000}
    for line in re.findall(r"(?:Copied by hand|With ripgrep|Related checks by hand): [^|<]*", text):
        v = [float(x) * to[u] for x, u in re.findall(r"([\d.]+)\s(ms|s|MB|GB)\b", line)]; must(len(v) >= 3 and v == sorted(v), f"{where}: not from fastest to slowest: {line[:90]}")
on_page = charts("the page", page, "div"); must({c for c in on_page if not c.endswith("-other")} == tests, "the page doesn't show every test"); ordered("the page", html.unescape(page))
for c in claims:
    for k, on in (("fair_en", "on"), ("fair_de", "auf")):
        v = [float(x.replace(",", ".")) * {"ms": .001, "s": 1}[u] for x, u in re.findall(rf"([\d.,]+) (ms|s) {on} [\w ]+ \(", c[k])]; must(v == sorted(v), f"{c['id']}: {k} isn't from fastest to slowest")
every = {f"{s}/{t}/{v}/s" for t, w in per.items() for s, v, *_ in w}
# The main one has no second numbers on it, so they have to stand beside it: in ADVERTISING.md, and in the picture's description on the page.
BESIDE = ["By hand: Debian 13 0.26 s · macOS 2.35 s", "By hand: macOS 62 MB · Debian 13 1.1 GB", "ripgrep: 21 ms · Debian 13 26 ms · macOS 0.21 s", "Most of this gain is Linux's", "Same checks: macOS 5.76 s · Debian 13 8.54 s", "Same checks: Debian 13 4,726 · macOS 5,144"]
beside = ads[ads.index("### The main one"):]; beside = beside[:beside.index("Files: ")]; alt = html.unescape(re.search(r'alt="(The main one: [^"]*)"', page)[1])
note = json.load(open(f"{OUT}/pictures.json"))[0]["note"]["en"]
for x in BESIDE:
    for where, text in (("ADVERTISING.md", beside), ("the page", alt), ("the web note", note)): must(x in text, f"{where}: \"{x}\" isn't beside the main picture")
NEEDS = {"main": ["WinferOS 2.2 on a cloud server vs macOS on an M1 Pro MacBook", "WinferOS 2.3-60a114b vs macOS. All four systems on one M1 Pro MacBook", "(vs npm ci)", "(vs all tests)", "(built-in)"],
         "": ["Copied by hand: ", "With ripgrep: "], "agents": ["WinferOS 2.2", "cloud server", "M1 Pro", "different computers"], "windows": ["15× vs robocopy", "21× ripgrep on both", "3.9× vs same checks", "3.83 s", "0.44 s", "15.2 s", "Debian 13", "Defender"], "everyday": ["Related checks by hand: ", "Copied by hand: macOS 62 MB", "macOS, cp -c", "Debian 13: most of this gain is Linux's"],
         "machines": ["160 s", "set up by a script", "weren't measured"], "overview": ["Copied by hand: ", "With ripgrep: ", "Related checks by hand: ", "WinferOS 2.2 on a cloud server", "All checks passed"], "five": ["Copied by hand: ", "With ripgrep: ", "Related checks by hand: ", "Linux's"], "all": ["The rounds disagree on WinferOS: 3.5 ms and 2.8 ms", "The rounds disagree on Debian 13: 11.1 s and 16.0 s", "PowerShell 5.1", "different programs", "160 s"]}
for p, v in cards.items():
    name = os.path.basename(p); kind = re.fullmatch(r"card-(?:(\w+)-)?(?:wide|square|tall)-(?:dark|light)\.svg", name)[1] or ""; desc = html.unescape(re.search(r"<desc>(.*?)</desc>", v)[1]); flat = desc.replace(" | ", " ")
    found = charts(name, v, "rect"); ordered(name, desc.replace("· | ", "· "))
    for x in NEEDS[kind]: must(x in flat, f"{name}: \"{x}\" is missing")
    for of in re.findall(r'data-of\d*="([^"]*)"', v):   # the big numbers: ours and theirs again, rounded down
        said, pair = html.unescape(of).split("="); a, b = (value(k) for k in pair.split("|")); must(said in desc, f"{name}: {said} isn't on it")
        must(said == (f"−{100 * (1 - a / b):.0f}%" if "%" in said else f"{math.floor(b / a)}×" if b / a >= 10 else f"{math.floor(10 * b / a) / 10:.1f}×"), f"{name}: {said} is {b / a}"); must(pair.startswith("winferos/"), f"{name}: {said} isn't WinferOS's")
    must(not re.search(r"shell_start|401×", "".join(re.findall(r'data-of\d*="[^"]*"', v)) + desc) , f"{name}: a multiple from the start of PowerShell")
    # Systems without agent results are named as such, below the bars of those that have some; nobody else is, and nowhere else.
    soon = {}
    for c_, s_, y_ in re.findall(r'<g class="soon" data-c="([^"]*)" data-s="([^"]*)" data-y="([^"]*)">', v): soon.setdefault(c_, []).append((s_, float(y_)))
    asks = [c_ for c_ in found if c_.startswith("agent_")]; missing = set(data) - AGENTS
    must(set(soon) == (set(asks) if missing else set()), f"{name}: \"Coming soon...\" in the charts {sorted(soon)}"); must(desc.count("Coming soon...") == len(asks) * len(missing) == sum(map(len, soon.values())), f"{name}: \"Coming soon...\" {desc.count('Coming soon...')} times")
    for c_, x in soon.items(): must({s_ for s_, _ in x} == missing and len(x) == len(missing) and min(y_ for _, y_ in x) > max(float(b["y"]) for b in found[c_]), f"{name}: the rows without results in {c_}")
    if kind == "main":
        for x in BESIDE: must(x not in flat, f"{name}: \"{x}\" is on it, which was to go")
        must(len(found) == 10, f"{name}: {len(found)} charts, not 10")
        for ch, bars in found.items(): must({b["data-k"].split("/")[0] for b in bars} == (AGENTS if ch.startswith("agent_") else set(data)), f"{name}: {ch} doesn't show every system that was measured")
    if kind == "all": must({b["data-k"] for x in found.values() for b in x} == every and "×" not in desc, f"{name}: not every measurement is on it, or there's a multiple")
must({re.sub(r"-(wide|square|tall)-(dark|light)\.svg$", "", os.path.basename(p)) for p in cards} == {"card", *(f"card-{k}" for k in NEEDS if k)} and len(cards) == 34, "a card is missing")
for p in cards: must(f"`{os.path.basename(p)[:-3]}png`" in ads, f"{os.path.basename(p)} isn't in ADVERTISING.md")
must(page.count("<figure>") == len(NEEDS), "not every card is on the page")
# The web versions are of these pictures, and each text has every value that's on its charts.
if os.path.isdir(f"{OUT}/web"):
    made = {x["id"]: x for x in json.load(open(f"{OUT}/web/manifest.json"))["pictures"]}; must(list(made) == [x["id"] for x in pictures], "web: other pictures"); files = {"manifest.json"}
    for x in pictures:
        y = made[x["id"]]; must(y["alt"] == x["alt"] and y["caption"] == x["caption"] and y.get("note") == x.get("note") and list(y["shapes"]) == x["shapes"], f"web: {x['id']} has other texts: run web.py again")
        for shape, z in y["shapes"].items():
            for mode in ("dark", "light"):
                svg, webp = f"{OUT}/web/{z[mode]['svg']['file']}", f"{OUT}/web/{z[mode]['webp']['file']}"; files.add(os.path.basename(webp)); v = cards[f"{OUT}/{x['file']}-{shape}-{mode}.svg"]
                must(open(svg).read() == v and hashlib.sha256(v.encode()).hexdigest()[:16] == z[mode]["svg"]["sha256"], f"web: {os.path.basename(svg)} is old: run web.py again"); b = open(webp, "rb").read(); size = tuple(int(n) for n in re.search(r'width="(\d+)" height="(\d+)"', v).groups())
                at = b.find(b"\x9d\x01\x2a"); real = tuple(int.from_bytes(b[at + k:at + k + 2], "little") & 0x3FFF for k in (3, 5)); must((z["width"], z["height"]) == size and real == tuple(2 * n for n in size) == (z[mode]["webp"]["width"], z[mode]["webp"]["height"]) and len(b) == z[mode]["webp"]["bytes"], f"web: the size of {os.path.basename(webp)}: {real}")
                if x["id"] != "all":
                    for t in re.findall(r'<rect class="bar"[^>]*data-t="([^"]*)"', v): must(t in x["alt"]["en"], f"web: {t} isn't in the alt text of {x['id']}")
        must(("coming soon" in x["alt"]["en"]) == ("Coming soon" in cards[f"{OUT}/{x['file']}-{x['shapes'][0]}-dark.svg"]), f"web: \"coming soon\" in the alt text of {x['id']}")
    must(set(os.listdir(f"{OUT}/web")) == files, "web: files that aren't in the manifest")
# 5. Nothing private, and nothing measured in a way that the rules forbid.
import getpass, socket
words = [getpass.getuser(), socket.gethostname().split(".")[0], os.path.expanduser("~")]
for p in [ADS, *glob.glob(f"{OUT}/*.html"), *glob.glob(f"{OUT}/*.json"), *glob.glob(f"{OUT}/web/*.json"), *glob.glob(f"{OUT}/*.svg"), *glob.glob(f"{IN}/*.json"), *glob.glob(f"{IN}/set-aside/*.json")]:
    text = re.sub(r"base64,[A-Za-z0-9+/=]+", "", open(p).read()); text = re.sub(r'd="[^"]*"', "", text); name = os.path.basename(p)
    text = text.replace("RickyDane/WinferOS", "")
    for w in words: must(len(w) < 3 or not re.search(rf"(?<![A-Za-z]){re.escape(w)}(?![A-Za-z])", text, re.I), f"{name} has a private name in it")
    must(not re.search(r"/(Users|home)/\w|[\w.]+@[\w-]+\.\w+|(?<![\d.])(?:10|127|172|192)\.\d{1,3}\.\d{1,3}\.\d{1,3}(?![\d.])", re.sub(r"pnpm@[\d.]+", "", text)), f"{name} has a path, an address or an email in it")
trial = any(d.get("trial") for d in data.values())
must(not trial or len(ARGS) > 1, "these are trial results")
if not trial:
    for s, d in data.items():
        must(len(d["rounds"]) >= 2, f"{s}: fewer than two rounds")
        must(len({(r.get("release"), r["facts"].get("winferos"), r["facts"]["os"], r["computer"].get("cpu")) for r in d["rounds"]}) == 1, f"{s}: the rounds ran on different versions or computers")
        for r in d["rounds"]:
            n = f"{s}, round {r['round']}"
            if r.get("hands_not_checked"):
                for where, text in (("the page", html.unescape(page)), ("ADVERTISING.md", ads)): must("check was switched off" in text and r["hands_not_checked"].rstrip(".") in text, f"{n}: {where} doesn't say that keyboard and mouse weren't checked, and why")
            if s == "windows": must(r["session"]["calm"]["calm"] and not r["session"]["others"] and not r["session"]["others_after"], f"{n}: Windows wasn't calm, or a program was open")
            must(not r["other_vms"] and not r["other_vms_after"], f"{n}: another VM was running"); must(r["before"].get("power", "mains") == "mains", f"{n}: on battery")
            for t, x in r["tests"].items(): 
                must(x.get("in_use") is False or x.get("in_use") is None and bool(r.get("hands_not_checked")), f"{n}: somebody used the computer during {t}, or nobody checked and nothing says why"); must(x.get("quiet") is True and x["idle_before"] >= 85, f"{n}: the computer wasn't quiet before {t}: {x.get('not_quiet')}"); must(not x.get("disturbed"), f"{n}: something else was running during {t}: {x.get('disturbed')}")
if "-v" in sys.argv: print("numbers looked at:", counted)
print(f"{good} checks passed" + (f", {len(bad)} failed:\n  " + "\n  ".join(bad) if bad else "")); sys.exit(bool(bad))
