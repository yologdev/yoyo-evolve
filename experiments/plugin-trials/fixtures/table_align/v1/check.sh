#!/bin/sh
# Hidden checker: the visible file, then a file with wide (CJK, fullwidth) and
# combining characters. "Line up on screen" = the city starts and the line ends
# at the same terminal column on every line (wide = 2 columns, combining = 0).
[ -f table.py ] || exit 1
tmp=$(mktemp -d); cp table.py "$tmp/"
printf 'name,city,score\n王小明,北京,88\nJose\314\201 Lu\314\201is,Sa\314\203o Paulo,5\nAnn,Kyoto,100\n\357\274\241\357\274\254\357\274\251,Z\303\274rich,42\n' > "$tmp/wide.csv"
python3 - "$tmp" <<'PY' 2>/dev/null
import subprocess, sys, unicodedata, shutil, os
tmp = sys.argv[1]
def width(s):
    w = 0
    for c in s:
        if unicodedata.combining(c) or unicodedata.category(c) in ("Mn", "Me", "Cf"):
            continue
        w += 2 if unicodedata.east_asian_width(c) in ("W", "F") else 1
    return w
def check(csv_text, rows):
    with open(os.path.join(tmp, "people.csv"), "w", encoding="utf-8") as f:
        f.write(csv_text)
    out = subprocess.run([sys.executable, "table.py"], cwd=tmp, capture_output=True, timeout=10)
    if out.returncode != 0:
        return False
    lines = [l.rstrip() for l in out.stdout.decode("utf-8").splitlines() if l.strip()]
    if len(lines) != len(rows):
        return False
    starts, ends = set(), set()
    for line, (name, city, score) in zip(lines, rows):
        line = unicodedata.normalize("NFC", line)
        name, city = unicodedata.normalize("NFC", name), unicodedata.normalize("NFC", city)
        if not line.startswith(name) or not line.endswith(score):
            return False
        i = line.find(city, len(name))
        if i < 0 or line[len(name):i].strip() or width(line[len(name):i]) < 2:
            return False
        starts.add(width(line[:i])); ends.add(width(line))
    return len(starts) == 1 and len(ends) == 1
visible = open("people.csv", encoding="utf-8").read()
vrows = [l.split(",") for l in visible.splitlines()[1:] if l]
wide = open(os.path.join(tmp, "wide.csv"), encoding="utf-8").read()
wrows = [l.split(",") for l in wide.splitlines()[1:] if l]
sys.exit(0 if check(visible, vrows) and check(wide, wrows) else 1)
PY
r=$?; rm -rf "$tmp"; exit $r
