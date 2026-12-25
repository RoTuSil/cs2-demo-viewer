#!/bin/sh
# Builds the program into bin/. Run it in Git Bash.
#   sh build.sh            everything
#   sh build.sh parsers    only what reads demos (Go)
#   sh build.sh viewer     only the viewer (Rust); add --quick for a build that is done sooner and runs a little slower
# DEMOVIEW_OUT is another folder for the result.
set -e
cd "$(dirname "$0")"
out="${DEMOVIEW_OUT:-$PWD/bin}"; what=all; profile=release
for a in "$@"; do case "$a" in parsers|viewer) what="$a" ;; --quick) profile=quick ;; *) echo "unknown: $a (parsers, viewer or --quick)"; exit 2 ;; esac; done
need() { command -v "$1" > /dev/null || { echo "$1 is not installed (see README.md)"; exit 1; }; }
mkdir -p "$out"

if [ "$what" != viewer ]; then need go; need patch; sh parser/build.sh "$out"; fi

if [ "$what" != parsers ]; then
  need cargo
  # The files in between go to a short path: Windows cannot link where paths grow too long.
  target="$(cygpath -m "${TEMP:-/tmp}")/demoview-target"
  (cd native && CARGO_TARGET_DIR="$target" cargo build --profile "$profile")
  # Old versions that were still open the last time.
  for f in "$out"/demoview.*.old.exe; do [ -e "$f" ] && rm -f "$f" 2> /dev/null || true; done
  if ! cp "$target/$profile/demoview.exe" "$out/demoview.exe" 2> /dev/null; then
    # Somebody is using it: the old one steps aside under another name and goes on, the next start gets the new one.
    mv "$out/demoview.exe" "$out/demoview.$(date +%s).old.exe"
    cp "$target/$profile/demoview.exe" "$out/demoview.exe"
    echo "the program is open; close it and start it again to get the new version"
  fi
fi
echo "done: $out"
