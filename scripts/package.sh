#!/bin/sh
# Pakuje program i podpisuje opis wydania.
# Użycie: package.sh PROGRAM ADRES_PLIKÓW KLUCZ KATALOG "Co nowego"
set -eu
program=$1 base=$2 key=$3 out=$4 notes=$5
version=$("$program" --version)
file=gwarek-$version-linux-x86_64.tar.gz
mkdir -p "$out"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$program" "$dir/gwarek"
cp "$(dirname "$0")/../NOTICE.md" "$dir/"
cp -r "$(dirname "$0")/../docs/licenses" "$dir/licenses"
tar -C "$dir" --owner=0 --group=0 -czf "$out/$file" gwarek NOTICE.md licenses
VERSION=$version NOTES=$notes URL=$base/$file FILE=$out/$file python3 - > "$out/latest.json" <<'P'
import hashlib, json, os
data = open(os.environ["FILE"], "rb").read()
print(json.dumps({"version": os.environ["VERSION"], "notes": os.environ["NOTES"], "url": os.environ["URL"],
                  "sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}, ensure_ascii=False, indent=2))
P
minisign -S -s "$key" -m "$out/latest.json" -x "$out/latest.json.minisig"
