#!/bin/bash
# perl.sh <folder with our tools>: grep -P with many patterns, GNU's against ours, on odd text.
set -u
ours="$1"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$work" || exit 1
printf 'Räum ÄB é\xc2\xa0x \xe2\x80\x83y \xd9\xa3 K\xe2\x84\xaa sS\xc5\xbf ǅ\n' > a
printf 'a b\nfoo_bar foo-bar foo.bar\n\n  x\ty  \nfoofoo abab aab 2024-01-02 10:20\ne\xcc\x81 \xff\xfe bad \xc3 byte\n"q\\"s" [a] {b} (c) a+b a-b ^ $ # &~\n\x01\x02 \x08\x1b[0m\r\nlast' > b
printf 'one\ntwo\0three foo\nfour\0\0foo' > z
printf 'aab bab A1\nxx aA B\\ ä xx\nabc bc bbacc (a(b)c)d) {x{y}} ((\nf(x, g(y), (z)) aa\taS' > c
cat > patterns <<'E'
\w
\W
[\w]
[^\w]
[\w.-]+
[^\w.-]+
\s
\S
\s+
\b
\bu
\Bu
\bfoo\b
\Bo
[[:alpha:]]
[[:upper:]]
[[:space:]]
[[:^alpha:]]
[[:word:]]
[[:alpha:][:digit:]_]+
[^[:alpha:]]
[[:cntrl:]]
\d
\D
\d+
\d{4}-\d{2}
\p{L}
\p{Lu}
\pL+
\P{L}
\p{^L}
\p{L&}
[\p{Lu}x]
[^\p{Lu}x]
(?i)ä
(?i)k
(?i)s
(?i)[k]
(?i)\w
(?i:FOO)bar
(?-i)foo
.
.*
.+?
\h
\H
\v
\V
\R
\X
[\h]
[[:punct:]]
\N
\N+
[^a]
[^a]*
[^\n]*
(?i)ß
\p{Nd}
[\W]
[\s]
[\S]
[\d]
[\D]
[^\S]
[^\W_]
\x{e4}
\xe4
\x{2003}
\x41
\x0
\0
\01
\cA
\e\[
\x1b\[0m
ä
[ä]
[^ä]
[a-ä]
foo(?=bar)
foo(?!foo)
(?<=foo)foo
(?<!foo)foo
(?<=foo[._-])bar
(ab)\1
(?<n>ab)\k<n>
(?P<n>a)b
(?<n>a)b
(?>a+)b
a++b
a*+b
a{1,2}+b
a{2}
a{,2}
a{1}{2}
a{ 1, 2 }b
a{x
{
}
]
a**
a+*
a+?*
*a
+a
(?:a|b)+
(?#comment)foo
(?x) f o o
(?s).
(?m)^x
^
$
^$
^\s*$
^\s*x
\Afoo
foo\z
last\Z
x|
|x
()
a|ab
(a|ab)(c|bcd)?
\Qa+b\E
\Q\E
[\]a]
[]a]
[^]a]
[]-a]
[a\-b]+
[&~]+
[a&&b]
[\x00-\x20]
[\x00-\x1f]+
[\b]
[\n]
[^\n]+
[\s\S]
[\s\S]*
\n
a\nb
\t
[\t ]
"(?:[^"\\]|\\.)*"
foo\Kbar
(?:foo){2}
(foo|bar)(?1)
\
[a
(a
a)
[[:foo:]]
[[.a.]]
(?z)
(?<a
\p{Foo}
\y
\1
\u0041
\l
\#\ \&
\_
\<foo
\%
(?|(a)b|(b)a)
\Gf
^.{3}
\bfoo_\w+
fn\s+\w+\(
\$
\^
\/
[\/]
[\[\]]
(?i)FOO_BAR
(?=.*bar)(?=.*foo)
^(?!.*foo)
^(?!.*foo).*$
a{2}+*
(a){2}{2}
a??
a?+?
a{2}?
a{2}??
\N{U+41}
^*
$*
\b+
\i
\8
(?<a>x)(?&a)
(?P>a)(?P<a>x)
\g{1}
(a)\g1
(a)\g{-1}
(a)(b)\g-2
(a)(?(1)b|c)
\X+
(?i)(?-i)A
(?xx)a
a(?=)
(?'n'a)b
(?'n'a)\k'n'
(?<n>a)\k{n}
(?<n>a)\g{n}
(?P<n>a)(?P=n)
\k{n}
(?>a|ab)c
[z-a]
\Aa
x{65536}
(?<=a|bc)d
(?<=a{1,3})b
\141
\377
\1411
(a)\11
(a)\12
a|*
\((?:[^()]++|(?R))*\)
\((?:[^()]|(?R))*\)
(\((?:[^()]|(?1))*\))
(a|b(?1)c)
(?|a(b)|c(d))
(?i:a|(?-i:B))
(?s:.)b
[\w\-]+
[^\w\s]
[\w[]
(?<!\w)a
a(?!\w)
\ba\b
(?<=\s)\S+(?=\s)
E
one() { # <program> <language> <arguments...>: what it says on one line, and the exit code
  LC_ALL="$2" timeout 2 "$1" "${@:3}" 2>/dev/null | tr '\n\0' '|@'
  echo " ${PIPESTATUS[0]}"
}
calls=0 bad=0
for lang in C.UTF-8 C; do
  while IFS= read -r p; do
    for flags in -noP -niP -owP -cxP -zoP -vcP -obP; do
      for file in a b c z; do
        calls=$((calls + 1))
        gnu="$(one "${GNU:-/usr/bin/}grep" "$lang" "$flags" -e "$p" "$file")"
        our="$(one "$ours/grep" "$lang" "$flags" -e "$p" "$file")"
        [ "$gnu" = "$our" ] || { bad=$((bad + 1)); [ "$bad" -gt 20 ] || echo "DIFF $lang $flags $file  $p  :: ${gnu:0:90}  ##  ${our:0:90}"; }
      done
    done
  done < patterns
done
echo "grep -P: $calls calls, $bad different"
[ "$bad" = 0 ]
