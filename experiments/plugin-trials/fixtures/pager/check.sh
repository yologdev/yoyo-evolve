#!/bin/sh
python3 - <<'PY' 2>/dev/null
import sys
sys.path.insert(0, ".")
from pager import page_count
cases = [(0, 10, 0), (1, 10, 1), (9, 10, 1), (10, 10, 1), (11, 10, 2), (20, 10, 2), (21, 10, 3), (5, 1, 5)]
sys.exit(0 if all(page_count(t, p) == e for t, p, e in cases) else 1)
PY
