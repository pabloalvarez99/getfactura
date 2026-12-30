#!/bin/bash
# Folios de prueba: cuánto demora emitir, mil emisiones con cortes al azar y las secuencias cortas, en release.
# Demora un par de minutos, sin contar la compilación. No toca los datos de este equipo.
# Uso: herramientas/probar-folios.sh [medir|cortes|modelo]   (las tres si no se dice; se pueden correr por separado).
# Para repetir una corrida de cortes: GETFACTURA_SEMILLA.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
# En /var/tmp y no en /tmp: ahí `fsync` llega a un disco de verdad y demora lo que demora.
TMPDIR=$(mktemp -d /var/tmp/getfactura-folios-XXXXXX)
trap 'rm -rf "$TMPDIR"' EXIT
export TMPDIR HOME=$TMPDIR/casa
mkdir "$HOME"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
probar() { cargo test --locked --release -p getfactura-storage "$@" --nocapture; }
que=${1:-todo}
case $que in todo|medir|cortes|modelo) ;; *) echo "Se pide medir, cortes o modelo." >&2; exit 2 ;; esac
# El tope del contrato, 50 ms, es para el Mac de referencia.
if [[ $que = todo || $que = medir ]]; then
  GETFACTURA_MEDIDAS=${GETFACTURA_MEDIDAS:-1000} GETFACTURA_TOPE_MS=${GETFACTURA_TOPE_MS:-50} \
    probar --test folios -- cuanto_demora_emitir
fi
if [[ $que = todo || $que = cortes ]]; then
  GETFACTURA_EMISIONES=${GETFACTURA_EMISIONES:-1000} probar --test folios -- mil_emisiones
fi
if [[ $que = todo || $que = modelo ]]; then
  # Aquí no se mide el disco: en /tmp es más rápido.
  TMPDIR=/tmp GETFACTURA_MODELO=${GETFACTURA_MODELO:-3} probar --lib -- ninguna_secuencia
fi
