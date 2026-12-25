#!/bin/sh
# Makes the ZIP for a release in dist/: programs that hold no paths of this computer and need nothing installed, and the licences of everything in them.
# Run it in Git Bash; it also needs Python.
set -e
cd "$(dirname "$0")/.."
version="$(sed -n 's/^version = "\(.*\)"/\1/p' native/Cargo.toml | head -1)"; name="cs2-demo-viewer-$version"; out="$PWD/dist/$name"
rm -rf "$out" "dist/$name-windows-x64.zip"; mkdir -p "$out/bin"

sh parser/build.sh "$out/bin"

# Paths are written as /cargo, /src and /build, and the C runtime goes into the program.
sep="$(printf '\037')"; target="$(cygpath -m "${TEMP:-/tmp}")/demoview-release"
CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static${sep}--remap-path-prefix=$(cygpath -w "${CARGO_HOME:-$HOME/.cargo}")=/cargo${sep}--remap-path-prefix=$(cygpath -w "$PWD")=/src${sep}--remap-path-prefix=$target=/build${sep}-Clink-arg=/PDBALTPATH:demoview.pdb"
export CARGO_ENCODED_RUSTFLAGS
(cd native && CARGO_TARGET_DIR="$target" cargo build --profile release)
cp "$target/release/demoview.exe" "$out/bin/"

python release/licenses.py > "$out/LICENSES.txt"
cp README.md README.ko.md LICENSE THIRD_PARTY.md "$out/"
python - "$out" "dist/$name-windows-x64.zip" <<'P'
import os, sys, zipfile
top, to = sys.argv[1:]
with zipfile.ZipFile(to, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for d, _, files in os.walk(top):
        for f in sorted(files): p = os.path.join(d, f); z.write(p, os.path.relpath(p, os.path.dirname(top)))
P
python release/check.py "$out"/bin/*.exe
sha256sum "dist/$name-windows-x64.zip"
