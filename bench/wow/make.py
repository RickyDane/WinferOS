#!/usr/bin/env python3
"""Makes everything that's for showing from the results: make.py [results folder] [out folder]

  card-<wide|square>-<dark|light>.svg and .png, the same for card-main-<tall|wide>-<dark|light> (the one to post if it's only one),
  card-<agents|windows|everyday|machines|overview|five>-..., card-all-tall-<dark|light>,
  index.html, claims.json, and ADVERTISING.md. What's on the cards is in cards.py.
Don't edit those: change the words in claims.py or here and run it again. check.py tests them against the results. PNGs need macOS's
sips or rsvg-convert."""
import base64, concurrent.futures, glob, html, json, os, re, shutil, subprocess, sys
import cards, claims as C, stats, web

HERE = os.path.dirname(os.path.abspath(__file__))
IN = sys.argv[1] if len(sys.argv) > 1 else f"{HERE}/results"
OUT = sys.argv[2] if len(sys.argv) > 2 else f"{HERE}/share"
ADS = f"{HERE}/../../ADVERTISING.md" if len(sys.argv) < 3 else f"{OUT}/ADVERTISING.md"
data = stats.load(IN)
NOTES = json.load(open(f"{IN}/notes.json")) if os.path.exists(f"{IN}/notes.json") else {}
C.NOTES.update(NOTES)
if "winferos" not in data or len(data) < 2: sys.exit(f"{IN} needs WinferOS and at least one other system")
TRIAL = any(d.get("trial") for d in data.values())
if TRIAL and len(sys.argv) < 3: sys.exit("these are trial results; give an out folder if you only want to see how it looks")
if not TRIAL and stats.unsound(data): sys.exit("not made, as some tests weren't measured on a quiet computer:\n  " + "\n  ".join(stats.unsound(data)))
os.makedirs(OUT, exist_ok=True)
M, LABEL, TABLE, CLAIMS = C.machine(data), stats.LABEL, C.speed(data), C.claims(data)
SYSTEMS = [s for s in stats.SYSTEMS if s in data]
LAST, HANDS = stats.windows_last(data), stats.hands_said(data)
def aside():
    """Rounds that were begun and set aside: said openly, with their numbers, and whether they count."""
    for sy in SYSTEMS:
        for a in data[sy].get("aside", []):
            said = lambda tests: "; ".join(f"{TEST[t]['title']} ({', '.join(stats.seconds(x['s']) for x in v['samples'])})" for t, y in tests.items() for v in y["variants"].values())
            yield (f"A first round of {LABEL[sy]} was broken off and set aside, and the round was measured again. The reason written down then: \"{a['why'].rstrip('.')}\". {NOTES.get('set_aside', {}).get(sy, '')} "
                   + (f"Counted from it: {said(a['counted'])}." if a["counted"] else f"Not counted: {said(a['tests']) or 'nothing was finished'}.")).replace("  ", " ")
TEST = {t["id"]: t for t in stats.TESTS}
logo = base64.b64encode(open(f"{HERE}/assets/logo-winferos.png", "rb").read()).decode()


# --- Cards ---

# What's on the card: worktrees and the two biggest of the others that are clearly better than macOS (or what else was measured). Not where
# another system shown is as good: that wouldn't be a gain of WinferOS, but of Linux.
SHOWN = [("worktree_npm", "New npm worktree, ready to test (others: npm ci)", "npm ci"), ("check", "Check a change (others: pnpm test, all tests)", "pnpm test"), ("search", "Search node_modules, built-in tools", "grep"), ("worktree_five", "Five npm worktrees (others: npm ci)", "npm ci")]
VERSUS = {i: v for i, _, v in SHOWN}
FOE = next(s for s in C.ORDER if s in data)
ahead = lambda i: all(TABLE[i, s]["clear"] and TABLE[i, s]["times"] > 1 for s in SYSTEMS[1:] if (i, s) in TABLE)
picked = [(i, t) for i, t, _ in SHOWN if (i, FOE) in TABLE and C.sound(TABLE[i, FOE]) and TABLE[i, FOE]["times"] >= 2 and ahead(i)]
picked = picked[:1] + sorted(picked[1:], key=lambda p: -TABLE[p[0], FOE]["times"])[:2]
DRAW = cards.Cards(data, TABLE, logo, TRIAL, NOTES)
beside = DRAW.beside
if not picked: sys.exit(f"nothing is clearly faster than {LABEL[FOE]}: no card")

def png(svg, out):
    """The main one has twice the pixels, as its text would be soft on a phone otherwise."""
    if "card-main" in svg:
        t = re.sub(r'width="(\d+)" height="(\d+)"', lambda m: f'width="{2 * int(m[1])}" height="{2 * int(m[2])}"', open(svg).read(), count=1); svg = out[:-3] + "2x.svg"; open(svg, "w").write(t)
    if shutil.which("sips"): r = subprocess.run(["sips", "-s", "format", "png", svg, "--out", out], capture_output=True)
    elif shutil.which("rsvg-convert"): r = subprocess.run(["rsvg-convert", svg, "-o", out], capture_output=True)
    else: return print("no sips or rsvg-convert: no PNG")
    if r.returncode: sys.exit(r.stderr.decode())
    if svg.endswith(".2x.svg"): os.remove(svg)


drawn = {}
FULL = all(s in data for s in stats.SYSTEMS)   # all cards but the first need all four systems
for mode in ("dark", "light"):
    if FULL:
        for shape in ("tall", "wide"): drawn[f"card-main-{shape}-{mode}"] = DRAW.main(shape, mode)
    for shape in ("wide", "square"): drawn[f"card-{shape}-{mode}"] = DRAW.headline(shape, mode, picked, FOE, VERSUS)
SPECS = DRAW.specs() if FULL else []
for mode in ("dark", "light"):
    for s in SPECS:
        for shape in ("wide", "square"): drawn[f"card-{s['id']}-{shape}-{mode}"] = DRAW.card(s, shape, mode)
    if FULL: drawn[f"card-all-tall-{mode}"] = DRAW.everything(mode)
wrong = [x for p, _ in drawn.values() for x in p.wrong()]
if wrong: print("can't be read well:\n  " + "\n  ".join(wrong)); BAD = True
else: BAD = False
for p in glob.glob(f"{OUT}/card-*"): os.remove(p)
for name, (_, svg) in drawn.items(): open(f"{OUT}/{name}.svg", "w").write(svg)
with concurrent.futures.ThreadPoolExecutor(4) as pool: list(pool.map(lambda n: png(f"{OUT}/{n}.svg", f"{OUT}/{n}.png"), drawn))
if BAD: sys.exit(1)


# --- What doesn't hold up, from the same numbers ---

def weak():
    """Ties, losses, and gains that are gone with another way of doing it."""
    lost, tied = [], []
    for (id_, s), t in TABLE.items():
        a, b = stats.seconds(t["ours"]["median"]), stats.seconds(t["theirs"]["median"])
        if t["clear"] and t["times"] < 1: lost.append((id_, s, f"{LABEL[s]} is {stats.times(1 / t['times'])}× faster: {b} against {a}"))
        elif not t["clear"]: tied.append((id_, s, f"about the same: {a} against {b} on {LABEL[s]}"))
    return lost, tied


def others(id_):
    """The other ways that were measured on each system."""
    r = []
    for s in SYSTEMS:
        usual = stats.cell(s, data[s], id_)
        r += [x for x in stats.variants(s, data[s], id_) if usual and x["variant"] != usual["variant"]]
    return r


apart = [(t["id"], s, x) for t in stats.TESTS for s in SYSTEMS for x in [stats.cell(s, data[s], t["id"])] if x and not x["rounds_agree"]]
skipped = [(TEST[i]["title"], LABEL[s], x["skipped"]) for s in SYSTEMS for r in data[s]["rounds"] for i, x in r["tests"].items() if x.get("skipped")]
skipped = list({k[:2]: k for k in skipped}.values())


def never():
    """What not to claim, and why. The numbers come from the same results."""
    lost, tied = weak(); out = []
    even = {}
    for id_, s, text in tied: even.setdefault(id_, []).append(f"{LABEL[s]}")
    if even: out.append(("Ties", "; ".join(f"{TEST[i]['title']} (about the same as on {', '.join(s)})" for i, s in even.items()) + "."))
    cell = lambda sy, t: stats.cell(sy, data[sy], t) if sy in data else None
    w = cell("winferos", "worktree_npm")
    if w: out.append(("\"Nobody else can do this\" about worktrees", "Copying node_modules by hand is fast, too, and on Linux as fast. The gain is over npm ci, and that it happens by itself."))
    if cell("windows", "worktree_npm") and w:
        k, x = (stats.compare(w, cell("windows", "worktree_npm")), stats.compare(w, stats.cell("windows", data["windows"], "worktree_npm", "copy")))
        out.append((f"\"{stats.times(k['times'])}× faster than Windows\" for worktrees", f"True against npm ci, but robocopy does it in {stats.seconds(stats.cell('windows', data['windows'], 'worktree_npm', 'copy')['median'])}, which makes it {stats.times(x['times'])}×. Windows also ran in another VM program, with Defender on."))
    a, b = cell("winferos", "worktree_python"), stats.cell("winferos", data["winferos"], "worktree_python", "install")
    if a and b and b["median"] < a["median"]: out.append(("\"Python worktrees are faster, too\"", f"Filling one by itself takes {stats.seconds(a['median'])} on WinferOS, and a plain uv sync on the same WinferOS {stats.seconds(b['median'])}. Debian is faster with both."))
    if cell("winferos", "check"): out.append(("\"winfer-check saves N times the tokens\"", "Only the characters it prints were counted, and only with all checks passing. No agent run has shown what that saves."))
    if cell("winferos", "check"): out.append(("winfer-check \"runs all tests\"", "It runs those related to the change."))
    if cell("winferos", "search_rg"): out.append(("\"Search is N times faster\" without \"built-in\"", f"With ripgrep it's {C.ripgrep(data)[0]}."))
    a, b = cell("winferos", "shell_start"), cell("windows", "shell_start")
    if a and b: out.append((f"\"Starts a shell {stats.times(stats.compare(a, b)['times'])}× faster than Windows\"", f"bash and PowerShell are two different programs ({stats.seconds(a['median'])} and {stats.seconds(b['median'])}). It only matters because an agent starts one for each command."))
    a, b = cell("winferos", "copy"), cell("debian", "copy")
    if a and b: out.append(("\"Copies files faster\"", f"Than macOS and Windows, yes, but a plain Debian takes {stats.seconds(b['median'])} against {stats.seconds(a['median'])}. That's Linux, not WinferOS."))
    fp = {s: stats.footprint(data[s], "memory_used_mb") for s in ("winferos", "debian") if s in data}
    if len(fp) == 2 and all(fp.values()): out.append(("\"Takes less memory\"", f"Right after the setup {fp['winferos']['median']:.0f} MB are in use on WinferOS and {fp['debian']['median']:.0f} MB on Debian, which has no winferd running."))
    for id_, s, x in apart: out.append((f"{TEST[id_]['title']} on {LABEL[s]}, as an exact number", "The rounds don't agree: " + ", ".join(stats.seconds(v) for v in x["round_medians"]) + f". {NOTES.get('apart', {}).get(f'{id_}/{s}', '')}".rstrip(". ") + ". No claim is made from it."))
    out += [("Agent numbers for a newer version than 2.2", "The 71 tasks ran on WinferOS 2.2, on other hardware than the Mac. They weren't repeated since."),
            ("Fewer tokens from better file lookup", "The newer winfer-context finds the right files more often, but nobody has measured with live agents what that saves."),
            ("\"Agents run commands faster\"", "In the agent benchmark the median shell call took longer on WinferOS (141 ms against 94 ms). There were fewer of them."),
            ("The 1 GB kill test, 12,000 connections, minified files, dead networks", "Real fixes, but rare cases, and measured against older WinferOS versions only."),
            ("\"Compiles faster\"", "macOS on the bare computer was 1.8 to 3.2 times faster at compiling in the earlier comparison. Nothing newer was measured.")]
    return out


NEVER = never()

# --- ADVERTISING.md ---

sizes = f"{M['cpu']}, {M['cores']} cores, {M['memory']} GB"
ads = [f"# Claims for WinferOS", "",
       "<!-- Made by bench/wow/make.py from bench/wow/results/*.json and bench/results.csv. Don't edit: run it again. bench/wow/check.py tests it. -->", "",
       *(["**TRIAL DATA. NOT FOR USE.**", ""] if TRIAL else []),
       f"{len(CLAIMS)} claims, ranked by effect. Say what's under \"In fairness\" wherever there's room for more than one sentence, and print the footnote with each. Every number is a median of real runs; \"times faster\" is rounded down.", "",
       f"- **Computer:** {sizes}" + (", the same one for all systems, except in the agent benchmark (Claude Code, WinferOS 2.2)." if M["same"] else " for WinferOS. Not all systems ran on it: no pure comparison of systems."),
       *[f"- **{LABEL[s]}:** {d['rounds'][0]['facts']['os']}" + (f", release {d['rounds'][0].get('release')}" if d["rounds"][0].get("release") else "") + f", {'in a VM (' + d['rounds'][0]['vm']['program'] + ')' if 'vm' in d['rounds'][0] else 'natively'}, {d['rounds'][0]['facts']['cpus']} CPUs, {d['rounds'][0]['facts']['memory_gb']} GB, {d['rounds'][0]['facts']['filesystem']}, Node {d['rounds'][0]['facts']['tools']['node']['version']}, {d['rounds'][0]['facts']['tools']['rg']['version'].split(' (')[0]}, {d['rounds'][0]['facts']['tools']['git']['version']}; rounds: {len(d['rounds'])}" + ({True: "; Microsoft Defender's real-time protection on", False: "; Microsoft Defender's real-time protection off"}.get(d["rounds"][0]["facts"].get("defender_real_time"), "")) for s, d in data.items()],
       f"- **This WinferOS** is a build of the main branch ({M['version']}), newer than the last release. `bench/wow.sh all` measures the newest pre-release unless it gets this image with `--image`.",
       "- **Rounds:** one system at a time, in turns with the order reversed each time" + (". Windows was the exception: all of its rounds were measured last, after the other systems" if LAST else "") + ("." if TRIAL else ", and no other VM running."),
       *([f"- **Keyboard and mouse:** {HANDS}"] if HANDS else []), *[f"- **Set aside:** {t}" for t in aside()], *[f"- **The run:** {t}" for t in NOTES.get("run", [])], ""]
for i, c in enumerate(CLAIMS, 1):
    ads += [f"## {i}. {c['en']}", "", f"> {c['de']}", "", "| | |", "| --- | --- |", f"| Number | " + (f"**{c['times']}×**" if "times" in c else f"**−{c['percent']}%**") + f": {c['ours']} against {c['theirs']} |", f"| **In fairness** | {c['fair_en']} |", f"| **Zur Fairness** | {c['fair_de']} |",
            *([f"| 95% interval | {c['interval'][0]}× to {c['interval'][1]}× |"] if c["interval"] else []), f"| Compared with | {LABEL[c['foe']]}: `{c['commands'][1]}` |", f"| WinferOS does | `{c['commands'][0]}` |",
            *([f"| Also | " + "; ".join(f"{x['times']}× against {LABEL[x['foe']]} ({x['theirs']}, {x['n']} runs, same commands as in the comparison above{', in Parallels, Defender on' if x['foe'] == 'windows' and data['windows']['rounds'][0]['facts'].get('defender_real_time') else ''})" for x in c["also"]) + " |"] if c["also"] else []),
            *([f"| Don't name | {', '.join(c['not'])}: the gain there is small, unclear or none |"] if c["not"] else []),
            f"| Footnote | {c['note_en']} |", f"| Fußnote | {c['note_de']} |", f"| Reproduce | `{c['reproduce']}` |" if c["reproduce"].startswith("bench") else f"| Reproduce | {c['reproduce']} |", ""]
LOST = C.losses(data)
ads += ["## Where WinferOS loses", "", "| What | WinferOS | Faster there |", "| --- | --- | --- |", *[f"| {w} | {a} | {LABEL[s]}: {b}, {t}× as fast{'' if clear else ' (a small lead or few runs)'} |" for w, s, a, b, t, clear in LOST], ""]
ads += ["## Don't claim this", "", *[f"- **{a}.** {b}" for a, b in NEVER], ""]
if SPECS:
    where = os.path.relpath(OUT, os.path.dirname(os.path.abspath(ADS))) if len(sys.argv) < 3 else "bench/wow/share"
    A, S = DRAW.main_panels()
    SHOTS = [("card-main", "The main one", [f"{q['big']} {q['title']}, WinferOS 2.2 on a cloud server against macOS on an M1 Pro" for q in A] + [f"{q['big']} {q['title']}, against macOS; {q['note'].rstrip('.')}" for q in S], "tall")] + [("card", "Worktrees", [f"{stats.times(TABLE[i, FOE]['times'])}× {t}, vs {VERSUS[i]} on {LABEL[FOE]}" for i, t in picked], "wide")] + [(f"card-{s['id']}", s["name"], [f"{q['big']} {q['title']}" + (f", {q['vs']}" if q["vs"] else f" ({q['line']})" if q["line"] else ", WinferOS 2.2 on a cloud server against macOS on an M1 Pro") + (f"; {q['more']}" if q["more"] else "") for q in s["panels"]], "wide") for s in SPECS] + [("card-all", "All measurements", ["All 20 tests with every way of doing them, without multiples"], "tall")]
    ads += ["## Cards", "", "Each has its comparison and the fairer numbers printed on it, and all but the main one their footnote. Bars go from fastest to slowest. Each comes dark and light, as `-wide-` (1200 × 675) and `-square-` (1080 × 1080); all measurements are one tall picture. If you post only one, post the main one: `-tall-` (4:5, 2160 × 2700) for feeds, `-wide-` (3200 × 1800) for everything else. The PNGs aren't in the repository, as they are large: `bench/wow/make.py` makes them in `bench/wow/share/` on a Mac. The SVGs are there under the same names, and WebP versions in `bench/wow/share/web/`.", ""]
    for f, name, on, shape in SHOTS: ads += [f"### {name}", "", f"![{name}]({where}/web/winferos-{'worktrees' if f == 'card' else f[5:]}-{shape}-dark.webp)", "", *[f"- {x}" for x in on], "", *([f"How it was measured, to post beside it: {DRAW.main_foot()}", ""] if f == "card-main" else []), "Files: " + ", ".join(f"`{f}-{sh}-{mo}.png`" for sh in (("tall", "wide") if f == "card-main" else ("wide", "square") if shape == "wide" else ("tall",)) for mo in ("dark", "light")), ""]
open(ADS, "w").write("\n".join(ads))
if SPECS: json.dump(web.texts(DRAW, SPECS, picked, [(i, TEST[i]["title"]) for i in ("worktree_npm", "worktree_five", "search", "check", "git_status")]), open(f"{OUT}/pictures.json", "w"), indent=1, ensure_ascii=False)   # for web.py
json.dump({"trial": TRIAL, "claims": CLAIMS}, open(f"{OUT}/claims.json", "w"), indent=1, ensure_ascii=False)

# --- The page ---

e = html.escape
font = base64.b64encode(open(f"{HERE}/assets/Geist.ttf", "rb").read()).decode()


def chart(id_):
    t = TEST[id_]; cells = [x for s in SYSTEMS for x in [stats.cell(s, data[s], id_)] if x]
    if len(cells) < 2 or cells[0]["system"] != "winferos": return ""
    us = cells[0]; cells.sort(key=lambda x: x["median"]); hand = sorted(others(id_), key=lambda x: x["median"]); longest = max(x["median"] for x in cells + hand)
    def row(x, other=False):
        s = x["system"]; gap = ""
        if s != "winferos":
            k = stats.compare(us, x)
            gap = "another program" if id_ == "shell_start" and s == "windows" else "rounds don't agree" if not k["rounds_agree"] else "about the same" if not k["clear"] else f"WinferOS {stats.times(k['times'])}× faster" if k["times"] > 1 else f"{LABEL[s]} {stats.times(1 / k['times'])}× faster"
        tip = f"{x['command']} — {x['n']} runs, {stats.seconds(x['min'])} to {stats.seconds(x['max'])}; rounds: {', '.join(stats.seconds(v) for v in x['round_medians'])}"
        name = LABEL[s] + (f" <small>{e(x['command'])}</small>" if other else "")
        return f'<div class="row{" us" if s == "winferos" and not other else ""}{" other" if other else ""}" tabindex="0" data-c="{id_}{"-other" if other else ""}" data-k="{s}/{id_}/{x["variant"]}/s" data-t="{stats.seconds(x["median"])}" data-tip="{e(tip)}"><span class="who">{name}</span><span class="track"><i style="width:{max(.4, 100 * x["median"] / longest):.2f}%"></i></span><b>{stats.seconds(x["median"])}</b><em class="{"win" if gap.startswith("WinferOS") else ""}">{gap}</em></div>'
    more = f'<details><summary>Other ways to do it</summary>{"".join(row(x, True) for x in hand)}</details>' if hand else ""
    what = t["what"] + (": " + ", ".join(f"{data[s]['rounds'][0]['facts']['tools']['rg']['version'].split()[1]} on {LABEL[s]}" for s in SYSTEMS) if id_ == "search_rg" else "")
    return f'<section class="chart" id="{id_}"><h3>{e(t["title"])}</h3><p>{e(what)}</p>{"".join(row(x) for x in cells)}{f'<p class="fair"><b>In fairness:</b> {e(FAIR[id_])}</p>' if id_ in FAIR else ""}{more}</section>'


def table():
    rows = []
    for t in stats.TESTS:
        for s in SYSTEMS:
            for x in stats.variants(s, data[s], t["id"]):
                rows.append(f"<tr><td>{e(t['title'])}</td><td>{LABEL[s]}</td><td><code>{e(x['command'])}</code></td><td>{stats.seconds(x['median'])}</td><td>{stats.seconds(x['min'])} – {stats.seconds(x['max'])}</td><td>{x['n']}</td><td>{', '.join(stats.seconds(v) for v in x['round_medians'])}</td></tr>")
    return "<table><thead><tr><th>Test<th>System<th>Command<th>Median<th>Range<th>Runs<th>Each round</thead><tbody>" + "".join(rows) + "</tbody></table>"


lost, tied = weak()
waits = ["worktree_npm", "worktree_five", "worktree_pnpm", "check", "search", "git_status", "vm_ready", "vm_start"]
FAIR = {c["id"]: c["fair_en"] for c in CLAIMS}
rest = [t["id"] for t in stats.TESTS if t["id"] not in waits]
whole = lambda s: " ".join(x.replace(" ", "\u00a0") for x in s.replace(": ", ":\n", 1).replace(" · ", " ·\n").split("\n"))   # breaks only between systems
hero = "".join(f'<div class="stat"><b>{stats.times(TABLE[i, FOE]["times"])}×</b><span>{e(title)}</span><small class="vs">vs {VERSUS[i]} on {LABEL[FOE]}</small><small>{stats.seconds(TABLE[i, FOE]["ours"]["median"])} against {stats.seconds(TABLE[i, FOE]["theirs"]["median"])} on {LABEL[FOE]}</small><small class="also">{e(whole(beside(i)))}</small></div>' for i, title in picked)
g = C.agent()
agents = "".join(f'<div class="stat"><b>−{g[m]["less"]}%</b><span>{n}</span><small>{f(g[m]["winferos"])} against {f(g[m]["macos"])} per task</small></div>' for m, n, f in (("calls", "Tool calls", lambda v: f"{v:.1f}"), ("seconds", "Time", lambda v: f"{v:.1f} s"), ("tokens", "Tokens", lambda v: f"{v / 1000:.0f}k"), ("cost", "Cost at list prices", lambda v: f"{100 * v:.1f}¢")))
listed = " and ".join(filter(None, [", ".join(LABEL[s] for s in SYSTEMS[1:-1]), LABEL[SYSTEMS[-1]]]))
shielded = "windows" in data and data["windows"]["rounds"][0]["facts"].get("defender_real_time")
on_windows = f"<li>On Windows, times are taken inside PowerShell, without its start. Of PowerShell 7, Windows PowerShell 5.1 and the classic tools, the fastest counts. Microsoft Defender's real-time protection was {'on, as on a normal PC' if shielded else 'not on'}. WinferOS and Debian ran in Apple's virtualization framework, Windows in Parallels.</li>" if "windows" in data else ""
setup = "".join(f"<tr><td>{LABEL[s]}</td><td>{e(d['rounds'][0]['facts']['os'])}</td><td>{'VM, ' + e(d['rounds'][0]['vm']['program']) if 'vm' in d['rounds'][0] else 'natively'}</td><td>{d['rounds'][0]['facts']['cpus']} CPUs, {d['rounds'][0]['facts']['memory_gb']} GB</td><td>{e(d['rounds'][0]['facts']['filesystem'])}</td><td>{e('; '.join(k + ' ' + (v['version'] or '?').replace('git version ', '').replace('ripgrep ', '').replace('uv ', '') + ('' if v['runs'] == 'native' else ' (' + v['runs'] + ')') for k, v in d['rounds'][0]['facts']['tools'].items() if k in ('git', 'node', 'rg', 'uv', 'shell', 'shell 5.1')))}</td><td>{', '.join(r['started'][:16].replace('T', ' ') for r in d['rounds'])}</td></tr>" for s, d in data.items())
def shot(f, name, on, shape):
    svg = base64.b64encode(open(f"{OUT}/{f}-{shape}-dark.svg", "rb").read()).decode()
    return f'<figure><a href="{f}-{shape}-dark.svg"><img loading="lazy" src="data:image/svg+xml;base64,{svg}" alt="{e(name + ": " + "; ".join(on))}"></a><figcaption>{e(name)}</figcaption></figure>'
shots = '<h2>Pictures to share</h2><p>Fastest first in each. Click one for the full size.</p><div class="shots">' + "".join(shot(*x) for x in SHOTS) + "</div>" if SPECS else ""
fp = [(s, {k: stats.footprint(data[s], k) for k in ("disk_mb", "packages", "memory_used_mb")}) for s in ("winferos", "debian") if s in data]
foot_rows = "".join(f"<tr><td>{LABEL[s]}</td>" + "".join(f"<td>{v['median']:.0f}{u}</td>" for v, u in ((x['disk_mb'], ' MB'), (x['packages'], ''), (x['memory_used_mb'], ' MB'))) + "</tr>" for s, x in fp if all(x.values()))
page = f"""<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>WinferOS, measured</title><meta name="description" content="WinferOS against {', '.join(LABEL[s] for s in SYSTEMS[1:])}, measured">
<style>@font-face{{font-family:Geist;src:url(data:font/ttf;base64,{font});font-weight:100 900}}
:root{{--bg:#f7f7ff;--ink:#12122b;--soft:#54567a;--line:#dfe1f5;--pane:#fff;--us:#5357ea;--them:#b9bdd9;--win:#4a45dd}}
@media(prefers-color-scheme:dark){{:root:not([data-theme=light]){{--bg:#0c0c16;--ink:#f2f2ff;--soft:#a6a9cc;--line:#26284a;--pane:#15162a;--us:#8f99ff;--them:#4b4f7c;--win:#b4bcff}}}}
:root[data-theme=dark]{{--bg:#0c0c16;--ink:#f2f2ff;--soft:#a6a9cc;--line:#26284a;--pane:#15162a;--us:#8f99ff;--them:#4b4f7c;--win:#b4bcff}}
*{{box-sizing:border-box;margin:0}}body{{font:450 17px/1.5 Geist,system-ui,sans-serif;color:var(--ink);background:var(--bg)}}a{{color:inherit}}
header{{color:#fff;background:linear-gradient(135deg,#6470fb,#5357ea 50%,#3a2db0);padding:56px max(24px,calc(50vw - 540px)) 64px}}.brand{{display:flex;gap:12px;align-items:center;font-weight:600;font-size:24px;letter-spacing:-.02em}}.brand img{{width:48px}}
h1{{font-size:clamp(44px,8vw,92px);line-height:.98;letter-spacing:-.045em;margin:56px 0 24px}}header p{{max-width:620px;font-size:20px}}
main{{max-width:1128px;margin:auto;padding:24px}}h2{{font-size:34px;letter-spacing:-.03em;line-height:1.1;margin:72px 0 12px}}h2+p{{color:var(--soft);max-width:720px;margin-bottom:28px}}
.stats{{display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:16px;margin-top:40px}}.stat{{border-radius:28px;padding:26px;background:linear-gradient(#1a1b31,#0c0c16);color:#fff}}.stat b{{display:block;font-size:64px;line-height:1;letter-spacing:-.05em;color:#b4bcff}}.stat span{{display:block;font-weight:600;margin:14px 0 2px}}.stat small{{color:#c9ceff;font-size:14px}}
.grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,500px),1fr));gap:16px}}.chart{{background:var(--pane);border:1px solid var(--line);border-radius:24px;padding:24px}}h3{{font-size:19px;letter-spacing:-.015em}}.chart p{{color:var(--soft);font-size:14px;margin-bottom:14px}}
.row{{display:grid;grid-template-columns:92px 1fr 62px 148px;gap:10px;align-items:center;font-size:14px;padding:5px 0;border-radius:6px;outline-offset:2px}}.row b{{font-variant-numeric:tabular-nums;font-weight:600;white-space:nowrap}}.row em{{font-style:normal;color:var(--soft);font-size:13px}}.fair{{border-left:3px solid var(--us);padding:2px 0 2px 12px;margin:14px 0 0!important;color:var(--ink)!important}}.stat small.also{{display:block;margin-top:10px;font-size:13px;line-height:1.45}}.stat small.vs{{display:block;color:#fff;font-weight:600}}.row em.win{{color:var(--win);font-weight:600}}.track i{{display:block;height:14px;border-radius:0 4px 4px 0;background:var(--them)}}.us .who,.us b{{font-weight:700}}.us i{{background:var(--us)}}.row:hover i{{filter:brightness(1.12)}}
.other{{grid-template-columns:210px 1fr 62px 148px}}.other small{{display:block;color:var(--soft);font-size:12px;line-height:1.3}}.other i{{opacity:.75}}details{{margin-top:10px;font-size:14px}}summary{{cursor:pointer;color:var(--soft)}}
.shots{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,500px),1fr));gap:20px 16px}}figure{{min-width:0}}figure:last-child{{grid-column:1/-1}}figure a{{display:block;overflow-x:auto;border-radius:16px}}figure img{{display:block;width:100%}}figcaption{{color:var(--soft);font-size:14px;margin-top:6px}}
.wrap{{overflow-x:auto;background:var(--pane);border:1px solid var(--line);border-radius:20px;padding:8px 16px}}table{{border-collapse:collapse;width:100%;font-size:13.5px}}th,td{{text-align:left;padding:8px 10px 8px 0;border-bottom:1px solid var(--line);vertical-align:top;font-variant-numeric:tabular-nums}}tr:last-child td{{border:0}}code{{font-size:12px}}ul{{padding-left:20px}}li{{margin:8px 0}}
#tip{{position:fixed;z-index:9;max-width:340px;background:#12122b;color:#fff;font-size:13px;line-height:1.4;padding:9px 12px;border-radius:10px;pointer-events:none;opacity:0;transition:opacity .1s}}.trial{{background:#d92d2d;color:#fff;text-align:center;font-weight:700;padding:12px}}footer{{color:var(--soft);font-size:14px;margin:64px 0 40px}}
@media(max-width:640px){{.row,.other{{grid-template-columns:84px 1fr 60px}}.row em{{grid-column:2/4;margin-top:-4px}}.row em:empty{{display:none}}.stat b{{font-size:54px}}figure img{{width:760px}}}}</style>
{'<div class="trial">TRIAL DATA, NOT FOR SHOWING</div>' if TRIAL else ''}<header><div class="brand"><img src="data:image/png;base64,{logo}" alt="">WinferOS</div><h1>Your agents<br>wait less.</h1><p>WinferOS is an operating system made for coding agents. Here is what that changes in the things they wait for every day, measured against {listed}{' on the same computer' if M['same'] else ''}.</p><div class="stats">{hero}</div></header>
<main><h2>What agents wait for</h2><p>Shorter is better. Each bar is the median of all runs; point at it for the command, the range and each round.</p><div class="grid">{"".join(chart(i) for i in waits)}</div>
<h2>With an agent at work</h2><p>Claude Code did the same {g['tasks']} tasks three times on macOS and on WinferOS 2.2, {g['pair']} runs in all. {g['passed']['winferos']} of {g['runs']['winferos']} passed on WinferOS, {g['passed']['macos']} of {g['runs']['macos']} on macOS. This one ran on two different computers, a cloud server and a MacBook Pro (M1 Pro), and wasn't repeated with the version above.</p><div class="stats">{agents}</div>
{shots}<h2>Where WinferOS loses</h2><p>It doesn't make programs compute faster. macOS, with all cores and no VM, wins wherever the same command has to work hard, and a plain Debian is ahead in some small things.</p><div class="wrap"><table><thead><tr><th>What<th>WinferOS<th>Faster there</thead><tbody>{"".join(f"<tr><td>{e(w)}</td><td>{a}</td><td>{LABEL[s]}: {b}, {t}× as fast{'' if clear else ' (a small lead or few runs)'}</td></tr>" for w, s, a, b, t, clear in LOST)}</tbody></table></div>
<h2>Everything else that was measured</h2><p>No claims are made from these: small times, ties, losses, or rounds that don't agree.</p><div class="grid">{"".join(chart(i) for i in rest)}</div>
{f'<h2>How big it is</h2><p>Right after the setup, with Claude Code and Codex on it.</p><div class="wrap"><table><thead><tr><th>System<th>Disk used<th>Packages<th>Memory in use</thead><tbody>{foot_rows}</tbody></table></div>' if foot_rows else ''}
<h2>What these numbers don't say</h2><ul>{"".join(f"<li><b>{e(a)}.</b> {e(b)}</li>" for a, b in NEVER)}</ul>
<h2>How it was measured</h2><p>One system at a time, with every other VM shut down, in turns with the order reversed each round, each test after one unmeasured run so that the files are in memory.{' <b>Windows was measured last:</b> all of its rounds came after those of the other systems, as Parallels kept a processor core busy once Windows had been ended, which would have slowed down whatever came next.' if LAST else ''} {'All systems ran on the same computer: ' + e(sizes) + '.' if M['same'] else 'The systems ran on different computers.'}</p><div class="wrap"><table><thead><tr><th>System<th>Version<th>Runs<th>Size<th>Files<th>Tools<th>Rounds started (UTC)</thead><tbody>{setup}</tbody></table></div>
<ul><li>On macOS the work runs on all cores, without a VM. That helps macOS.</li><li>WinferOS is a build of its main branch, newer than the last release. It uses XFS and a kernel with 16 KB memory pages; Debian's cloud image uses ext4 and 4 KB. That belongs to what WinferOS is.</li><li>"npm ci" found all packages in its cache. Nothing was downloaded in the worktree tests.</li><li>For two things Debian got help: apt fetches one file at a time, as it otherwise stood still for 30 s in most larger downloads, and the time it takes a person to look up and type the setup isn't counted.</li>{on_windows}{"".join(f"<li>{e(t)}</li>" for t in NOTES.get("run", []))}{f"<li>{e(HANDS)}</li>" if HANDS else ""}{"".join(f"<li>{e(t)}</li>" for t in aside())}{"".join(f"<li>Skipped: {e(a)} on {b}. {e(w[:160])}</li>" for a, b, w in skipped)}</ul>
<h2>Every measurement</h2><p>The raw results are in <code>bench/wow/results/</code>. Run it yourself with <code>bench/wow.sh</code>.</p><details><summary>Show the table</summary><div class="wrap">{table()}</div></details>
<footer>github.com/RickyDane/WinferOS · WinferOS {e(M['version'] or '')} · made from the results by bench/wow/make.py</footer></main><div id="tip" role="status"></div>
<script>const tip=document.getElementById('tip'),put=(r,x,y)=>{{tip.textContent=r.dataset.tip;tip.style.opacity=1;tip.style.left=Math.min(x+14,innerWidth-tip.offsetWidth-8)+'px';tip.style.top=(y+18+tip.offsetHeight>innerHeight?y-tip.offsetHeight-10:y+18)+'px'}},off=()=>tip.style.opacity=0;
document.querySelectorAll('.row').forEach(r=>{{r.onmousemove=e=>put(r,e.clientX,e.clientY);r.onmouseleave=off;r.onfocus=()=>{{const b=r.getBoundingClientRect();put(r,b.left,b.bottom-14)}};r.onblur=off}})</script></html>
"""
open(f"{OUT}/index.html", "w").write(page)
print(f"made {len(CLAIMS)} claims, {len(drawn)} pictures and the page in {os.path.relpath(OUT)}")
