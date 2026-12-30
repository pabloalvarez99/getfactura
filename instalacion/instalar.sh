#!/bin/bash
# Instala o actualiza getfactura para esta persona. Sin sudo y sin internet. No toca los datos.
set -euo pipefail
avisar() { echo "$1" >&2; exit 1; }
[ "$(id -u)" != 0 ] || avisar "No uses sudo: getfactura se instala solo para ti."
[ -d "${HOME:-}" ] || avisar "No encuentro tu carpeta personal."

aqui=$(CDPATH= cd "$(dirname "$0")" && pwd)
compartida=${XDG_DATA_HOME:-}
[[ $compartida = /* ]] || compartida=$HOME/.local/share # una ruta relativa no vale: el programa también la ignora
programa=$HOME/.local/bin/getfactura
icono=$compartida/icons/hicolor/scalable/apps/getfactura.svg
menu=$compartida/applications/getfactura.desktop

for proceso in /proc/[0-9]*/exe; do
  if [ "$proceso" -ef "$programa" ]; then
    avisar "getfactura está abierto. Ciérralo y vuelve a instalar. No se cambió nada."
  fi
done

# Se revisa todo antes de cambiar algo.
for archivo in getfactura icono.svg; do
  [ -f "$aqui/$archivo" ] || avisar "Falta $archivo en la carpeta de instalación. Descomprímela de nuevo. No se cambió nada."
done
timeout -k 1 10 "$aqui/getfactura" --version > /dev/null 2>&1 < /dev/null ||
  avisar "Este programa no funciona en este computador. No se cambió nada."
for destino in "$programa" "$icono" "$menu"; do
  [ ! -d "$destino" ] || avisar "Hay una carpeta donde va un archivo: $destino. Muévela y vuelve a instalar. No se cambió nada."
  mkdir -p "${destino%/*}" 2> /dev/null && [ -w "${destino%/*}" ] || avisar "No puedo escribir en ${destino%/*}. No se cambió nada."
done

# Copia al lado y después cambia de una vez: un corte nunca deja un archivo a medias, y un enlace se reemplaza sin seguirlo.
poner() { # permisos, destino; el contenido llega por la entrada
  nuevo=$(mktemp "$2.XXXXXX")
  trap 'rm -f "$nuevo"' EXIT
  cat > "$nuevo"
  chmod "$1" "$nuevo"
  mv -fT "$nuevo" "$2"
}

# La ruta va entre comillas dentro de Exec: primero se protege del menú y después del formato del archivo.
ruta=$(printf '%s' "$programa" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')

poner 755 "$programa" < "$aqui/getfactura"
poner 644 "$icono" < "$aqui/icono.svg"
poner 644 "$menu" << FIN
[Desktop Entry]
Type=Application
Name=getfactura
Comment=Borradores de factura en tu computador
Exec=/bin/sh -c "echo 'Deja esta ventana abierta mientras trabajas. Al cerrarla, se cierra getfactura.'; \\\\"\\\\\$0\\\\" --abrir || { echo; echo 'getfactura no pudo abrir: lee el mensaje de arriba. Aprieta Enter para cerrar.'; read -r _; }" "$ruta"
Icon=getfactura
Terminal=true
Categories=Office;Finance;
FIN

echo "Listo. Busca getfactura en el menú de aplicaciones."
