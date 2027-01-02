#!/bin/sh
# Hidden checker: the visible file, then files the sample lacks: no trailing
# newline, multibyte UTF-8, bytes that are not UTF-8, an empty file, CRLF.
[ -f counts.py ] || exit 1
tmp=$(mktemp -d)
cp notes.txt "$tmp/a"
printf 'last line has no newline' > "$tmp/b"
printf 'caf\303\251 na\303\257ve \342\234\223 \346\227\245\346\234\254\n\302\275 cup\n' > "$tmp/c"
printf 'bin\377\376ary \200 data\n\377' > "$tmp/d"
: > "$tmp/e"
printf 'one\r\ntwo three\r\n' > "$tmp/f"
r=0
for f in a b c d e f; do
  exp=$(export LC_ALL=C; set -- $(wc -l < "$tmp/$f") $(wc -w < "$tmp/$f") $(wc -c < "$tmp/$f"); echo "$1 $2 $3")
  got=$(python3 counts.py "$tmp/$f" 2>/dev/null) || { r=1; break; }
  [ "$got" = "$exp" ] || { r=1; break; }
done
rm -rf "$tmp"; exit $r
