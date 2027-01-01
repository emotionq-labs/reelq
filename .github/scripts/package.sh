#!/usr/bin/env bash
# Pack a release build into ./dist as reelq-<tag>-<target> with a .sha256 file.
#
# usage: package.sh <tag> <target>
set -euo pipefail
name="reelq-$1-$2"
exe=reelq
case "$2" in *windows*) exe=reelq.exe ;; esac
mkdir -p dist "$name"
cp "target/$2/release/$exe" LICENSE-MIT LICENSE-APACHE README.md README.ko.md "$name/"
case "$2" in
  *windows*) file="$name.zip"; 7z a "dist/$file" "$name" > /dev/null ;;
  *) file="$name.tar.gz"; tar czf "dist/$file" "$name" ;;
esac
rm -r "$name"
cd dist
if command -v sha256sum > /dev/null; then sha256sum "$file" > "$file.sha256"; else shasum -a 256 "$file" > "$file.sha256"; fi
