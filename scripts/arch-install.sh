#!/usr/bin/env bash
# Build the Arch/Manjaro package from a clean temporary directory and install it.
set -euo pipefail

if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
  echo "error: do not run arch-install as root; makepkg refuses to run as root" >&2
  echo "       run it as your normal user; pacman uses sudo for installation" >&2
  exit 1
fi

if ! command -v makepkg >/dev/null 2>&1; then
  echo "error: makepkg not found (this is for Manjaro/Arch)" >&2
  exit 1
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

"$root/scripts/make-source-tarball.sh" >/dev/null

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
if [[ -z "$version" ]]; then
  echo "could not read version from Cargo.toml" >&2
  exit 1
fi

tarball="imgkey-$version.tar.gz"
if [[ ! -f "$tarball" ]]; then
  echo "source tarball not found: $tarball" >&2
  exit 1
fi

build="$(mktemp -d)"
trap 'rm -rf "$build"' EXIT

cp PKGBUILD "$tarball" "$build"/
cd "$build"

makepkg -C -si --nocheck "$@"
