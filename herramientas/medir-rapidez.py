#!/usr/bin/env python3
"""Mide getfactura con 1.000 clientes y 10.000 borradores inventados.

Uso: herramientas/medir-rapidez.py [programa]
Sin programa, compila y usa el de release. No toca los datos de este equipo.
Cada cosa se mide diez veces y vale la peor. Al final muestra una huella de lo que respondieron
las listas y los borradores: si un cambio de rapidez la cambia, cambió el resultado.
"""

import hashlib
import http.client
import json
import os
import platform
import random
import shutil
import signal
import sqlite3
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
CLIENTES, BORRADORES, VECES, LIMITE_MS = 1_000, 10_000, 10, 200
CLAVE = "clave inventada para medir"
AHORA = 1_766_000_000
azar = random.Random(2026)


def rut(cuerpo):
    suma = sum(int(d) * (2 + i % 6) for i, d in enumerate(reversed(str(cuerpo))))
    return f"{cuerpo}-{'0123456789K0'[11 - suma % 11]}"


def id_nuevo():
    return str(uuid.UUID(int=azar.getrandbits(128), version=4))


def llenar(ruta, empresa):
    """Directo en la base: por la API demoraría más que medir. El programa está cerrado."""
    rubros = ["Almacén", "Panadería", "Ferretería", "Librería", "Taller", "Viñedo"]
    sin_tildes = str.maketrans("áéíñ", "aein")
    clientes, borradores, items = [], [], []
    for n in range(CLIENTES):
        nombre = f"{azar.choice(rubros)} Inventado {n:04} Ltda."
        clientes.append((
            id_nuevo(), empresa, rut(20_000_000 + n * 37), nombre, "Comercio", "Calle Falsa 123",
            "Ñuñoa", f"compras{n}@ejemplo.invalid", "", nombre.lower().translate(sin_tildes),
            1, AHORA, AHORA,
        ))
    for n in range(BORRADORES):
        borrador = id_nuevo()
        # El 0 es el editado hace más tiempo. Los últimos cien llevan 60 ítems: la peor primera lista.
        largo = 60 if n >= BORRADORES - 100 or n % 20 == 0 else azar.randint(1, 12)
        estado = azar.choices(["borrador", "completo", "descartado"], [70, 25, 5])[0]
        cliente = None if n % 50 == 1 else azar.choice(clientes)[0]
        borradores.append((
            borrador, empresa, cliente, estado, f"2026-{n % 12 + 1:02}-{n % 28 + 1:02}",
            "Nota inventada. " * azar.randint(0, 20), azar.choice([None, "5", "7.5"]),
            1, AHORA + n, AHORA + n,
        ))
        for posicion in range(1, largo + 1):
            tipo, valor = azar.choice([(None, None), ("porcentaje", "10"), ("monto", "100")])
            items.append((
                borrador, posicion, f"Producto vendido {azar.randint(1, 5000)} de 25 kg",
                str(azar.randint(1, 40)), str(azar.randint(500, 90_000)), tipo, valor,
                azar.choice(["iva", "iva", "iva", "exento"]),
            ))
    # Lo que se editó hace poco no siempre es lo último que se creó.
    azar.shuffle(borradores)
    con = sqlite3.connect(ruta)
    con.execute("PRAGMA foreign_keys = ON")
    with con:
        for tabla, filas in [("clientes", clientes), ("borradores", borradores),
                             ("borrador_items", items)]:
            con.executemany(f"INSERT INTO {tabla} VALUES ({','.join('?' * len(filas[0]))})", filas)
    con.close()
    return len(items)


class Programa:
    def __init__(self, binario, datos):
        self.orden = [binario, "--datos", datos, "--puerto", "0"]
        self.token = None
        self.proceso = None

    def abrir(self):
        self.proceso = subprocess.Popen(self.orden, stdout=subprocess.PIPE, text=True)
        linea = self.proceso.stdout.readline()
        if not linea.startswith("Abre http://"):
            sys.exit(f"getfactura no abrió: {linea}")
        self.puerto = int(linea.split()[1].rsplit(":", 1)[1])

    def cerrar(self):
        self.proceso.send_signal(signal.SIGTERM)
        if self.proceso.wait(timeout=30) != 0:
            sys.exit("getfactura no cerró bien")

    def pedir(self, metodo, ruta, cuerpo=None, clave=None):
        con = http.client.HTTPConnection("127.0.0.1", self.puerto, timeout=60)
        encabezados = {"Content-Type": "application/json"}
        if self.token:
            encabezados["Authorization"] = f"Bearer {self.token}"
        else:
            encabezados["Origin"] = f"http://127.0.0.1:{self.puerto}"
        if clave:
            encabezados["Idempotency-Key"] = clave
        con.request(metodo, "/api/v1" + ruta, cuerpo and json.dumps(cuerpo), encabezados)
        respuesta = con.getresponse()
        texto = respuesta.read()
        con.close()
        if respuesta.status not in (200, 201):
            sys.exit(f"{metodo} {ruta}: {respuesta.status} {texto.decode()}")
        return texto

    def entrar(self):
        cuerpo = {"usuario": "ana", "clave": CLAVE, "tipo": "api"}
        self.token = json.loads(self.pedir("POST", "/sesion", cuerpo))["token"]


def aparato():
    try:
        texto = Path("/proc/cpuinfo").read_text()
        procesador = texto.split("model name", 1)[1].split(":", 1)[1].split("\n", 1)[0].strip()
    except (OSError, IndexError):
        procesador = platform.processor() or platform.machine()
    return f"{procesador}, {os.cpu_count()} hilos, {platform.system()} {platform.release()}"


def soltar_memoria(ruta):
    """Para que abrir lea del disco y no de la memoria. Donde no se puede, se mide sin eso."""
    if hasattr(os, "posix_fadvise"):
        with open(ruta, "rb") as archivo:
            os.fsync(archivo.fileno())
            os.posix_fadvise(archivo.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)


def medir(programa, binario, carpeta, datos):
    base = datos / "getfactura.db"
    programa.abrir()
    programa.pedir("POST", "/inicio", {"usuario": "ana", "clave": CLAVE})
    programa.entrar()
    ficha = {"pais": "CL", "identificador": "11111111-1", "nombre": "Empresa Inventada SpA",
             "actividad": "Comercio", "direccion": "Calle Falsa 1", "localidad": "Maipú",
             "correo": "", "telefono": ""}
    empresa = json.loads(programa.pedir("POST", "/empresas", ficha, "empresa"))["id"]
    programa.cerrar()
    cuantos_items = llenar(base, empresa)

    tiempos, huella = {}, hashlib.sha256()

    def cronometrar(nombre, tarea):
        inicio = time.perf_counter()
        valor = tarea()
        tiempos.setdefault(nombre, []).append((time.perf_counter() - inicio) * 1000)
        return valor

    def ver(nombre, ruta):
        texto = cronometrar(nombre, lambda: programa.pedir("GET", ruta))
        huella.update(texto)
        return json.loads(texto)

    borradores = f"/empresas/{empresa}/borradores"
    clientes = f"/empresas/{empresa}/clientes"
    for _ in range(VECES):
        soltar_memoria(base)
        cronometrar("Abrir el programa", programa.abrir)
        ver("Primera lista, recién abierto", borradores)
        programa.cerrar()
    programa.abrir()
    for _ in range(VECES):
        cronometrar("Entrar a la cuenta", programa.entrar)

    con = sqlite3.connect(f"file:{base}?mode=ro", uri=True)
    visibles = con.execute("SELECT count(*) FROM borradores WHERE estado <> 'descartado'")
    ultima = (visibles.fetchone()[0] + 49) // 50
    con.close()
    for vez in range(VECES):
        primera = ver("Primera lista", borradores)["datos"]
        final = ver("Última página", f"{borradores}?pagina={ultima}")
        assert final["datos"] and not final["hay_mas"]
        numero = f"{vez * 97:04}"
        assert ver("Buscar borrador, con resultado", f"{borradores}?buscar=inventado%20{numero}")["datos"]
        assert not ver("Buscar borrador, sin resultado", f"{borradores}?buscar=noexiste")["datos"]
        ver("Buscar borrador, muchos resultados", f"{borradores}?buscar=ferreteria&pagina=20")
        # Por lo vendido. Un programa anterior, que mira solo el cliente, no halla nada con lo primero.
        ver("Buscar lo vendido, está en pocos", f"{borradores}?buscar=vendido%204{vez:03}")
        ver("Buscar una sola letra", f"{borradores}?buscar=o")
        ver("Buscar una sola letra, última página", f"{borradores}?buscar=o&pagina={ultima}")
        ver("Ver solo los descartados", f"{borradores}?estado=descartado")
        assert ver("Buscar cliente, con resultado", f"{clientes}?buscar=inventado%20{numero}")["datos"]
        assert not ver("Buscar cliente, sin resultado", f"{clientes}?buscar=noexiste")["datos"]
        abierto = ver("Abrir borrador de 60 ítems", f"{borradores}/{primera[vez]['id']}")
        assert len(abierto["items"]) == 60

    # Desde aquí cambian los datos: ya no entra en la huella.
    campos = ("cliente_id", "fecha", "notas", "descuento_global", "items")
    contenido = {campo: abierto[campo] for campo in campos}
    for vez in range(VECES):
        nuevo = json.loads(cronometrar(
            "Guardar nuevo, 60 ítems",
            lambda: programa.pedir("POST", borradores, contenido, f"nuevo-{vez}")))
        cambios = contenido | {"notas": f"Cambio {vez}", "version": nuevo["version"]}
        cronometrar("Guardar cambios, 60 ítems",
                    lambda: programa.pedir("PUT", f"{borradores}/{nuevo['id']}", cambios))
        orden = [binario, "respaldar", carpeta / f"{vez}.respaldo", "--datos", datos]
        cronometrar("Respaldar, con el programa abierto",
                    lambda: subprocess.run(orden, check=True, stdout=subprocess.DEVNULL))
        (carpeta / f"{vez}.respaldo").unlink()
    programa.cerrar()

    print(f"Aparato: {aparato()}")
    print(f"Base: {base.stat().st_size / 1e6:.1f} MB, {CLIENTES} clientes, {BORRADORES} borradores, "
          f"{cuantos_items} ítems. Carpeta: {carpeta.parent}\n")
    print(f"| Qué | Peor de {VECES} | Del medio |\n|---|---:|---:|")
    for nombre, lista in tiempos.items():
        lista.sort()
        marca = " **más de 200**" if lista[-1] > LIMITE_MS else ""
        print(f"| {nombre} | {lista[-1]:.0f} ms{marca} | {lista[len(lista) // 2]:.0f} ms |")
    print(f"\nHuella de lo leído: {huella.hexdigest()}")


def main():
    if len(sys.argv) > 1:
        binario = Path(sys.argv[1]).resolve()
    else:
        subprocess.run(["cargo", "build", "--locked", "--release", "-p", "getfactura"],
                       cwd=RAIZ, check=True)
        binario = Path(os.environ.get("CARGO_TARGET_DIR", RAIZ / "target")) / "release/getfactura"
    # En /var/tmp y no en /tmp: ahí los datos llegan a un disco de verdad.
    carpeta = Path(tempfile.mkdtemp(prefix="getfactura-rapidez-", dir="/var/tmp"))
    os.environ["HOME"] = str(carpeta)
    for nombre in ("XDG_DATA_HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME"):
        os.environ.pop(nombre, None)
    inicio = time.perf_counter()
    programa = Programa(binario, carpeta / "datos")
    try:
        medir(programa, binario, carpeta, carpeta / "datos")
    finally:
        # Si algo falló a medias, no queda abierto.
        if programa.proceso and programa.proceso.poll() is None:
            programa.proceso.kill()
            programa.proceso.wait()
        shutil.rmtree(carpeta)
    print(f"Demoró {time.perf_counter() - inicio:.0f} s, sin contar la compilación.")


if __name__ == "__main__":
    main()
