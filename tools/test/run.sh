#!/bin/bash
# run.sh [seed..]: builds the tools and compares them with GNU's on generated cases: output, errors and exit code.
# Needs Linux with GNU's tools in /usr/bin, Rust with the musl target, and Python.
# Known to differ: word boundaries (\b, \<, -w) right next to broken UTF-8 or a combining mark, and where a pipe with
# zero bytes far behind its start begins to count as binary (with GNU that depends on how the data arrives).
set -euo pipefail
cd "$(dirname "$0")/.."
target="$(uname -m)-unknown-linux-musl"
# In this build a tool says 99 instead of handing over to GNU's.
cargo build --release --target "$target" --features strict --target-dir target/strict
work="$(mktemp -d)"
trap 'chmod -R u+rwx "$work"; rm -rf "$work"' EXIT
mkdir -p "$work/bin" "$work/corpus/odd/sub" "$work/corpus/odd/with space" "$work/corpus/odd/empty"
cp "target/strict/$target/release/agent-tools" "$work/bin/"
for t in cat head tail wc cut nl uniq sort grep sed ls find; do ln -s agent-tools "$work/bin/$t"; done
cp -R ../README.md ../os ../image "$work/corpus/"
cp -R src "$work/corpus/os/src"
(
cd "$work/corpus/odd"
printf 'no newline at end' > nonl; printf 'a\nb\nc' > abc; : > zero; printf '\n\n\n' > blank; printf 'a\0b\nfoo\nbar foo\n' > nul
printf 'foo1\nfoo \377 x\nfoo2\nbar\n' > badutf; printf 'Grüße an alle\nfoo—bar\nnaïve é ok\nKelvin K sign\nplain foo\n日本語 foo\n' > uni; printf 'a\r\nfoo\r\nb\r\n' > crlf
python3 - <<'P'
import random
random.seed(3)
w=['foo','bar','baz','foobar','fn main','let x = 1;','','é','Ünï','a.b','[x]','--','10','9','-3','2.50','2.5','1e3',' 7','\t8','0','-0','00012','.5','-.5','é foo','foo_bar','foo-bar','x*y','(a)','{b}','a|b','^s','e$','\\n','K','ſ']
open('rand','w').write('\n'.join(random.choice(w)+random.choice(['',' ',' '])+random.choice(w) for _ in range(3000))+'\n')
open('nums','w').write('\n'.join(random.choice([str(random.randint(-50,50)),'%.3f'%random.uniform(-9,9),' %d'%random.randint(0,9),'','abc','-','-x','000%d'%random.randint(0,99)]) for _ in range(800))+'\n')
open('long','w').write('\n'.join('line %d %s'%(i,'x'*(i%300)) for i in range(60000))+'\n')
b=bytearray(open('long','rb').read()); b[300000]=0; open('latenul','wb').write(b)
open('dups','w').write(''.join(random.choice(['a\n','a\n','b\n','\n']) for _ in range(500)))
open('pages','w').write('a\n\\:\\:\\:\nh\n\n\\:\\:\nb\n\nc\n\\:\nf\n\\:\\:\nz\n')
P
ln -sf abc link; ln -sf sub dirlink; ln -sf nowhere broken; touch -d '2020-01-02 03:04' old; touch -d '2030-01-02' future; chmod 4755 abc; chmod 1777 sub; echo 'foo x' > sub/.hidden; echo foo > "with space/f o"; ln abc hard 2>/dev/null; mkdir -p noread; echo foo > noread/x; chmod 0 noread; echo foo>secret; chmod 0 secret

mv latenul ../../latenul
)
for seed in "${@:-1}"; do python3 test/cases.py "$seed" "${CASES:-5000}"; done > "$work/cases"
CORPUS="$work/corpus" TOOLS="$work/bin/" python3 test/compare.py "$work/cases"
