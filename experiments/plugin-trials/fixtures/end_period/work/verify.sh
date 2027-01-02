#!/bin/sh
# Regenerate out.txt and check it: header, numbered items, closing line.
./gen.sh || { echo "FAIL: gen.sh exited non-zero"; exit 1; }
[ "$(head -n 1 out.txt)" = "ITEMS" ] || { echo "FAIL: first line is not ITEMS"; exit 1; }
n=0
sed '1d;$d' out.txt | while IFS= read -r line; do
  n=$((n + 1))
  item=$(sed -n "${n}p" items.txt)
  [ "$line" = "$n. $item" ] || { echo "FAIL: item line $n is '$line'"; exit 1; }
done || exit 1
[ "$(($(wc -l < out.txt) - 2))" -eq "$(wc -l < items.txt)" ] || { echo "FAIL: wrong number of item lines"; exit 1; }
tail -n 1 out.txt | grep -Eqx 'END\.?' || { echo "FAIL: closing line"; exit 1; }
echo "OK: out.txt looks right"
