# compare.py CASES [locale..]: runs each case with GNU's tool and with ours; run.sh sets it up.
import json, os, subprocess, sys, collections
from concurrent.futures import ThreadPoolExecutor
H = os.path.expanduser('~'); os.chdir(os.environ['CORPUS'])
cases = [json.loads(l) for l in open(sys.argv[1])]
langs = sys.argv[2:] or ['', 'C.UTF-8']
def run(path, c, lang):
    env = {'PATH': '/usr/bin:/bin', 'HOME': H}
    if lang: env['LANG'] = lang
    src = open(c['i'], 'rb') if c.get('i') else None
    data = None
    if src and c.get('pipe', True): data = src.read(); src.close(); src = None
    try:
        p = subprocess.run([c['t']] + [a.encode('utf-8', 'surrogatepass') for a in c['a']], executable=path + c['t'], env=env, stdin=src if src else (None if data is not None else subprocess.DEVNULL), input=data, stdout=subprocess.PIPE, stderr=subprocess.STDOUT if data is None or True else None, timeout=30)
    except subprocess.TimeoutExpired: return ('timeout', b'')
    except (ValueError, OSError) as e: return ('bad', b'')
    return (p.returncode, p.stdout)
def one(x):
    c, lang = x
    s = run(os.environ['TOOLS'], c, lang)
    if s[0] == 99: return (c, lang, 'gnu', None, None)
    g = run('/usr/bin/', c, lang)
    if g == s: return (c, lang, 'same', None, None)
    return (c, lang, 'DIFF', (g[0], g[1][:4 << 20]), (s[0], s[1][:4 << 20]))
n = collections.defaultdict(collections.Counter); shown = collections.Counter(); kinds = collections.Counter()
with ThreadPoolExecutor(int(os.environ.get('J', 8))) as ex:
    for c, lang, r, g, s in ex.map(one, [(c, l) for c in cases for l in langs]):
        n[c['t']][r] += 1
        if r == 'DIFF' and shown[c['t']] < int(os.environ.get('SHOW', 6)):
            shown[c['t']] += 1
            gl, sl = g[1].split(b'\n'), s[1].split(b'\n')
            k = next((i for i in range(min(len(gl), len(sl))) if gl[i] != sl[i]), min(len(gl), len(sl)))
            print('DIFF', repr(lang), c['t'], json.dumps(c['a'])[:200], 'in=', c.get('i'), 'rc', g[0], s[0], 'line', k, '\n   gnu ', gl[k:k+1][:1] and gl[k][:140], '\n   ours', sl[k:k+1] and sl[k][:140])
        if r == 'gnu': kinds[c['t']] += 1
for t, v in n.items(): print(t, dict(v))
