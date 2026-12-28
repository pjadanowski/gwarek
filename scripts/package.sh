#!/bin/sh
# Pakuje programy i podpisuje opisy wydania, osobny dla każdego systemu.
# Użycie: package.sh WERSJA ADRES_PLIKÓW KLUCZ KATALOG "Co nowego" linux=PROGRAM windows=PROGRAM
set -eu
version=$1 base=$2 key=$3 out=$4 notes=$5
shift 5
root=$(cd "$(dirname "$0")/.." && pwd)
python=$(command -v python3 || command -v python)
mkdir -p "$out"
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
cp "$root/NOTICE.md" "$dir/"
cp -r "$root/docs/licenses" "$dir/licenses"
for item in "$@"; do
  system=${item%%=*} program=${item#*=}
  case $system in
    linux) name=gwarek manifest=latest.json ;;
    windows) name=gwarek.exe manifest=latest-windows.json ;;
    *) echo "nieznany system: $system" >&2; exit 1 ;;
  esac
  file=gwarek-$version-$system-x86_64.tar.gz
  cp "$program" "$dir/$name"
  chmod 755 "$dir/$name"
  tar -C "$dir" --owner=0 --group=0 -czf "$out/$file" "$name" NOTICE.md licenses
  VERSION=$version NOTES=$notes URL=$base/$file FILE=$out/$file PYTHONIOENCODING=utf-8 "$python" - > "$out/$manifest" <<'P'
import hashlib, json, os
data = open(os.environ["FILE"], "rb").read()
print(json.dumps({"version": os.environ["VERSION"], "notes": os.environ["NOTES"], "url": os.environ["URL"],
                  "sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}, ensure_ascii=False, indent=2))
P
  minisign -S -s "$key" -m "$out/$manifest" -x "$out/$manifest.minisig"
done
