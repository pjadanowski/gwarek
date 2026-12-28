#!/bin/sh
# Instaluje Gwarka dla bieżącego użytkownika, bez uprawnień administratora:
#   curl -fsSL https://pjadanowski.github.io/gwarek/install.sh | sh
set -eu

main() {
  base=${GWAREK_BASE:-https://github.com/pjadanowski/gwarek/releases/latest/download}
  bin=$HOME/.local/bin

  [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || fail "Ten skrypt jest dla Linuksa x86_64. Instalator dla Windowsa: https://pjadanowski.github.io/gwarek/"
  [ "$(id -u)" != 0 ] || fail "Uruchom to jako zwykły użytkownik, bez sudo."
  for tool in curl tar sha256sum sed; do command -v "$tool" >/dev/null || fail "Brakuje programu: $tool"; done

  dir=$(mktemp -d)
  trap 'rm -rf "$dir"' EXIT
  curl -fsSL "$base/latest.json" -o "$dir/latest.json" || fail "Nie mogę pobrać opisu wydania."
  url=$(field url) sum=$(field sha256) version=$(field version)
  [ -n "$url" ] && [ -n "$sum" ] || fail "Opis wydania jest uszkodzony."

  echo "Pobieram Gwarka $version"
  curl -fL --progress-bar "$url" -o "$dir/gwarek.tar.gz" || fail "Pobieranie się nie udało."
  echo "$sum  $dir/gwarek.tar.gz" | sha256sum -c --quiet - || fail "Pobrany plik jest uszkodzony."
  tar -xzf "$dir/gwarek.tar.gz" -C "$dir" gwarek

  # Program sam powie, czego mu brakuje w systemie.
  if ! "$dir/gwarek" --version >/dev/null 2>"$dir/error"; then
    cat "$dir/error" >&2
    fail "Gwarek nie uruchamia się na tym systemie. W Ubuntu 26.04 pomoże:
  sudo apt install libwebkit2gtk-4.1-0 libayatana-appindicator3-1"
  fi
  missing=
  command -v pw-record >/dev/null || missing="$missing pipewire-bin"
  command -v wl-copy >/dev/null || missing="$missing wl-clipboard"

  mkdir -p "$bin"
  cp "$dir/gwarek" "$bin/gwarek.new"
  chmod 755 "$bin/gwarek.new"
  mv -f "$bin/gwarek.new" "$bin/gwarek"
  "$bin/gwarek" --register || echo "Nie udało się dodać Gwarka do menu aplikacji; zrobi to sam przy pierwszym uruchomieniu."
  echo "Gotowe. Gwarek jest w menu aplikacji."
  [ -z "$missing" ] || echo "Doinstaluj jeszcze: sudo apt install$missing"
  if pgrep -u "$(id -u)" -x gwarek >/dev/null; then
    echo "Gwarek już działa. Zakończ go z ikony przy zegarze, a potem uruchom: $bin/gwarek"
  else
    echo "Uruchom: $bin/gwarek"
  fi
}

field() { sed -n "s/^ *\"$1\": *\"\([^\"]*\)\".*/\1/p" "$dir/latest.json"; }
fail() { echo "$1" >&2; exit 1; }

main "$@"
