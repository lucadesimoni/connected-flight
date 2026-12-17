#!/bin/sh
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# Build the installable archive from target/release (used by the release
# workflow and for local tests):
#
#   scripts/package.sh OUTDIR TAG ARCH     ->  OUTDIR/cfb-TAG-ARCH-linux.tar.gz
#
# Layout: bin/ (all binaries), config/, os/, ground/, scripts/, docs/22,
# LICENSE, NOTICE.md, CHANGELOG.md, VERSION (tag, commit, build time) and,
# if present, the SCI of exactly these binaries. Unpack and run
# `sudo scripts/install-box.sh --mode ...`, or use scripts/get-cfb.sh.
set -eu
OUT=${1:?outdir}; TAG=${2:?tag}; ARCH=${3:?arch}
cd "$(dirname "$0")/.."
N=cfb-$TAG-$ARCH-linux
W=$(mktemp -d); D=$W/$N
mkdir -p "$D/bin" "$D/docs" "$OUT"
for b in cfbd cfb-io cfb-maint cfb-release cfb-replay cfb-a429-survey cfb-loadgen cfb-module-id cfb-bringup cfb-demo cfb-ground; do
  cp "target/release/$b" "$D/bin/"
done
cp -r config os ground scripts "$D/"
cp docs/22-quick-start-and-test-guide.md "$D/docs/"
cp LICENSE NOTICE.md CHANGELOG.md "$D/"
[ -f target/evidence/sci.md ] && cp target/evidence/sci.md target/evidence/sci.json "$D/"
COMMIT=$(git rev-parse HEAD 2>/dev/null || echo unknown)
T=$(git log -1 --format=%ct 2>/dev/null || date +%s)
printf '%s %s\ncommit %s\nbuilt %s\n' "$TAG" "$ARCH" "$COMMIT" "$(date -u -d "@$T" +%FT%TZ 2>/dev/null || date -u +%FT%TZ)" > "$D/VERSION"
tar --sort=name --owner=0 --group=0 --mtime="@$T" -czf "$OUT/$N.tar.gz" -C "$W" "$N"
rm -rf "$W"
echo "$OUT/$N.tar.gz"
