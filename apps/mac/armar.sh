#!/usr/bin/env bash
# Arma y prueba la ventana, en un Mac. No instala, no usa sudo y no firma con cuentas.
#
#   apps/mac/armar.sh          prueba el motor y la ventana, y la arma
#   apps/mac/armar.sh mirar    después de armar: usa la ventana con teclas, saca las capturas y
#                              mide abrir y guardar. Pide una sesión con pantalla abierta.
#   apps/mac/armar.sh medir    después de armar: abrir, buscar y guardar con 1.000 clientes y 5.000
#                              borradores. Diez veces, vale la peor, y falla si pasa el tope.
#   apps/mac/armar.sh lleno    apagado: solo si se pide. La app con el disco lleno de verdad, en una
#                              imagen de 64 MB dentro de ~/getfactura, montada ahí mismo.
#
# Deja todo en target/ (o en CARGO_TARGET_DIR). Un paso que falla corta todo.
set -Eeuo pipefail
cd "$(dirname "$0")/../.."
raiz=$PWD

paso="partir"
decir() { paso=$1; printf '\n== %s\n' "$paso"; }
cortar() { echo "$1" >&2; exit 1; }
trap 'echo "FALLÓ: $paso" >&2' ERR

# Los Mac no traen `timeout`. Corta también a los hijos: así nada colgado deja tomado el Mac.
corta='
    my $tope = shift; my $hijo = fork // die;
    if (!$hijo) { setpgrp; exec @ARGV or die "$ARGV[0]: $!\n" }
    # También los que abrieron su propio grupo, como el que corre las pruebas de Swift. Se juntan por su
    # número, se detienen y se mira otra vez: entre mirar y detener, uno pudo morir y su número pasar a
    # un ajeno. Al que ya no cuelga de este se le suelta. Se mata recién cuando nada cambió.
    sub cuelgan {
        my %suyos = ($hijo => 1);
        my @todos = map { [split] } `ps -axo pid=,ppid=,pgid=`;
        for (my $crece = 1; $crece;) {
            $crece = 0;
            for (@todos) {
                my ($pid, $padre, $grupo) = @$_;
                next if $suyos{$pid} || !($suyos{$padre} || $suyos{$grupo});
                $suyos{$pid} = $crece = 1;
            }
        }
        return %suyos;
    }
    sub matar {
        my %quietos;
        while (1) {
            my %suyos = cuelgan();
            my @ajenos = grep { !$suyos{$_} } keys %quietos;
            my @nuevos = grep { !$quietos{$_} } keys %suyos;
            last if !@ajenos && !@nuevos;
            kill "CONT", @ajenos;
            kill "STOP", @nuevos;
            %quietos = %suyos;
        }
        kill "KILL", -$hijo, keys %quietos;
    }
    $SIG{ALRM} = sub { matar(); print STDERR "Pasaron $tope segundos: se cortó.\n"; exit 124 };
    $SIG{INT} = $SIG{TERM} = $SIG{HUP} = sub { matar(); exit 130 };
    alarm $tope; waitpid $hijo, 0;
    exit($? & 127 ? 128 + ($? & 127) : $? >> 8)'
tope() { perl -e "$corta" "$@"; } # segundos, orden

modo=${1:-armar}
case $modo in armar | mirar | medir | lleno) ;; *) cortar "Uso: apps/mac/armar.sh [mirar | medir | lleno]" ;; esac
[ "$(uname)" = Darwin ] || cortar "Esto se corre en un Mac."
xcode-select -p >/dev/null 2>&1 || cortar "Falta Xcode. Este guion no lo instala."

destino=${CARGO_TARGET_DIR:-$raiz/target}
mkdir -p "$destino"
destino=$(cd "$destino" && pwd)
export CARGO_TARGET_DIR=$destino

# El Rust que ya está, aunque no sea el que fija el proyecto: bajar otro sería instalar.
export RUSTUP_AUTO_INSTALL=0
export RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup} CARGO_HOME=${CARGO_HOME:-$destino/cargo}
export PATH="$HOME/.cargo/bin:$PATH"

casa=$(cd "$HOME" && pwd -P)

# Desde aquí nada escribe en la carpeta de la persona ni en sus datos.
mkdir -p "$destino/tmp"
temporal=$(mktemp -d "$destino/tmp/armar.XXXXXX")
# Las pruebas que sigan corriendo se cortan, con sus hijos.
trap 'corriendo=$(jobs -p); [ -z "$corriendo" ] || kill $corriendo 2>/dev/null || true; wait; rm -rf "$temporal"' EXIT
trap 'exit 130' INT TERM HUP
export TMPDIR=$temporal
export HOME=$temporal CFFIXED_USER_HOME=$temporal GETFACTURA_BASE=$temporal/base/getfactura.db
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME

app=$destino/getfactura-mac
# El commit, y debajo lo que haya sin commit.
version() { git rev-parse HEAD && git status --porcelain; }

# Si no, se podría aprobar una app anterior.
es_la_de_este_commit() {
    [ -x "$app" ] || cortar "Primero hay que armarla: apps/mac/armar.sh"
    ahora=$(version)
    [ "$ahora" = "$(git rev-parse HEAD)" ] || cortar "Hay cambios sin commit: así no se sabe qué se prueba."
    [ "$(cat "$app.commit" 2>/dev/null || true)" = "$ahora" ] ||
        cortar "La app no se armó con este commit, limpio. Ármala de nuevo: apps/mac/armar.sh"
}

if [ "$modo" = medir ]; then
    es_la_de_este_commit

    # Armarla demora: se guarda, y se rehace solo si cambió lo que trae o cómo se guarda.
    grande=$destino/rapidez
    marca=$(cat apps/mac/Sources/Ventana/Rapidez.swift crates/storage/src/migraciones/* | cksum)
    if [ "$(cat "$grande/marca" 2>/dev/null || true)" != "$marca" ]; then
        decir "Armar la base grande, una sola vez"
        rm -rf "$grande"
        mkdir -m 700 "$grande"
        GETFACTURA_BASE=$grande/getfactura.db tope 1800 "$app" --sembrar-grande si
        echo "$marca" >"$grande/marca"
    fi
    mkdir -m 700 "$temporal/base"
    cp -p "$grande"/getfactura.db* "$temporal/base/"

    decir "Con 1.000 clientes y 5.000 borradores, diez veces, en milisegundos"
    sysctl -n machdep.cpu.brand_string hw.model
    cargas() { echo "Carga $1: $(sysctl -n vm.loadavg), con $(sysctl -n hw.ncpu) núcleos"; }
    cargas "al partir"
    dibujado=si
    for vez in 1 2 3 4 5 6 7 8 9 10; do
        tope 60 perl -MTime::HiRes=time -e 'exec @ARGV, "--medir-grande", sprintf("%.3f", time) or die' "$app" >"$temporal/una" || { dibujado=no; break; }
        paste -s -d ' ' "$temporal/una"
        cat "$temporal/una" >>"$temporal/tiempos"
    done
    cargas "al terminar"
    if [ "$dibujado" = no ]; then
        mkdir -p "$destino/capturas-mac"
        cp "$temporal"/base/*.png "$destino/capturas-mac/" 2>/dev/null || true
        cortar "La vuelta $vez no sirve: arriba dice por qué. No hay medida."
    fi

    decir "La peor de diez, contra su tope"
    echo "La base estaba en memoria, recién copiada: con el disco frío, abrir puede demorar más."
    awk '
        { n[$1]++; if ($2 > peor[$1]) peor[$1] = $2 }
        END {
            total = split("abrir buscar-cliente buscar-vendido buscar-nada guardar-nuevo guardar-de-la-lista", todas, " ")
            for (i = 1; i <= total; i++) {
                que = todas[i]; tope = que == "abrir" ? 2000 : 500
                bien = n[que] == 10 && peor[que] < tope
                printf "%-20s %5d de %d ms, %d veces: %s\n", que, peor[que], tope, n[que], bien ? "bien" : "NO"
                if (!bien) mal = 1
            }
            exit mal
        }' "$temporal/tiempos" || cortar "No cumple la velocidad del sello."
    printf '\nTodo bien.\n'
    exit 0
fi

if [ "$modo" = lleno ]; then
    es_la_de_este_commit
    disco=$(cd "$destino" && pwd -P)/disco-lleno
    case $disco in "$casa"/getfactura/*) ;; *) cortar "La imagen solo va dentro de ~/getfactura, y sería $disco" ;; esac
    imagen=$disco/lleno.dmg
    monte=$disco/montada
    # Sin `grep -q`: cierra antes de tiempo, y con `pipefail` parecería que no está.
    montada() { mount | grep -F " on $monte (" >/dev/null; }
    # El disco que salió de nuestra imagen, esté montado o no. De otra imagen, nada.
    suyo() {
        tope 60 hdiutil info | IMAGEN=$imagen perl -ne '
            if (/^=+$/) { $es = 0 }
            elsif (/^image-path\s*:\s*(.*?)\s*$/) { $es = $1 eq $ENV{IMAGEN} }
            elsif ($es && !$ya && m{^(/dev/disk\d+)\s}) { print "$1\n"; $ya = 1 }'
    }
    # Sale bien solo si se sabe que no queda nada conectado.
    desmontar() {
        for vez in 1 2 3 4 5; do
            cual=$(suyo) || return 1
            [ -n "$cual" ] || break
            if [ "$vez" = 5 ]; then tope 60 hdiutil detach -force "$cual" || true
            else tope 60 hdiutil detach "$cual" || sleep 1; fi
        done
        cual=$(suyo) || return 1
        [ -z "$cual" ] && ! montada
    }
    # Si una corrida anterior murió de golpe, pudo quedar conectada.
    desmontar || cortar "Sigue conectada una anterior, ${cual:-no se sabe en qué disco}. Mira: hdiutil info"
    # Pase lo que pase: se corta la app, se desmonta y recién entonces se borra la imagen.
    trap 'salida=$?; corriendo=$(jobs -p); [ -z "$corriendo" ] || kill $corriendo 2>/dev/null || true; wait
        if desmontar; then rm -f "$imagen"; rmdir "$monte" "$disco" 2>/dev/null || true
        else echo "QUEDÓ CONECTADA $imagen, en ${cual:-un disco que no se pudo saber}. Mira: hdiutil info" >&2; salida=1; fi
        rm -rf "$temporal"; exit $salida' EXIT
    rm -f "$imagen"
    mkdir -p "$monte"

    decir "Un disco de 64 MB, dentro de un archivo"
    tope 120 hdiutil create -size 64m -fs APFS -volname getfactura-lleno "$imagen"
    tope 120 hdiutil attach -nobrowse -noautoopen -owners on -mountpoint "$monte" "$imagen" >"$temporal/disco"
    cat "$temporal/disco"
    # Lo que respondió al conectarla, y lo que después dice que es suyo: tiene que ser el mismo.
    respondido=$(perl -ne 'print "$1\n" if !$ya++ && m{^(/dev/disk\d+)\s}' "$temporal/disco")
    cual=$(suyo)
    [ -n "$cual" ] && [ "$cual" = "$respondido" ] ||
        cortar "No calza el disco de la imagen: «$respondido» y «$cual»."
    montada || cortar "La imagen no quedó montada en $monte."
    df -k "$monte"

    decir "Guardar, respaldar y recuperar con el disco lleno"
    fotos=$destino/capturas-lleno
    rm -rf "$fotos"
    mkdir -p "$fotos"
    mkdir -m 700 "$monte/base"
    export GETFACTURA_BASE=$monte/base/getfactura.db
    # La app sale con 0 si la cierran antes: vale la última foto.
    tope 180 "$app" --lleno "$fotos"
    [ -e "$fotos/z3-recuperar-sin-espacio.png" ] || cortar "Se cerró antes de terminar."

    decir "Abrir de nuevo, con espacio"
    tope 90 "$app" --despues-de-lleno "$fotos"
    [ -e "$fotos/z4-despues.png" ] || cortar "Se cerró antes de terminar."
    printf '\nTodo bien.\n'
    exit 0
fi

if [ "$modo" = mirar ]; then
    [ -x "$app" ] || cortar "Primero hay que armarla: apps/mac/armar.sh"

    fotos=$destino/capturas-mac
    rm -rf "$fotos"
    mkdir -p "$fotos"

    # Una falla no corta: se anota, se sigue con lo demás y al final se sale con error.
    fallaron=""
    anotar() { fallaron="$fallaron
  $1"; echo "FALLÓ: $1" >&2; }
    bases=0
    base_nueva() {
        bases=$((bases + 1))
        export GETFACTURA_BASE=$temporal/mirar-$bases/getfactura.db
    }
    # Cada parte sigue con la base de la anterior. Si esa falló, la app prepara una nueva.
    recorrer() { # parte, archivo que tiene que quedar: si la app se cierra antes, sale con 0; segundos
        if tope "${3:-90}" "$app" "$1" "$fotos" && [ -e "$2" ]; then return; fi
        anotar "$1"
        base_nueva
    }

    decir "Los dos toques, con teclas, cerrar de cada forma y reabrir"
    base_nueva
    recorrer --dos-toques "$fotos/r4-guardado.png"
    recorrer --cambios "$fotos/r7-guardado-con-comando.png"
    recorrer --guardar-y-cerrar "$fotos/r8-el-foco-vuelve-al-error.png"
    recorrer --cerrar-sin-guardar "$fotos/r9-elegir-total.png"
    recorrer --reabrir "$fotos/r9-reabierta.png"

    decir "Mis datos, y la app muere a la mitad"
    recorrer --mis-datos "$GETFACTURA_BASE.empezar"

    decir "Lo retoma, cliente nuevo, segundo borrador y buscar"
    pedido=$GETFACTURA_BASE.empezar
    recorrer --retomar "$fotos/s8-encontrado.png"
    [ ! -e "$pedido" ] || anotar "El pedido quedó anotado después de terminar."

    decir "Completar lo que falta desde el aviso, y marcar como completo"
    recorrer --completar "$fotos/t5-completo.png"

    decir "Descartar, verlo al filtrar, y un borrador que no se abre"
    recorrer --descartar "$fotos/u5-no-se-abrio.png"

    decir "Vista previa y PDF, con 1 ítem y con 60"
    base_nueva
    recorrer --previa "$fotos/v2-60-items.pdf"

    decir "Respaldar, y un respaldo que no se puede"
    base_nueva
    recorrer --respaldar "$fotos/w3-termino.png"

    decir "Respaldar, cambiar algo, recuperar y ver que volvió lo de antes"
    base_nueva
    recorrer --recuperar "$fotos/x4-volvio.png"

    decir "El motor no contesta: «Cerrar igual» cierra de verdad, y al abrir está lo que quedó"
    base_nueva
    recorrer --cerrar-guardando "$fotos/y4-cerrar-igual-guardando.png"
    recorrer --tras-guardando "$fotos/y5-tras-cerrar-guardando.png"
    recorrer --cerrar-recuperando "$fotos/y6-cerrar-igual-recuperando.png"
    recorrer --tras-recuperando "$fotos/y7-tras-cerrar-recuperando.png"

    # La base de prueba queda al lado de la otra, en la misma carpeta temporal, y su llave en memoria:
    # con GETFACTURA_BASE nunca se usa el Llavero de la persona.
    decir "«Probar documentos» con los seis tipos, solo con teclas: normal, con letra grande y en oscuro"
    base_nueva
    recorrer --documentos "$fotos/p-normal-9-la-de-siempre.png" 180
    base_nueva
    recorrer --documentos-grande "$fotos/p-grande-9-la-de-siempre.png" 180
    base_nueva
    recorrer --documentos-oscuro "$fotos/p-oscuro-9-la-de-siempre.png" 180

    # La app avisa «guardado N» apenas lo da por guardado, y ahí se mata: solo ella, por su número.
    # `read` despierta con esa línea, sin esperar.
    morir() { # primero o empresa
        for vuelta in 1 2 3 4 5 6 7 8; do
            export GETFACTURA_VUELTA=$vuelta
            rm -f "$temporal/dice"
            mkfifo "$temporal/dice"
            "$app" "--morir-$1" "$fotos" >"$temporal/dice" &
            numero=$!
            dijo=no
            while IFS= read -r -t 60 linea; do
                if [ "$linea" = "guardado $vuelta" ]; then
                    kill -9 "$numero" || true
                    dijo=si
                    break
                fi
                echo "$linea"
            done <"$temporal/dice"
            [ "$dijo" = si ] || kill -9 "$numero" 2>/dev/null || true
            salida=0
            wait "$numero" 2>/dev/null || salida=$?
            # 137 es SIGKILL: no alcanzó a cerrarse sola.
            if [ "$dijo" = no ] || [ "$salida" != 137 ]; then
                anotar "--morir-$1, vuelta $vuelta"
                return
            fi
        done
        recorrer "--sigue-$1" "$2"
    }
    decir "Matar la app al decir «Guardado», ocho veces, y encontrar todo"
    base_nueva
    morir primero "$fotos/y1-sigue-el-primero.png"
    base_nueva
    morir empresa "$fotos/y2-siguen-los-de-la-empresa.png"

    decir "Capturas de cada estado, y que la letra grande sea grande"
    base_nueva
    tope 300 "$app" --capturas "$fotos" || anotar "--capturas"
    [ "$(ls "$fotos" | grep -c '^[0-9]')" = 92 ] || anotar "Faltan capturas."
    ls "$fotos"

    decir "Abrir y guardar, diez veces, en milisegundos (vale la peor)"
    base_nueva
    if for vez in 1 2 3 4 5 6 7 8 9 10; do
        tope 60 perl -MTime::HiRes=time -e 'exec @ARGV, "--medir", sprintf("%.3f", time) or die' "$app" || exit 1
    done | tee "$temporal/tiempos"; then
        awk '{ if ($1 > a) a = $1; if ($2 > g) g = $2 }
             END { printf "Peor: abrir %d, guardar %d\n", a, g }' "$temporal/tiempos"
        echo "La base tiene un solo borrador: la velocidad del sello, con 5.000, la mide «armar.sh medir»."
    else
        anotar "--medir"
    fi

    # Lo último que se lee: no falló, pero tampoco se probó.
    bien="Todo bien."
    if [ -s "$fotos/sin-mirar.txt" ]; then
        bien="Lo que se miró está bien."
        printf '\n****************************************\n'
        echo "FALTÓ MIRAR. Esto no cuenta como probado:"
        cat "$fotos/sin-mirar.txt"
        echo "Hay que repetirlo con la ventana adelante."
        echo "****************************************"
    fi
    [ -z "$fallaron" ] || cortar "
Falló:$fallaron"
    printf '\n%s\n' "$bien"
    exit 0
fi

decir "La app no hace cuentas con montos ni usa coma flotante"
perl apps/mac/montos.pl apps/*/Sources/*/*.swift || cortar "Los montos son texto, y las cuentas las hace el motor."

# Si algo falla, `mirar` no puede quedarse con el programa de antes.
rm -f "$app" "$app.commit"
armada=$(version)

if [ -z "${RUSTUP_TOOLCHAIN:-}" ]; then
    RUSTUP_TOOLCHAIN=$(rustup toolchain list | awk '/default|active/ && !ya { print $1; ya = 1 }')
fi
[ -n "$RUSTUP_TOOLCHAIN" ] || cortar "No encuentro el Rust que ya está."
export RUSTUP_TOOLCHAIN
# Lo mismo para Rust, el C de SQLite y Swift.
export MACOSX_DEPLOYMENT_TARGET=14.0

decir "Con qué se arma"
sw_vers
uname -m
rustc --version
swift --version
git log --oneline -1

# Primero se compila todo, de a uno. Así las pruebas corren a la vez sin esperarse.
paquetes="domain storage motor puente"
decir "El programa, con el que se comparan las pruebas del puente"
tope 2400 cargo build --locked -p getfactura
for paquete in $paquetes; do
    decir "Compilar las pruebas de $paquete"
    tope 2400 cargo test --locked --no-run -p "getfactura-$paquete"
done

decir "El puente"
tope 2400 cargo build --locked --release -p getfactura-puente
export GETFACTURA_LIB=$destino/release
[ -f "$GETFACTURA_LIB/libgetfactura_puente.a" ] || cortar "No quedó la biblioteca del puente."

# Desde cero: Swift no nota que cambió la biblioteca de Rust.
rm -rf "$destino/swift" "$destino/swift-comun"
ventana=(--package-path "$raiz/apps/mac" --scratch-path "$destino/swift")
comun=(--package-path "$raiz/apps/comun" --scratch-path "$destino/swift-comun")
decir "Compilar las pruebas de lo común con el iPhone"
tope 1200 swift build --build-tests "${comun[@]}"
decir "Compilar las pruebas de la ventana"
tope 1200 swift build --build-tests "${ventana[@]}"

decir "Todas las pruebas, a la vez"
# Sin `tope`: así el número es el del que corta, y no el de un bash intermedio.
numeros=""
for paquete in $paquetes; do
    perl -e "$corta" 1200 cargo test --locked --no-fail-fast -p "getfactura-$paquete" >"$temporal/$paquete.txt" 2>&1 &
    numeros="$numeros $!:$paquete"
done
# Sin guardar en memoria: si se corta, la salida llega hasta lo último. Tardan medio minuto.
NSUnbufferedIO=YES perl -e "$corta" 420 swift test --skip-build "${ventana[@]}" >"$temporal/ventana.txt" 2>&1 &
numeros="$numeros $!:ventana"
NSUnbufferedIO=YES perl -e "$corta" 420 swift test --skip-build "${comun[@]}" >"$temporal/comun.txt" 2>&1 &
numeros="$numeros $!:comun"
fallaron=""
for uno in $numeros; do
    nombre=${uno#*:}
    if wait "${uno%%:*}"; then
        echo "bien: $nombre"
        grep -E '^test result|Test run with' "$temporal/$nombre.txt" || true
    else
        fallaron="$fallaron $nombre"
        printf '\nFALLÓ %s:\n' "$nombre"
        cat "$temporal/$nombre.txt"
        # Si se cortó, la culpable está entre las que partieron y no terminaron.
        perl -CSD -ne '
            if (/Test (?:case passing .* to )?(\S+\(.*?\)) started/) { $faltan{$1} = 1 }
            elsif (/Test (\S+\(.*?\)) .*(?:passed|failed) after/) { delete $faltan{$1} }
            END { print "Sin terminar: ", join(", ", sort keys %faltan), "\n" if %faltan }' "$temporal/$nombre.txt"
    fi
done
[ -z "$fallaron" ] || cortar "Fallaron las pruebas de:$fallaron"

decir "La ventana"
tope 1200 swift build -c release "${ventana[@]}"
carpeta=$(swift build -c release "${ventana[@]}" --show-bin-path)
cp "$carpeta/getfactura" "$app"
if [ "$(version)" = "$armada" ]; then
    echo "$armada" >"$app.commit"
else
    echo "Algo cambió mientras se armaba: «armar.sh medir» no la va a aceptar."
fi

printf '\nQuedó en %s\n' "$app"
echo "Para probarla sin tocar tus datos: GETFACTURA_BASE=/una/carpeta/de/prueba/getfactura.db '$app'"
