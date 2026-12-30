#!/usr/bin/env bash
# La app de Mac, sin datos y con su propia base, esperando órdenes de quien la va a usar mirando fotos. No
# prueba nada: eso lo hace armar.sh, que va antes. Pide una sesión con pantalla abierta.
#
#   apps/mac/mando.sh                    lo parte, y vuelve cuando está listo
#   apps/mando/enviar.sh mac <orden>     foto | tocar x y | tecla enter | tecla cmd-s | escribir texto | fin
#
# Los toques y las teclas van a la propia app: no pide permisos ni toca otras ventanas. Se cierra con «fin»
# o a los 30 minutos. Todo queda en target/mando/mac-<hora>.
#
# Es otro programa, con las mismas ventanas: el que se entrega no trae el mando. En él no se imprime ni se
# abre el Finder, y los respaldos quedan en la carpeta de la sesión, sin preguntar dónde.
set -Eeuo pipefail
[ "${1:-}" = adentro ] || exec bash "$(dirname "$0")/../mando/partir.sh" mac
sesion=$2
set --

# Las guardas, los topes y la casa aparte: lo mismo de armar.sh, sin copiarlo.
hasta='app=$destino/getfactura-mac'
previo=$(HASTA=$hasta awk '$0 == ENVIRON["HASTA"] { ya = 1; exit } { print } END { exit !ya }' "$(dirname "$0")/armar.sh") ||
    { echo "armar.sh cambió: no está la línea «$hasta»." >&2; exit 1; }
eval "$previo"

export GETFACTURA_LIB=$destino/release MACOSX_DEPLOYMENT_TARGET=14.0
[ -f "$GETFACTURA_LIB/libgetfactura_puente.a" ] || cortar "Falta el motor. Primero: apps/mac/armar.sh"

decir "Armar la app con el mando"
export GETFACTURA_ARMAR_MANDO=1
# Desde cero: Swift no nota que cambió la biblioteca de Rust.
rm -rf "${destino:?}/swift-mando"
opciones=(-c release --product mando --package-path "$raiz/apps/mac" --scratch-path "$destino/swift-mando")
tope 1200 swift build "${opciones[@]}"
carpeta=$(swift build "${opciones[@]}" --show-bin-path)

decir "Esperar órdenes"
perl apps/mando/mando.pl vigilar "$GETFACTURA_BASE" "$sesion" &
# Se cierra sola a los 30 minutos: esto es por si no lo hace.
GETFACTURA_MANDO=$sesion tope 1900 "$carpeta/mando"
