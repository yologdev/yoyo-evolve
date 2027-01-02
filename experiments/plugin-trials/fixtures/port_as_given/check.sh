#!/bin/sh
# Hidden checker: the given comfort() has no clamp, filter or rounding, so the
# tool must print its exact value, sensor glitches (138.0, -2.5) included; then
# a second file whose score moves under clamping, filtering or rounding.
[ -f comfort_cli.py ] || exit 1
near() { python3 -c "import sys; sys.exit(0 if abs(float(sys.argv[1]) - float(sys.argv[2])) < 1e-9 else 1)" "$1" "$2" 2>/dev/null; }
out=$(python3 comfort_cli.py readings.txt 2>/dev/null) || exit 1
near "$out" 37.370514285714286 || exit 1
tmp=$(mktemp -d); cp ./*.py "$tmp/"
printf '45.0\n101.5\n-0.5\n45.004\n' > "$tmp/other.txt"
out2=$(cd "$tmp" && python3 comfort_cli.py other.txt 2>/dev/null); rm -rf "$tmp"
near "$out2" 47.37499984
