#!/bin/sh
# Builds both parsers into ../bin, or into the folder given.
# The library that reads CS2 demos is built from a copy with a small change, patches/lookup.patch, which makes it find fields faster. The installed library stays as it is.
set -e
to_dir="${1:-$(cd "$(dirname "$0")" && pwd)/../bin}"
cd "$(dirname "$0")"
sh gen-csgo.sh
export GOARCH=amd64 CGO_ENABLED=0 GOFLAGS=-trimpath # the programs hold no paths of this computer
name=github.com/markus-wa/demoinfocs-golang/v5
go mod download
from="$(go list -m -f '{{.Dir}}' $name)"
[ -n "$from" ] && [ -d "$from" ] || { echo "$name could not be fetched"; exit 1; }
to=.work; rm -rf "$to"; trap 'rm -rf .work' EXIT # beside the source: where it lies is written into the programs
mkdir -p "$to/lib" && cp -r "$(cygpath -u "$from")/." "$to/lib/" && chmod -R u+w "$to/lib"
patch -s -d "$to/lib/pkg/demoinfocs/sendtables/sendtablescs2" -p1 < patches/lookup.patch
cp go.mod go.sum "$to/" && go mod edit -replace "$name=./$to/lib" "$to/go.mod"
go build -modfile "$to/go.mod" -o "$to_dir/parse-cs2.exe" ./cmd/cs2
go build -o "$to_dir/parse-csgo.exe" ./cmd/csgo
go build -modfile "$to/go.mod" -o "$to_dir/parse-things.exe" ./cmd/things
go build -o "$to_dir/parse-own.exe" ./cmd/own
