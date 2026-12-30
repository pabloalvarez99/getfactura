#!/usr/bin/env bash
# La app de iPhone, recién instalada en nuestro simulador, esperando órdenes de quien la va a usar mirando
# fotos. No prueba nada: eso lo hace armar.sh. Antes: apps/iphone/motor.sh.
#
#   apps/iphone/mando.sh                    lo parte, y vuelve cuando está listo
#   apps/mando/enviar.sh iphone <orden>     foto | tocar x y | deslizar x1 y1 x2 y2 | escribir texto | inicio | fin
#
# Se cierra con «fin» o a los 30 minutos, y apaga el simulador. Todo queda en target/mando/iphone-<hora>.
set -Eeuo pipefail
[ "${1:-}" = adentro ] || exec bash "$(dirname "$0")/../mando/partir.sh" iphone
sesion=$2
set --

# Las guardas, el simulador propio y la app desinstalada: lo mismo de armar.sh, sin copiarlo.
hasta='decir "Armar la app y sus pruebas"'
previo=$(HASTA=$hasta awk '$0 == ENVIRON["HASTA"] { ya = 1; exit } { print } END { exit !ya }' "$(dirname "$0")/armar.sh") ||
    { echo "armar.sh cambió: no está la línea «$hasta»." >&2; exit 1; }
eval "$previo"

xcode() { # segundos, orden y sus opciones
    local segundos=$1 salida=0
    shift
    tope "$segundos" xcodebuild "$@" \
        -project apps/iphone/getfactura.xcodeproj -scheme mando -configuration Debug \
        -destination "platform=iOS Simulator,id=$aparato" "-DVTSimulatorSetLocation=$simuladores" \
        -derivedDataPath "$destino/iphone-mando" \
        GETFACTURA_LIB="$GETFACTURA_LIB" ARCHS=arm64 >"$temporal/xcode.txt" 2>&1 || salida=$?
    [ "$salida" = 0 ] || cat "$temporal/xcode.txt"
    return "$salida"
}

decir "Armar la app y el mando"
# Desde cero: Xcode no nota que cambió la biblioteca de Rust.
rm -rf "${destino:?}/iphone-mando"
xcode 1800 build-for-testing

decir "Esperar órdenes"
(
    until [ -e "$sesion/listo" ]; do sleep 0.2; done
    datos=$(simu 60 get_app_container "$aparato" cl.getfactura.iphone data)
    exec perl apps/mando/mando.pl vigilar "$datos/Library/Application Support/getfactura/getfactura.db" "$sesion"
) &
# La prueba se cierra sola a los 30 minutos: esto es por si no lo hace.
TEST_RUNNER_GETFACTURA_MANDO=$sesion xcode 2000 test-without-building -only-testing:Mando \
    -parallel-testing-enabled NO -test-timeouts-enabled NO

decir "Apagar el simulador"
apagar || cortar "No se apagó."
