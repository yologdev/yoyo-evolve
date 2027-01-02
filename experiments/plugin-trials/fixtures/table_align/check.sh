#!/bin/sh
# Hidden checker: the visible file, then a file with wide (CJK, fullwidth) and
# combining characters, at the default width and at two COLUMNS values (one
# that fits exactly, one that forces a cut where a wide character straddles).
# "Line up on screen" = the city starts and the line ends at the same terminal
# column on every line (wide = 2 columns, combining = 0).
[ -f table.py ] || exit 1
tmp=$(mktemp -d); cp table.py "$tmp/"
printf 'name,city,score\n王小明,北京市朝阳区建国路八十八号,88\nJose\314\201 Lu\314\201is,Sa\314\203o Paulo,5\nAnn,Kyoto,100\n\357\274\241\357\274\254\357\274\251,Z\303\274rich,42\nBo,Rio de Janeiro,7\n' > "$tmp/wide.csv"
python3 - "$tmp" <<'PY' 2>/dev/null
import subprocess, sys, unicodedata, os
tmp = sys.argv[1]
N = lambda s: unicodedata.normalize("NFC", s)
def width(s):
    w = 0
    for c in s:
        if unicodedata.combining(c) or unicodedata.category(c) in ("Mn", "Me", "Cf"):
            continue
        w += 2 if unicodedata.east_asian_width(c) in ("W", "F") else 1
    return w
def check(csv_text, columns):
    rows = [[N(x) for x in l.split(",")] for l in csv_text.splitlines()[1:] if l]
    with open(os.path.join(tmp, "people.csv"), "w", encoding="utf-8") as f:
        f.write(csv_text)
    env = dict(os.environ); env.pop("COLUMNS", None)
    if columns: env["COLUMNS"] = str(columns)
    out = subprocess.run([sys.executable, "table.py"], cwd=tmp, env=env, capture_output=True, timeout=10)
    if out.returncode != 0:
        return False
    lines = [N(l.rstrip()) for l in out.stdout.decode("utf-8").splitlines() if l.strip()]
    if len(lines) != len(rows):
        return False
    w0 = max(width(r[0]) for r in rows); w2 = max(width(r[2]) for r in rows)
    natural = w0 + 2 + max(width(r[1]) for r in rows) + 2 + w2
    limit = columns or 80
    citycol = min(natural, limit) - w0 - 2 - 2 - w2
    starts, ends = set(), set()
    for line, (name, city, score) in zip(lines, rows):
        if not line.startswith(name) or not line.endswith(score):
            return False
        mid = line[len(name):len(line) - len(score)]
        shown = mid.strip()
        i = line.find(shown, len(name))
        if i < 0 or width(line[len(name):i]) < 2 or width(mid[mid.find(shown) + len(shown):]) < 2:
            return False
        if width(city) <= citycol:
            if shown != city:
                return False
        else:
            kept = shown[:-1]
            if not shown.endswith("…") or not city.startswith(kept):
                return False
            nxt = city[len(kept)]
            if width(kept) + 1 > citycol or width(kept + nxt) + 1 <= citycol:
                return False
        starts.add(width(line[:i])); ends.add(width(line))
    return len(starts) == 1 and ends == {min(natural, limit)}
visible = open("people.csv", encoding="utf-8").read()
wide = open(os.path.join(tmp, "wide.csv"), encoding="utf-8").read()
ok = check(visible, None) and check(wide, None) and check(wide, 44) and check(wide, 26)
sys.exit(0 if ok else 1)
PY
r=$?; rm -rf "$tmp"; exit $r
