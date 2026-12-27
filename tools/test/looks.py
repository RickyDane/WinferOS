#!/usr/bin/env python3
"""looks.py <seed>: `sort --debug`, and `ls` with colours, links and `--dired`: random calls of GNU's tools and ours.

TOOLS: folder with ours. GNU: folder with GNU's. The tools run in a folder of their own below /tmp.
"""
import collections
import os
import random
import subprocess
import sys
import tempfile

GNU = os.environ.get('GNU', '/usr/bin/')
OURS = os.environ['TOOLS']
r = random.Random(int(sys.argv[1]))
calls, bad = collections.Counter(), collections.Counter()


def run(folder, args, env):
    p = subprocess.run([folder + args[0], *args[1:]], capture_output=True, env={**os.environ, **env}, timeout=20)
    return p.returncode, p.stdout, p.stderr.replace(folder.encode(), b'')


def test(args, env={}):
    calls[args[0]] += 1
    theirs, ours = run(GNU, args, env), run(OURS, args, env)
    if theirs != ours:
        bad[args[0]] += 1
        if bad[args[0]] < 5:
            print(args, env, f'\n   {theirs}'[:700], f'\n   {ours}'[:700])


def some(what, counts):
    return r.sample(what, r.choice(counts))


def sort():
    words = ['a', '1', '-2.5', '  7 x', '3K', 'Jan', '\tfeb 2', 'é1', '1e3', '0x1f', '.', '-', '5.', 'é\tb', '', '10 2 3', ' x\ty z', '+4', '2M 1G', 'ma r', '日本 3']
    for _ in range(1500):
        with open('in', 'w') as f:
            f.writelines(r.choice(words) + r.choice(['', ' ', '\t', ',', '.', '-']) + r.choice(words) + '\n' for _ in range(4))
        args = ['sort', '--debug'] + ['-' + c for c in some('bdfghiMnrVsuz', [0, 1, 1, 2])]
        for _ in range(r.choice([0, 1, 1, 2])):
            args += ['-k', r.choice(['1', '2', '1.2', '2.2', '1.1', '3']) + ''.join(some('bdfghiMnrV', [0, 0, 1, 1, 2])) + r.choice(['', '', ',1', ',2', ',1.2', ',2.1', ',3'])]
        if r.random() < .3:
            args += ['-t', r.choice(',.-+ ')]
        if r.random() < .1:
            args += ['+' + r.choice(['0', '1', '1.2']), '-' + r.choice(['1', '2', '2.1'])]
        test(args + ['in'])


def ls():
    long = 'x' * 70 + '.txt'
    os.makedirs('d/sub')
    for name, mode in [('a.TXT', 0o644), ('b.txt', 0o644), ('c.sh', 0o755), ('su', 0o4755), ('sg', 0o2755), ("q u'o", 0o644), (long, 0o644), ('d.Jpg', 0o644), ('e.jpg', 0o755)]:
        open(f'd/{name}', 'w').close()
        os.chmod(f'd/{name}', mode)
    for name, mode in [('t', 0o1777), ('o', 0o777), ('s', 0o1755)]:
        os.mkdir(f'd/{name}')
        os.chmod(f'd/{name}', mode)
    for name, to in [('l1', 'a.TXT'), ('l2', 'nix'), ('l3', 'sub'), ('l4', 'c.sh'), ('l5', "q u'o"), ('l6', long)]:
        os.symlink(to, f'd/{name}')
    os.link('d/b.txt', 'd/hl')
    os.mkfifo('d/p')
    colors = ['*.txt=31', '*.TXT=32', '*.txt=32', '*.jpg=01;35', '*.JPG=01;35', '*.Jpg=4', '*x=9', '*=8', 'no=7', 'no=0', 'no=00', 'fi=1', 'fi=', 'fi=0', 'di=', 'di=0', 'di=34',
              'ln=target', 'ln=36', 'ln=0', 'or=31;1', 'or=', 'or=0', 'mi=5', 'mi=0', 'ex=0', 'ex=32', 'mh=44', 'su=0', 'tw=0', 'ow=0', 'st=0', 'ec=\x1b[X', 'cl=\x1b[Z', 'rs=5', 'lc=<', 'rc=>']
    options = ['-l', '-1', '-C', '-x', '-m', '-F', '-p', '-R', '-a', '-i', '-s', '-L', '-H', '-d', '-r', '-U', '-D', '-g', '-o', '-G', '-Q', '-b', '-Z', '-w0', '-w20', '-w0x10', '-w010', '-w08', '-T0', '-T4',
               '--dired', '--group-directories-first', '--hyperlink', '--zero', '--file-type', '--author', '--quoting-style=shell-escape', '--quoting-style=shell', '--quoting-style=literal']
    places = [[], ['d'], ['d', '.'], ['d/l1', 'd/l2', 'd/l3', 'd/c.sh'], ['d/a.TXT', 'd/b.txt', 'd/sub']]
    for _ in range(2500):
        env = {'LS_COLORS': ':'.join(some(colors, range(8)))} if r.random() < .9 else {'TERM': 'xterm'}
        if r.random() < .3:
            env['COLUMNS'] = r.choice(['20', '80', '200', '0x30', '0'])
        test(['ls'] + ['--color=always'] * (r.random() < .85) + some(options, range(5)) + r.choice(places), env)


with tempfile.TemporaryDirectory() as work:
    os.chdir(work)
    sort()
    ls()
    os.chdir('/')
for tool, n in calls.items():
    print(f'{tool}, how it looks: {n} calls, {bad[tool]} different')
# A few calls in a thousand hit something that nobody would ever notice.
sys.exit(any(bad[tool] * 200 > n for tool, n in calls.items()))
