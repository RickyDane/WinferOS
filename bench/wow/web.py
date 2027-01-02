#!/usr/bin/env python3
"""The pictures for a website: web.py [out folder]. Run it after make.py. Makes share/web/ with each picture as WebP at double resolution, and
manifest.json, which names its SVG, too: sizes, alt texts and captions in English and German. Needs cwebp, and macOS's sips for the PNGs in between.

The texts come from texts(), which make.py calls and writes to pictures.json; the numbers in them are those of the pictures."""
import concurrent.futures, hashlib, json, os, re, shutil, subprocess, sys, tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
CHARTS = {"worktree_npm": "Neuer npm-Worktree, bereit zum Testen (andere: npm ci)", "worktree_five": "Fünf npm-Worktrees gleichzeitig (andere: npm ci)", "worktree_disk": "Speicherplatz für fünf npm-Worktrees (andere: npm ci)", "worktree_pnpm": "Neuer pnpm-Worktree, bereit zum Testen",
          "search": "node_modules durchsuchen, mit eingebauten Werkzeugen", "git_status": "git status", "check": "Eine Änderung prüfen (andere: alle Tests)", "check_output": "Ausgabe der Prüfung (andere: alle Tests)", "vm_ready": "Eine neue Maschine, bereit für Agenten", "vm_start": "VM starten und einen Befehl ausführen",
          "agent_calls": "Tool-Aufrufe pro Aufgabe", "agent_tokens": "Tokens pro Aufgabe", "agent_seconds": "Zeit pro Aufgabe", "agent_cost": "Kosten pro Aufgabe, zu Listenpreisen"}
SAME = {"Same checks": "Dieselben Prüfungen", "same checks": "dieselben Prüfungen", "By hand": "Von Hand kopiert", "Most of this gain is Linux's": "Der größte Teil dieses Gewinns kommt von Linux"}
# id: (name, English caption, German caption)
WORDS = {"main": ("The main picture", "What changes for coding agents on WinferOS: fewer tool calls and tokens, and less waiting.", "Was sich für Coding-Agenten auf WinferOS ändert: weniger Tool-Aufrufe, weniger Tokens, weniger Warten."),
         "worktrees": ("Worktrees", "A new worktree is ready to test at once, as WinferOS fills it from the main checkout.", "Ein neuer Worktree ist sofort bereit zum Testen, denn WinferOS füllt ihn aus dem Haupt-Checkout."),
         "agents": ("Agents at work", "The same tasks with Claude Code, on WinferOS 2.2 and on macOS. Two different computers.", "Dieselben Aufgaben mit Claude Code, auf WinferOS 2.2 und auf macOS. Zwei verschiedene Rechner."),
         "windows": ("Against Windows 11", "WinferOS and Windows 11, each in a VM of the same size on the same Mac.", "WinferOS und Windows 11, jeweils in einer gleich großen VM auf demselben Mac."),
         "everyday": ("Everyday work", "Worktrees, checks, disk space and git on four systems.", "Worktrees, Prüfungen, Speicherplatz und git auf vier Systemen."),
         "machines": ("Machines", "From a disk image to a machine on which agents can work.", "Vom Festplatten-Image zur Maschine, auf der Agenten arbeiten können."),
         "overview": ("Overview", "The most important numbers, each with what it's compared with.", "Die wichtigsten Zahlen, jede mit dem, womit sie verglichen wird."),
         "five": ("Five comparisons", "Five everyday jobs on four systems, fastest first.", "Fünf alltägliche Aufgaben auf vier Systemen, das schnellste zuerst."),
         "all": ("All measurements", "Everything that was measured, also where WinferOS isn't ahead.", "Alles, was gemessen wurde, auch wo WinferOS nicht vorn liegt.")}


def german(t):
    t = re.sub(r"(?<=\d),(?=\d{3}\b)", "\0", t); t = re.sub(r"(?<=\d)\.(?=\d)", ",", t).replace("\0", ".")
    t = re.sub(r"(?<=\d)(?=[%¢])", " ", re.sub(r"(\d)k\b", r"\1 Tausend", t)); t = t.replace("WinferOS 2,2", "WinferOS 2.2")
    for a, b in {**SAME, " chars": " Zeichen", " characters": " Zeichen", " vs ": " gegen ", " on ": " auf "}.items(): t = t.replace(a, b)
    return t


def texts(draw, specs, picked, small):
    """[{id, name, alt, caption, shapes}] for every picture. small: a few tests for the one that shows all of them."""
    import cards
    agents, speed = draw.main_panels()
    quick = lambda ids: [dict(chart=i, title=t, rows=sorted(draw.four(i), key=lambda r: r["value"]), line="") for i, t in ids]
    sets = [("main", "card-main", ["tall", "wide"], agents + speed), ("worktrees", "card", ["wide", "square"], quick(picked))] + [(s["id"], f"card-{s['id']}", ["wide", "square"], s["panels"]) for s in specs] + [("all", "card-all", ["tall"], quick(small))]
    out = []
    for id_, file, shapes, panels in sets:
        name, en, de = WORDS[id_]; a, b = [], []
        for q in panels:
            big = f", {q['big']}" if q.get("big") and "%" in q["big"] else ""; title = CHARTS[q["chart"]]
            if id_ in ("windows", "overview"): title = re.sub(r" \(andere.*|, mit eingebauten.*", "", title)   # the values say what the others did
            values = "; ".join(f"{r['label']}: {r['text']}" for r in q["rows"]) or q["line"]; a.append(f"{q['title']}{big} – {values}"); b.append(f"{title}{german(big)} – {german(values)}")
        where = {"main": ("The agents ran on two different computers, a cloud server and a MacBook; the rest on one MacBook.", "Die Agenten liefen auf zwei verschiedenen Rechnern, einem Cloud-Server und einem MacBook, alles andere auf einem MacBook."), "agents": ("Two different computers, a cloud server and a MacBook.", "Zwei verschiedene Rechner, ein Cloud-Server und ein MacBook.")}.get(id_)
        soon = [cards.LABEL[s] for s in draw.missing("agent_")] if where else []
        if where: a.append(where[0].rstrip(".")); b.append(where[1].rstrip("."))
        if soon: a.append(f"Agent results for {' and '.join(soon)} are coming soon"); b.append(f"Die Agenten-Ergebnisse für {' und '.join(soon)} folgen")
        first = (f"Bar charts of all 20 tests, most of them on WinferOS, macOS, Debian 13 and Windows 11. {len(small)} of them", f"Balkendiagramme aller 20 Tests, die meisten auf WinferOS, macOS, Debian 13 und Windows 11. {len(small)} davon") if id_ == "all" else ("WinferOS in numbers", "WinferOS in Zahlen") if id_ == "overview" else ("Bar charts, lowest first", "Balkendiagramme, das Niedrigste zuerst")
        out.append({"id": id_, "file": file, "shapes": shapes, "name": name, "alt": {"en": f"{first[0]}. {'. '.join(a)}.", "de": f"{first[1]}. {'. '.join(b)}."}, "caption": {"en": en, "de": de}})
        if id_ == "main":   # the fairer second numbers aren't on it, so a page should have them below it
            out[-1]["note"] = {"en": ". ".join(f"{q['title']} – {q['note'].rstrip('.')}" for q in speed) + ".", "de": ". ".join(f"{CHARTS[q['chart']]} – {german(q['note'].rstrip('.'))}" for q in speed) + ".", "measured": draw.main_foot()}
    return out


def sha(path):
    with open(path, "rb") as f: return hashlib.sha256(f.read()).hexdigest()[:16]


def main(out):
    web = f"{out}/web"; pictures = json.load(open(f"{out}/pictures.json"))
    if not shutil.which("cwebp") or not shutil.which("sips"): sys.exit("cwebp or sips is missing")
    shutil.rmtree(web, ignore_errors=True); os.makedirs(web); made = []
    def one(job):
        picture, shape, mode, tmp = job; name = f"{picture['file']}-{shape}-{mode}"; svg = open(f"{out}/{name}.svg").read(); w, h = map(int, re.search(r'width="(\d+)" height="(\d+)"', svg).groups()); to = f"winferos-{picture['id']}-{shape}-{mode}"
        big = f"{tmp}/{name}"; open(big + ".svg", "w").write(svg.replace(f'width="{w}" height="{h}"', f'width="{2 * w}" height="{2 * h}"', 1))
        subprocess.run(["sips", "-s", "format", "png", big + ".svg", "--out", big + ".png"], check=True, capture_output=True)
        subprocess.run(["cwebp", "-quiet", "-preset", "drawing", "-q", "82", "-m", "6", "-sharp_yuv", "-metadata", "none", big + ".png", "-o", f"{web}/{to}.webp"], check=True, capture_output=True)
        return picture["id"], shape, mode, w, h, {"webp": {"file": f"{to}.webp", "width": 2 * w, "height": 2 * h, "bytes": os.path.getsize(f"{web}/{to}.webp")}, "svg": {"file": f"../{name}.svg", "bytes": os.path.getsize(f"{out}/{name}.svg"), "sha256": sha(f"{out}/{name}.svg")}}
    with tempfile.TemporaryDirectory() as tmp, concurrent.futures.ThreadPoolExecutor(6) as pool:
        made = list(pool.map(one, [(x, s, m, tmp) for x in pictures for s in x["shapes"] for m in ("dark", "light")]))
    for x in pictures:
        x["shapes"] = {s: {"width": next(d[3] for d in made if d[:2] == (x["id"], s)), "height": next(d[4] for d in made if d[:2] == (x["id"], s)), **{m: next(d[5] for d in made if d[:3] == (x["id"], s, m)) for m in ("dark", "light")}} for s in x["shapes"]}; del x["file"]
    with open(f"{web}/manifest.json", "w") as f:
        json.dump({"about": "width and height of a shape are in CSS pixels, for the img tag; the WebP has twice as many. note: what isn't on the main picture and belongs below it. The SVGs have their letters as outlines and the logo inside, so they need no font and no other file. Made by bench/wow/web.py.", "pictures": pictures}, f, indent=1, ensure_ascii=False); f.write("\n")
    size = sorted(d[5]["webp"]["bytes"] for d in made); print(f"made {len(made)} WebP pictures in {os.path.relpath(web)}: {size[0] // 1000} to {size[-1] // 1000} kB, {sum(size) / 1e6:.1f} MB in all")


if __name__ == "__main__": main(sys.argv[1] if len(sys.argv) > 1 else f"{HERE}/share")
