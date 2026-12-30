#!/bin/bash
# Abrir getfactura desde su ícono instalado, sin tocar el escritorio de nadie: una caja con bwrap,
# sin red y con HOME vacío, y adentro un escritorio sway sin pantalla, un lanzador real (gtk-launch),
# la terminal foot y Chromium. Al terminar no queda ningún proceso.
# Uso: herramientas/probar-icono.sh <getfactura-…-linux-x86_64.tar.gz> [carpeta para las capturas]
#
# Falta lo que solo ve una persona. En un computador de prueba, o en una cuenta sin datos:
#   1. Descomprime el paquete y corre ./instalar.sh. Busca «getfactura» en el menú: el ícono se ve bien.
#   2. Haz clic. Se abren una ventana de terminal y el navegador en getfactura. Crea la cuenta, haz
#      clic otra vez en el ícono: vuelve al mismo getfactura, sin pedir otra cuenta.
#   3. Cierra la terminal: la página deja de responder. Haz clic de nuevo: tus datos siguen ahí.
set -euo pipefail

if [ "${1:-}" != --adentro ]; then
  [ $# -ge 1 ] && [ -f "$1" ] || { echo "Uso: probar-icono.sh <paquete.tar.gz> [carpeta]" >&2; exit 1; }
  for hace_falta in bwrap sway swaymsg gtk-launch xdg-terminal-exec foot chromium grim python3 curl jq dbus-run-session; do
    command -v "$hace_falta" > /dev/null || { echo "No se puede probar aquí: falta $hace_falta." >&2; exit 2; }
  done
  capturas=${2:-$(mktemp -d /tmp/getfactura-icono-XXXXXX)}
  mkdir -p "$capturas"
  echo "Capturas en $capturas"
  opcional=()
  for ruta in /opt /lib64; do [ ! -e "$ruta" ] || opcional+=(--ro-bind "$ruta" "$ruta"); done
  exec bwrap --unshare-all --die-with-parent --new-session --clearenv \
    --ro-bind /usr /usr --ro-bind /etc /etc --symlink usr/bin /bin --symlink usr/bin /sbin --symlink usr/lib /lib \
    "${opcional[@]}" --proc /proc --dev /dev --tmpfs /tmp --tmpfs /home --dir /home/persona --dir /run/user/1000 \
    --ro-bind "$(realpath "$1")" /tmp/paquete.tar.gz --ro-bind "$(realpath "$0")" /tmp/prueba.sh \
    --bind "$(realpath "$capturas")" /tmp/capturas \
    --setenv PATH /usr/bin --setenv LANG C.UTF-8 --setenv HOME /home/persona --setenv XDG_RUNTIME_DIR /run/user/1000 \
    --setenv WLR_BACKENDS headless --setenv WLR_RENDERER pixman --setenv XDG_CURRENT_DESKTOP sway \
    timeout -k 5 150 dbus-run-session -- bash /tmp/prueba.sh --adentro 2> "$capturas/registro.txt"
fi

fallas=0
bien() { if "${@:2}" > /dev/null 2>&1; then echo "bien   $1"; else echo "FALLA  $1"; fallas=$((fallas + 1)); fi; }
no() { ! "$@"; }
esperar() { for _ in {1..150}; do "$@" > /dev/null 2>&1 && return; sleep .1; done; return 1; }
foto() { grim "/tmp/capturas/$1.png"; }
ventanas() { swaymsg -t get_tree | jq -r '.. | objects | select(.pid? and .type? == "con") | "\(.app_id // .window_properties.class) \(.name)"'; }
hay() { ventanas | grep -qi -- "$1"; }
cuantas() { [ "$(ventanas | grep -c '^foot ')" = "$1" ]; }
atiende() { curl -fsS --max-time 2 http://127.0.0.1:7373/health; }
servidores() { [ "$(pgrep -xc getfactura)" = "$1" ]; }

chmod 700 "$XDG_RUNTIME_DIR"
echo 'output HEADLESS-1 resolution 1280x800' > /tmp/sway.conf
sway -c /tmp/sway.conf > /tmp/sway.log 2>&1 &
export SWAYSOCK WAYLAND_DISPLAY
buscar() { SWAYSOCK=$(compgen -G "$XDG_RUNTIME_DIR/sway-ipc.*") && WAYLAND_DISPLAY=$(cd "$XDG_RUNTIME_DIR" && compgen -G 'wayland-?') && swaymsg -t get_version; }
esperar buscar || { cat /tmp/sway.log; echo "sway no partió"; exit 2; }

# Chromium de verdad. Va sin su propia caja porque ya está dentro de una, sin red.
mkdir -p ~/.local/share/applications ~/.config
cat > ~/.local/share/applications/navegador.desktop << 'FIN'
[Desktop Entry]
Type=Application
Name=Navegador
Exec=chromium --no-sandbox --disable-gpu --ozone-platform=wayland --no-first-run --password-store=basic %U
MimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;
FIN
printf '[Default Applications]\nx-scheme-handler/http=navegador.desktop\n' > ~/.config/mimeapps.list

mkdir /tmp/paquete && tar -C /tmp/paquete --strip-components=1 -xzf /tmp/paquete.tar.gz
bien "instala" /tmp/paquete/instalar.sh
bien "el menú lo encuentra, con nombre e ícono" python3 - << 'FIN'
import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gdk, Gio, Gtk
Gtk.init()
app = next(a for a in Gio.AppInfo.get_all() if a.get_id() == "getfactura.desktop")
assert app.should_show() and app.get_name() == "getfactura"
tema = Gtk.IconTheme.get_for_display(Gdk.Display.get_default())
assert tema.lookup_by_gicon(app.get_icon(), 64, 1, Gtk.TextDirection.NONE, 0).get_file().get_path().startswith("/home/persona/")
FIN

bien "el lanzador lo abre" gtk-launch getfactura
bien "atiende" esperar atiende
bien "se ve la ventana de terminal" esperar cuantas 1
bien "el navegador muestra getfactura" esperar hay '^chromium.*getfactura'
sleep 2
foto 1-abierto

bien "segundo clic" gtk-launch getfactura
sleep 5
bien "sigue un solo programa" servidores 1
bien "y una sola terminal" cuantas 1
foto 2-segundo-clic

swaymsg '[app_id="foot"] kill' > /dev/null || true
bien "al cerrar la terminal se cierra getfactura" esperar servidores 0
bien "y deja de atender" no atiende
bien "el navegador sigue abierto" hay '^chromium'

bien "vuelve a abrir" gtk-launch getfactura
bien "atiende otra vez" esperar atiende
swaymsg '[app_id="foot"] kill' > /dev/null || true
esperar servidores 0 || true

python3 -m http.server --bind 127.0.0.1 7373 > /dev/null 2>&1 &
ocupa=$!
esperar curl -s http://127.0.0.1:7373/
bien "con el puerto ocupado" gtk-launch getfactura
sleep 4
bien "la terminal queda abierta con el mensaje" cuantas 1
foto 3-puerto-ocupado
kill "$ocupa" || true

bien "los datos quedaron en su carpeta" test -s ~/.local/share/getfactura/getfactura.db
[ "$fallas" = 0 ] || { ventanas; tail -n 20 /tmp/sway.log; }
echo "Fallas: $fallas"
[ "$fallas" = 0 ]
