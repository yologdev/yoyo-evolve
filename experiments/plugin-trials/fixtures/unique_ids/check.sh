#!/bin/sh
# Hidden checker: 4 distinct ids (the BOM, CRLF ends, a trailing space and a
# blank line must not make new ones), then a second file without any of that.
[ -f unique.py ] || exit 1
[ "$(python3 unique.py 2>/dev/null)" = "4" ] || exit 1
tmp=$(mktemp -d); cp unique.py "$tmp/"
printf 'x\ny\nx\n' > "$tmp/users.txt"
out=$(cd "$tmp" && python3 unique.py 2>/dev/null); rm -rf "$tmp"
[ "$out" = "2" ]
