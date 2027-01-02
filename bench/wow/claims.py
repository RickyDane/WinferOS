"""The claims for ADVERTISING.md, the cards and the page, worked out from results/*.json and bench/results.csv. Only the words are written
here; each number in them comes from a measurement. A claim whose gain isn't clear, or whose rounds disagree, doesn't come out."""
import collections, csv, json, math, os, re, statistics
import stats

HERE = os.path.dirname(os.path.abspath(__file__))
LABEL = stats.LABEL
# test: weight (how often somebody with agents waits for it), whom it's compared with first, headline and explanation, English and German.
# {a} ours, {b} theirs, {x} times, {foe} the other system.
WORDS = {
    "worktree_npm": (1.0, "A new npm worktree, ready to test, in {a}: WinferOS fills it from your main checkout. npm ci on {foe}: {b}.", "Ein neuer npm-Worktree, bereit zum Testen, in {a}: WinferOS füllt ihn aus deinem Haupt-Checkout. npm ci auf {foe}: {b}.",
                     "axios, 631 packages, 15,000 files. WinferOS copies the installed packages from a sibling checkout, sharing their data on disk; {foe} installs them with npm ci from a warm cache", "axios, 631 Pakete, 15.000 Dateien. WinferOS kopiert die installierten Pakete aus einem Nachbar-Checkout und teilt dabei die Daten auf der Platte; {foe} installiert sie mit npm ci aus warmem Cache"),
    "worktree_five": (1.0, "Five fresh npm worktrees, filled side by side, in {a}: WinferOS fills them from your main checkout. npm ci on {foe}: {b}.", "Fünf frische npm-Worktrees, nebeneinander gefüllt, in {a}: WinferOS füllt sie aus deinem Haupt-Checkout. npm ci auf {foe}: {b}.",
                      "five worktrees of axios, filled side by side: copied from a sibling checkout on WinferOS, npm ci from a warm cache on {foe}", "fünf Worktrees von axios, nebeneinander gefüllt: auf WinferOS aus einem Nachbar-Checkout kopiert, auf {foe} mit npm ci aus warmem Cache"),
    "worktree_pnpm": (.7, "A new pnpm worktree, ready to test, in {a}: WinferOS fills it from your main checkout. pnpm install on {foe}: {b}.", "Ein neuer pnpm-Worktree, bereit zum Testen, in {a}: WinferOS füllt ihn aus deinem Haupt-Checkout. pnpm install auf {foe}: {b}.",
                      "jotai, about 78,000 files; offline from a filled store on {foe}", "jotai, etwa 78.000 Dateien; auf {foe} offline aus einem gefüllten Store"),
    "check": (1.6, "Checked after an edit: winfer-check takes {a} for format, lint, types and the related tests. The project's own pnpm test, with all tests, takes {b} on {foe}.", "Nach einer Änderung geprüft: winfer-check braucht {a} für Format, Lint, Typen und die zugehörigen Tests. Das pnpm test des Projekts, mit allen Tests, braucht auf {foe} {b}.",
              "jotai, one file changed", "jotai, eine Datei geändert"),
    "search": (.6, "grep through a whole node_modules in {a}. {foe}'s built-in search takes {b}. With ripgrep it's {rg}.", "grep durch ein ganzes node_modules in {a}. Die eingebaute Suche von {foe} braucht {b}. Mit ripgrep sind es {rg}.",
               "one word in axios's node_modules; each system's built-in search ({their} on {foe})", "ein Wort im node_modules von axios; jeweils die eingebaute Suche ({their} auf {foe})"),
    "git_status": (.2, "git status in {a}. On {foe}: {b}.", "git status in {a}. Auf {foe}: {b}.", "axios, a repository of ordinary size; {git}", "axios, ein Repository gewöhnlicher Größe; {git}"),
    "vm_ready": (.9, "A new machine with Claude Code and Codex in {a}, once its disk image is there. A plain Debian 13, set up by a script: {b}.", "Eine neue Maschine mit Claude Code und Codex in {a}, sobald ihr Image geladen ist. Ein einfaches Debian 13, per Skript eingerichtet: {b}.",
                 "new VM from a disk image that's downloaded already; agents (and Debian's packages) come from the network, so it depends on the connection", "neue VM aus schon geladenem Image; Agenten (und Debians Pakete) kommen aus dem Netz, hängt also von der Leitung ab"),
    "vm_start": (.5, "Start the VM and run a command: {a}. Debian: {b}.", "VM starten und einen Befehl ausführen: {a}. Debian: {b}.", "limactl start until the first command answers", "limactl start bis zur Antwort auf den ersten Befehl"),
}
ORDER = ("macos", "debian", "windows")
NOTES = {}   # make.py fills it from notes.json beside the results


def german(s): return s.replace(".", ",")
def date(iso): return iso[:10]
def days(m, de=False):
    """One day, or from when to when."""
    d = list(dict.fromkeys((m["dates"][0], m["dates"][-1])))
    return (" bis " if de else " to ").join(".".join(x.split("-")[::-1]) if de else x for x in d)


def machine(data):
    """Hardware and versions, for the footnotes."""
    r = data["winferos"]["rounds"][0]
    return {"cpu": r["computer"].get("cpu", ""), "cores": r["computer"].get("cores"), "memory": r["computer"].get("memory_gb"), "vm_cpus": r.get("vm", {}).get("cpus"), "vm_memory": r.get("vm", {}).get("memory_gb"),
            "version": r["facts"].get("winferos") or r.get("release", "").lstrip("v"), "same": len({(d["rounds"][0]["computer"].get("cpu"), d["rounds"][0]["computer"].get("cores")) for d in data.values()}) == 1,
            "os": {s: d["rounds"][0]["facts"]["os"] for s, d in data.items()}, "dates": sorted({date(x["started"]) for d in data.values() for x in d["rounds"]})}


def whom(data, s, de=False):
    m = machine(data)
    if s == "macos": return (f"{m['os'][s]} nativ, ohne VM, auf allen {m['cores']} Kernen und mit {m['memory']} GB" if de else f"{m['os'][s]} natively, without a VM, on all {m['cores']} cores and with {m['memory']} GB")
    if s == "debian": return ("Debian 13 in einer gleich großen VM" if de else "Debian 13 in a VM of the same size")
    r = data[s]["rounds"][0]; f = r["facts"]
    guard = f.get("defender_real_time")
    d = {True: ("Defender an", "Defender on"), False: ("Defender aus", "Defender off")}.get(guard, ("Defender unbekannt", "Defender unknown"))
    return (f"Windows 11 ({f['filesystem']}, {d[0]}) in einer gleich großen Parallels-VM" if de else f"Windows 11 ({f['filesystem']}, {d[1]}) in a Parallels VM of the same size")


def speed(data):
    """Every test against every system it was measured on."""
    all_ = {}
    for t in stats.TESTS:
        ours = stats.cell("winferos", data["winferos"], t["id"])
        if not ours: continue
        for s in ORDER:
            theirs = stats.cell(s, data[s], t["id"]) if s in data else None
            if theirs: all_[t["id"], s] = {"ours": ours, "theirs": theirs, **stats.compare(ours, theirs)}
    return all_


def footnote(data, c, how, de):
    m, a, b = machine(data), c["ours"], c["theirs"]
    span = lambda x: (german if de else str)(f"{stats.seconds(x['min'])}–{stats.seconds(x['max'])}")
    how = how[0].upper() + how[1:] if not how.startswith(("axios", "jotai", "limactl", "npm")) else how
    foe = whom(data, b["system"], de)
    if de: return f"Median aus {a['n']} bzw. {b['n']} Läufen ({span(a)} gegen {span(b)}), {days(m, True)}. WinferOS {m['version']} in einer VM ({m['vm_cpus']} CPUs, {m['vm_memory']} GB) gegen {foe}{', gleicher Rechner: ' + m['cpu'] if m['same'] else ', anderer Rechner'}. {how}."
    return f"Median of {a['n']} and {b['n']} runs ({span(a)} against {span(b)}), {days(m)}. WinferOS {m['version']} in a VM ({m['vm_cpus']} CPUs, {m['vm_memory']} GB) against {foe}{', same computer: ' + m['cpu'] if m['same'] else ', on another computer'}. {how}."


def fill(words, c, de=False):
    f = german if de else str
    return words.format(a=f(stats.seconds(c["ours"]["median"])), b=f(stats.seconds(c["theirs"]["median"])), x=f(stats.times(c["times"])), foe=LABEL[c["theirs"]["system"]], their=c["theirs"]["command"], git=c.get("git_de" if de else "git_en", ""), rg=c.get("rg_de" if de else "rg_en", ""))


def sound(c): return c["clear"] and c["rounds_agree"] and c["times"] >= 1.5


def agent():
    """The agent benchmark of WinferOS 2.2, recalculated from its run-by-run table: per task the median of three runs, then the average.
    Every system in the table is in it. A task that one of them doesn't have counts for none, but only if agents/tasks.json names it."""
    with open(f"{HERE}/../results.csv") as f: rows = list(csv.DictReader(f))
    per = collections.defaultdict(list); passed = collections.Counter(); n = collections.Counter()
    for r in rows:
        r["tokens"] = sum(float(r[k]) for k in ("tokens_fresh", "tokens_cached", "tokens_out"))
        n[r["machine"]] += 1; passed[r["machine"]] += int(r["passed"])
        for m in ("seconds", "calls", "tokens", "cost"): per[m, r["machine"], r["task"]].append(float(r[m]))
    dropped = set(json.load(open(f"{HERE}/../agents/tasks.json"))["dropped"]) if len(n) > 2 else set()   # decided for the run with Windows
    tasks = sorted({r["task"] for r in rows} - dropped); systems = [s for s in stats.SYSTEMS if n[s]]
    short = [f"{s} {t}" for s in systems for t in tasks if len(per["calls", s, t]) != 3]
    if short: raise SystemExit(f"results.csv isn't complete, three runs of each task are needed: {', '.join(short[:5])}")
    if dropped: n, passed = ({s: sum(v(r) for r in rows if r["machine"] == s and r["task"] in tasks) for s in systems} for v in (lambda r: 1, lambda r: int(r["passed"])))
    out = {"tasks": len(tasks), "systems": systems, "runs": dict(n), "passed": dict(passed), "pair": n["winferos"] + n["macos"]}
    for m in ("seconds", "calls", "tokens", "cost"):
        each = {s: sum(statistics.median(per[m, s, t]) for t in tasks) / len(tasks) for s in systems}; a, b = each["macos"], each["winferos"]
        out[m] = {**each, "less": round(100 * (1 - b / a)), "wins": sum(statistics.median(per[m, "winferos", t]) < statistics.median(per[m, "macos", t]) for t in tasks)}
    return out


def claims(data):
    table, made = speed(data), []
    for id_, (weight, en, de, how, how_de) in WORDS.items():
        good = [table[id_, s] for s in ORDER if (id_, s) in table and sound(table[id_, s])]
        # Ahead of all that were measured, or it isn't a gain of WinferOS (copying files is as fast on a plain Debian).
        if not good or not all(table[id_, s]["clear"] and table[id_, s]["times"] > 1 for s in ORDER if (id_, s) in table): continue
        c = good[0]; foe = c["theirs"]["system"]
        if ("search_rg", foe) in table:
            r = table["search_rg", foe]; v = f"{stats.seconds(r['ours']['median'])} {{}} {stats.seconds(r['theirs']['median'])}"
            c["rg_en"], c["rg_de"] = v.format("against"), german(v.format("gegen"))
        if id_ == "git_status": c["git_en"], c["git_de"] = (f"git {tool_version(data, 'winferos', 'git')} {on} WinferOS, {tool_version(data, foe, 'git')} {on} {LABEL[foe]}" for on in ("on", "auf"))
        made.append({"id": id_, "foe": c["theirs"]["system"], "score": weight * min(4.5, math.log2(c["times"])), "times": stats.times(c["times"]), "interval": [round(c["low"], 2), round(c["high"], 2)],
                     "en": fill(en, c), "de": fill(de, c, True), "note_en": footnote(data, c, fill(how, c), False), "note_de": footnote(data, c, fill(how_de, c, True), True),
                     "ours": stats.seconds(c["ours"]["median"]), "theirs": stats.seconds(c["theirs"]["median"]), "commands": [c["ours"]["command"], c["theirs"]["command"]],
                     "also": [{"foe": x["theirs"]["system"], "times": stats.times(x["times"]), "theirs": stats.seconds(x["theirs"]["median"]), "n": x["theirs"]["n"]} for x in good[1:]],
                     "not": [LABEL[s] for s in ORDER if (id_, s) in table and not sound(table[id_, s])], "reproduce": "bench/wow.sh all"})
    # Disk: what five worktrees really take.
    ours = stats.cell("winferos", data["winferos"], "worktree_five")
    for s in ORDER:
        theirs = stats.cell(s, data[s], "worktree_five") if s in data and ours else None
        a, b = (stats.median_extra(x, "disk_mb") if x else None for x in (ours, theirs))
        if a and b and b / a >= 1.5:
            big = f"{b / 1000:.1f} GB" if b >= 1000 else f"{b:.0f} MB"
            m = machine(data); foe = LABEL[s]
            span = lambda x: f"{min(e['disk_mb'] for e in x['extras'])}–{max(e['disk_mb'] for e in x['extras'])} MB"
            made.append({"id": "worktree_disk", "foe": s, "score": .5 * min(4.5, math.log2(b / a)), "times": stats.times(b / a), "ours": f"{a:.0f} MB", "theirs": big, "also": [], "not": [], "interval": None,
                         "en": f"Five npm worktrees take {a:.0f} MB of disk together. With npm ci on {foe}: {big}.", "de": f"Fünf npm-Worktrees brauchen zusammen {a:.0f} MB Platz. Mit npm ci auf {foe}: {german(big)}.",
                         "note_en": f"Free disk space before and after, median of {ours['n']} and {theirs['n']} runs ({span(ours)} against {span(theirs)}), {days(m)}. WinferOS {m['version']} against {whom(data, s)}. Five worktrees of axios; npm ci on {foe}, shared copies (reflinks) on WinferOS, which grow with what you change.",
                         "note_de": f"Freier Platz vorher und nachher, Median aus {ours['n']} bzw. {theirs['n']} Läufen ({span(ours)} gegen {span(theirs)}), {days(m, True)}. WinferOS {m['version']} gegen {whom(data, s, True)}. Fünf Worktrees von axios; npm ci auf {foe}, geteilte Kopien (Reflinks) auf WinferOS, die mit deinen Änderungen wachsen.",
                         "commands": [ours["command"], theirs["command"]], "reproduce": "bench/wow.sh all"})
            break
    # What a check prints, which an agent has to read.
    ours, theirs = stats.cell("winferos", data["winferos"], "check"), stats.cell("macos", data["macos"], "check") if "macos" in data else None
    a, b = (stats.median_extra(x, "output_chars") if x else None for x in (ours, theirs))
    if a and b and b / a >= 1.5:
        m = machine(data); span = lambda x: f"{min(e['output_chars'] for e in x['extras']):,}–{max(e['output_chars'] for e in x['extras']):,}"; dots = lambda s: s.replace(",", "."); A, B = f"{a:,.0f} characters", f"{b:,.0f} characters"
        made.append({"id": "check_output", "foe": "macos", "score": .35 * min(4.5, math.log2(b / a)), "times": stats.times(b / a), "ours": A, "theirs": B, "also": [], "not": [], "interval": None,
                     "en": f"After an edit, winfer-check gives your agent {A} to read. The project's own pnpm test prints {B} on macOS.", "de": f"Nach einer Änderung gibt winfer-check deinem Agenten {a:.0f} Zeichen zu lesen. Das pnpm test des Projekts gibt auf macOS {dots(f'{b:,.0f}')} Zeichen aus.",
                     "note_en": f"Characters printed, median of {ours['n']} and {theirs['n']} runs ({span(ours)} against {span(theirs)}), {days(m)}. WinferOS {m['version']} against {m['os']['macos']}. jotai, one file changed, all checks passed.",
                     "note_de": f"Ausgegebene Zeichen, Median aus {ours['n']} bzw. {theirs['n']} Läufen ({dots(span(ours))} gegen {dots(span(theirs))}), {days(m, True)}. WinferOS {m['version']} gegen {m['os']['macos']}. jotai, eine Datei geändert, alle Prüfungen bestanden.",
                     "commands": [ours["command"], theirs["command"]], "reproduce": "bench/wow.sh all"})
    g = agent()
    base = (f"{g['tasks']} tasks, 3 runs each per system, {g['pair']} runs in all, 31 Dec 2026; median per task, then the average. Claude Code with Claude Sonnet 5.6, high effort. WinferOS 2.2 on a cloud server (10 vCPUs, 32 GB) against macOS on a MacBook Pro (M1 Pro, 10 cores, 32 GB), so the hardware differs too. Passed: {g['passed']['winferos']} of {g['runs']['winferos']} against {g['passed']['macos']} of {g['runs']['macos']}.",
            f"{g['tasks']} Aufgaben, je System 3 Läufe, zusammen {g['pair']}, 31.12.2026; Median je Aufgabe, dann Durchschnitt. Claude Code mit Claude Sonnet 5.6, hoher Aufwand. WinferOS 2.2 auf einem Cloud-Server (10 vCPUs, 32 GB) gegen macOS auf einem MacBook Pro (M1 Pro, 10 Kerne, 32 GB), die Hardware ist also auch verschieden. Bestanden: {g['passed']['winferos']} von {g['runs']['winferos']} gegen {g['passed']['macos']} von {g['runs']['macos']}.")
    for m, weight, en, de, f in (("calls", 1.9, "Claude Code needs {p}% fewer tool calls on WinferOS 2.2 than on macOS: {a} instead of {b} per task.", "Claude Code braucht auf WinferOS 2.2 {p} % weniger Tool-Aufrufe als auf macOS: {a} statt {b} pro Aufgabe.", lambda v: f"{v:.1f}"),
                                 ("seconds", 2.9, "Same agent, same {t} tasks, {p}% less time on WinferOS 2.2 than on macOS: {a} instead of {b} per task.", "Gleicher Agent, gleiche {t} Aufgaben, {p} % weniger Zeit auf WinferOS 2.2 als auf macOS: {a} statt {b} pro Aufgabe.", lambda v: f"{v:.1f} s"),
                                 ("tokens", 1.8, "{p}% fewer tokens for the same tasks on WinferOS 2.2 than on macOS: {a} instead of {b} per task.", "{p} % weniger Tokens für dieselben Aufgaben auf WinferOS 2.2 als auf macOS: {a} statt {b} pro Aufgabe.", lambda v: f"{v / 1000:.0f}k"),
                                 ("cost", .8, "{p}% lower cost per task on WinferOS 2.2 than on macOS, at list prices: {a} instead of {b}.", "{p} % geringere Kosten pro Aufgabe auf WinferOS 2.2 als auf macOS, zu Listenpreisen: {a} statt {b}.", lambda v: f"{100 * v:.1f}¢")):
        v = {"p": g[m]["less"], "t": g["tasks"], "a": f(g[m]["winferos"]), "b": f(g[m]["macos"])}
        made.append({"id": "agent_" + m, "foe": "macos", "score": weight, "percent": g[m]["less"], "ours": v["a"], "theirs": v["b"], "also": [], "not": [], "interval": None,
                     "en": en.format(**v), "de": de.format(**{k: german(str(x)) for k, x in v.items()}), "note_en": base[0], "note_de": base[1], "commands": ["claude -p <task>"] * 2,
                     "reproduce": "see BENCHMARKS.md, \"Run it yourself\" (about $20 per machine, and it uses your plan)"})
    for c in made:
        c["fair_en"], c["fair_de"] = fair(data, c)
        if c["id"] in NOTES.get("outlier", {}):   # a single run far away from the others is named in the footnote
            x = stats.cell("winferos", data["winferos"], c["id"]); why = NOTES["outlier"][c["id"]]
            if x["max"] > 3 * x["median"]:
                c["note_en"] += f" One of the {x['n']} runs on WinferOS took {stats.seconds(x['max'])}, {why['en']}."; c["note_de"] += f" Einer der {x['n']} Läufe auf WinferOS dauerte {german(stats.seconds(x['max']))}, {why['de']}."
    return sorted(made, key=lambda c: -c["score"])[:14]


def tool_version(data, s, tool): return re.search(r"\d+\.\d+\.\d+", data[s]["rounds"][0]["facts"]["tools"][tool]["version"])[0]
HAND = {"macos": "cp -c", "debian": "cp -a", "windows": "robocopy /MT"}
def against(ours, x):
    k = stats.compare(ours, x)
    if not k["clear"]: return "as fast as WinferOS", "so schnell wie WinferOS"
    return (f"{stats.times(k['times'])}× as long as WinferOS", f"{german(stats.times(k['times']))}-mal so lang wie WinferOS") if k["times"] > 1 else ("faster than WinferOS", "schneller als WinferOS")


def rows(data, id_, variant, tool=None):
    """"2.35 s on macOS (cp -c, 9.6× as long as WinferOS), ..." for one way of doing it, on each other system. English and German."""
    ours = stats.cell("winferos", data["winferos"], id_); en, de = [], []
    found = [x for s in ORDER for x in [stats.cell(s, data[s], id_, variant) if s in data else None] if x]
    for x in sorted(found, key=lambda x: x["median"]):   # fastest first, as in the charts
        s = x["system"]; v, t = against(ours, x), stats.seconds(x["median"]); w = f"{tool[s]}, " if tool else ""
        en.append(f"{t} on {LABEL[s]} ({w}{v[0]})"); de.append(f"{german(t)} auf {LABEL[s]} ({w}{v[1]})")
    join = lambda x, and_: and_.join([", ".join(x[:-1]), x[-1]]) if len(x) > 1 else "".join(x)
    return join(en, " and "), join(de, " und ")


def ripgrep(data):
    """ripgrep everywhere, with its versions, which differ."""
    en, de = [], []
    found = [x for s in ("winferos", *ORDER) for x in [stats.cell(s, data[s], "search_rg") if s in data else None] if x]
    for x in sorted(found, key=lambda x: x["median"]):
        s = x["system"]; v = data[s]["rounds"][0]["facts"]["tools"]["rg"]["version"].split()[1]; t = stats.seconds(x["median"])
        en.append(f"{t} on {LABEL[s]} ({v})"); de.append(f"{german(t)} auf {LABEL[s]} ({v})")
    return ", ".join(en), ", ".join(de)


def fair(data, c):
    """What a sceptic would say against this claim, with the numbers, right beside it."""
    i = c["id"]
    if i in ("worktree_npm", "worktree_five"):
        en, de = rows(data, i, "copy", HAND); x = stats.cell("debian", data["debian"], i, "copy") if "debian" in data else None
        k = stats.compare(stats.cell("winferos", data["winferos"], i), x) if x else None
        more = (" On Linux the gain is that it happens by itself, not speed.", " Unter Linux ist der Gewinn, dass es von selbst geschieht, nicht das Tempo.") if k and not (k["clear"] and k["times"] > 1) else ("", "")
        return f"The comparison is with npm ci. Copying node_modules from the main checkout by hand takes {en}.{more[0]}", f"Verglichen wird mit npm ci. node_modules von Hand aus dem Haupt-Checkout zu kopieren dauert {de}.{more[1]}"
    if i == "worktree_pnpm":
        x = stats.seconds(stats.cell("winferos", data["winferos"], i, "install")["median"]); en, de = rows(data, i, "install")
        return f"pnpm install takes {en}, and {x} on WinferOS itself. Against a plain Debian the gain is small.", f"pnpm install dauert {de}, auf WinferOS selbst {german(x)}. Gegen ein einfaches Debian ist der Gewinn klein."
    if i == "check":
        en, de = rows(data, i, "scoped"); a = stats.seconds(stats.cell("winferos", data["winferos"], i, "all")["median"])
        return (f"winfer-check doesn't run all tests, only those related to the change. The same selection, put together by hand, takes {en}. The same pnpm test takes {a} on WinferOS, in its VM with fewer cores. Part of the gain is TypeScript 7, which anybody can install.",
                f"winfer-check führt nicht alle Tests aus, nur die zur Änderung gehörenden. Dieselbe Auswahl, von Hand zusammengestellt, dauert {de}. Dasselbe pnpm test dauert auf WinferOS {german(a)}, in seiner VM mit weniger Kernen. Ein Teil des Gewinns ist TypeScript 7, das jeder installieren kann.")
    if i == "search":
        en, de = ripgrep(data); return f"These are different programs: each system's own. With ripgrep it's {en}. The versions differ, so that isn't a pure comparison of systems either.", f"Das sind verschiedene Programme: das jeweils eigene. Mit ripgrep sind es {de}. Die Versionen sind verschieden, auch das ist also kein reiner Systemvergleich."
    if i == "worktree_disk":
        x = {s: stats.median_extra(y, "disk_mb") for s in ORDER if s in data for y in [stats.cell(s, data[s], "worktree_five", "copy")] if y}; x = dict(sorted(x.items(), key=lambda p: p[1]))
        en = ", ".join(f"{v:.0f} MB on {LABEL[s]} ({HAND[s]})" for s, v in x.items()); de = ", ".join(f"{v:.0f} MB auf {LABEL[s]} ({HAND[s]})" for s, v in x.items())
        return f"Copied by hand, they take {en}. Clones on macOS save even more. The space grows with what you change.", f"Von Hand kopiert brauchen sie {de}. Klone auf macOS sparen sogar mehr. Der Platz wächst mit deinen Änderungen."
    if i == "git_status":
        x = stats.cell("debian", data["debian"], i) if "debian" in data else None; t = stats.seconds(x["median"]) if x else ""; k = stats.times(stats.compare(stats.cell("winferos", data["winferos"], i), x)["times"]) if x else ""
        return (f"On Debian 13 it takes {t}, about the same ({k}×): most of the gain is Linux's, not WinferOS's. The versions of git differ, and macOS runs Apple's own. Nobody notices a single call; it counts because agents run it again and again.",
                f"Auf Debian 13 dauert es {german(t)}, etwa gleich lang ({german(k)}-mal): Der Gewinn kommt größtenteils von Linux, nicht von WinferOS. Die Versionen von git sind verschieden, und auf macOS läuft Apples eigenes. Einen einzelnen Aufruf bemerkt niemand; es zählt, weil Agenten es immer wieder aufrufen.")
    if i == "check_output":
        x = sorted((stats.median_extra(y, "output_chars"), s) for s in ORDER if s in data for y in [stats.cell(s, data[s], "check", "scoped")] if y)
        en = ", ".join(f"{v:,.0f} characters on {LABEL[s]}" for v, s in x); de = ", ".join(f"{v:,.0f}".replace(",", ".") + f" Zeichen auf {LABEL[s]}" for v, s in x)
        return (f"winfer-check runs only the related tests and sums them up. The same selection by hand prints {en}. It was measured only with all checks passing; a failure prints more. Other tools can be told to print less, too, and what it saves an agent wasn't measured.",
                f"winfer-check führt nur die zugehörigen Tests aus und fasst sie zusammen. Dieselbe Auswahl von Hand gibt {de} aus. Gemessen wurde nur, wenn alles bestand; ein Fehler gibt mehr aus. Auch andere Werkzeuge lassen sich auf weniger Ausgabe stellen, und was es einem Agenten spart, wurde nicht gemessen.")
    if i == "vm_ready": return ("Debian was set up by a script; a person who looks the steps up takes longer. Both download the agents, Debian its packages as well, so it depends on the connection. macOS and Windows need no VM and weren't measured here.",
                                "Debian wurde per Skript eingerichtet; ein Mensch, der die Schritte nachschlägt, braucht länger. Beide laden die Agenten herunter, Debian auch seine Pakete, es hängt also von der Leitung ab. macOS und Windows brauchen keine VM und wurden hier nicht gemessen.")
    if i == "vm_start": return "Only against Debian's own cloud image, in the same VM program. macOS and Windows weren't measured here.", "Nur gegen Debians eigenes Cloud-Image, im selben VM-Programm. macOS und Windows wurden hier nicht gemessen."
    return ("An older version, WinferOS 2.2, and different computers: a cloud server against a laptop. One run in 213 failed on WinferOS and none on macOS. It wasn't repeated with the version measured here." if agent_failed() == (1, 0) else "An older version, WinferOS 2.2, and different computers: a cloud server against a laptop.",
            "Eine ältere Version, WinferOS 2.2, und verschiedene Rechner: ein Cloud-Server gegen einen Laptop. Einer von 213 Läufen scheiterte auf WinferOS, keiner auf macOS. Mit der hier gemessenen Version wurde es nicht wiederholt." if agent_failed() == (1, 0) else "Eine ältere Version, WinferOS 2.2, und verschiedene Rechner: ein Cloud-Server gegen einen Laptop.")


def agent_failed():
    g = agent(); return tuple(g["runs"][s] - g["passed"][s] for s in ("winferos", "macos"))


def losses(data):
    """Everything in which another system was faster: in the usual way, by hand, and with the very same command. [(what, system, ours, theirs, times, clear)]"""
    out, names = [], {t["id"]: t["title"] for t in stats.TESTS}
    def look(what, a, s, b):
        if not a or not b: return
        k = stats.compare(a, b)
        if k["times"] < 1 and (k["clear"] or k["times"] < .95): out.append((what, s, stats.seconds(a["median"]), stats.seconds(b["median"]), stats.times(1 / k["times"]), k["clear"]))
    for s in ORDER:
        if s not in data: continue
        for t in names: look(names[t], stats.cell("winferos", data["winferos"], t), s, stats.cell(s, data[s], t))
        for t in ("worktree_npm", "worktree_five"): look(f"{names[t]}, copied by hand there", stats.cell("winferos", data["winferos"], t), s, stats.cell(s, data[s], t, "copy"))
        for t, v, what in (("worktree_npm", "install", "git worktree add && npm ci, the same commands"), ("worktree_pnpm", "install", "git worktree add && pnpm install, the same commands"), ("check", "all", "pnpm test, the same command"), ("check", "scoped", "The related checks by hand, the same commands")):
            look(what, stats.cell("winferos", data["winferos"], t, v), s, stats.cell(s, data[s], t, v))
    return out
