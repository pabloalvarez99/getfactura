#!/bin/bash
# Prueba instalar, abrir, actualizar y desinstalar. Todo en una carpeta temporal con HOME propio: no toca este equipo.
# El programa es de mentira hasta que el real tenga --abrir. Se corre con: instalacion/probar.sh
set -u
aqui=$(CDPATH= cd "$(dirname "$0")" && pwd)
base=$(mktemp -d "${TMPDIR:-/tmp}/getfactura-instalar-XXXXXX")
trap 'rm -rf "$base"' EXIT
# Nada de lo que sigue hereda las carpetas reales, aunque un caso olvide poner las suyas.
export HOME="$base/nadie"
unset XDG_DATA_HOME
fallas=0
bien() { if "${@:2}"; then echo "bien   $1"; else echo "FALLA  $1"; fallas=$((fallas + 1)); fi; }
no() { ! "$@"; }
dice() { grep -qF -- "$1" "$base/salida"; }
correr() { env -u XDG_DATA_HOME HOME="$casa" "$@" > "$base/salida" 2>&1 < /dev/null; }
huella() { (cd "$1" || exit; find . -printf '%p %m %s %T@\n' | sort; find . -type f -exec sha256sum {} + | sort) 2>/dev/null; }

# De mentira: anota cómo lo llamaron. Con ESPERA queda abierto hasta que se cierre la ventana.
de_mentira() {
  cat > "$1" <<PROGRAMA
#!/bin/bash
[ "\$1" = --version ] && { echo "getfactura $2"; exit; }
printf '%s|%s\n' "$2" "\$*" >> "\$HOME/llamadas"
[ -n "\${FALLAR:-}" ] && { echo "El puerto 7373 está ocupado." >&2; exit 1; }
[ -n "\${ESPERA:-}" ] && { trap 'echo cerrado >> "\$HOME/llamadas"; exit' HUP; echo listo; while :; do sleep .1; done; }
exit 0
PROGRAMA
  chmod 755 "$1"
}

probar_en() {
  casa=$1
  echo "== HOME: ${casa#"$base"/}"
  paquete="$base/paquete con espacios y ñ"
  rm -rf "$paquete"; mkdir -p "$paquete" "$casa"
  cp "$aqui"/{instalar.sh,desinstalar.sh,LEEME.txt} "$aqui/../crates/api/ui/icono.svg" "$paquete/" 2>/dev/null
  de_mentira "$paquete/getfactura" 0.1.0
  programa="$casa/.local/bin/getfactura"
  icono="$casa/.local/share/icons/hicolor/scalable/apps/getfactura.svg"
  menu="$casa/.local/share/applications/getfactura.desktop"

  datos="$casa/.local/share/getfactura"
  mkdir -p "$datos"; chmod 700 "$datos"
  head -c 100000 /dev/urandom > "$datos/getfactura.db"; echo wal > "$datos/getfactura.db-wal"
  mkdir -p "$casa/.local/bin"; echo ajeno > "$casa/.local/bin/otro"
  antes=$(huella "$datos")

  cd / || exit 1
  bien "instala" correr "$paquete/instalar.sh"
  bien "programa igual y ejecutable" test -x "$programa" -a "$(cat "$programa")" = "$(cat "$paquete/getfactura")"
  bien "ícono igual" cmp -s "$icono" "$paquete/icono.svg"
  bien "entrada del menú válida" validar
  bien "solo agrega esos tres archivos" test "$(cd "$casa" && find . -type f ! -path './.local/share/getfactura/*' | sort | tr '\n' ' ')" = \
    "./.local/bin/getfactura ./.local/bin/otro ./.local/share/applications/getfactura.desktop ./.local/share/icons/hicolor/scalable/apps/getfactura.svg "

  # El menú de verdad lee el archivo: se lanza con gio, sin la ventana.
  if command -v gio > /dev/null; then
    sed 's/^Terminal=true/Terminal=false/' "$menu" > "$base/lanzar.desktop"
    correr gio launch "$base/lanzar.desktop"
    for _ in {1..50}; do [ -s "$casa/llamadas" ] && break; sleep .1; done
    bien "el ícono llama a getfactura --abrir" test "$(cat "$casa/llamadas" 2>/dev/null)" = "0.1.0|--abrir"
  else
    echo "SIN PROBAR: falta gio para lanzar el ícono"
  fi
  bien "la ventana: mensaje, cierre y error a la vista" python3 "$base/ventana.py" "$menu" "$casa"

  de_mentira "$paquete/getfactura" 0.2.0
  bien "actualiza" correr "$paquete/instalar.sh"
  bien "queda el programa nuevo" test "$("$programa" --version)" = "getfactura 0.2.0"

  # Abierto: hace falta un ejecutable de verdad, por eso una copia de bash.
  cp "$BASH" "$programa"; mkfifo "$casa/freno"
  "$programa" -c 'read -r < "$1"' - "$casa/freno" & abierto=$!
  sleep .3
  igual=$(huella "$casa/.local")
  bien "abierto: instalar se niega" no correr "$paquete/instalar.sh"
  bien "abierto: lo dice" dice "está abierto"
  bien "abierto: desinstalar se niega" no correr "$paquete/desinstalar.sh"
  bien "abierto: no cambió nada" test "$(huella "$casa/.local")" = "$igual"
  echo > "$casa/freno"; wait "$abierto"; rm "$casa/freno"

  echo roto > "$paquete/getfactura"
  igual=$(huella "$casa/.local")
  bien "programa que no corre: se niega" no correr "$paquete/instalar.sh"
  bien "programa que no corre: conserva el anterior" test "$(huella "$casa/.local")" = "$igual"

  bien "desinstala" correr "$paquete/desinstalar.sh"
  bien "dice dónde quedaron los datos" dice "$datos"
  bien "quita los tres" test ! -e "$programa" -a ! -e "$icono" -a ! -e "$menu"
  bien "no toca lo ajeno" test "$(cat "$casa/.local/bin/otro")" = ajeno
  bien "los datos quedan byte a byte" test "$(huella "$datos")" = "$antes"
  bien "desinstalar otra vez no falla" correr "$paquete/desinstalar.sh"
}

validar() {
  command -v desktop-file-validate > /dev/null || { echo "SIN PROBAR: falta desktop-file-validate"; return 0; }
  desktop-file-validate "$menu"
}

# Hace de ventana de terminal: corre lo que dice Exec y después la cierra.
cat > "$base/ventana.py" <<'PYTHON'
import os, pty, re, select, sys, time
menu, casa = sys.argv[1:]
texto = open(menu, encoding="utf-8").read()
assert "\nTerminal=true\n" in texto, "abre en una terminal"
exec_ = re.search(r"^Exec=(.*)$", texto, re.M)[1].replace("\\\\", "\\").replace("%%", "%")
# Las comillas de Exec: \\ protege al carácter que sigue.
orden = [re.sub(r"\\(.)", r"\1", con) or sin for con, sin in re.findall(r'"((?:[^"\\]|\\.)*)"|(\S+)', exec_)]
def abrir(**extra):
    pid, fd = pty.fork()
    if pid == 0:
        os.execve(orden[0], orden, {"PATH": os.environ["PATH"], "HOME": casa, **extra})
    return pid, fd
def leer(fd, hasta):
    visto = ""; limite = time.time() + 5
    while hasta not in visto:
        assert time.time() < limite, f"no apareció {hasta!r}: {visto!r}"
        if select.select([fd], [], [], .1)[0]:
            visto += os.read(fd, 4096).decode()
    return visto
pid, fd = abrir(ESPERA="1")
visto = leer(fd, "listo")
assert "Al cerrarla, se cierra getfactura" in visto, visto
os.close(fd)  # la persona cierra la ventana
os.waitpid(pid, 0)
limite = time.time() + 5
while "cerrado" not in open(f"{casa}/llamadas").read():
    assert time.time() < limite, "cerrar la ventana no cerró el programa"
    time.sleep(.05)
pid, fd = abrir(FALLAR="1")
visto = leer(fd, "Enter")
assert "ocupado" in visto, visto
time.sleep(.3)
assert os.waitpid(pid, os.WNOHANG) == (0, 0), "la ventana espera para poder leer el error"
os.write(fd, b"\n")
os.waitpid(pid, 0)
PYTHON

probar_en "$base/casa"
probar_en "$base/José Ñandú \$HOME 100% \"x\" \`y\` \\z"

echo "== Con XDG_DATA_HOME"
otra="$base/otros datos"; mkdir -p "$otra/getfactura"; echo mios > "$otra/getfactura/getfactura.db"
de_mentira "$paquete/getfactura" 0.1.0
con_xdg() { XDG_DATA_HOME="$otra" HOME="$casa" "$@" > "$base/salida" 2>&1; }
bien "instala" con_xdg "$paquete/instalar.sh"
bien "usa esa carpeta" test -f "$otra/applications/getfactura.desktop" -a -f "$otra/icons/hicolor/scalable/apps/getfactura.svg"
bien "desinstala" con_xdg "$paquete/desinstalar.sh"
bien "deja solo los datos y dice dónde" test "$(cd "$otra" && find . -type f)" = ./getfactura/getfactura.db -a "$(grep -cF "$otra/getfactura" "$base/salida")" = 1

echo "== Casos raros"
casa="$base/raros"; mkdir -p "$casa/.local/bin" "$casa/.local/share/applications" "$casa/.local/share/getfactura"
datos="$casa/.local/share/getfactura"; echo mios > "$datos/getfactura.db"; chmod 600 "$datos/getfactura.db"
programa="$casa/.local/bin/getfactura"; menu="$casa/.local/share/applications/getfactura.desktop"
antes=$(huella "$datos")
ln -s "$datos/getfactura.db" "$programa"; ln -s "$datos/getfactura.db" "$menu"
bien "enlaces a la base: instala" correr "$paquete/instalar.sh"
bien "enlaces a la base: los reemplaza" test ! -L "$programa" -a ! -L "$menu"
bien "enlaces a la base: queda intacta" test "$(huella "$datos")" = "$antes"

relativa() { (cd "$base/vacia" && XDG_DATA_HOME=relativa HOME="$casa" "$@" > "$base/salida" 2>&1); }
mkdir "$base/vacia"; rm "$menu"
bien "XDG_DATA_HOME relativa: instala" relativa "$paquete/instalar.sh"
bien "XDG_DATA_HOME relativa: usa la carpeta de siempre" test -f "$menu" -a -z "$(ls -A "$base/vacia")"
bien "XDG_DATA_HOME relativa: desinstala" relativa "$paquete/desinstalar.sh"
bien "XDG_DATA_HOME relativa: quita el menú y dice dónde están los datos" test ! -e "$menu" -a "$(grep -cF "$datos" "$base/salida")" = 1

con_cdpath() { (cd "$base" && CDPATH="$base" HOME="$casa" bash "${paquete##*/}/$1" > "$base/salida" 2>&1); }
bien "con CDPATH: instala" con_cdpath instalar.sh

# Si algo falta o estorba, se niega antes de cambiar el programa.
se_niega() { # nombre, mensaje
  igual=$(huella "$casa/.local")
  bien "$1: se niega" no correr "$paquete/instalar.sh"
  bien "$1: lo dice" dice "$2"
  bien "$1: no cambió nada" test "$(huella "$casa/.local")" = "$igual"
}
de_mentira "$paquete/getfactura" 0.3.0
mv "$paquete/icono.svg" "$base/guardado.svg"
se_niega "falta el ícono" "Falta icono.svg"
mv "$base/guardado.svg" "$paquete/icono.svg"
rm -f "$menu"; mkdir "$menu"
se_niega "carpeta donde va el menú" "Hay una carpeta donde va"
rmdir "$menu"
chmod 500 "${menu%/*}"
se_niega "sin permiso para escribir" "No puedo escribir en"
chmod 700 "${menu%/*}"
printf '#!/bin/bash\nexec sleep 40\n' > "$paquete/getfactura"
se_niega "programa que no termina" "no funciona"

echo "== Paquete"
casa="$base/casa"; mkdir -p "$base/armar"; cd "$base/armar" || exit 1
cp "$BASH" "$base/getfactura"   # un ejecutable de verdad, con su propia versión
mkdir -p "$base/repo/crates/api/ui"; cp -r "$aqui" "$base/repo/instalacion"; cp "$aqui/../crates/api/ui/icono.svg" "$base/repo/crates/api/ui/"
armar="$base/repo/instalacion/armar.sh"
se_niega_armar() { # nombre, mensaje, binario
  bien "$1: se niega" no correr "$armar" "$3"
  bien "$1: lo dice" dice "$2"
  bien "$1: no deja nada" test -z "$(ls -A "$base/armar")"
}
se_niega_armar "sin licencias" "Falta crates/api/licencias.txt" "$base/getfactura"
echo "licencias de prueba" > "$base/repo/crates/api/licencias.txt"
objcopy --add-section .debug_info=<(echo x) "$base/getfactura" "$base/depuracion"
se_niega_armar "binario de depuración" "es de depuración" "$base/depuracion"
bien "arma el paquete" "$armar" "$base/getfactura"
paquete=$(ls "$base/armar")
bien "nombre: $paquete" grep -qE '^getfactura-[0-9]+\.[0-9]+\.[0-9]+-linux-x86_64\.tar\.gz$' <<< "$paquete"
esperado="LEEME.txt desinstalar.sh getfactura icono.svg instalar.sh licencias.txt "
bien "trae lo justo" test "$(tar -tzf "$paquete" | sed 's,.*/,,' | grep . | LC_ALL=C sort | tr '\n' ' ')" = "$esperado"
bien "sin el nombre de quien lo armó" test "$(tar -tvzf "$paquete" --numeric-owner | awk '{print $2}' | sort -u)" = 0/0
bien "no pisa un paquete que ya existe" no "$armar" "$base/getfactura"
de_mentira "$base/guion" 9.9.9
bien "rechaza lo que no es un programa x86_64" no "$armar" "$base/guion"
tar -xzf "$paquete" -C "$base/armar"
bien "lo descomprimido se instala" correr "$base/armar/${paquete%.tar.gz}/instalar.sh"

bien "ningún caso se salió de su carpeta" test ! -e "$HOME"

echo
if [ "$fallas" = 0 ]; then echo "TODO BIEN"; else echo "$fallas FALLAS"; exit 1; fi
