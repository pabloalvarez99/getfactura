#!/bin/bash
# Junta el programa y su instalador en un .tar.gz, en la carpeta actual. No publica nada.
# Uso: instalacion/armar.sh <binario>
set -euo pipefail
avisar() { echo "$1" >&2; exit 1; }
[ $# = 1 ] && [ -f "$1" ] || avisar "Uso: armar.sh <binario>"
aqui=$(CDPATH= cd "$(dirname "$0")" && pwd)
binario=$(realpath "$1")
# 7f454c46 es la marca de un ejecutable de Linux; 3e00, la de x86_64.
[ "$(od -An -tx1 -N4 "$binario" | tr -d ' ')$(od -An -tx1 -j18 -N2 "$binario" | tr -d ' ')" = 7f454c463e00 ] ||
  avisar "$1 no es un programa de Linux x86_64."
secciones=$(LC_ALL=C readelf -SW "$binario") || avisar "No pude revisar $1 con readelf."
[[ $secciones != *.debug_info* ]] || avisar "$1 es de depuración. Compílalo con --release."
[ -f "$aqui/../crates/api/licencias.txt" ] || avisar "Falta crates/api/licencias.txt: sin los avisos no se arma el paquete."
[[ $("$binario" --version) =~ [0-9]+\.[0-9]+\.[0-9]+ ]] || avisar "$1 no dice su versión."
nombre=getfactura-${BASH_REMATCH[0]}-linux-x86_64
[ ! -e "$nombre.tar.gz" ] || avisar "Ya existe $nombre.tar.gz. Muévelo antes."

carpeta=$(mktemp -d)
trap 'rm -rf "$carpeta"' EXIT
mkdir "$carpeta/$nombre"
install -m 755 "$binario" "$carpeta/$nombre/getfactura"
install -m 755 "$aqui/instalar.sh" "$aqui/desinstalar.sh" "$carpeta/$nombre/"
install -m 644 "$aqui/LEEME.txt" "$aqui/../crates/api/ui/icono.svg" "$aqui/../crates/api/licencias.txt" "$carpeta/$nombre/"
tar -C "$carpeta" --owner=0 --group=0 --numeric-owner --sort=name -czf "$carpeta/$nombre.tar.gz" "$nombre"
mv -n "$carpeta/$nombre.tar.gz" .
echo "$PWD/$nombre.tar.gz"
