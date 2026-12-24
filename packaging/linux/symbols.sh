#!/usr/bin/env bash
# Takes the lines out of the Linux programs into a file of their own (.github/workflows/release.yml runs it before
# package.sh, on a build made with CARGO_PROFILE_RELEASE_STRIP=none):
#
#   VERSION=0.1.0-alpha.31 ARCH=x86_64 BIN_DIR=target/release packaging/linux/symbols.sh
#
# - VERSION, ARCH, BIN_DIR, OUT: as in package.sh.
# - OBJCOPY: the objcopy for ARCH, when it is not this computer's.
#
# Writes disccraft-symbols-$VERSION-linux-$ARCH.tar.xz (disccraft.debug), in which `cargo xtask symbolicate` finds the
# functions and lines of a crash record (M6.1360), and leaves in BIN_DIR the programs as `strip = "debuginfo"` makes them:
# with the names of their functions and without lines. Both have the same build ID, which the record says. Only
# disccraft writes crash records, so the lines of disccraft-cli are kept nowhere.
set -euo pipefail

: "${VERSION:?}" "${ARCH:?}" "${BIN_DIR:?}"
OUT="${OUT:-dist}"
OBJCOPY="${OBJCOPY:-objcopy}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$OUT"

"$OBJCOPY" --only-keep-debug "$BIN_DIR/disccraft" "$work/disccraft.debug"
# (readelf complains of a file of symbols that it names no interpreter.)
if ! readelf -S -W "$work/disccraft.debug" 2>/dev/null | grep -q '\.debug_line'; then
  echo "error: $BIN_DIR/disccraft has no lines: build it with CARGO_PROFILE_RELEASE_STRIP=none" >&2
  exit 1
fi
build_id() { readelf -n "$1" 2>/dev/null | sed -n 's/.*Build ID: //p'; }
id="$(build_id "$work/disccraft.debug")"
for program in disccraft disccraft-cli; do
  # (A program that several names share, as cargo makes them, is not to change under the other name.)
  "$OBJCOPY" --strip-debug "$BIN_DIR/$program" "$work/$program"
  mv -f "$work/$program" "$BIN_DIR/$program"
done
if [ -z "$id" ] || [ "$id" != "$(build_id "$BIN_DIR/disccraft")" ]; then
  echo "error: the program and its symbols do not have one build ID" >&2
  exit 1
fi
tar -C "$work" -cJf "$OUT/disccraft-symbols-$VERSION-linux-$ARCH.tar.xz" disccraft.debug
echo "symbols $id"
ls -l "$OUT/disccraft-symbols-$VERSION-linux-$ARCH.tar.xz" "$BIN_DIR/disccraft"
