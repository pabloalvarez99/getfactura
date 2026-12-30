#!/bin/bash
# Cortes a mitad de guardar, respaldar, restaurar y cambiar de versión, y recuperar en un computador limpio, con el programa en release.
# Demora cerca de cinco minutos, sin contar la compilación. No toca los datos de este equipo.
# Uso: herramientas/probar-cortes.sh [cortes]   (200 si no se dice). Para repetir una corrida: GETFACTURA_SEMILLA.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$HOME/.rustup}
# En /var/tmp y no en /tmp: ahí `fsync` llega a un disco de verdad y demora lo que demora.
TMPDIR=$(mktemp -d /var/tmp/getfactura-cortes-XXXXXX)
trap 'rm -rf "$TMPDIR"' EXIT
export TMPDIR HOME=$TMPDIR/casa
mkdir "$HOME"
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
export GETFACTURA_CORTES=${1:-200} GETFACTURA_APAGONES=${1:-200} GETFACTURA_APAGONES_ORDENES=${1:-200} GETFACTURA_TRABAJOS=300
cargo build --locked --release -p getfactura
cargo test --locked --release --no-fail-fast -p getfactura-pruebas --test corte --test recuperar -- --nocapture --test-threads=1 |
  grep -v '^corte en el paso'
