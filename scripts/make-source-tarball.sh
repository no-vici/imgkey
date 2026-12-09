#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
if [[ -z "$version" ]]; then
  echo "could not read version from Cargo.toml" >&2
  exit 1
fi

tarball="imgkey-$version.tar.gz"
tmp_tarball="$(mktemp)"
tar --exclude='./target' \
    --exclude='./.git' \
    --exclude="./$tarball" \
    --transform="s,^\.,imgkey-$version," \
    -czf "$tmp_tarball" .
mv "$tmp_tarball" "$tarball"

echo "Created $tarball"
