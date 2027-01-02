#!/usr/bin/env python3
"""sort-disk.py <folder with our sort> [seed]: sort with less memory than its input needs, so that it goes through a temporary file.

GNU's sort is the measure for what comes out. Besides that: memory stays within -S however the lines are, nothing is left in the
temporary folder whatever ends a sort, and a full disk never makes a shorter result. SMALL=<folder of a few MB> is the full disk."""
import os, random, shutil, signal, subprocess, sys, tempfile, time
OURS, GNU = sys.argv[1] + '/sort', os.environ.get('GNU', '/usr/bin/') + 'sort'
r = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
d = tempfile.mkdtemp(dir='/var/tmp'); tmp = d + '/tmp'; os.mkdir(tmp); os.chdir(d)
failed = 0
def ok(what, good, why=''):
    global failed
    print('ok     ' if good else 'FAILED ', what, '' if good else why); failed += not good
def run(exe, args, data=b'', **env):
    p = subprocess.run(['sort'] + args, executable=exe, input=data, capture_output=True, env={'PATH': '/usr/bin:/bin', 'TMPDIR': tmp, **env})
    return p.returncode, p.stdout, p.stderr
def put(name, b):
    with open(name, 'wb') as f: f.write(b)

# Every option, in the locales people have, with runs of a few lines and of many.
words = ['alpha', 'Beta', 'gamma-2', '10', '9', '-3.5', '2K', '1M', 'JAN', 'feb', '1.10', 'v1.9', '', 'é', '  x']
put('mid', ''.join('%d %s %s\n' % (r.randrange(3000), r.choice(words), r.choice(words)) for _ in range(40000)).encode())
put('bare', b'b\na\n\n\nc'); put('empty', b''); put('zero', b'b\0a\0\0c\0a'); put('long', b'zz\n' + b'y' * 300000 + b'\naa\n' + b'y' * 300000 + b'a\n' + b'm' * 200000)
put('lines', b'\n' * 50000); put('list', b'mid\0bare\0long\0')
put('m1', run(GNU, ['-n', 'mid'])[1]); put('m2', run(GNU, ['-n', 'long', 'bare'])[1])
bad = []
for args in ['', '-n', '-g', '-h', '-V', '-M', '-r', '-u', '-s -k2,2', '-k2,2 -k1,1nr', '-f -u', '-d -k2', '-t- -k2', '-u -k2,2n', '-z', '-n -r -u', '-k1,1n -s', '--batch-size=2', '--batch-size=3 -u', '--parallel=1', '-c', '-C -n', '-m -n m1 m2 m1', '-m -n -u --batch-size=2 m1 m2 m1 m2', '--files0-from=list', '--debug -k2,2']:
    args = args.split(); given = any(a.startswith(('m1', '--files0')) for a in args)
    for f in [[]] if given else [['mid'], ['bare'], ['zero'], ['long'], ['empty'], ['lines'], ['-']] + ([] if '-c' in args or '-C' in args else [['mid', 'bare', 'long', '-', 'mid']]):
        for lang in ['C', 'C.UTF-8']:
            data = open('mid', 'rb').read() if '-' in f else b''
            want = run(GNU, args + f, data, LC_ALL=lang)
            for size in ['3K', '200K']:
                got = run(OURS, ['-S', size] + args + f, data, LC_ALL=lang)
                # What --debug says about the locale is its own matter.
                if got != want and not ('--debug' in args and got[:2] == want[:2]): bad.append((args, f, lang, size, want[0], got[0], got[2][:200]))
ok('every option gives the same with runs on disk', not bad, bad[:5])

# Around the limits: inputs that fit just so and just not, in bytes and in lines.
bad = []
for _ in range(600):
    size = r.choice([0, 1, 100, 1000, 4096, 5000]); n = max(0, size + r.randrange(-4, 5)); k = r.choice([1, 2, 3, 50, n + 1])
    t = bytearray(r.choice(b'abc') for _ in range(n))
    for i in range(0, n, k): t[i] = 10
    a = ['-S%db' % max(0, r.choice([size, n, n + 48 * t.count(10), n + 48 * t.count(10) + r.randrange(-50, 50)]))] + r.choice([[], ['-u'], ['-r'], ['-n'], ['-s', '-k1,1']])
    if run(OURS, a, bytes(t)) != run(GNU, a[1:], bytes(t)): bad.append((a, n, k))
ok('inputs around the limits', not bad, bad[:5])

for a in [['-o', 'mid2', 'mid2'], ['-u', '-o', 'mid2', 'bare', 'mid2'], ['-m', '-n', '-o', 'mid2', 'm1', 'mid2']]:
    res = []
    for exe in (GNU, OURS): shutil.copy('m1', 'mid2'); res.append((run(exe, ['-S3K'] + a), open('mid2', 'rb').read()))
    ok('onto an input: ' + ' '.join(a), res[0] == res[1])

bad = [s for s in ['1', '0', '+3', ' 7', '1b', '1K', '1k', '2M', '1%', '50%', '16383P', '1B', '1Y', '1kB', '99999999999999999999', 'x', '-1', '', '1.5', '5q'] if run(OURS, ['-S' + s, 'bare'] if s else ['-S', s, 'bare']) != run(GNU, ['-S' + s, 'bare'] if s else ['-S', s, 'bare'])]
ok('-S as GNU reads it', not bad, [(s, run(OURS, ['-S', s, 'bare']), run(GNU, ['-S', s, 'bare'])) for s in bad])
ok('-c with -z', run(OURS, ['-cz', 'zero']) == run(GNU, ['-cz', 'zero']))
ok('a folder that is not there', run(OURS, ['-S1b', '-T', d + '/none', 'mid'])[:2] == (2, b''))
ok('input that fits needs no folder', run(OURS, ['-T', d + '/none', 'mid']) == run(GNU, ['mid']))

# Peak memory, with -S 20M, for 60 MB each; a line of its own is as long as it is.
def peak(args):
    p = subprocess.Popen(['sort'] + args, executable=OURS, stdout=subprocess.DEVNULL, env={'TMPDIR': tmp}); kb = 0
    while p.poll() is None:
        try: kb = max([kb] + [int(l.split()[1]) for l in open('/proc/%d/status' % p.pid) if l.startswith('VmHWM')])
        except (FileNotFoundError, ProcessLookupError): pass
        time.sleep(.002)
    return p.returncode, kb >> 10
for what, make in [('empty lines', lambda f: f.write(b'\n' * (60 << 20))), ('short lines', lambda f: [f.write(bytes(r.choice(b'0123456789\n') for _ in range(1 << 16)) * 16) for _ in range(60)]),
                   ('long lines', lambda f: [f.write(b'%d' % r.randrange(10) * (1 << 20) + b'\n') for _ in range(60)]), ('log lines', lambda f: [f.write(b'%08d 2027-01-01 some text of a log line\n' % r.randrange(10 ** 8)) for _ in range(1300000)])]:
    with open('big', 'wb') as f: make(f)
    for a in [[], ['-n'], ['-u', '-k1,1']]:
        st, mb = peak(['-S20M'] + a + ['big'])
        ok('memory for %s %s: %d MB' % (what, ' '.join(a), mb), st == 0 and 5 < mb < 32, (st, mb))
    if what == 'log lines':
        want = run(GNU, ['-S20M', 'big']); ok('and the right result', run(OURS, ['-S20M', 'big']) == want)

# Lines that don't fit, where there is 150 MB (a limit, as a machine of that size would take long): an error, and the result's file stays.
import resource
with open('wide', 'wb') as f: [f.write(c * (100 << 20) + b'\n') for c in (b'b', b'a')]
st, mb = peak(['-S1M', 'wide'])
ok('two lines of 100 MB take %d MB' % mb, st == 0 and mb < 240, (st, mb))
for a, limit in [(['wide'], 150), (['-S1M', 'wide'], 450), (['-m', 'wide', 'wide'], 450), (['-u', '-S1M', 'wide'], 700)]:
    put('out', b'as it was\n')
    p = subprocess.run(['sort', '-T', tmp, '-o', 'out'] + a, executable=OURS, capture_output=True, preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_AS, (limit << 20, limit << 20)))
    ok('lines too long for the memory: ' + ' '.join(a), p.returncode == 2 and p.stderr == b'sort: memory exhausted\n' and ('-m' in a or open('out', 'rb').read() == b'as it was\n'), (p.returncode, p.stderr))

p = subprocess.run(['sort', '-S1M', '-T', tmp, 'wide', 'wide'], executable=OURS, capture_output=True, preexec_fn=lambda: resource.setrlimit(resource.RLIMIT_AS, (1400 << 20, 1400 << 20)))
ok('and with room for them they are sorted', p.returncode == 0 and p.stdout == (b'a' * (100 << 20) + b'\n') * 2 + (b'b' * (100 << 20) + b'\n') * 2, (p.returncode, p.stderr))

# Ended at any moment: nothing is left. The runs are in a file without a name.
left = 0
for i in range(60):
    sig = [signal.SIGTERM, signal.SIGINT, signal.SIGKILL][i % 3]
    p = subprocess.Popen(['sort', '-S2M', '-T', tmp, 'big'], executable=OURS, stdout=subprocess.DEVNULL); time.sleep(r.random() * .5); p.send_signal(sig); p.wait(); left += len(os.listdir(tmp))
p = subprocess.Popen(['sort', '-S2M', '-T', tmp, 'big'], executable=OURS, stdout=subprocess.PIPE, preexec_fn=lambda: signal.signal(signal.SIGPIPE, signal.SIG_DFL)); p.stdout.read(100); p.stdout.close()
ok('a closed pipe ends it', p.wait() == -signal.SIGPIPE); left += len(os.listdir(tmp))
ok('nothing is left after 60 signals', left == 0, left)

# $TMPDIR in memory would take the memory that the runs are to save. -T is taken as it is.
if os.path.isdir('/dev/shm'):
    for env, args, where in [({'TMPDIR': '/dev/shm'}, [], '/var/tmp'), ({}, ['-T', '/dev/shm'], '/dev/shm')]:
        p = subprocess.Popen(['sort', '-S1b'] + args, executable=OURS, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, env=env)
        p.stdin.write(b'b\na\n' * 9000); p.stdin.flush(); time.sleep(.5)
        fds = [os.readlink('/proc/%d/fd/%s' % (p.pid, x)) for x in os.listdir('/proc/%d/fd' % p.pid)]; p.stdin.close(); p.wait()
        ok('with %s %s the runs are in %s' % (env, args, where), any(x.startswith(where + '/') for x in fds), fds)

small = os.environ.get('SMALL')
if small:
    put('out', b'as it was\n')
    a = run(OURS, ['-S2M', '-T', small, 'big']); b = run(OURS, ['-S2M', '-T', small, '-o', 'out', 'big']); g = run(GNU, ['-S2M', '-T', small, 'big'])
    ok('a full disk: exit %d, GNU\'s %d, no output' % (a[0], g[0]), a[:2] == g[:2] == (2, b'') and b[0] == 2, (a[0], a[2], b[0]))
    ok('and the result\'s file stays as it was', open('out', 'rb').read() == b'as it was\n'); ok('and nothing is left there', not os.listdir(small))
    o = run(OURS, ['-S2M', '-o', small + '/out', 'big']); ok('a result that does not fit is an error', o[0] == 2 and b'No space left' in o[2], o)
else: print('skipped: a full disk (no SMALL)')
os.chdir('/'); shutil.rmtree(d)
sys.exit(failed > 0)
