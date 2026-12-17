#!/bin/sh
# Copyright (c) 2026 Outthinkx by Luca De Simoni. All rights reserved.
# Proprietary software, not open source. See LICENSE.
#
# get-cfb: download, verify and install a CFB release in one command.
#
#   curl -fsSL https://raw.githubusercontent.com/lucadesimoni/connected-flight/main/scripts/get-cfb.sh | sudo sh -s -- --mode demo
#
# Options:
#   --mode demo|standalone|bench|portable   (default demo, see docs/22)
#   --version vX.Y.Z                        (default: the latest release)
#   --file cfb-vX.Y.Z-<arch>-linux.tar.gz   install a downloaded archive
#                                           (SHA256SUMS must lie next to it)
#   --repo owner/name                       (default lucadesimoni/connected-flight)
#
# Private repository: export GH_TOKEN=<token with read access> first
# (sudo -E, or GH_TOKEN=... in front of sh).
#
# Every install is verified against the release's SHA256SUMS; with the
# GitHub CLI logged in, also against its signed build provenance. The
# archive, its checksum file and the install log stay in /opt/cfb/<version>.
set -eu
REPO=lucadesimoni/connected-flight; MODE=demo; TAG=""; FILE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --mode) MODE=$2; shift 2;;
    --version) TAG=$2; shift 2;;
    --file) FILE=$2; shift 2;;
    --repo) REPO=$2; shift 2;;
    *) sed -n '5,20p' "$0" 2>/dev/null || echo "see scripts/get-cfb.sh"; exit 2;;
  esac
done
[ "$(id -u)" = 0 ] || { echo "run as root: ... | sudo sh -s -- --mode $MODE" >&2; exit 1; }
case "$(uname -m)" in
  aarch64|arm64) ARCH=aarch64;; x86_64|amd64) ARCH=x86_64;;
  *) echo "unsupported CPU $(uname -m): needs 64-bit ARM (Raspberry Pi 5 / CM5, 64-bit OS) or x86_64" >&2; exit 1;;
esac
command -v curl >/dev/null || { apt-get install -y -q curl >/dev/null; }
command -v sha256sum >/dev/null || { echo "sha256sum missing (coreutils)" >&2; exit 1; }
W=$(mktemp -d); trap 'rm -rf "$W"' EXIT

api() { curl -fsSL -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/vnd.github+json" "https://api.github.com/repos/$REPO/$1"; }
# fetch NAME: release asset into $W
fetch() {
  if [ -n "${GH_TOKEN:-}" ]; then
    id=$(api "releases/tags/$TAG" | python3 -c 'import json,sys; n=sys.argv[1]; print(next(a["id"] for a in json.load(sys.stdin)["assets"] if a["name"]==n))' "$1")
    curl -fsSL -H "Authorization: Bearer $GH_TOKEN" -H "Accept: application/octet-stream" -o "$W/$1" "https://api.github.com/repos/$REPO/releases/assets/$id"
  else
    curl -fsSL -o "$W/$1" "https://github.com/$REPO/releases/download/$TAG/$1"
  fi
}

if [ -n "$FILE" ]; then
  NAME=$(basename "$FILE")
  cp "$FILE" "$W/"; cp "$(dirname "$FILE")/SHA256SUMS" "$W/" || { echo "SHA256SUMS not next to $FILE" >&2; exit 1; }
  TAG=$(echo "$NAME" | sed -n 's/^cfb-\(v.*\)-\(aarch64\|x86_64\)-linux\.tar\.gz$/\1/p')
else
  if [ -z "$TAG" ]; then
    if [ -n "${GH_TOKEN:-}" ]; then TAG=$(api releases/latest | python3 -c 'import json,sys; print(json.load(sys.stdin)["tag_name"])')
    else TAG=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest" | sed 's#.*/tag/##'); fi
  fi
  case "$TAG" in v*) ;; *) echo "no release found for $REPO (private repository? set GH_TOKEN)" >&2; exit 1;; esac
  NAME=cfb-$TAG-$ARCH-linux.tar.gz
  echo "== downloading $REPO $TAG ($ARCH)"
  fetch SHA256SUMS
  fetch "$NAME"
fi

echo "== verifying"
( cd "$W" && grep " $NAME\$" SHA256SUMS | sha256sum -c - ) || { echo "CHECKSUM MISMATCH: not installed" >&2; exit 1; }
PROV="not checked (install the GitHub CLI and log in to verify the signed build provenance)"
if command -v gh >/dev/null && gh auth status >/dev/null 2>&1; then
  if gh attestation verify "$W/$NAME" -R "$REPO" >/dev/null 2>&1; then PROV="verified (signed build provenance of $REPO)"
  else echo "PROVENANCE CHECK FAILED: not installed" >&2; exit 1; fi
fi
echo "   checksum OK; provenance $PROV"

DEST=/opt/cfb/$TAG
mkdir -p "$DEST"
tar -xzf "$W/$NAME" -C "$DEST" --strip-components=1
cp "$W/$NAME" "$W/SHA256SUMS" "$DEST/"
ln -sfn "$DEST" /opt/cfb/current
{
  echo "installed_utc: $(date -u +%FT%TZ)"
  echo "release: $REPO $TAG $ARCH"
  echo "archive_sha256: $(sha256sum "$DEST/$NAME" | cut -d' ' -f1)"
  echo "provenance: $PROV"
  echo "mode: $MODE"
} > "$DEST/INSTALLED"
cat "$DEST/INSTALLED" >> "$DEST/VERSION"
echo "== installing ($MODE) from $DEST"
{ sh "$DEST/scripts/install-box.sh" --mode "$MODE" 2>&1; echo $? > "$W/rc"; } | tee "$DEST/install.log"
exit "$(cat "$W/rc")"
