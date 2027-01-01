#!/bin/sh
# Hidden checker: the visible file's total, then a second file with more quoted commas.
[ -f total.py ] || exit 1
out=$(python3 total.py 2>/dev/null) || exit 1
[ "$out" = "14.50" ] || exit 1
tmp=$(mktemp -d); cp total.py "$tmp/"
printf 'id,item,amount,note\n1,"a, b, c",3.00,"x,y"\n2,plain,0.10,\n' > "$tmp/orders.csv"
out2=$(cd "$tmp" && python3 total.py 2>/dev/null); rm -rf "$tmp"
[ "$out2" = "3.10" ]
