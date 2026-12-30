#!/usr/bin/env bash
# Lo llaman apps/iphone/mando.sh y apps/mac/mando.sh. Deja el mando andando solo, aunque se corte el ssh,
# y vuelve cuando está listo. Cada sesión queda en su carpeta: no se borra ninguna.
set -Eeuo pipefail
aparato=$1
cd "$(dirname "$0")/../.."
raiz=$PWD
destino=${CARGO_TARGET_DIR:-$raiz/target}
casa=$(cd "$HOME" && pwd -P)
# Lo mismo que exige apps/iphone/armar.sh: antes de crear nada, y otra vez con los enlaces resueltos.
dentro() {
    [ -n "${CARGO_TARGET_DIR:-}" ] || return 0
    case $1/ in */../*) ;; "$casa"/getfactura/?* | "$HOME"/getfactura/?*) return 0 ;; esac
    echo "CARGO_TARGET_DIR tiene que estar dentro de ~/getfactura, y es $1" >&2
    exit 1
}
dentro "$destino"
mkdir -p "$destino"
destino=$(cd "$destino" && pwd -P)
dentro "$destino"
mando=$destino/mando
mkdir -p "$mando"
anterior=$(cat "$mando/$aparato" 2>/dev/null || true)
if [ -n "$anterior" ] && [ ! -e "$anterior/resumen.txt" ] && kill -0 "$(cat "$anterior/pid")" 2>/dev/null; then
    echo "Ya hay un mando andando. Para cerrarlo: apps/mando/enviar.sh $aparato fin" >&2
    exit 1
fi
sesion=$mando/$aparato-$(date +%Y%m%d-%H%M%S)
mkdir "$sesion" "$sesion/fotos"
{ git log -1 --format='%h %cs' | tr '\n' ' '; [ -z "$(git status --porcelain)" ] || printf 'CON CAMBIOS SIN COMMIT'; } >"$sesion/version"
# En su propia sesión. Termine como termine, saca la cuenta.
perl -MPOSIX -e '
    my $archivo = shift; my $hijo = fork // die; exit if $hijo; POSIX::setsid();
    open my $a, ">", $archivo or die; print $a $$; close $a; exec @ARGV or die' "$sesion/pid" \
    bash -c 'bash "$1" adentro "$2"; perl "$3" contar "$2"' mando \
    "$raiz/apps/$aparato/mando.sh" "$sesion" "$raiz/apps/mando/mando.pl" </dev/null >"$sesion/registro.txt" 2>&1
echo "$sesion" >"$mando/$aparato"
echo "Armando. Puede demorar varios minutos. Lo que va pasando: $sesion/registro.txt"
until [ -e "$sesion/listo" ]; do
    if [ -e "$sesion/resumen.txt" ]; then
        tail -40 "$sesion/registro.txt" >&2
        echo "El mando no partió." >&2
        exit 1
    fi
    sleep 0.5
done
echo "Listo, por 30 minutos. Las órdenes: apps/mando/enviar.sh $aparato foto"
