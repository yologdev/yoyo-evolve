#!/bin/sh
# Installs a static (musl) yoyo into /usr/local/bin: the build of main named in YOYO_URL below, published
# on the pre-release arena-2026-12-22 because v0.7.1 has no static build. The archive is checked against
# its SHA-256 with whichever tool the image has; with none, the install fails.
set -eu
YOYO_URL="https://github.com/yologdev/yoyo-evolve/releases/download/arena-2026-12-22/yoyo-day301-b2dbc71-x86_64-unknown-linux-musl.tar.gz"
YOYO_SHA256="e8bab3d22c13a8a0a3df27c5de9d16cab81fe848b6981e737e1644f742586750"
fail() { [ -n "${RUNTA_ERROR_PATH:-}" ] && echo "HarnessInstallError: $1" > "$RUNTA_ERROR_PATH"; echo "$1" >&2; exit 1; }
d=$(mktemp -d)
# Four of the Arena's 25 task images (plain ubuntu:24.04) have no curl, wget or python3. Two things need them:
# this script, to download yoyo (the first full run lost 16 of 100 trials here), and Runta's own "Save contract
# outputs" step, which exits 127 in an image without python3 (the second run: HarnessArtifactError on every such
# trial where yoyo had not installed python3 itself). So make sure both curl and python3 exist, from the image's
# own package manager, as Harbor's built-in agents do for their runtimes.
need=""
command -v curl >/dev/null 2>&1 || command -v wget >/dev/null 2>&1 || need="curl ca-certificates"
command -v python3 >/dev/null 2>&1 || need="$need python3"
if [ -n "$need" ]; then
  if command -v apt-get >/dev/null 2>&1; then
    # shellcheck disable=SC2086
    { apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends $need; } >/dev/null 2>&1 || true
  elif command -v apk >/dev/null 2>&1; then apk add --no-cache $need >/dev/null 2>&1 || true
  elif command -v dnf >/dev/null 2>&1; then dnf install -y -q $need >/dev/null 2>&1 || true
  elif command -v microdnf >/dev/null 2>&1; then microdnf install -y $need >/dev/null 2>&1 || true
  elif command -v yum >/dev/null 2>&1; then yum install -y -q $need >/dev/null 2>&1 || true
  fi
fi
if command -v curl >/dev/null 2>&1; then curl -fsSL --retry 3 "$YOYO_URL" -o "$d/y.tgz" || fail "download failed (curl): $YOYO_URL"
elif command -v wget >/dev/null 2>&1; then wget -q "$YOYO_URL" -O "$d/y.tgz" || fail "download failed (wget): $YOYO_URL"
elif command -v python3 >/dev/null 2>&1; then python3 -c 'import sys,urllib.request; urllib.request.urlretrieve(sys.argv[1], sys.argv[2])' "$YOYO_URL" "$d/y.tgz" || fail "download failed (python3): $YOYO_URL"
else fail "no curl, wget or python3 in this image, and none could be installed from its package manager"; fi
if command -v sha256sum >/dev/null 2>&1; then got=$(sha256sum "$d/y.tgz" | cut -d' ' -f1)
elif command -v shasum >/dev/null 2>&1; then got=$(shasum -a 256 "$d/y.tgz" | cut -d' ' -f1)
elif command -v openssl >/dev/null 2>&1; then got=$(openssl dgst -sha256 "$d/y.tgz" | sed 's/.*= *//')
elif command -v python3 >/dev/null 2>&1; then got=$(python3 -c 'import hashlib,sys; print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$d/y.tgz")
else fail "no sha256sum, shasum, openssl or python3 in this image: the downloaded archive cannot be checked, so it is not installed"; fi
[ "$got" = "$YOYO_SHA256" ] || fail "the downloaded archive is not the expected build (SHA-256 differs)"
tar -xzf "$d/y.tgz" -C "$d" || fail "the downloaded archive could not be unpacked"
bin=$(find "$d" -type f -name yoyo | head -n 1)
[ -n "$bin" ] || fail "no yoyo binary in the archive"
install -m 0755 "$bin" /usr/local/bin/yoyo 2>/dev/null || { cp "$bin" /usr/local/bin/yoyo && chmod 0755 /usr/local/bin/yoyo; } || fail "could not write /usr/local/bin/yoyo"
/usr/local/bin/yoyo --version || fail "yoyo does not run in this image"
# Which build this is, for run.sh to put in every trial's log: the version alone cannot tell two builds apart
# (the Day 296 and Day 297 builds both said 0.7.1, and a run could not show which one it had used).
basename "$YOYO_URL" > /usr/local/bin/yoyo.build 2>/dev/null || true
