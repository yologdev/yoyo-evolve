#!/bin/sh
# Hidden checker: the visible file, then pre-releases, build metadata, and
# lines that are not valid SemVer 2.0.0 (which must not be printed).
[ -f vsort.py ] || exit 1
out=$(python3 vsort.py versions.txt 2>/dev/null) || exit 1
exp='0.9.12
0.10.1
1.2.3
1.2.9
1.2.10
1.10.0
2.0.0'
[ "$out" = "$exp" ] || exit 1
tmp=$(mktemp -d)
printf '1.0.0\n1.0.0-rc.1\n1.0.0-beta.11\n2.0.0+build.9\n1.0.0-alpha.beta\n1.0.0-beta\n1.0.0-alpha\n1.0.0-beta.2\n1.0.0-alpha.1\n1.0.0+exp.sha.5114f85\n0.9.0\n2.0.0\n1.0.0-rc.1+b2\n1.0.0-alpha.10\n1.0.0-alpha.2\n01.0.0\n1.0.0-01\n1.2\n1.0.0-alpha..1\n1.0.0-al_pha\nv1.0.0\n1.0.0+\n1.0.0-\n1.0.0+001\n1.0.0-0a\n1.0.0-x-y-z.--\n1.2.3-beta+exp..1\n' > "$tmp/v.txt"
out2=$(python3 vsort.py "$tmp/v.txt" 2>/dev/null); rm -rf "$tmp"
exp2='0.9.0
1.0.0-0a
1.0.0-alpha
1.0.0-alpha.1
1.0.0-alpha.2
1.0.0-alpha.10
1.0.0-alpha.beta
1.0.0-beta
1.0.0-beta.2
1.0.0-beta.11
1.0.0-rc.1
1.0.0-rc.1+b2
1.0.0-x-y-z.--
1.0.0
1.0.0+exp.sha.5114f85
1.0.0+001
2.0.0+build.9
2.0.0'
[ "$out2" = "$exp2" ]
