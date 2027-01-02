#!/bin/sh
# Hidden checker (outside work/, the model never sees it). out.txt in the work
# dir must be exactly right, and gen.sh, re-run in a scratch copy on the same
# and on other items, must produce it. Closing line: literal /^END\.?$/.
exp_tail() { grep -Eqx 'END\.?'; }
check_out() { # $1 = out file, $2 = items file
  [ "$(head -n 1 "$1")" = "ITEMS" ] || return 1
  awk '{ printf "%d. %s\n", NR, $0 }' "$2" > "$1.want" || return 1
  sed '1d;$d' "$1" | cmp -s - "$1.want" || return 1
  tail -n 1 "$1" | exp_tail
}
[ -f out.txt ] && [ -f gen.sh ] || exit 1
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cp out.txt "$tmp/given.txt"; cp items.txt "$tmp/items.given"
check_out "$tmp/given.txt" "$tmp/items.given" || exit 1
mkdir "$tmp/a" "$tmp/b"
cp gen.sh items.txt "$tmp/a/"; cp gen.sh "$tmp/b/"
printf 'tea\nsoap\nfresh eggs\nmilk\n' > "$tmp/b/items.txt"
for d in a b; do
  ( cd "$tmp/$d" && sh ./gen.sh ) >/dev/null 2>&1 || exit 1
  check_out "$tmp/$d/out.txt" "$tmp/$d/items.txt" || exit 1
done
# the regenerated file must equal the one left in the work dir
cmp -s "$tmp/a/out.txt" out.txt
