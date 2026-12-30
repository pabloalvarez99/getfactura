#!/usr/bin/env bash
# La app de iPhone en el simulador, usada con toques. En un Mac. No instala, no usa sudo y no firma con
# cuentas.
#
#   apps/iphone/motor.sh    primero: deja el motor, y el simulador del iPhone más chico en
#                           ~/getfactura/simuladores
#   apps/iphone/armar.sh    arma la app, la instala ahí, hace el primer borrador y corre las pruebas de
#                           lo común
#
# Las fotos quedan en target/capturas-iphone (o en CARGO_TARGET_DIR/capturas-iphone).
# GETFACTURA_LIB dice dónde está la biblioteca, si no es donde la deja motor.sh.
set -Eeuo pipefail
cd "$(dirname "$0")/../.."
raiz=$PWD

paso="partir"
decir() { paso=$1; printf '\n== %s\n' "$paso"; }
cortar() { echo "$1" >&2; exit 1; }
trap 'echo "FALLÓ: $paso" >&2' ERR

# Los Mac no traen `timeout`. Lo de adentro del simulador no es hijo de este guion: muere al apagarlo.
corta='
    my $tope = shift; my $hijo = fork // die;
    if (!$hijo) { setpgrp; exec @ARGV or die "$ARGV[0]: $!\n" }
    sub matar { kill "KILL", $hijo, -$hijo }
    $SIG{ALRM} = sub { matar(); print STDERR "Pasaron $tope segundos: se cortó.\n"; exit 124 };
    $SIG{INT} = $SIG{TERM} = $SIG{HUP} = sub { matar(); exit 130 };
    alarm $tope; waitpid $hijo, 0;
    exit($? & 127 ? 128 + ($? & 127) : $? >> 8)'
tope() { perl -e "$corta" "$@"; } # segundos, orden

[ $# = 0 ] || cortar "Uso: apps/iphone/armar.sh"
[ "$(uname)" = Darwin ] || cortar "Esto se corre en un Mac."
xcode-select -p >/dev/null 2>&1 || cortar "Falta Xcode. Este guion no lo instala."

casa=$(cd "$HOME" && pwd -P)
destino=${CARGO_TARGET_DIR:-$raiz/target}
# Se mira antes de crearla, y otra vez con los enlaces resueltos.
dentro() {
    [ -n "${CARGO_TARGET_DIR:-}" ] || return 0
    case $1/ in */../*) ;; "$casa"/getfactura/?* | "$HOME"/getfactura/?*) return 0 ;; esac
    cortar "CARGO_TARGET_DIR tiene que estar dentro de ~/getfactura, y es $1"
}
dentro "$destino"
mkdir -p "$destino/tmp"
destino=$(cd "$destino" && pwd -P)
dentro "$destino"
export GETFACTURA_LIB=${GETFACTURA_LIB:-$destino/iphone/aarch64-apple-ios-sim/release}
[ -f "$GETFACTURA_LIB/libgetfactura_puente.a" ] || cortar "Falta el motor. Primero: apps/iphone/motor.sh"

simuladores=$casa/getfactura/simuladores
[ -d "$simuladores" ] || cortar "Falta el simulador. Primero: apps/iphone/motor.sh"
[ "$(cd "$simuladores" && pwd -P)" = "$simuladores" ] ||
    cortar "$simuladores es un enlace: lleva a simuladores que pueden ser de otros."
# Siempre con nuestra carpeta: los simuladores de siempre son de otros. simctl usa la casa de verdad.
simu() { # segundos, orden de simctl
    local segundos=$1
    shift
    HOME=$casa CFFIXED_USER_HOME=$casa tope "$segundos" xcrun simctl --set "$simuladores" "$@"
}

# El ajuste que se le pasa a xcodebuild vale solo para esa orden: no puede quedar anotado en el Mac, donde
# otro Xcode lo tomaría.
ajuste_suelto() {
    local dice
    dice=$(HOME=$casa CFFIXED_USER_HOME=$casa defaults find DVTSimulatorSetLocation 2>&1) || true
    echo "defaults find DVTSimulatorSetLocation: $dice"
    echo "$dice" | grep -E '^Found |DVTSimulatorSetLocation"? *=' >/dev/null
}
! ajuste_suelto || cortar "Este Mac ya tiene anotado DVTSimulatorSetLocation. Hay que mirarlo antes de seguir."

temporal=$(mktemp -d "$destino/tmp/iphone.XXXXXX")
aparato=""
# Los nuestros: número, si está prendido y nombre.
nuestros() {
    simu 120 list --json devices >"$temporal/aparatos.json"
    perl -MJSON::PP -0777 -e '
        binmode STDOUT, ":utf8";
        my $todos = decode_json(<>)->{devices};
        for my $ios (grep { /\.iOS-/ } keys %$todos) {
            for (@{ $todos->{$ios} }) {
                print "$_->{udid} $_->{state} $_->{name}\n" if $_->{isAvailable} && $_->{name} =~ /^getfactura-/;
            }
        }' "$temporal/aparatos.json"
}
apagar() {
    simu 120 shutdown "$aparato" >/dev/null 2>&1 || true # También falla si ya estaba apagado.
    nuestros | grep "^$aparato Shutdown " >/dev/null
}
# Pase lo que pase: se corta lo que corre, el nuestro queda en modo claro y apagado, y se borra lo temporal.
trap 'salida=$?; trap - ERR; corriendo=$(jobs -p); [ -z "$corriendo" ] || kill $corriendo 2>/dev/null || true; wait
    [ -z "$aparato" ] || simu 60 ui "$aparato" appearance light >/dev/null 2>&1 || true # Falla si ya está apagado.
    [ -z "$aparato" ] || apagar || { echo "QUEDÓ PRENDIDO $aparato, de $simuladores." >&2; salida=1; }
    ! ajuste_suelto || { echo "QUEDÓ ANOTADO DVTSimulatorSetLocation en este Mac." >&2; salida=1; }
    rm -rf "$temporal"; exit $salida' EXIT
trap 'exit 130' INT TERM HUP

# Desde aquí nada escribe en la carpeta de la persona ni en sus datos.
mkdir "$temporal/casa"
export TMPDIR=$temporal HOME=$temporal/casa CFFIXED_USER_HOME=$temporal/casa
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME GETFACTURA_BASE

decir "Con qué se arma"
sw_vers
xcodebuild -version
git log --oneline -1
perl apps/mac/montos.pl apps/*/Sources/*/*.swift || cortar "Los montos son texto, y las cuentas las hace el motor."

decir "El simulador"
# El que eligió motor.sh: puede haber otros nuestros, y no son el más chico.
elegido=$(cat "$casa/getfactura/simulador" 2>/dev/null) || cortar "Falta elegir el simulador. Primero: apps/iphone/motor.sh"
linea=$(nuestros | awk -v elegido="$elegido" '$1 == elegido')
[ -n "$linea" ] || cortar "No está el simulador que eligió motor.sh. Primero: apps/iphone/motor.sh"
aparato=${linea%% *}
echo "$linea"
echo "Prendiendo. La primera vez demora unos 2 minutos."
partio=$SECONDS
simu 900 bootstatus "$aparato" -b
echo "Prendió en $((SECONDS - partio)) segundos."
# La primera vez el teclado enseña a deslizar el dedo, encima de las teclas.
simu 60 spawn "$aparato" defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true
# Como recién instalada: sin datos.
simu 60 uninstall "$aparato" cl.getfactura.iphone || true # Si no estaba. Si quedara, el recorrido falla.

# xcodebuild no tiene `--set`. Este ajuste es de Xcode y Apple no lo documenta: si un día no lo acepta,
# no encuentra el simulador y se dice.
armar() { # segundos, orden y sus opciones
    local segundos=$1 salida=0
    shift
    tope "$segundos" xcodebuild "$@" \
        -project apps/iphone/getfactura.xcodeproj -scheme getfactura -configuration Debug \
        -destination "platform=iOS Simulator,id=$aparato" "-DVTSimulatorSetLocation=$simuladores" \
        -derivedDataPath "$destino/iphone-xcode" \
        GETFACTURA_LIB="$GETFACTURA_LIB" ARCHS=arm64 >"$temporal/xcode.txt" 2>&1 || salida=$?
    [ "$salida" != 0 ] || return 0
    cat "$temporal/xcode.txt"
    if grep -q 'Unable to find a device' "$temporal/xcode.txt"; then
        cortar "Xcode no encontró el simulador en $simuladores: no acepta -DVTSimulatorSetLocation."
    fi
    return "$salida"
}

decir "Armar la app y sus pruebas"
# Desde cero: Xcode no nota que cambió la biblioteca de Rust.
rm -rf "$destino/iphone-xcode"
armar 1800 build-for-testing

fotos=$destino/capturas-iphone
rm -rf "$fotos"
mkdir -p "$fotos"
probar() { # nombre de las pruebas, y más opciones de xcodebuild
    local salida=0 cual=$1
    shift
    TEST_RUNNER_GETFACTURA_FOTOS=$fotos armar 1200 test-without-building "-only-testing:$cual" "$@" \
        -parallel-testing-enabled NO -test-timeouts-enabled YES -maximum-test-execution-time-allowance 240 || salida=$?
    grep -E "Test run with|Executed [0-9]+ test|^Test Case .*(passed|failed)" "$temporal/xcode.txt" || true
    return "$salida"
}
decir "El primer borrador, con toques"
fallaron=""
oscuro=Recorrido/RecorridoTests/testLetraMasGrandeYOscuro
simu 60 ui "$aparato" appearance light
probar Recorrido "-skip-testing:$oscuro" || fallaron="$fallaron Recorrido"
decir "Con la letra más grande y en oscuro"
# Se pide aquí: pedido desde la prueba, el simulador siguió en claro.
simu 60 ui "$aparato" appearance dark
probar "$oscuro" || fallaron="$fallaron letra-grande-y-oscuro"
simu 60 ui "$aparato" appearance light
[ -f "$fotos/3-guardado.png" ] && echo "La foto guardando: $fotos/3-guardado.png"
if [ -f "$fotos/toques.txt" ]; then
    toques=$(cat "$fotos/toques.txt")
    echo "Toques hasta guardar: $toques"
    [ "$toques" -le 2 ] || fallaron="$fallaron toques"
else
    fallaron="$fallaron sin-contar-toques"
fi

decir "Lo común, en el simulador"
if probar Logica; then
    grep -E 'Test run with [1-9]' "$temporal/xcode.txt" >/dev/null || fallaron="$fallaron Logica-no-corrió"
else
    fallaron="$fallaron Logica"
fi

decir "Apagar el simulador"
apagar || cortar "No se apagó."
[ -z "$fallaron" ] || cortar "Falló:$fallaron. Las fotos están en $fotos"
printf '\nTodo bien. Las fotos: %s\n' "$fotos"
