#!/usr/bin/env bash
# Whether a crash record of the program just packaged leads to its place (.github/workflows/release.yml runs it, M6.1360):
#
#   packaging/check-crash-record.sh <disccraft> <symbols>...
#
# Starts the program with DISCCRAFT_CRASH=panic (docs/testing.md), which ends it before it opens a window, with a folder
# of its own for the settings, and looks the record up in the symbols: a file or a folder of `cargo xtask symbolicate`.
set -euo pipefail

program="${1:?the program}"
shift
home="$(mktemp -d)"
trap 'rm -rf "$home"' EXIT
folder="$home"
if command -v cygpath > /dev/null; then folder="$(cygpath -w "$home")"; fi
env APPDATA="$folder" LOCALAPPDATA="$folder" HOME="$folder" XDG_CONFIG_HOME="$folder" XDG_DATA_HOME="$folder" \
  DISCCRAFT_CRASH=panic "$program" > /dev/null 2>&1 && { echo "error: the program did not crash" >&2; exit 1; }
record="$(find "$home" -name 'crash-*.log' | head -n 1)"
if [ -z "$record" ]; then
  echo "error: no crash record" >&2
  exit 1
fi
cargo xtask symbolicate "$record" "$@" > "$home/named.txt"
cat "$home/named.txt"
if ! grep -Eq '^ {6}disccraft::main at .*main\.rs:[0-9]+' "$home/named.txt"; then
  echo "error: the record does not lead to the line in main.rs" >&2
  exit 1
fi
