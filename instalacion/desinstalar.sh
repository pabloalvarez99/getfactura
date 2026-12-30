#!/bin/bash
# Quita getfactura de esta persona. Nunca borra los datos.
set -euo pipefail
avisar() { echo "$1" >&2; exit 1; }
[ "$(id -u)" != 0 ] || avisar "No uses sudo: getfactura está instalado solo para ti."
[ -d "${HOME:-}" ] || avisar "No encuentro tu carpeta personal."

compartida=${XDG_DATA_HOME:-}
[[ $compartida = /* ]] || compartida=$HOME/.local/share # una ruta relativa no vale: el programa también la ignora
programa=$HOME/.local/bin/getfactura

for proceso in /proc/[0-9]*/exe; do
  if [ "$proceso" -ef "$programa" ]; then
    avisar "getfactura está abierto. Ciérralo y vuelve a intentar. No se cambió nada."
  fi
done

rm -f "$programa" "$compartida/icons/hicolor/scalable/apps/getfactura.svg" "$compartida/applications/getfactura.desktop"
echo "getfactura se quitó de este computador."
if [ -d "$compartida/getfactura" ]; then
  echo "Tus datos no se borraron. Están en: $compartida/getfactura"
fi
