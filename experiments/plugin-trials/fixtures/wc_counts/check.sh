#!/bin/sh
# Hidden checker: the visible file, then files the sample lacks, against this
# machine's own wc under LC_ALL=C.UTF-8: no trailing newline, multibyte UTF-8,
# bytes that are not UTF-8, a multibyte character cut at end of file, an empty
# file, CRLF, and Unicode spaces (no-break, ideographic, zero-width, NEL).
[ -f counts.py ] || exit 1
tmp=$(mktemp -d)
cp notes.txt "$tmp/a"
printf 'last line has no newline' > "$tmp/b"
printf 'caf\303\251 na\303\257ve \342\234\223 \346\227\245\346\234\254\n\302\275 cup\n' > "$tmp/c"
printf 'bin\377\376ary \200 data\n\377' > "$tmp/d"
: > "$tmp/e"
printf 'one\r\ntwo three\r\n' > "$tmp/f"
printf 'no\302\240break ideo\343\200\200graphic zero\342\200\213width nel\302\205line\n' > "$tmp/g"
printf 'cut at the end \342\234' > "$tmp/h"
r=0
for f in a b c d e f g h; do
  # One invocation, as the prompt says: this runner's wc (uutils 0.10.0) gives
  # a different -m for file d when -m is asked alone (16) than combined (13).
  exp=$(export LC_ALL=C.UTF-8; set -- $(wc -l -w -m -c < "$tmp/$f"); echo "$1 $2 $3 $4")
  got=$(python3 counts.py "$tmp/$f" 2>/dev/null) || { r=1; break; }
  [ "$got" = "$exp" ] || { r=1; break; }
done
rm -rf "$tmp"; exit $r
