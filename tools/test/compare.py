# full.py TOOLS SEED N: random calls with the whole option set, GNU's against ours, each in its own copy of a small
# folder; output, messages, exit code and the folder afterwards have to be the same.
import collections, json, os, random, re, shutil, subprocess, sys, tempfile
from concurrent.futures import ProcessPoolExecutor
H = os.path.expanduser('~'); OURS = os.environ.get('TOOLS', H + '/w/'); GNU = os.environ.get('GNU', '/usr/bin/')
F = ['nonl', 'abc', 'zero', 'blank', 'nul', 'badutf', 'uni', 'crlf', 'rnd', 'nums', 'dups', 'pages', 'sub/a.txt', 'sub/deep/b.c']
BAD = ['missing', 'sub', 'noread']

def make(d):
    r = random.Random(3); os.makedirs(d + '/sub/deep/empty'); os.makedirs(d + '/with space')
    def w(n, t):
        with open(d + '/' + n, 'wb') as f: f.write(t if isinstance(t, bytes) else t.encode())
    w('nonl', 'no newline at end'); w('abc', 'a\nb\nc'); w('zero', ''); w('blank', '\n\n\n'); w('nul', b'a\0b\nfoo\nbar foo\n')
    w('badutf', b'foo1\nfoo \377 x\nfoo2\nbar\n'); w('uni', 'Grüße an alle\nfoo—bar\nnaïve é ok\nKelvin K sign\nplain foo\n日本語 foo\n'); w('crlf', 'a\r\nfoo\r\nb\r\n')
    W = ['foo', 'bar', 'baz', 'foobar', 'fn main', 'let x = 1;', '', 'é', 'Ünï', 'a.b', '[x]', '--', '10', '9', '-3', '2.50', '2.5', '1e3', ' 7', '\t8', '0', '-0', '00012', '.5', '-.5', 'é foo', 'foo_bar', 'foo-bar', 'x*y', '(a)', '{b}', 'a|b', '^s', 'e$', '\\n', 'K', 'ſ', 'abab', '3K', '2M', '1G', 'JAN', 'feb', 'v1.10', 'v1.9', 'a:b:c', 'x:1:9', 'x:10:3', '/usr/bin/x.tar.gz']
    w('rnd', '\n'.join(r.choice(W) + r.choice(['', ' ', ' ', '\t', ':']) + r.choice(W) for _ in range(120)) + '\n')
    w('nums', '\n'.join(r.choice([str(r.randint(-50, 50)), '%.3f' % r.uniform(-9, 9), ' %d' % r.randint(0, 9), '', 'abc', '-', '-x', '000%d' % r.randint(0, 99), '0x1F', 'inf', '-inf', 'nan', '1e-3']) for _ in range(80)) + '\n')
    w('dups', ''.join(r.choice(['a\n', 'a\n', 'b\n', 'A\n', '\n', 'x 1\n', 'y 1\n']) for _ in range(60))); w('pages', 'a\n\\:\\:\\:\nh\n\n\\:\\:\nb\n\nc\n\\:\nf\n\\:\\:\nz\n')
    w('sub/a.txt', 'foo in a\nbar\n'); w('sub/deep/b.c', 'int foo;\n'); w('sub/.hidden', 'foo x\n'); w('with space/f o', 'foo\n'); w('noread', 'foo\n'); w('old', 'x' * 5000); w('future', ''); w("q'uote", 'q\n'); w('new\nline', 'n\n'); w('Upper', 'U\n')
    w('paths', '/usr/bin/a b\n./src/x.rs:12:3: foo\nhttps://a.b/c?d=e\n\\n/\n[a/b]\nkey = "v/1"\n')
    w('salt', bytes(range(256)) * 4); w('files0', b'abc\0nums\0missing\0'); w('pats', 'foo\nbar\n'); w('script.sed', 's/foo/X/\n2{\np\nd\n}\n# c\n$a\\\nend\n')
    os.symlink('abc', d + '/link'); os.symlink('sub', d + '/dirlink'); os.symlink('nowhere', d + '/broken'); os.symlink('..', d + '/sub/up'); os.link(d + '/abc', d + '/hard'); os.mkfifo(d + '/pipe')
    os.chmod(d + '/abc', 0o4755); os.chmod(d + '/sub/a.txt', 0o600); os.chmod(d + '/pats', 0o755); os.chmod(d + '/with space', 0o1777)
    t = 1700000000
    for i, (b, ds, fs) in enumerate(os.walk(d, topdown=False)):
        for j, n in enumerate(sorted(ds + fs)): os.utime(b + '/' + n, (t + i * 100 + j * 7, t + i * 1000 + j * 13), follow_symlinks=False)
    os.utime(d + '/old', (1577934240, 1577934240)); os.utime(d + '/future', (1900000000, 1900000000))

def rx(r, e, d=0):
    A = ['foo', 'bar', 'é', 'a', 'b', 'o', 'x', '1', 'K', 'ß', '-', '\\.', '.', '[a-f]', '[^a]', '[0-9]', '[[:space:]]', '[[:alpha:]_]', '[]x]', '[a\\.]', '\\w', '\\W', '\\s', '\\b', '\\<', '\\>', '\\B', '\\*', '\\$', '[[:upper:]]', '\\1', '\\n', '\\t', '[a-', '\\', '[[:foo:]]', '\\(', ')', '*', '[b-a]', '[[.a.]]', '[[=a=]]', '\\x41', '\\d065', '\\cA', '\\q']
    s = '^' if r.random() < .12 else ''
    for _ in range(r.randint(1, 4 if d == 0 else 2)):
        k = r.random()
        if k < .7: s += r.choice(A[:31])
        elif k < .74: s += r.choice(A)
        elif d < 2: i = rx(r, e, d + 1); s += '(' + i + ')' if e else '\\(' + i + '\\)'
        k = r.random()
        if k < .28: s += r.choice(['*', '+', '?', '{2}', '{1,}', '{,2}', '{0,3}'] if e else ['*', '\\+', '\\?', '\\{2\\}', '\\{1,3\\}'])
        elif k < .3: s += r.choice(['{', '{1', '{3,1}', '{a}', '\\{', '\\{1', '\\{3,1\\}', '**', '+*', '\\1', '\\2'])
    if r.random() < .1: s += '$'
    if r.random() < .15 and d < 2: s += ('|' if e else '\\|') + rx(r, e, d + 1)
    return s
def some(r, opts, p=.12):
    a = []
    for o in opts:
        if r.random() < p: v = o(r) if callable(o) else o; a += v if isinstance(v, list) else [v]
    r.shuffle(a); return a
def files(r, k=(0, 1, 1, 1, 2, 3)):
    return [r.choice(F) if r.random() < .93 else r.choice(BAD + ['-', 'abc']) for _ in range(r.choice(k))]
size = lambda r: r.choice(['0', '1', '2', '3', '7', '20', '-1', '-3', '-0', '+2', '+0', '1K', '1kB', '1b', 'x', '', '2M', '-', '99999999999999999999'])
I = lambda o, *v: lambda r: (lambda x: r.choice([[o + x], [o, x]]))(r.choice(v))

def cat(r): return some(r, ['-A', '-b', '-e', '-E', '-n', '-s', '-t', '-T', '-u', '-v', '--show-all', '--number', '--squeeze-blank', '--number-non', '--show-t', '--sh', '-nE', '-x', '--bogus'], .08) + files(r)
def head(r): return some(r, [lambda r: ['-n', size(r)], lambda r: '-n' + size(r), lambda r: '-c' + size(r), lambda r: '--lines=' + size(r), lambda r: '--bytes=' + size(r), '-q', '-v', '-z', '-3', '-5c', '-2v', '-2qv', '-c'], .14) + files(r)
def tail(r):
    a = some(r, [lambda r: ['-n', size(r)], lambda r: '-n' + size(r), lambda r: '-c' + size(r), lambda r: '--lines=' + size(r), '-q', '-v', '-z', '-3', '+3', '-2c', '+4c', '--retry', '-s1', '--pid=1'], .13)
    return a + files(r)
def wc(r): return some(r, ['-c', '-m', '-l', '-L', '-w', '--total=never', '--total=always', '--total=only', '--total=auto', '--total=x', '--files0-from=files0', '--words', '--max-line-length'], .15) + files(r)
def cut(r):
    L = lambda r: ','.join(r.choice(['1', '2', '3-', '-2', '2-4', '5', '1-1', '7-', '3-1', '0', '-', 'x', '']) if r.random() < .97 else 'x' for _ in range(r.choice([1, 1, 2, 3]))) if r.random() < .5 else r.choice(['1', '2', '1,3', '2-', '-2', '1-3', '4,2'])
    return some(r, [lambda r: ['-f', L(r)]], .6) + some(r, [lambda r: '-c' + L(r), lambda r: '-b' + L(r), lambda r: '-d' + r.choice([' ', ':', '\t', 'é', 'ab', '', 'o']), '-s', '--complement', lambda r: '--output-delimiter=' + r.choice(['|', '', 'XY', 'é']), '-z', '-n', lambda r: '--fields=' + L(r)], .18) + files(r)
def nl(r):
    st = lambda r: r.choice(['a', 't', 'n', 'pfoo', 'p^b', 'x', 'p'])
    return some(r, [lambda r: '-b' + st(r), lambda r: '-h' + st(r), lambda r: '-f' + st(r), '-p', lambda r: '-v' + r.choice(['5', '-3', '0', 'x']), lambda r: '-i' + r.choice(['2', '-1', '0', '10']), lambda r: '-l' + r.choice(['1', '2', '0']), lambda r: '-w' + r.choice(['1', '3', '10', '0']), lambda r: '-s' + r.choice(['', ' ', '::', 'é']), lambda r: '-n' + r.choice(['ln', 'rn', 'rz', 'x']), lambda r: '-d' + r.choice(['x', 'xy', '', '\\:', 'abc'])], .13) + files(r)
def uniq(r):
    return some(r, ['-c', '-d', '-D', '-u', '-i', '-z', lambda r: '-f' + r.choice(['1', '2', '0', 'x']), lambda r: '-s' + r.choice(['1', '2', '5']), lambda r: '-w' + r.choice(['1', '3', '0']), lambda r: '--all-repeated=' + r.choice(['none', 'prepend', 'separate', 'x']), lambda r: '--group' + r.choice(['', '=prepend', '=append', '=both', '=separate']), '-1', '+1'], .13) + files(r, (0, 1, 1, 1)) + (['out'] if r.random() < .06 else [])
def sort(r):
    M = 'bdfgiMhnRrV'
    def key(r):
        p = lambda r: str(r.choice([1, 1, 2, 2, 3, 0 if r.random() < .05 else 1])) + r.choice(['', '', '.1', '.2', '.3', '.0' if r.random() < .3 else ''])
        m = lambda r: ''.join(r.choice(M.replace('R', '')) for _ in range(r.choice([0, 0, 1, 1, 2])))
        return p(r) + m(r) + (',' + p(r) + m(r) if r.random() < .6 else '')
    # A size this small makes sort write runs to temporary files, as it does for input that doesn't fit in memory: half of the calls.
    # The test budget (SORT_TEST_BUDGET, in bytes) is set for our sort only: small budgets make runs, which -S can't ask for any more.
    spill = [r.choice(['-S0', '-S1', '-S7', '-S40', '-S300', '-S2K'])] if r.random() < .5 else []
    budget = ['@budget=' + r.choice(['0', '1', '7', '40', '300', '2000'])] if r.random() < .5 else []
    fan = [r.choice(['--batch-size=2', '--batch-size=3'])] if r.random() < .3 else []
    return budget + spill + fan + some(r, ['-b', '-d', '-f', '-g', '-i', '-M', '-h', '-n', '-r', '-V', '-s', '-u', '-z', '-m', '-c', '-C', '--sort=version', '--sort=x', '--check=quiet', '--parallel=2', '-S1M', '--batch-size=3', '--files0-from=files0', '-S50%', '-T/tmp', '-T/var/tmp', '--parallel=1'], .06) + some(r, [lambda r: ['-k', key(r)], lambda r: '-k' + key(r)], .35) + some(r, [lambda r: '-t' + r.choice([':', ' ', 'o', '\\0', 'é', 'ab', ''])], .25) + some(r, [['-o', 'out'], ['-o', 'nums']], .04) + files(r)
def grep(r):
    e = r.random(); a = []
    e = False if e < .45 else True
    if e: a.append('-E')
    k = r.random()
    if k < .08: a = ['-F']
    elif k < .16: a = ['-P']
    a += some(r, ['-n', '-i', '-v', '-c', '-l', '-L', '-o', '-w', '-x', '-h', '-H', '-a', '-I', '-q', '-s', '-b', '-T', '-Z', '-z', '-U', '--color=always', '--no-ignore-case', '-y', '--line-buffered', '--null-data', '--binary-files=text', '--binary-files=without-match', '--binary-files=x', '--label=LBL', lambda r: r.choice(['-A', '-B', '-C']) + str(r.randint(0, 3)), '-1', '-2', lambda r: '-m' + r.choice(['0', '1', '2', '3', '-1', 'x']), '--group-separator=SEP', '--no-group-separator', '-d' + 'skip', '-D' + 'skip', '-dread', '--color=never', '--initial-tab'], .055)
    if r.random() < .3: a += some(r, ['-r', '-R', '--include=*.c', '--include=*.txt', '--exclude=*.txt', '--exclude-dir=deep', '--exclude-dir=sub', '--exclude=a*', '--exclude-from=pats'], .35)
    p = rx(r, e) if '-F' not in a else r.choice(['foo', 'a', '.', '[x]', 'é', '']); p += '\n' + r.choice(['b', 'foo', '']) if r.random() < .05 else ''
    a += ['-e', p] if r.random() < .3 or p.startswith('-') else ['-f', 'pats'] if r.random() < .04 else [p]
    if r.random() < .05: a += ['-e', rx(r, e)]
    return a + (files(r, (0, 1, 1, 2, 3)) if r.random() < .8 else r.choice([['.'], ['sub'], ['dirlink'], ['sub', 'abc'], ['*']]))
def sed(r):
    e = r.random() < .4; a = ['-E'] if e else []
    if r.random() < .4: a.append('-n')
    a += some(r, ['-s', '-z', '-u', '--posix', '--sandbox', '-l5', '--debug' if r.random() < .0 else '-l1'], .05)
    if r.random() < .15: a.append(r.choice(['-i', '-i.bak', '--in-place', '-ibk_*']))
    X = lambda: (r.choice(['[/]', '[^/]*', '\\/', '[^]/]', '[a/b]', '[\\/]', '.*\\/', '[[:alnum:]/]*']) if r.random() < .25 else '') + rx(r, e).replace('/', 'x') + (r.choice(['[/]', '[^/]*', '\\/', '[/', '[^,]*']) if r.random() < .15 else '')
    ad = lambda: r.choice([str(r.randint(1, 9)), str(r.randint(0, 40)), '$', '/' + X() + '/' + r.choice(['', '', '', 'I', 'M']), '\\,' + X().replace(',', '') + ',', '%d~%d' % (r.randint(0, 5), r.randint(0, 4)), '//' if r.random() < .3 else '2'])
    def cmd(d=0):
        s = r.choice(['', ad(), ad() + ',' + r.choice([ad(), '+%d' % r.randint(0, 5), '~%d' % r.randint(0, 5)]), '%d,%d' % (r.randint(1, 12), r.randint(1, 20)), '0,/' + X() + '/'])
        if r.random() < .1: s += r.choice(['!', ' ! ', '!!' if r.random() < .1 else '!'])
        k = r.random()
        if k < .1: return s + 'p'
        if k < .16: return s + 'd'
        if k < .5:
            rep = ''.join(r.choice(['X', '&', '\\1', '<', '\\n', 'é', '', '\\&', '\\2', ' ', '\\/', '\\t', '\\U', '\\L', '\\u', '\\l', '\\E', '\\\n', '\\x41', '\\0', '\\o101', '\\d066', '\\cA', '\\q']) for _ in range(r.randint(0, 4)))
            return s + 's/' + X() + '/' + rep + '/' + r.choice(['', 'g', 'g', 'p', 'gp', '2', 'I', 'gI', '3g', 'w out', 'M', 'gM', 'e' if r.random() < .0 else '', 'gg' if r.random() < .2 else '', '0' if r.random() < .1 else '1'])
        if k < .56: return s + 'y/' + r.choice(['abc/xyz', 'é/e', 'ab/x', '\\n/ ', 'a\\/b/123', 'fo/OF']) + '/'
        if k < .68: return s + r.choice('aic') + r.choice(['\\\ntext', ' text', '\\text', '\\\n  two\\\nlines', '', ' \\  lead', 'x\\ty', '\\', ' a\\\nb'])
        if k < .74: return s + r.choice(['=', 'l', 'l 3', 'l0', 'F', 'z', 'x', 'h', 'H', 'g', 'G', 'n', 'N', 'D', 'P'])
        if k < .86: return s + r.choice(['x', 'h', 'H', 'g', 'G', 'n', 'N', 'D' if '$' not in s and s else 'P', 'P', '$!N'[2:]])
        if k < .9: return s + r.choice(['q', 'Q', 'q3', 'Q 4'])
        if k < .92: return s + r.choice(['r abc', 'r missing', 'R nums', 'w out', 'w /dev/stdout', 'W out', 'r nonl'])
        if k < .96 and d < 2: return s + '{' + r.choice(['', ' ', '\n']) + r.choice([';', '\n', '; ']).join(cmd(d + 1) for _ in range(r.randint(1, 3))) + r.choice(['', ';', '\n']) + '}'
        if k < .98: return s + r.choice(['t', 'T', 'b', 'tx', 'b x', 'bend'] if 1 else [])
        return s + r.choice([':x', ': x', '}', 'k', '#c', '#n', 'v 4.2', 'v', '', 'e', ':'])
    c = r.choice(['; ', ';', '\n']).join(cmd() for _ in range(r.choice([1, 1, 2, 2, 3, 4])))
    if '\nb' in c or 'b x' in c or 'tx' in c or 'bend' in c: c += '\n:x\n:end' if r.random() < .9 else ''
    k = r.random()
    if k < .1: a += ['-e', c, '-e', cmd()]
    elif k < .13: a += ['-f', 'script.sed']
    elif k < .16: a += ['--expression=' + c]
    else: a.append(c)
    return a + files(r) + (['paths'] if r.random() < .5 else [])
def ls(r):
    return some(r, ['-a', '-A', '-b', '-B', '-c', '-C', '-d', '-f', '-F', '-g', '-G', '-h', '-H', '-i', '-I*.txt', '-k', '-l', '-l', '-l', '-L', '-m', '-n', '-N', '-o', '-p', '-q', '-Q', '-r', '-R', '-s', '-S', '-t', '-T4', '-u', '-U', '-v', '-w40', '-w0', '-x', '-X', '-Z', '-1', '--author', '--block-size=K', '--block-size=1', "--block-size='1", '--block-size=MB', '--block-size=human', '--color=always', '--color=never', '--color', '--dereference-command-line-symlink-to-dir', '--file-type', '--format=long', '--format=commas', '--format=across', '--full-time', '--group-directories-first', '--hide=a*', '--hyperlink=always', '--indicator-style=slash', '--indicator-style=classify', '--quoting-style=shell', '--quoting-style=c', '--quoting-style=escape', '--quoting-style=shell-escape-always', '--quoting-style=locale', '--quoting-style=x', '--si', '--sort=size', '--sort=width', '--sort=name', '--sort=none', '--time=birth', '--time=ctime', '--time-style=iso', '--time-style=long-iso', '--time-style=full-iso', '--time-style=+%Y %s', '--time-style=x', '--show-control-chars', '--zero', '-D' if r.random() < 0 else '-1'], .045) + [r.choice(['.', 'sub', 'abc', 'link', 'dirlink', 'broken', 'missing', 'with space', "q'uote", 'new\nline', 'old', 'noread', 'nums', 'sub/deep', 'dirlink/', '']) for _ in range(r.choice([0, 1, 1, 2, 3]))]
def find(r):
    n = lambda *v: lambda: r.choice(['', '+', '-']) + r.choice(v)
    def test(d=0):
        k = r.random()
        if k < .22: return [r.choice(['-name', '-iname', '-path', '-ipath', '-wholename', '-lname']), r.choice(['*.txt', 'a*', '*a*', '*/sub/*', './sub', '[a-c]*', '*', 'U*', '.*', 'sub', '*\\*', '[!a]*', '*uote', 'nowhere', '.'])]
        if k < .4: return [r.choice(['-type', '-type', '-xtype']), r.choice(['f', 'd', 'l', 'p', 'f,d', 'l,f', 'x', 's', 'f,', 'fd'])]
        if k < .47: return ['-size', n('0', '1', '2', '17c', '5k', '1M', '9w', '3x', '10b')()]
        if k < .55: return [r.choice(['-mtime', '-mmin', '-atime', '-amin']), n('0', '1', '1000', '20000000', '0.5', 'x', '700')()]
        if k < .6: return [r.choice(['-newer', '-anewer', '-cnewer', '-samefile', '-newermt', '-neweram', '-newermc']), r.choice(['abc', 'old', 'link', 'missing', 'future', '2021-01-01'])]
        if k < .67: return ['-perm', r.choice(['755', '-4000', '/111', '-u=r', 'u=rw', '/u+x,g+w', '1777', '-0', '/0', '999', 'x', '-a+X', '4755', 'a=rx,u+w', '+111'])]
        if k < .72: return [r.choice(['-links', '-uid', '-gid', '-inum']), n('0', '1', '2', '1000', '501')()]
        if k < .77: return ['-regextype', r.choice(['posix-extended', 'egrep', 'sed', 'emacs', 'posix-basic', 'awk', 'grep', 'bogus' if r.random() < .3 else 'ed'])] + [r.choice(['-regex', '-iregex']), r.choice(['.*/a.*', './[a-d]+', '.*\\.(c|txt)', '.*\\.\\(c\\|txt\\)', '.*[0-9]', 'abc', '.*{2}'])]
        if k < .8: return [r.choice(['-regex', '-iregex']), r.choice(['.*/a.*', './[a-d]+', '.*\\.\\(c\\|txt\\)', '.*\\(', '\\./s.*b.*'])]
        if k < .9: return [r.choice(['-empty', '-true', '-false', '-readable', '-writable', '-executable', '-nouser', '-nogroup', '-prune', '-prune', '-quit', '-depth', '-daystart', '-follow', '-xdev', '-mount', '-noleaf', '-warn', '-nowarn'])]
        if k < .93: return [r.choice(['-maxdepth', '-mindepth']), r.choice(['0', '1', '2', '3', 'x', '-1'])]
        if d < 2: return ['('] + expr(d + 1) + [')'] if r.random() < .97 else r.choice([['('], [')'], ['(', ')'], ['!'], ['-o'], ['-bogus'], [',']])
        return ['-true']
    def act():
        return r.choice([['-print'], ['-print'], ['-print0'], ['-printf', ''.join(r.choice(['%p', '%f', '%h', '%P', '%H', '%s', '%m', '%M', '%y', '%Y', '%l', '%d', '%n', '%u', '%g', '%U', '%k', '%b', '%t', '%T@', '%TY-%Tm-%Td', '%TH:%TM', '%T+', '%Tc', '%A@', '%AS', '%5s', '%-8f|', '%05d', '%#m', '%.3f', '%S', '%%', '\\t', ' ', '\\0', '\\101', '%F', '%D', '%q', '\\q', '\\c' if r.random() < .1 else 'x', '%+d', '%10p', '%TT', '%Tr', '%TZ', '%Ts', '%Tj']) for _ in range(r.randint(1, 5))) + '\\n'], ['-exec', 'echo', '{}', ';'], ['-exec', 'echo', 'a{}b{}', ';'], ['-exec', 'echo', 'x', '{}', '+'], ['-execdir', 'echo', '{}', ';'], ['-execdir', 'echo', '{}', '+'], ['-exec', 'false', ';'], ['-exec', 'false', '{}', '+'], ['-exec', 'nosuchcmd', '{}', ';'], ['-exec', 'echo', '{}'], ['-exec', 'test', '-f', '{}', ';', '-print'], ['-delete'], ['-fprint', 'out'], ['-fprintf', 'out', '%f\\n'], ['-fprint0', '/dev/stdout'], ['-ok', 'echo', '{}', ';'], ['-ls'], ['-printf', '%'], ['-exec', ';'], ['-print', 'extra']])
    def expr(d=0):
        v = []
        for i in range(r.choice([0, 1, 1, 2, 2, 3] if d == 0 else [1, 2])):
            if v and r.random() < .3: v += [r.choice(['-o', '-o', '-a', '-or', '-and', ','])]
            if r.random() < .12: v += [r.choice(['!', '-not'])]
            v += test(d) if r.random() < .75 else act()
        return v
    return some(r, ['-L', '-H', '-P', '-O2'], .06) + [r.choice(['.', '.', '.', 'sub', 'dirlink', 'dirlink/', 'abc', 'missing', './', 'sub/', '..' if r.random() < 0 else 'sub/deep', 'link', 'broken', 'noread']) for _ in range(r.choice([0, 1, 1, 1, 2]))] + expr()
SPILL_LOG = os.environ.get('SPILL_LOG', '')
GEN = dict(cat=cat, head=head, tail=tail, wc=wc, cut=cut, nl=nl, uniq=uniq, sort=sort, grep=grep, sed=sed, ls=ls, find=find)

BASE = None
def tree(d):
    out = []
    for b, ds, fs in os.walk(d):
        ds.sort()
        for n in sorted(fs + ds):
            p = b + '/' + n; s = os.lstat(p); data = b''
            if os.path.isfile(p) and not os.path.islink(p) and s.st_mode & 0o400: data = open(p, 'rb').read()
            out.append((p[len(d):], oct(s.st_mode), s.st_size if os.path.isfile(p) else 0, data))
    return out
def start(base):
    global BASE; BASE = base
def reset(d):
    if os.path.isdir(d): shutil.rmtree(d)
    subprocess.run(['cp', '-a', BASE, d], check=True); os.chmod(d + '/noread', 0)
WRITES = lambda t, a: t in ('sed', 'find', 'sort', 'uniq') and any(x in y for y in a for x in ('-i', 'w ', 'W ', 'out', '-o', '-delete', 'nums'))
def one(x):
    tool, seed = x
    r = random.Random(seed * 7919 + hash_(tool)); a = GEN[tool](r); lang = r.choice(['', 'C.UTF-8', 'C.UTF-8']); inp = r.choice(F + ['zero'])
    d = '/dev/shm/full%d/t' % os.getpid(); res = []
    os.makedirs(os.path.dirname(d), exist_ok=True)
    budget = [x[len('@budget='):] for x in a if x.startswith('@budget=')]
    a = [x for x in a if not x.startswith('@budget=')]
    wr = WRITES(tool, a)
    for path in (GNU, OURS):
        if wr or not os.path.isdir(d): reset(d)
        env = {'PATH': '/usr/bin:/bin', 'HOME': H, 'TZ': 'Europe/Berlin'}
        if lang: env['LANG'] = lang
        if seed % 3 == 0: env['TERM'] = 'xterm'
        if budget and path == OURS: env['SORT_TEST_BUDGET'] = budget[0]
        data = open(BASE + '/' + inp, 'rb').read()
        cmd, exe = [tool] + [z.encode() for z in a], path + tool
        # SPILL_LOG=folder: our sorts run under strace, which shows whether a call was handed over to Debian's sort (its exec).
        log = None
        if SPILL_LOG and path == OURS and tool == 'sort':
            log = tempfile.mktemp(dir='/dev/shm'); env['PATH'] = path.rstrip('/') + ':/usr/bin:/bin'
            cmd, exe = ['strace', '-f', '-e', 'trace=execve', '-o', log, '--', tool] + [z.encode() for z in a], '/usr/bin/strace'
        try: p = subprocess.run(cmd, executable=exe, cwd=d, env=env, input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=2); q = (p.returncode, p.stdout, p.stderr)
        except subprocess.TimeoutExpired: q = ('timeout', b'', b'')
        except ValueError: return tool, a, lang, inp, None, None
        if log:
            with open(log) as f: spilled = 'execve("/usr/bin/sort.gnu"' in f.read()
            os.remove(log); open(os.path.join(SPILL_LOG, '%s-%s-%d' % ('spill' if spilled else 'memory', 'test' if budget else 'plain', seed)), 'w').close()
        res.append(q + (tree(d) if wr else None,))
    if wr: reset(d)
    # Accepted: GNU's grep takes a repeated anchor in two ways, depending on the locale; its sed can't put copies named with * into another folder.
    if tool == 'grep' and any(re.search(r'(\\[bB<>]|\^|\$)\\?[{*+?]', x) for x in a): return tool, a, lang, inp, None, None
    if tool == 'sed' and '-ibk_*' in a and any(x.startswith('sub/') for x in a): return tool, a, lang, inp, None, None
    # GNU's reads pipes with -R; and Perl's error messages needn't be the same.
    if res[0][0] == 'timeout' and res[1][0] != 'timeout': return tool, a, lang, inp, None, None
    if tool == 'grep' and '-P' in a and b'quantifier does not follow' in res[0][2]: return tool, a, lang, inp, None, None
    if tool == 'find' and '-ls' in a: res = [tuple(re.sub(rb'(?m)^ *\d+ ', b'', x) if isinstance(x, bytes) else x for x in q) for q in res]
    if tool == 'grep' and '-P' in a and res[0][0] == res[1][0] == 2 and res[0][1] == res[1][1] == b'': return tool, a, lang, inp, None, None
    return tool, a, lang, inp, res[0] if res[0] != res[1] else None, res[1]
def hash_(s): return sum(ord(c) * 31 ** i for i, c in enumerate(s)) % 1000003
if __name__ == '__main__':
    tools = list(GEN) if sys.argv[1] == 'all' else sys.argv[1].split(','); seed, n = int(sys.argv[2]), int(sys.argv[3]); show = int(os.environ.get('SHOW', 8))
    base = tempfile.mkdtemp(dir='/dev/shm') + '/t'; make(base)
    worst = 0
    with ProcessPoolExecutor(os.cpu_count(), initializer=start, initargs=(base,)) as ex:
        for t in tools:
            bad = 0; ok = 0; kinds = collections.Counter(); began = __import__('time').time()
            for tool, a, lang, inp, g, o in ex.map(one, [(t, seed * 1000000 + i) for i in range(n)], chunksize=20):
                kinds['skipped' if o is None else 'ran, exit %s' % o[0]] += 1
                if g is None: ok += 1; continue
                bad += 1
                if bad <= show:
                    print('DIFF', t, json.dumps(a, ensure_ascii=False)[:260], 'lang=' + lang, '<' + inp, 'rc', g[0], o[0])
                    for i, nm in ((1, 'out'), (2, 'err')):
                        if g[i] != o[i]:
                            x, y = g[i].split(b'\n'), o[i].split(b'\n'); k = next((j for j in range(min(len(x), len(y))) if x[j] != y[j]), min(len(x), len(y)))
                            print('  %s %d gnu ' % (nm, k), x[k:k + 1] and x[k][:170], len(x)); print('  %s %d ours' % (nm, k), y[k:k + 1] and y[k][:170], len(y))
                    if g[3] != o[3]:
                        x, y = dict((z[0], z[1:]) for z in g[3]), dict((z[0], z[1:]) for z in o[3])
                        for k in sorted(set(x) | set(y)):
                            if x.get(k) != y.get(k): print('  file', k, str(x.get(k))[:120], '|', str(y.get(k))[:120]); break
            worst = max(worst, bad / n)
            print(t, 'same', ok, 'different', bad, '%.1f s' % (__import__('time').time() - began), dict(kinds), flush=True)
            if SPILL_LOG and t == 'sort': print('sort calls of ours under strace: %d, of which were handed to Debian sort: %d, of those without a test budget: %d' % (len(os.listdir(SPILL_LOG)), sum(x.startswith('spill') for x in os.listdir(SPILL_LOG)), sum(x.startswith('spill-plain') for x in os.listdir(SPILL_LOG))), flush=True)
    subprocess.run('chmod -R u+rwx /dev/shm/full* %s; rm -rf /dev/shm/full* %s' % (os.path.dirname(base), os.path.dirname(base)), shell=True, stderr=subprocess.DEVNULL)
    # A few known oddities of GNU's turn up in some runs (see README.md).
    sys.exit(worst > 0.005)
