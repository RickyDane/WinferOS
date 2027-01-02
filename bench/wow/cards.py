"""The cards: SVG with the letters as outlines. What's on each one is below under "What's on the cards"; every number comes from stats.py or
claims.py. A card isn't made if a text runs into another one or into a bar, leaves its panel, or is too small to read."""
import html, json, os, re, sys
import claims as C, stats

HERE = os.path.dirname(os.path.abspath(__file__))
GLYPHS = json.load(open(f"{HERE}/assets/glyphs.json"))
LABEL, ALL = stats.LABEL, stats.SYSTEMS
INKS = {"dark": dict(bg=("#6470fb", "#5357ea", "#3a2db0"), ink="#ffffff", soft="#e4e6ff", pane=("#1a1b31", "#0c0c16"), on="#ffffff", quiet="#c9ceff", ours="#b4bcff", theirs="#565a8c", big="#b4bcff"),
        "light": dict(bg=("#fbfbff", "#eef0ff", "#dfe2ff"), ink="#12122b", soft="#4a4c6e", pane=("#ffffff", "#ffffff"), on="#12122b", quiet="#4a4c6e", ours="#5357ea", theirs="#b9bdd9", big="#4a45dd")}


def measure(text, size, weight, tight=0):
    g = GLYPHS[str(weight)]; k = size / g["em"]
    return sum(g["glyphs"][c][0] + g["kern"].get(text[i:i + 2], 0) for i, c in enumerate(text)) * k + tight * size * (len(text) - 1)


def wrap(text, size, weight, room, tight=0):
    lines = [""]
    text = re.sub(r"(\d) (ms|s|GB|MB|CPUs|characters)\b", "\\1\0\\2", text)   # a number stays with its unit
    for a in LABEL.values(): text = re.sub(re.escape(a) + r" (?=\d)", a + "\0", text).replace(a, a.replace(" ", "\0"))   # nor is a system cut off from its value
    for w in re.sub(r" · ", "\0· ", text).split(" "):
        w = w.replace("\0", " "); new = (lines[-1] + " " + w).strip()
        if measure(new, size, weight, tight) <= room or not lines[-1]: lines[-1] = new
        else: lines.append(w)
    return lines


class Pen:
    def __init__(self, name, w, h, mode, small):
        self.name, self.w, self.h, self.c, self.small = name, w, h, INKS[mode], small
        self.out, self.said, self.texts, self.bars, self.panes, self.used = [], [], [], [], [], {}

    def text(self, x, y, text, size, weight, fill, tight=0):
        g = GLYPHS[str(weight)]; k = size / g["em"]; d, at = [], 0
        for i, c in enumerate(text):
            if g["glyphs"][c][1]:
                id_ = f"g{weight}-{ord(c)}"; self.used[id_] = g["glyphs"][c][1]; d.append(f'<use xlink:href="#{id_}" x="{at:.0f}"/>')
            at += g["glyphs"][c][0] + g["kern"].get(text[i:i + 2], 0) + tight * g["em"]
        self.out.append(f'<g fill="{fill}" transform="translate({x:.1f} {y:.1f}) scale({k:.5f} {-k:.5f})">{"".join(d)}</g>')
        self.said.append(text); self.texts.append((x, y - .74 * size, x + measure(text, size, weight, tight), y + (.2 if re.search(r"[gjpqy,;()_/]", text) else .03) * size, text, size))

    def lines(self, x, y, lines, size, weight, fill, step, tight=0):
        for i, l in enumerate(lines): self.text(x, y + i * step, l, size, weight, fill, tight)

    def pane(self, x, y, w, h, r=26, of=()):
        self.panes.append((x, y, x + w, y + h))
        extra = "".join(f' data-of{i or ""}="{html.escape(f"{t}={a}|{b}")}"' for i, (t, a, b) in enumerate(of))
        self.out.append(f'<rect class="pane" x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{r}" fill="url(#pane)"{extra}/>')

    def bar(self, x, y, length, th, r, chart):
        self.bars.append((x, y, x + length, y + th))
        self.out.append(f'<rect class="bar" data-c="{chart}" data-k="{r["key"]}" data-t="{r["text"]}" x="{x:.1f}" y="{y:.1f}" width="{length:.1f}" height="{th:.1f}" rx="{min(4, length / 2):.1f}" fill="{self.c["ours"] if r["us"] else self.c["theirs"]}"/>')

    def soon(self, x, y, lab, label, size, chart, system):
        """A system that isn't measured yet: its name and two words, no bar and no value."""
        self.out.append(f'<g class="soon" data-c="{chart}" data-s="{system}" data-y="{y:.1f}">'); self.text(x, y, label, size, 450, self.c["quiet"]); self.text(x + lab, y, "Coming soon...", size, 450, self.c["quiet"]); self.out.append("</g>")

    def logo(self, x, y, png, size=26):
        self.out.append(f'<image xlink:href="data:image/png;base64,{png}" x="{x - 5}" y="{y - 7}" width="{size * 2}" height="{size * 2}"/>'); self.text(x + size * 2.15, y + size * 1.08, "WinferOS", size, 600, self.c["ink"], -.02)

    def wrong(self):
        """What can't be read well."""
        bad, t = [], self.texts
        hit = lambda a, b: a[0] < b[2] - .5 and b[0] < a[2] - .5 and a[1] < b[3] - .5 and b[1] < a[3] - .5
        for i, a in enumerate(t):
            if a[5] < self.small: bad.append(f"too small ({a[5]:.1f}): {a[4]}")
            if a[0] < 20 or a[1] < 12 or a[2] > self.w - 20 or a[3] > self.h - 12: bad.append(f"leaves the card: {a[4]}")
            bad += [f"runs into \"{b[4]}\": {a[4]}" for b in t[i + 1:] if hit(a, b)] + [f"runs into a bar: {a[4]}" for b in self.bars if hit(a, b)]
            for p in self.panes:
                if hit(a, p) and not (a[0] >= p[0] + 10 and a[1] >= p[1] + 5 and a[2] <= p[2] - 10 and a[3] <= p[3] - 5): bad.append(f"leaves its panel: {a[4]}")
        return [f"{self.name}: {x}" for x in bad]

    def svg(self, title, trial):
        w, h, c = self.w, self.h, self.c; said = " | ".join(self.said)
        if trial: self.text(w / 2 - 330, h / 2, "TRIAL DATA", 120, 700, "#ff5d5d")
        stops = lambda s: "".join(f'<stop offset="{i / (len(s) - 1)}" stop-color="{x}"/>' for i, x in enumerate(s))
        return (f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img"><title>WinferOS: {html.escape(title)}</title><desc>{html.escape(said)}</desc>'
                f'<defs><linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">{stops(c["bg"])}</linearGradient><linearGradient id="pane" x1="0" y1="0" x2="0" y2="1">{stops(c["pane"])}</linearGradient>'
                f'{"".join(f"""<path id="{i}" d="{d}"/>""" for i, d in sorted(self.used.items()))}</defs><rect width="{w}" height="{h}" fill="url(#bg)"/>{"".join(self.out)}</svg>\n')


# --- Values ---

def megabytes(v): return f"{v / 1000:.1f} GB" if v >= 1000 else f"{v:.0f} MB"
SAY = {"s": stats.seconds, "disk_mb": megabytes, "output_chars": lambda v: f"{v:,.0f}"}


class Cards:
    def __init__(self, data, table, logo, trial, notes):
        self.data, self.table, self.png, self.trial, self.notes = data, table, logo, trial, notes
        self.m, self.g = C.machine(data), C.agent(); self.ns = []

    # One bar, or one side of a comparison
    def val(self, s, test, variant=None, what="s", name=None):
        x = stats.cell(s, self.data[s], test, variant); v = x["median"] if what == "s" else stats.median_extra(x, what); self.ns.append(x["n"])
        return {"label": name or LABEL[s], "value": v, "text": SAY[what](v), "us": s == "winferos", "key": f"{s}/{test}/{x['variant']}/{what}", "cell": x, "system": s}

    def agent(self, s, m):
        v = self.g[m][s]; text = {"calls": f"{v:.1f}", "seconds": f"{v:.1f} s", "tokens": f"{v / 1000:.0f}k", "cost": f"{100 * v:.1f}¢"}[m]
        return {"label": "WinferOS 2.2" if s == "winferos" else LABEL[s], "value": v, "text": text, "us": s == "winferos", "key": f"{s}/agent_{m}//agent", "system": s}

    def four(self, test, variant=None, what="s"): return [self.val(s, test, variant, what) for s in ALL if s in self.data]
    def times(self, a, b): return f"{stats.times(b['value'] / a['value'])}×"

    def beside(self, test):
        """The fairer second numbers in one line, fastest first."""
        words, kind, variant, what = {"worktree_npm": ("Copied by hand", "worktree_npm", "copy", "s"), "worktree_five": ("Copied by hand", "worktree_five", "copy", "s"), "worktree_disk": ("Copied by hand", "worktree_five", "copy", "disk_mb"),
                                      "search": ("With ripgrep", "search_rg", None, "s"), "check": ("Related checks by hand", "check", "scoped", "s")}[test]
        r = [self.val(s, kind, variant, what) for s in ALL if s in self.data and stats.cell(s, self.data[s], kind, variant) and not (variant == "scoped" and s == "winferos")]
        return f"{words}: " + " · ".join(f"{x['label']} {x['text']}" for x in sorted(r, key=lambda x: x["value"]))

    def panel(self, chart, title, rows, a, b, vs, note="", second=None, line=""):
        """a against b is the big number. second: (words, a, b), a fairer multiple that stands beside it."""
        of = [(self.times(a, b), a["key"], b["key"])]; more = ""
        if second: of.append((self.times(second[1], second[2]), second[1]["key"], second[2]["key"])); more = f"{of[1][0]} {second[0]}"
        return dict(chart=chart, title=title, rows=sorted(rows, key=lambda r: r["value"]), big=of[0][0], of=of, vs=vs, more=more, note=note, line=line)

    # --- What's on the cards ---

    def npm(self, s="macos"): return self.val("winferos", "worktree_npm"), self.val(s, "worktree_npm")
    def git_versions(self): return {s: re.search(r"\d+\.\d+\.\d+", d["rounds"][0]["facts"]["tools"]["git"]["version"])[0] for s, d in self.data.items()}
    def rg(self, s): return self.data[s]["rounds"][0]["facts"]["tools"]["rg"]["version"].split()[1]

    def everyday_panels(self):
        v = self.val; own = v("winferos", "worktree_pnpm", "install")
        pnpm = self.panel("worktree_pnpm", "New pnpm worktree, ready to test", self.four("worktree_pnpm"), v("winferos", "worktree_pnpm"), v("macos", "worktree_pnpm"), "vs pnpm install on macOS", f"pnpm install on WinferOS itself: {own['text']}. The gain over Debian 13 is small.")
        check = self.panel("check", "Check after an edit (others: pnpm test, all tests)", self.four("check"), v("winferos", "check"), v("macos", "check"), "vs pnpm test on macOS", self.beside("check"))
        git = self.panel("git_status", "git status", self.four("git_status"), v("winferos", "git_status"), v("macos", "git_status"), "vs Apple's git on macOS", "About the same on Debian 13: most of this gain is Linux's.")
        return pnpm, check, git

    def specs(self):
        v, g = self.val, self.g; out = []
        pnpm, check, git = self.everyday_panels()
        tell = {"worktree_npm": "npm worktree: axios, 631 packages; npm ci from a warm cache; by hand with cp -c, cp -a, robocopy.", "worktree_pnpm": "pnpm worktree: jotai, offline from a filled store.", "check": "Check: jotai, winfer-check (related tests) against pnpm test (all tests).",
                "search": "Search: grep, on Windows findstr; " + self.versions(self.rg, "ripgrep") + ".", "git_status": "git status: axios; " + self.versions(lambda s: self.git_versions()[s], "git") + ".",
                "worktree_disk": "Disk: free space before and after five worktrees of axios; WinferOS shares the data (reflinks), and the space grows with what you change."}
        # Agents
        names = {"calls": "Tool calls per task", "seconds": "Time per task", "tokens": "Tokens per task", "cost": "Cost per task, at list prices"}
        tile = lambda m: dict(chart="agent_" + m, title=names[m], rows=sorted((self.agent(s, m) for s in ("winferos", "macos")), key=lambda r: r["value"]), big=f"−{g[m]['less']}%", of=[(f"−{g[m]['less']}%", f"winferos/agent_{m}//agent", f"macos/agent_{m}//agent")], vs="", more="", note="", line="")
        agents = next(c for c in C.claims(self.data) if c["id"] == "agent_calls")["note_en"]
        out.append(dict(id="agents", name="Agents at work", lead=["Fewer calls,", "less time."], sub=f"Claude Code did the same {g['tasks']} tasks on both. WinferOS 2.2 ran on a cloud server, macOS on an M1 Pro MacBook: different computers.", kind="stack", panels=[tile(m) for m in names], foot=agents + " Not repeated with a newer version.", wide=("left", 2), square=("top", 2)))
        # Windows
        w = lambda t, k, name: v("windows", t, k, name=f"Windows, {name}")
        o = lambda t, k=None, name=None: v("winferos", t, k, name=f"WinferOS, {name}" if name else "WinferOS")
        rob, ci, rg, fs, hand, full = w("worktree_npm", "copy", "robocopy"), w("worktree_npm", "install", "npm ci"), w("search_rg", None, "ripgrep"), w("search", None, "findstr"), w("check", "scoped", "same checks"), w("check", "all", "pnpm test")
        self.ns = []
        out.append(dict(id="windows", name="Against Windows 11", lead=["Against", "Windows 11."], sub="Each in a VM of the same size, on the same Mac. Microsoft Defender was on." if self.data["windows"]["rounds"][0]["facts"].get("defender_real_time") else "Each in a VM of the same size, on the same Mac.", kind="side", panels=[
            self.panel("worktree_npm", "New npm worktree, ready to test", [o("worktree_npm"), rob, ci], o("worktree_npm"), ci, "vs npm ci", "robocopy: node_modules copied by hand.", ("vs robocopy", o("worktree_npm"), rob)),
            self.panel("worktree_pnpm", "New pnpm worktree, ready to test", [o("worktree_pnpm"), o("worktree_pnpm", "install", "pnpm install"), w("worktree_pnpm", None, "pnpm install")], o("worktree_pnpm"), v("windows", "worktree_pnpm"), "vs pnpm install", "Both offline, from a filled store."),
            self.panel("search", "Search node_modules", [o("search", None, "grep"), o("search_rg", None, "ripgrep"), rg, fs], o("search"), fs, "grep vs findstr", "", ("ripgrep on both", o("search_rg"), rg)),
            self.panel("check", "Check after an edit", [o("check"), hand, full], o("check"), full, "vs pnpm test", "pnpm test runs all tests, the others the related ones.", ("vs same checks", o("check"), hand)),
            self.panel("git_status", "git status", [o("git_status"), v("debian", "git_status"), v("windows", "git_status")], o("git_status"), v("windows", "git_status"), "vs Git for Windows", "About the same on Debian 13: most of this gain is Linux's.")],
            foot=self.foot(("windows", "debian"), ["npm worktree: axios, 631 packages; npm ci from a warm cache; by hand with robocopy /MT.", tell["worktree_pnpm"], tell["check"], "Search: one word in axios's node_modules; " + self.versions(self.rg, "ripgrep", ("winferos", "windows")) + ".",
                "git status: axios; " + self.versions(lambda s: self.git_versions()[s], "git", ("winferos", "debian", "windows")) + "."]), wide=("cell", 2), square=("top", 1)))
        # Everyday work
        disk = [v(s, "worktree_five", None, "disk_mb") for s in ALL]; clone = v("macos", "worktree_five", "copy", "disk_mb", "macOS, cp -c")
        self.ns = []; pnpm, check, git = self.everyday_panels()
        out.append(dict(id="everyday", name="Everyday work", lead=["Everyday work."], sub="Worktrees, checks, disk space and git, on the same Mac.", kind="side", panels=[pnpm, check,
            self.panel("worktree_disk", "Disk space for five npm worktrees (others: npm ci)", disk + [clone], disk[0], disk[1], "vs npm ci on macOS", self.beside("worktree_disk")), git],
            foot=self.foot(ALL[1:], [tell[k] for k in ("worktree_pnpm", "check", "worktree_disk", "git_status")]), wide=("top", 2), square=("top", 1)))
        # Machines
        self.ns = []; a, b, c, d = v("winferos", "vm_ready"), v("debian", "vm_ready"), v("winferos", "vm_start"), v("debian", "vm_start")
        out.append(dict(id="machines", name="Machines", lead=["A new agent", "machine in", f"{a['text']}."], short=f"A new agent machine in {a['text']}.", sub="With Claude Code and Codex on it, from a disk image that's already downloaded. Both systems ran in the same VM program.", kind="side", panels=[
            self.panel("vm_ready", "A new machine, ready for agents", [a, b], a, b, "vs plain Debian 13", "Debian was set up by a script. Both download the agents, so it depends on the connection."),
            self.panel("vm_start", "Start the VM and run a command", [c, d], c, d, "vs plain Debian 13", "Against Debian's own cloud image. macOS and Windows weren't measured here.")],
            foot=self.foot(("debian",), ["New machine: VM from a disk image that's downloaded already, with git, Node, Python, search tools, Claude Code and Codex.", self.slow()]), wide=("left", 1), square=("top", 1)))
        # Overview
        self.ns = []; x, y = v("winferos", "check", None, "output_chars"), v("macos", "check", None, "output_chars"); hand = v("macos", "check", "scoped", "output_chars")
        (n, nm), (s, sm), (k, km) = self.npm(), (v("winferos", "search"), v("macos", "search")), (v("winferos", "check"), v("macos", "check"))
        t = lambda chart, title, a, b, line, note: self.panel(chart, title, [], a, b, "", note, None, line)
        say = lambda m: dict(tile(m), rows=[], line=f"{self.agent('winferos', m)['text']} vs {self.agent('macos', m)['text']}, Claude Code on macOS", note="WinferOS 2.2 on a cloud server, macOS on an M1 Pro.")
        out.append(dict(id="overview", name="Overview", lead=["WinferOS, measured."], sub="Each number says what it's compared with, and what speaks against it.", kind="stack", panels=[
            t("worktree_npm", "New npm worktree", n, nm, f"{n['text']} vs {nm['text']}, npm ci on macOS", self.beside("worktree_npm")),
            t("search", "Search node_modules", s, sm, f"{s['text']} vs {sm['text']}, grep on macOS", self.beside("search")),
            t("worktree_disk", "Disk for five worktrees", disk[0], disk[1], f"{disk[0]['text']} vs {disk[1]['text']}, npm ci on macOS", self.beside("worktree_disk")),
            t("check", "Check after an edit", k, km, f"{k['text']} vs {km['text']}, pnpm test on macOS", self.beside("check")),
            t("check_output", "Check output to read", x, y, f"{x['text']} vs {y['text']} characters, pnpm test on macOS", f"Same checks by hand: {hand['text']} characters. All checks passed."),
            say("calls"), say("seconds"),
            t("vm_start", "Start the VM", c, d, f"{c['text']} vs {d['text']}, Debian 13", "macOS and Windows weren't measured here.")],
            foot=self.foot(ALL[1:], ["Worktrees: axios. Check: jotai, related tests against all tests. " + self.versions(self.rg, "ripgrep") + "."]) .replace(" github.com", f" Agents: {g['tasks']} tasks, {g['pair']} runs, 31 Dec 2026, WinferOS 2.2 on a cloud server (10 vCPUs, 32 GB); passed {g['passed']['winferos']} of {g['runs']['winferos']} against {g['passed']['macos']} of {g['runs']['macos']}. github.com"), wide=("top", 4), square=("top", 2)))
        # Five comparisons
        brief = ["Worktrees: axios (npm) and jotai (pnpm), from a warm cache or filled store; by hand with cp -c, cp -a, robocopy.", "Check: jotai, related tests against all tests.", "Search: grep, on Windows findstr; " + self.versions(self.rg, "ripgrep") + ".", self.versions(lambda s: self.git_versions()[s], "git") + "."]
        self.ns = []; pnpm, check, git = self.everyday_panels(); (n, nm) = self.npm()
        out.append(dict(id="five", name="Five comparisons", lead=["Five jobs,", "four systems."], sub="Fastest first. The big number is WinferOS against macOS.", kind="side", panels=[
            self.panel("worktree_npm", "New npm worktree, ready to test (others: npm ci)", self.four("worktree_npm"), n, nm, "vs npm ci on macOS", self.beside("worktree_npm")), pnpm,
            self.panel("search", "Search node_modules, built-in tools", self.four("search"), v("winferos", "search"), v("macos", "search"), "vs grep on macOS", self.beside("search")), check, git],
            foot=self.foot(ALL[1:], brief), wide=("cell", 2), square=("top", 1)))
        return out

    def slow(self):
        """The single slow run of a new machine, named wherever its median is shown."""
        a = stats.cell("winferos", self.data["winferos"], "vm_ready"); why = self.notes.get("outlier", {}).get("vm_ready")
        return f"One of the {a['n']} runs of a new machine on WinferOS took {stats.seconds(a['max'])}, {why['en']}." if why and a["max"] > 3 * a["median"] else ""

    def versions(self, f, tool, systems=ALL):
        by = {}
        for s in ALL:
            if s in self.data and s in systems: by.setdefault(f(s), []).append(LABEL[s])
        return f"{tool} " + ", ".join(f"{k} on {' and '.join(v)}" for k, v in by.items())

    def foot(self, systems, notes):
        m = self.m; ns = self.ns; days = " to ".join(dict.fromkeys((m["dates"][0], m["dates"][-1]))); runs = f"{min(ns)}" if min(ns) == max(ns) else f"{min(ns)} to {max(ns)}"
        return (f"Medians of {runs} runs, {days}. WinferOS {m['version']} in a VM with {m['vm_cpus']} CPUs, {m['vm_memory']} GB" + "".join(f"; {C.whom(self.data, s)}" for s in systems if s in self.data)
                + f". {m['cpu']}{', same computer for all' if m['same'] else '; different computers'}. " + " ".join(notes) + " github.com/RickyDane/WinferOS")

    # --- Drawing ---

    def missing(self, chart):
        """The systems without agent results. They're named below the measured ones, until results.csv has them."""
        return [s for s in ("windows", "debian") if s not in self.g["systems"]] if chart.startswith("agent_") else []

    def bars(self, p, chart, rows, x, y, w, step, ls):
        """Labels, bars and values. y is the top of the first bar."""
        c, th, soon = p.c, step * .6, self.missing(chart); lab = max([measure(r["label"], ls, 600) for r in rows] + [measure(LABEL[s], ls, 450) for s in soon]) + 12; val = max(measure(r["text"], ls, 600) for r in rows) + 10
        longest = max(r["value"] for r in rows); room = w - lab - val
        for k, r in enumerate(rows):
            by = y + k * step; base = by + th / 2 + ls * .35; length = max(4, r["value"] / longest * room)
            p.text(x, base, r["label"], ls, 600 if r["us"] else 450, c["on"] if r["us"] else c["quiet"])
            p.bar(x + lab, by, length, th, r, chart); p.text(x + lab + length + 9, base, r["text"], ls, 600, c["on"] if r["us"] else c["quiet"])
        for k, s in enumerate(soon, len(rows)): p.soon(x, y + k * step + th / 2 + ls * .35, lab, LABEL[s], ls, chart, s)

    def side(self, p, s, x, y, w, h, k):
        """The big number at the left, title and bars beside it, the fairer numbers below."""
        c, m = p.c, 18 * k; p.pane(x, y, w, h, 22 if k <= 1 else 26, s["of"]); nf = 12.5 * k; ts = 16 * k; ls = 13 * k; col = 178 * k
        note = wrap(s["note"], nf, 450, w - 2 * m) if s["note"] else []; below = len(note) * nf * 1.3 + (5 * k if note else 0)
        n = len(s["rows"]); free = h - 2 * (12 if h > 150 else 9) * k - ts - 8 * k - below; step = min(27 * k, free / n); ls = min(ls, step / .97)
        block = ts + 8 * k + step * n + below; top = y + (h - block) / 2
        p.text(x + m + col, top + ts * .8, s["title"], self.fit(s["title"], ts, 600, w - m - col - 12, -.015), 600, c["on"], -.015)
        self.bars(p, s["chart"], s["rows"], x + m + col, top + ts + 8 * k + step * .2, w - 2 * m - col, step, ls)
        bs = self.fit(s["big"], 56 * k, 700, col - 24 * k, -.05); mid = top + (block - below) / 2; vf = 13 * k; tall = bs * .72 + vf * 1.45 * (2 if s["more"] else 1)
        base = mid - tall / 2 + bs * .72
        p.text(x + m - 2, base, s["big"], bs, 700, c["big"], -.05); p.text(x + m, base + vf * 1.5, s["vs"], self.fit(s["vs"], vf, 450, col - 20 * k), 450, c["quiet"])
        if s["more"]: p.text(x + m, base + vf * 2.95, s["more"], self.fit(s["more"], vf * 1.08, 600, col - 20 * k), 600, c["on"])
        p.lines(x + m, y + h - (y + h - top - block) - (len(note) - 1) * nf * 1.3 - nf * .2, note, nf, 450, c["quiet"], nf * 1.3)

    def stack(self, p, s, x, y, w, h, k):
        """The big number on top, then what it is, then the fairer numbers or the bars."""
        c, m = p.c, 18 * k; p.pane(x, y, w, h, 22 if k <= 1 else 26, s["of"]); room = w - 2 * m; bs = (66 if s["rows"] else 50) * k; at = y + 15 * k + bs * .74
        p.text(x + m - 2, at, s["big"], bs, 700, c["big"], -.05); ts = 16.5 * k; at += ts * 1.55
        p.text(x + m, at, s["title"], self.fit(s["title"], ts, 600, room, -.015), 600, c["on"], -.015)
        if s["line"]:
            l = wrap(s["line"], 13.5 * k, 450, room); p.lines(x + m, at + 20 * k, l, 13.5 * k, 450, c["on"], 17 * k)
        if s["note"]:
            nf = 12.5 * k; l = wrap(s["note"], nf, 450, room); p.lines(x + m, y + h - 14 * k - (len(l) - 1) * nf * 1.28, l, nf, 450, c["quiet"], nf * 1.28)
        if s["rows"]:
            n = len(s["rows"]) + len(self.missing(s["chart"])); step = min(27 * k, (y + h - 14 * k - at - 9 * k) / n); self.bars(p, s["chart"], s["rows"], x + m, y + h - 14 * k - step * n + step * .2, room, step, 14 * k)

    def fit(self, text, size, weight, room, tight=0):
        while measure(text, size, weight, tight) > room: size -= .25
        return size

    def card(self, s, shape, mode):
        wide = shape == "wide"; w, h = (1200, 675) if wide else (1080, 1080); layout, cols = s[shape]; pad = 44 if wide else 50; gap = 12 if wide or len(s['panels']) != 5 else 9
        p = Pen(f"{s['id']}-{shape}-{mode}", w, h, mode, 12 if wide else 14); c = p.c
        fs = 12.5 if wide else 14.5; foot = wrap(s["foot"], fs, 450, w - 2 * pad); low = h - (26 if wide else 36)
        p.lines(pad, low - (len(foot) - 1) * fs * 1.36, foot, fs, 450, c["soft"], fs * 1.36)
        bottom = low - len(foot) * fs * 1.36 - 12; n = len(s["panels"]); x0, y0, x1 = pad, pad, w - pad; cells = n
        if layout == "left":
            x0 = 430; p.logo(pad, pad, self.png); room = x0 - pad - 30; ls = min(self.fit(l, 66, 700, room, -.045) for l in s["lead"]); p.lines(pad - 3, 190, s["lead"], ls, 700, c["ink"], ls * 1.0, -.045)
            p.lines(pad, 190 + (len(s["lead"]) - 1) * ls + 50, wrap(s["sub"], 20, 450, room, -.01), 20, 450, c["ink"], 27, -.01)
        elif layout == "top":
            size = 24 if wide else 26; p.logo(x1 - size * 2.15 - measure("WinferOS", size, 600, -.02), pad - 2, self.png, size)
            lead = s.get("short") or " ".join(s["lead"]); ls = self.fit(lead, 52 if wide else 64, 700, w - 2 * pad - 220, -.045); base = pad + ls * .74; p.text(pad - 2, base, lead, ls, 700, c["ink"], -.045)
            sf = 18 if wide else 20; l = wrap(s["sub"], sf, 450, w - 2 * pad, -.01); p.lines(pad, base + sf * 1.75, l, sf, 450, c["ink"], sf * 1.35, -.01); y0 = base + sf * 1.75 + (len(l) - 1) * sf * 1.35 + sf * .9
        else: cells += 1   # the headline takes the first place in the grid
        rows = -(-cells // cols); cw, ch = (x1 - x0 - gap * (cols - 1)) / cols, (bottom - y0 - gap * (rows - 1)) / rows
        if layout == "cell":
            p.logo(pad, pad - 2, self.png, 22); ls = min(self.fit(l, 44, 700, cw - 20, -.045) for l in s["lead"]); p.lines(pad - 2, pad + 82, s["lead"], ls, 700, c["ink"], ls, -.045)
            p.lines(pad + 0, pad + 82 + ls * (len(s["lead"]) - 1) + 26, wrap(s["sub"], 15, 450, cw - 20, -.01), 15, 450, c["ink"], 19, -.01)
        k = {("side", "wide"): 1, ("side", "square"): 1.14, ("stack", "wide"): 1, ("stack", "square"): 1.2}[s["kind"], shape]
        if s["id"] == "machines": k = 1.4 if wide else 2
        if s["id"] == "agents": k = 1.25 if wide else 1.6
        for i, q in enumerate(s["panels"], cells - n): getattr(self, s["kind"])(p, q, x0 + (i % cols) * (cw + gap), y0 + (i // cols) * (ch + gap), cw, ch, k)
        return p, p.svg(" ".join(s["lead"]), self.trial)

    # --- The main one: agents and speed in one picture ---

    def main_panels(self):
        """(agents, speed). The notes, the fairer second numbers, aren't drawn: ADVERTISING.md has them beside the picture. Agents has a bar for every system in results.csv, so Windows and Debian appear once they're in there."""
        v, g = self.val, self.g; self.ns = []
        def agent(m, title): a, b = self.agent("winferos", m), self.agent("macos", m); return dict(chart="agent_" + m, title=title, rows=sorted((self.agent(s, m) for s in g["systems"]), key=lambda r: r["value"]), big=f"−{g[m]['less']}%", of=[(f"−{g[m]['less']}%", a["key"], b["key"])], note="")
        def speed(chart, title, test, note, what="s"): r = self.four(test, None, what); r = [dict(x, text=x["text"] + " chars") for x in r] if what == "output_chars" else r; a, b = (next(x for x in r if x["system"] == s) for s in ("winferos", "macos")); return self.panel(chart, title, r, a, b, "", note)
        def hand(test, variant, what="s", words="By hand", systems=("debian", "macos")): return f"{words}: " + " · ".join(f"{x['label']} {x['text']}" for x in sorted((v(s, test, variant, what) for s in systems), key=lambda x: x["value"]))
        return [agent("calls", "Tool calls per task"), agent("tokens", "Tokens per task"), agent("seconds", "Time per task"), agent("cost", "Cost per task")], [
            speed("worktree_npm", "New npm worktree (vs npm ci)", "worktree_npm", hand("worktree_npm", "copy")),
            speed("worktree_disk", "Disk, 5 worktrees (vs npm ci)", "worktree_five", hand("worktree_five", "copy", "disk_mb"), "disk_mb"),
            speed("search", "Search node_modules (built-in)", "search", hand("search_rg", None, words="ripgrep", systems=("winferos", "debian", "macos")).replace("WinferOS ", "")),
            speed("git_status", "git status", "git_status", "Most of this gain is Linux's."),
            speed("check", "Check an edit (vs all tests)", "check", hand("check", "scoped", words="Same checks")),
            speed("check_output", "Check output (vs all tests)", "check", hand("check", "scoped", "output_chars", "Same checks"), "output_chars")]

    def main_foot(self):
        """How the main one was measured. It isn't on the picture: ADVERTISING.md has it beside it."""
        g = self.g; self.main_panels(); passed = ", ".join(f"{LABEL[s]} {g['passed'][s]} of {g['runs'][s]}" for s in g["systems"])
        return "Speed: m" + self.foot(ALL[1:], ["npm worktree: axios, 631 packages, from a warm cache. By hand: cp -a on Debian, cp -c on macOS. Check: jotai, related tests against pnpm test. Search: grep, on Windows findstr; " + self.versions(self.rg, "ripgrep") + "."])[1:].replace(" github.com", f" Agents: {g['tasks']} tasks, {sum(g['runs'].values())} runs, median per task, then the average; Claude Sonnet 5.6, high effort; list prices. Cloud server: 10 vCPUs, 32 GB. Passed: {passed}. github.com")

    def main(self, shape, mode):
        wide = shape == "wide"; w, h = (1600, 900) if wide else (1080, 1350); p = Pen(f"main-{shape}-{mode}", w, h, mode, .015 * h); c, g = p.c, self.g
        agents, speed = self.main_panels(); pad, gap, f = (52, 16, 18) if wide else (44, 14, 20.5); lead = "Fewer calls. Fewer tokens. Less waiting."
        size = 30 if wide else 26; logo = size * 2.15 + measure("WinferOS", size, 600, -.02); p.logo(w - pad - logo, pad - 6, self.png, size); ls = self.fit(lead, 58, 700, w - 2 * pad - logo - 24, -.045); y = pad + 42
        p.text(pad - 2, y, lead, ls, 700, c["ink"], -.045)
        vms = [LABEL[s] for s in g["systems"] if s not in ("winferos", "macos")]; places = "WinferOS 2.2 on a cloud server vs macOS on an M1 Pro MacBook" + (f". {' and '.join(vms)}: VMs on that kind of Mac" if vms else "")
        def label(y, name, text):
            """The heading of a group: what ran where. Returns where its panels begin."""
            big = f * 1.4; p.text(pad, y + big, name, big, 700, c["ink"], -.02); x = pad + measure(name, big, 700, -.02) + 14; l = wrap(text, f, 450, w - pad - x); p.lines(x, y + big, l, f, 450, c["ink"], f * 1.25); return y + big + (len(l) - 1) * f * 1.25 + f * .8
        def grid(panels, cols, y, height, bs, tall=False):
            cw = (w - 2 * pad - gap * (cols - 1)) / cols; ts = min(self.fit(q["title"], f * (1.3 if tall else 1.2), 600, cw - 2.2 * f - (0 if tall else measure(q["big"], bs, 700, -.05) + 16), -.015) for q in panels)
            for i, q in enumerate(panels): self.tile(p, q, pad + (i % cols) * (cw + gap), y + (i // cols) * (height + gap), cw, height, f, bs, ts, tall)
        y = label(y + f * 1.1, "Agents", f"{g['tasks']} tasks. {places}"); ar, sr = (1, 2) if wide else (2, 3); sh = f * (10 if wide else 9.9)
        below = f * (1.1 + 1.4 + .8) + sr * sh + (sr - 1) * gap; ah = (h - pad - below - y - (ar - 1) * gap) / ar
        grid(agents, len(agents) // ar, y, ah, f * (5.2 if wide else 3.4), wide)
        y = label(y + ar * ah + (ar - 1) * gap + f * 1.1, "Speed", f"WinferOS {self.m['version']} vs macOS. All four systems on one {self.m['cpu'].replace('Apple ', '')} MacBook")
        grid(speed, len(speed) // sr, y, sh, f * 2.1)
        return p, p.svg(lead, self.trial)

    def tile(self, p, s, x, y, w, h, f, bs, ts, tall=False):
        """Title and big number in one line (tall: the number above its title), bars over the full width."""
        c, m = p.c, f * 1.1; p.pane(x, y, w, h, 24, s["of"]); n = len(s["rows"]) + len(self.missing(s["chart"])); big = measure(s["big"], bs, 700, -.05)
        base = y + f * .8 + bs * .74; head = base + (ts * 1.6 if tall else 0) + f * .55
        bx = x + m - 2 if tall else x + w - m - big; p.text(bx, base, s["big"], bs, 700, c["big"], -.05)
        p.text(x + m, base + (ts * 1.6 if tall else 0), s["title"], ts, 600, c["on"], -.015)
        free = y + h - f * .75 - head; step = min(free / n, f * (2.1 if n < 4 else 1.75)); self.bars(p, s["chart"], s["rows"], x + m, head + (free - step * n) / 2 + step * .2, w - 2 * m, step, max(f, min(f * 1.1, step * .8)))

    def headline(self, shape, mode, picked, foe, versus):
        """The first card: worktrees and two more, large."""
        wide = shape == "wide"; w, h = (1200, 675) if wide else (1080, 1080); p = Pen(f"headline-{shape}-{mode}", w, h, mode, 12 if wide else 14); c, M = p.c, self.m; TABLE = self.table
        top = TABLE["worktree_npm", foe] if ("worktree_npm", foe) in TABLE and C.sound(TABLE["worktree_npm", foe]) else TABLE[picked[0][0], foe]
        lead = ["Worktrees", "ready in", f"{stats.seconds(top['ours']['median'])}."]
        ci = sorted((x["median"], f"{stats.seconds(x['median'])} on {LABEL[s]}") for s in ALL[1:] if s in self.data for x in [stats.cell(s, self.data[s], "worktree_npm")] if x)
        sub = f"WinferOS fills a new npm worktree from your main checkout. npm ci{' on the same Mac' if M['same'] else ''}: {', '.join(x for _, x in ci)}."
        notes = {"worktree_npm": "Worktrees: axios, 631 packages; npm ci from a warm cache; by hand with cp -c, cp -a, robocopy.", "check": "Check: jotai, winfer-check (related tests) against pnpm test (all tests).", "search": f"Search: grep, on Windows findstr; {self.versions(self.rg, 'ripgrep')}."}
        self.ns = [TABLE[i, foe][k]["n"] for i, _ in picked for k in ("ours", "theirs")]; foot = self.foot(ALL[1:], [notes[i] for i, _ in picked if i in notes])
        pad = 54 if wide else 60; p.logo(pad, pad, self.png); size = 66 if wide else 92; y0 = 196 if wide else 222
        p.lines(pad - 3, y0, lead, size, 700, c["ink"], size * .99, -.045)
        if wide: p.lines(pad, y0 + 2 * size * .99 + 54, wrap(sub, 20, 450, 340, -.01), 20, 450, c["ink"], 27, -.01)
        fs = 12.5 if wide else 15; lines = wrap(foot, fs, 450, w - 2 * pad); low = h - (30 if wide else 42); p.lines(pad, low - (len(lines) - 1) * fs * 1.42, lines, fs, 450, c["soft"], fs * 1.42)
        bottom = low - len(lines) * fs * 1.42 - 22; x0, y1, x1 = (450 if wide else pad), (pad if wide else 222 + 2 * 92 * .99 + 44), w - pad; gap = 14; ph = (bottom - y1 - gap * (len(picked) - 1)) / len(picked)
        for n, (id_, title) in enumerate(picked):
            t, py = TABLE[id_, foe], y1 + n * (ph + gap); rows = sorted(self.four(id_), key=lambda r: r["value"]); big = f"{stats.times(t['times'])}×"; bs = 66 if wide else 76; col = 196 if wide else 236
            p.pane(x0, py, x1 - x0, ph, 26, [(big, f"winferos/{id_}/{t['ours']['variant']}/s", f"{foe}/{id_}/{t['theirs']['variant']}/s")]); bs = self.fit(big, bs, 700, col - 42, -.05); mid = py + ph / 2
            p.text(x0 + 26, mid + bs * .26, big, bs, 700, c["big"], -.05); p.text(x0 + 29, mid + bs * .26 + 25, f"vs {versus[id_]} on {LABEL[foe]}", 13.5 if wide else 16, 450, c["quiet"])
            ts = 17.5 if wide else 21; fl = 12 if wide else 14.5; step = min(25 if wide else 32, (ph - ts - 34 - fl - 8) / len(rows)); th = step * .6; ty = mid - (ts * .75 + 14 + step * (len(rows) - 1) + th + 8 + fl) / 2 + ts * .75
            p.text(x0 + col, ty, title, ts, 600, c["on"], -.015); self.bars(p, id_, rows, x0 + col, ty + 14, x1 - x0 - col - 30, step, 13.5 if wide else 16)
            p.text(x0 + col, ty + 14 + step * (len(rows) - 1) + th + 8 + fl, self.beside(id_), fl, 450, c["quiet"])
        return p, p.svg(" ".join(lead), self.trial)

    # --- All measurements ---

    GROUPS = [("Worktrees", ["worktree_npm", "worktree_five", "worktree_pnpm", "worktree_python"]), ("Files and search", ["copy", "delete", "search", "search_rg", "find", "git_status"]), ("Checks", ["check", "types", "unit"]),
              ("Starting things", ["node_start", "shell_start"]), ("Machines and first use", ["vm_ready", "vm_start", "first_sqlite3", "first_gcc", "first_go"])]
    HINT = {"worktree_five": "side by side", "worktree_python": "flask", "worktree_npm": "axios, 631 packages", "worktree_pnpm": "jotai", "copy": "about 15,000 files", "delete": "the same files", "search": "built-in tools", "search_rg": "the same search", "find": "package.json in axios", "git_status": "axios",
            "check": "jotai, one file changed", "types": "jotai", "unit": "jotai", "node_start": "node -e 0", "shell_start": "bash, zsh and PowerShell: different programs", "vm_ready": "with Claude Code and Codex", "vm_start": "until the first command answers"}

    def way(self, s, test, v):
        ps = {"ps7": "PowerShell 7", "ps51": "PowerShell 5.1"}
        if test.startswith("worktree"): return {"warm": "fills it by itself", "install": {"worktree_pnpm": "pnpm install", "worktree_python": "uv sync"}.get(test, "npm ci"), "copy": "by hand, " + {"macos": "cp -c", "debian": "cp -a", "windows": "robocopy"}.get(s, "")}[v]
        if test.startswith("first_"): return "installs it by itself" if s == "winferos" else "apt-get install, by script"
        if v in ps: return {"copy": "Copy-Item, ", "delete": "Remove-Item, ", "search": "Select-String, ", "find": "Get-ChildItem, ", "shell_start": ""}[test] + ps[v]
        if test == "search_rg": return f"ripgrep {self.rg(s)}"
        if test == "git_status": return f"git {self.git_versions()[s]}"
        if test == "shell_start": return "zsh" if s == "macos" else "bash"
        if test == "vm_ready": return "install.sh" if s == "winferos" else "set up by a script"
        return {"cp": "cp -R", "clone": "cp -c (clones)", "robocopy": "robocopy", "rm": "rm -rf", "rd": "rd", "grep": "grep", "findstr": "findstr", "find": "find", "dir": "dir", "winfer-check": "winfer-check, related tests", "all": "pnpm test, all tests", "scoped": "related checks by hand", "tsc": "tsc", "vitest": "vitest", "node": "node", "limactl": "limactl start"}[v]

    def everything(self, mode):
        """Every test and every way of doing it, in one tall picture."""
        W, pad, gap, k = 1600, 64, 20, 1; cw = (W - 2 * pad - gap) / 2; m, step, ls, ts = 26, 29, 18, 23; self.ns = []; blocks = []
        def size(t, rows, notes): return 24 + ts + 16 + step * len(rows) + (len(notes) * 23 + 8 if notes else 0) + 16
        for group, tests in self.GROUPS:
            made = []
            for t in tests:
                rows = [dict(self.val(s, t, x["variant"]), way=self.way(s, t, x["variant"])) for s in ALL if s in self.data for x in stats.variants(s, self.data[s], t)]
                rows.sort(key=lambda r: r["value"]); notes = []
                for r in rows:
                    if not r["cell"]["rounds_agree"]: notes += wrap(f"The rounds disagree on {LABEL[r['system']]}: {' and '.join(stats.seconds(x) for x in r['cell']['round_medians'])}. Not an exact number.", 17, 600, cw - 2 * m)
                made.append((t, rows, notes, size(t, rows, notes)))
            blocks.append((group, made))
        heads = 250; y = heads; place = []
        for group, made in blocks:
            tops = [y + 62, y + 62]; place.append((group, y + 34))
            for b in made:
                i = 0 if tops[0] <= tops[1] else 1; place.append((b, pad + i * (cw + gap), tops[i])); tops[i] += b[3] + gap
            y = max(tops) + 16
        foot = wrap("Each chart has its own scale. " + self.foot(ALL[1:], ["npm ci, pnpm install and uv sync from a warm cache or filled store. Machines and first use were measured only on WinferOS and Debian. " + "A VPN was on during the whole run and may have slowed down downloads (new machine, first use)." if "AdGuard" in str(self.notes.get("run")) else "", self.slow()]), 17, 450, W - 2 * pad)
        H = round(y + 20 + len(foot) * 24 + 40); p = Pen(f"all-tall-{mode}", W, H, mode, 17); c = p.c
        p.logo(W - pad - 30 * 2.15 - measure("WinferOS", 30, 600, -.02), pad, self.png, 30); p.text(pad - 4, pad + 62, "Everything we measured.", 84, 700, c["ink"], -.045)
        tests = sum(len(x) for _, x in self.GROUPS); p.text(pad, pad + 112, f"All {tests} tests of the run and every way of doing them, fastest first, including those WinferOS loses or ties.", 25, 450, c["ink"], -.01)
        for q in place:
            if len(q) == 2: p.text(pad, q[1], q[0], 32, 700, c["ink"], -.03); continue
            (t, rows, notes, tall), x, top = q; p.pane(x, top, cw, tall); title = next(z["title"] for z in stats.TESTS if z["id"] == t)
            p.text(x + m, top + 24 + ts * .74, title, ts, 600, c["on"], -.015)
            if self.HINT.get(t): p.text(x + m + measure(title, ts, 600, -.015) + 12, top + 24 + ts * .74, self.HINT[t], 17, 450, c["quiet"])
            lab = max(measure(r["label"] + " ", ls, 600) + measure(r["way"], 17, 450) for r in rows) + 16; val = max(measure(r["text"], ls, 600) for r in rows) + 12; longest = max(r["value"] for r in rows)
            for i, r in enumerate(rows):
                by = top + 24 + ts + 16 + i * step; base = by + 9 + ls * .35; ink = c["on"] if r["us"] else c["quiet"]; length = max(4, r["value"] / longest * (cw - 2 * m - lab - val))
                p.text(x + m, base, r["label"], ls, 600, ink); p.text(x + m + measure(r["label"] + " ", ls, 600) + 2, base, r["way"], 17, 450, ink); p.bar(x + m + lab, by, length, 18, r, t); p.text(x + m + lab + length + 10, base, r["text"], ls, 600, ink)
            p.lines(x + m, top + 24 + ts + 16 + step * len(rows) + 18, notes, 17, 600, c["big"], 23)
        p.lines(pad, H - 40 - (len(foot) - 1) * 24, foot, 17, 450, c["soft"], 24)
        return p, p.svg("Everything we measured.", self.trial)
