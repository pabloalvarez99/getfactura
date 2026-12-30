#!/usr/bin/env bash
# El motor para el simulador de iPhone, con sus pruebas corriendo ahí. En un Mac. No instala, no usa
# sudo y no firma con cuentas.
#
#   apps/iphone/motor.sh
#
# Deja todo en target/iphone (o en CARGO_TARGET_DIR/iphone), y el simulador en ~/getfactura/simuladores.
# Un paso que falla corta todo.
#
# Este Mac tiene el código de la biblioteca estándar de Rust, pero no la versión ya armada para el
# simulador, y bajarla con rustup sería instalar. Por eso se arma aquí, con `-Z build-std`: es una opción
# de prueba de Cargo, y RUSTC_BOOTSTRAP=1 la permite en el Rust estable. Va solo en esas órdenes y en una
# carpeta aparte: nada de lo que sale de aquí llega a una persona. Para un iPhone de verdad se usará el
# objetivo oficial, aarch64-apple-ios, con la biblioteca que publica Rust.
set -Eeuo pipefail
cd "$(dirname "$0")/../.."
raiz=$PWD
objetivo=aarch64-apple-ios-sim
paquetes="domain storage motor puente"

paso="partir"
decir() { paso=$1; printf '\n== %s\n' "$paso"; }
cortar() { echo "$1" >&2; exit 1; }
trap 'echo "FALLÓ: $paso" >&2' ERR

# Los Mac no traen `timeout`. Corta también a los hijos, que quedan en el mismo grupo. Lo que corre dentro
# del simulador no es hijo de este guion: muere al apagarlo.
corta='
    my $tope = shift; my $hijo = fork // die;
    if (!$hijo) { setpgrp; exec @ARGV or die "$ARGV[0]: $!\n" }
    sub matar { kill "KILL", $hijo, -$hijo }
    $SIG{ALRM} = sub { matar(); print STDERR "Pasaron $tope segundos: se cortó.\n"; exit 124 };
    $SIG{INT} = $SIG{TERM} = $SIG{HUP} = sub { matar(); exit 130 };
    alarm $tope; waitpid $hijo, 0;
    exit($? & 127 ? 128 + ($? & 127) : $? >> 8)'
# Con `wait`, para que un corte se atienda al tiro: bash no lo hace mientras espera una orden de las comunes.
tope() { perl -e "$corta" "$@" & wait $!; } # segundos, orden

[ $# = 0 ] || cortar "Uso: apps/iphone/motor.sh"
[ "$(uname)" = Darwin ] || cortar "Esto se corre en un Mac."
xcode-select -p >/dev/null 2>&1 || cortar "Falta Xcode. Este guion no lo instala."
xcrun --sdk iphonesimulator --show-sdk-path >/dev/null || cortar "A Xcode le falta el SDK del simulador."

destino=${CARGO_TARGET_DIR:-$raiz/target}/iphone
mkdir -p "$destino/tmp"
destino=$(cd "$destino" && pwd -P)

# El Rust que ya está, aunque no sea el que fija el proyecto: bajar otro sería instalar.
export RUSTUP_AUTO_INSTALL=0
export RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup} CARGO_HOME=${CARGO_HOME:-$(dirname "$destino")/cargo}
export CARGO_TARGET_DIR=$destino
export PATH="$HOME/.cargo/bin:$PATH"

casa=$(cd "$HOME" && pwd -P)
simuladores=$casa/getfactura/simuladores
mkdir -p "$simuladores"
[ "$(cd "$simuladores" && pwd -P)" = "$simuladores" ] ||
    cortar "$simuladores es un enlace: lleva a simuladores que pueden ser de otros."
# Siempre con nuestra carpeta: los simuladores de siempre son de otros. simctl usa la casa de verdad.
simu() { # segundos, orden de simctl
    local segundos=$1
    shift
    HOME=$casa CFFIXED_USER_HOME=$casa tope "$segundos" xcrun simctl --set "$simuladores" "$@"
}

temporal=$(mktemp -d "$destino/tmp/motor.XXXXXX")
aparato=""
# El de nuestra carpeta con ese nombre y sistema: su número y si está prendido.
buscar() { # nombre, sistema
    simu 120 list --json devices >"$temporal/aparatos.json"
    perl -MJSON::PP -0777 -e '
        my ($nombre, $sistema, $archivo) = @ARGV;
        open my $a, "<", $archivo or die; my $todos = decode_json(<$a>)->{devices}{$sistema} // [];
        for (@$todos) { if ($_->{name} eq $nombre) { print "$_->{udid} $_->{state}\n"; last } }' \
        "$1" "$2" "$temporal/aparatos.json"
}
apagar() {
    simu 120 shutdown "$aparato" >/dev/null 2>&1 || true # También falla si ya estaba apagado.
    case $(buscar "$nombre" "$sistema") in "$aparato Shutdown") ;; *) return 1 ;; esac
}
# Pase lo que pase: se corta lo que corre, se apaga el nuestro y se borra lo temporal.
trap 'salida=$?; trap - ERR; corriendo=$(jobs -p); [ -z "$corriendo" ] || kill $corriendo 2>/dev/null || true; wait
    [ -z "$aparato" ] || apagar || { echo "QUEDÓ PRENDIDO $aparato, de $simuladores." >&2; salida=1; }
    rm -rf "$temporal"; exit $salida' EXIT
trap 'exit 130' INT TERM HUP

# Desde aquí nada escribe en la carpeta de la persona ni en sus datos.
mkdir "$temporal/casa" "$temporal/c"
export TMPDIR=$temporal
export HOME=$temporal/casa CFFIXED_USER_HOME=$temporal/casa
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME

if [ -z "${RUSTUP_TOOLCHAIN:-}" ]; then
    RUSTUP_TOOLCHAIN=$(rustup toolchain list | awk '/default|active/ && !ya { print $1; ya = 1 }')
fi
[ -n "$RUSTUP_TOOLCHAIN" ] || cortar "No encuentro el Rust que ya está."
export RUSTUP_TOOLCHAIN
[ -f "$(rustc --print sysroot)/lib/rustlib/src/rust/library/Cargo.lock" ] ||
    cortar "Falta el código de la biblioteca estándar (rust-src). Este guion no lo instala."
# Lo mismo para Rust, el C de SQLite y el programa en C.
export IPHONEOS_DEPLOYMENT_TARGET=17.0

decir "Con qué se arma"
sw_vers
uname -m
rustc --version
xcrun --sdk iphonesimulator --show-sdk-version
git log --oneline -1

para_iphone() { # orden de cargo y sus opciones
    local orden=$1
    shift
    RUSTC_BOOTSTRAP=1 tope 2400 cargo "$orden" --locked -Z build-std --target "$objetivo" "$@"
}
# Primero se compila todo, de a uno. Así las pruebas corren a la vez sin esperarse.
decir "El puente, como lo usa la app"
para_iphone build --release -p getfactura-puente
biblioteca=$destino/$objetivo/release
[ -f "$biblioteca/libgetfactura_puente.a" ] || cortar "No quedó la biblioteca del puente."
decir "El programa, con el que se comparan las pruebas del puente"
para_iphone build -p getfactura
# `--tests`: el motor no tiene pruebas dentro de los comentarios.
for paquete in $paquetes; do
    decir "Compilar las pruebas de $paquete"
    para_iphone test --tests --no-run -p "getfactura-$paquete"
done

# Dentro del simulador no hay compilador: los programas en C de las pruebas van listos, con las mismas
# opciones de crates/puente/tests/desde_c.rs.
decir "Los programas en C que usan el puente"
en_c() { # nombre, opciones
    local nombre=$1
    shift
    tope 300 xcrun --sdk iphonesimulator clang -target "arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET-simulator" \
        -std=c11 -D_POSIX_C_SOURCE=200809L -Wall -Wextra -Werror "$@" -o "$temporal/c/$nombre" \
        crates/puente/tests/prueba.c "$biblioteca/libgetfactura_puente.a" -lpthread -ldl -lm
}
en_c prueba
en_c prueba-vigilada -fsanitize=address -fno-omit-frame-pointer -g
printf '#include <stdlib.h>\nint main(void) { return getenv("GETFACTURA_PRUEBAS_C") ? 7 : 1; }\n' >"$temporal/siete.c"
tope 300 xcrun --sdk iphonesimulator clang -target "arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET-simulator" \
    -o "$temporal/siete" "$temporal/siete.c"

decir "Un simulador propio, del iPhone más chico"
simu 120 list --json runtimes >"$temporal/sistemas.json"
# El iOS más nuevo que se pueda usar, y los iPhone que acepta.
perl -MJSON::PP -0777 -e '
    binmode STDOUT, ":utf8";
    my @ios = grep { $_->{isAvailable} && $_->{identifier} =~ /\.iOS-/ } @{ decode_json(<>)->{runtimes} };
    my $orden = sub { join "", map { sprintf "%05d", $_ } split /\./, $_[0]{version} };
    my ($nuevo) = sort { $orden->($b) cmp $orden->($a) } @ios or exit;
    print "$nuevo->{identifier}\n";
    print join("\t", @$_{qw(identifier name bundlePath)}), "\n"
        for grep { $_->{name} =~ /^iPhone/ } @{ $nuevo->{supportedDeviceTypes} };' \
    "$temporal/sistemas.json" >"$temporal/iphones"
sistema=$(sed -n 1p "$temporal/iphones")
[ -n "$sistema" ] || cortar "Xcode no trae un iOS para el simulador."
# Lo que mide la pantalla de $bulto. Desde Xcode 27 está en capabilities.plist; antes, en profile.plist.
medida() { # width, height o scale; y su nombre de antes
    local valor lugar=$bulto/Contents/Resources
    valor=$(plutil -extract "capabilities.ScreenDimensionsCapability.main-screen-$1" raw -o - \
        "$lugar/capabilities.plist" 2>/dev/null) ||
        valor=$(plutil -extract "mainScreen$2" raw -o - "$lugar/profile.plist" 2>/dev/null) || valor=0
    echo "$valor"
}
menor="" tipo="" cual="" pantalla="" sin_medir=0
while IFS=$'\t' read -r este nombre bulto; do
    # En puntos, que es lo que ocupa la letra: cuántos son, y ancho por alto.
    puntos=$(echo "$(medida width Width) $(medida height Height) $(medida scale Scale)" |
        awk '$1 > 0 && $2 > 0 && $3 > 0 { printf "%d %dx%d", $1 * $2 / $3 / $3, $1 / $3, $2 / $3 }')
    if [ -z "$puntos" ]; then sin_medir=$((sin_medir + 1)); continue; fi
    if [ -z "$menor" ] || [ "${puntos% *}" -lt "$menor" ]; then
        menor=${puntos% *} pantalla=${puntos#* } tipo=$este cual=$nombre
    fi
done < <(sed 1d "$temporal/iphones")
if [ -z "$tipo" ]; then
    # Para ver qué cambió, sin tener que entrar a buscarlo.
    bulto=$(awk -F'\t' 'END { print $3 }' "$temporal/iphones")
    [ -z "$bulto" ] || plutil -p "$bulto/Contents/Resources/capabilities.plist" 2>&1 | grep -A8 ScreenDimensions >&2 || true
    cortar "No se pudo medir ningún iPhone: no se sabe cuál es el más chico."
fi
[ "$sin_medir" = 0 ] || echo "OJO: $sin_medir no se pudieron medir; alguno puede ser más chico."
echo "$cual, $pantalla puntos, $sistema"

nombre="getfactura-motor $cual"
aparato=$(buscar "$nombre" "$sistema")
aparato=${aparato%% *}
[ -n "$aparato" ] || aparato=$(simu 300 create "$nombre" "$tipo" "$sistema")
# El que usan armar.sh y mando.sh: en la carpeta puede haber otros nuestros.
echo "$aparato" >"$temporal/simulador"
mv "$temporal/simulador" "$casa/getfactura/simulador"
echo "Prendiendo. La primera vez demora unos 2 minutos."
partio=$SECONDS
simu 900 bootstatus "$aparato" -b
echo "Prendió en $((SECONDS - partio)) segundos."

# Así corre Cargo cada prueba: dentro del simulador, que no hereda nada de afuera salvo esto.
export SIMCTL_CHILD_TMPDIR=$temporal SIMCTL_CHILD_HOME=$HOME SIMCTL_CHILD_GETFACTURA_PRUEBAS_C=$temporal/c
printf '#!/bin/sh\nHOME="%s" CFFIXED_USER_HOME="%s" exec xcrun simctl --set "%s" spawn "%s" "$@"\n' \
    "$casa" "$casa" "$simuladores" "$aparato" >"$temporal/correr"
chmod 700 "$temporal/correr"
export CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUNNER=$temporal/correr

decir "Lo que falla dentro del simulador se nota afuera"
salida=0
tope 60 "$temporal/correr" "$temporal/siete" || salida=$?
[ "$salida" = 7 ] || cortar "El programa termina con 7 y se vio $salida: no se podría creer en las pruebas."

decir "Todas las pruebas, a la vez, en el simulador"
numeros=""
for paquete in $paquetes; do
    # Sin `tope`: así el número es el del que corta, y no el de un bash intermedio.
    RUSTC_BOOTSTRAP=1 perl -e "$corta" 1200 cargo test --locked -Z build-std --target "$objetivo" --tests \
        --no-fail-fast -p "getfactura-$paquete" >"$temporal/$paquete.txt" 2>&1 &
    numeros="$numeros $!:$paquete"
done
fallaron=""
for uno in $numeros; do
    paquete=${uno#*:}
    bien=si
    wait "${uno%%:*}" || bien=no
    # Cada programa de pruebas que partió tiene que haber dicho que terminó bien.
    partieron=$(grep -cE '^ +Running ' "$temporal/$paquete.txt" || true)
    terminaron=$(grep -c '^test result: ok' "$temporal/$paquete.txt" || true)
    if [ "$bien" = si ] && [ "$partieron" -gt 0 ] && [ "$partieron" = "$terminaron" ]; then
        echo "bien: $paquete"
        grep '^test result' "$temporal/$paquete.txt"
    else
        fallaron="$fallaron $paquete"
        printf '\nFALLÓ %s: partieron %s y terminaron bien %s\n' "$paquete" "$partieron" "$terminaron"
        cat "$temporal/$paquete.txt"
    fi
done

decir "Lo que no corrió ahí, y por qué"
for paquete in $paquetes; do
    sed -nE "s/^test (.*) \.\.\. ignored(, )?/$paquete: \1: /p" "$temporal/$paquete.txt"
done
echo "La API, la pantalla web y tests/: no van en el iPhone."
[ -z "$fallaron" ] || cortar "Fallaron las pruebas de:$fallaron"

decir "Apagar el simulador"
apagar || cortar "No se apagó."
printf '\nTodo bien. La biblioteca, para GETFACTURA_LIB: %s\n' "$biblioteca"
du -sh "$destino" "$simuladores"
