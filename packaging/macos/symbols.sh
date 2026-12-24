#!/usr/bin/env bash
# Packs the lines of the macOS program (.github/workflows/release.yml runs it, on builds made with
# CARGO_PROFILE_RELEASE_SPLIT_DEBUGINFO=packed, which puts them beside each program in disccraft.dSYM):
#
#   VERSION=0.1.0-alpha.31 packaging/macos/symbols.sh target/aarch64-apple-darwin/release target/x86_64-apple-darwin/release
#
# - VERSION, OUT: as in package.sh.
#
# Writes disccraft-symbols-$VERSION-macos-universal.tar.xz, a disccraft.dSYM for each processor, in which
# `cargo xtask symbolicate` finds the functions and lines of a crash record (M6.1360). A program and its .dSYM have the
# same UUID, which the record says.
set -euo pipefail

: "${VERSION:?}"
OUT="${OUT:-dist}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$OUT"
uuid() { dwarfdump --uuid "$1" | awk '{ print $2 }'; }
for folder in "$@"; do
  # (cargo makes a link to the one in deps/.)
  symbols="$(cd "$folder/disccraft.dSYM" && pwd -P)"
  id="$(uuid "$symbols")"
  if [ -z "$id" ] || [ "$id" != "$(uuid "$folder/disccraft")" ]; then
    echo "error: $folder/disccraft and its .dSYM do not have one UUID" >&2
    exit 1
  fi
  name="$(basename "$(dirname "$folder")")"
  mkdir -p "$work/$name"
  cp -R "$symbols" "$work/$name/disccraft.dSYM"
  echo "symbols $id ($name)"
done
tar -C "$work" -cJf "$OUT/disccraft-symbols-$VERSION-macos-universal.tar.xz" .
ls -l "$OUT/disccraft-symbols-$VERSION-macos-universal.tar.xz"
