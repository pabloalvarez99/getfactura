"""Junta en crates/api/licencias.txt los avisos de lo que va dentro del binario.

    python3 herramientas/licencias.py            escribe el archivo
    python3 herramientas/licencias.py --revisar  falla si el archivo no está al día

No usa la red ni compila. Si algo no calza, falla: se resuelve a mano y se deja escrito aquí.
"""

import html
import json
import pathlib
import re
import subprocess
import sys

RAIZ = pathlib.Path(__file__).resolve().parent.parent
SALIDA = RAIZ / "crates/api/licencias.txt"
PLATAFORMA = "x86_64-unknown-linux-gnu"

# Únicas licencias permitidas, en orden de preferencia, con una frase propia de su texto.
PERMITIDAS = {
    "MIT": "Permission is hereby granted, free of charge, to any person obtaining a copy",
    "Apache-2.0": "Apache License Version 2.0, January 2004",
    "BSD-3-Clause": "Neither the name of the copyright holder nor the names of its contributors",
    "Zlib": "This software is provided 'as-is', without any express or implied warranty",
    "Unicode-3.0": "UNICODE LICENSE V3",
}
# Se reconocen solo para no copiar el texto de una opción que no se eligió.
NO_ELEGIDAS = {
    "Unlicense": "This is free and unencumbered software released into the public domain",
    "BSL-1.0": "Boost Software License - Version 1.0",
    "0BSD": "Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee",
}
# Nombres que hacen fallar, salvo en el texto de una opción que no se eligió.
PROHIBIDOS = re.compile(r"\bGNU\b|\b[AL]?GPL|\bMozilla\b|\bMPL\b|\bCommons Clause\b|\bnon-?commercial", re.I)

# Excepciones puestas a mano: solo se perdona esa frase, en ese archivo de ese paquete.
EXCEPCIONES = {
    # Solo explica que se puede elegir entre las dos; el texto MIT viene aparte.
    ("memchr", "COPYING"): "This project is dual-licensed under the Unlicense and MIT licenses. "
                           "You may use this code under the terms of either license.",
    # Solo nombra las dos opciones; los textos vienen aparte.
    ("typenum", "LICENSE"): "MIT OR Apache-2.0",
    # Mozilla es aquí dueña de parte del código, que entrega con licencia MIT.
    ("sha1", "LICENSE-MIT"): "Copyright (c) 2009-2013 Mozilla Foundation",
    ("sha2", "LICENSE-MIT"): "Copyright (c) 2009-2013 Mozilla Foundation",
    # Configuración de su autor: qué licencias acepta en lo que usa. No es un aviso.
    ("pdf-writer", "notices.toml"): 'allow = ["Apache-2.0", "Unlicense", "MIT"]',
    # Solo dice que se puede elegir entre las dos; los textos vienen aparte.
    ("rand_core", "COPYRIGHT"):
        "Copyrights in the Rand project are retained by their contributors. No copyright assignment is "
        "required to contribute to the Rand project. For full authorship information, see the version "
        "control history. Except as otherwise noted (below and/or in individual files), Rand is licensed "
        "under the Apache License, Version 2.0 <LICENSE-APACHE> or "
        "<http://www.apache.org/licenses/LICENSE-2.0> or the MIT license <LICENSE-MIT> or "
        "<http://opensource.org/licenses/MIT>, at your option.",
}

# La biblioteca estándar también va dentro del binario y no sale en Cargo.lock.
# Lista hecha a mano para esta versión de Rust, mirando los .rlib que trae:
# las piezas que usa `std` en Linux y la entrada de donde sale su texto en los
# avisos de Rust. addr2line 0.25.1 no tiene entrada: se usa la de 0.24.2, cuyo
# LICENSE-MIT es idéntico (comparado el 2026-12-23 con el paquete publicado).
RUST_REVISADO = "1.95.0"
PIEZAS_DE_STD = [
    ("addr2line", "0.25.1", "addr2line-0.24.2"),
    ("adler2", "2.0.1", "adler2-2.0.1"),
    ("cfg-if", "1.0.4", "cfg-if-1.0.4"),
    ("gimli", "0.32.3", "gimli-0.32.3"),
    ("hashbrown", "0.16.1", "hashbrown-0.16.1"),
    ("libc", "0.2.178", "libc-0.2.178"),
    ("memchr", "2.7.6", "memchr-2.7.6"),
    ("miniz_oxide", "0.8.9", "miniz_oxide-0.8.9"),
    ("object", "0.37.3", "object-0.37.3"),
    ("rustc-demangle", "0.1.27", "rustc-demangle-0.1.27"),
]

# Lo copiado de un paquete que no va entero en el binario: solo estos números.
COPIADO = [("Tabla de PDF417, de rxing", "rxing", "0.9.4", "Apache-2.0")]

TITULO_LISTA = "BIBLIOTECAS\n"
TITULO_COPIADO = "PARTES COPIADAS\n"
TITULO_ESTANDAR = "BIBLIOTECA ESTÁNDAR DE RUST\n"
SEPARADOR = "\n" + "=" * 80 + "\n"


class Falla(Exception):
    pass


def ejecutar(*orden):
    try:
        return subprocess.run(orden, cwd=RAIZ, check=True, capture_output=True, text=True).stdout
    except subprocess.CalledProcessError as error:
        raise Falla(f"falló {' '.join(orden[:2])}: {error.stderr.strip()}") from None


def leer(archivo):
    try:
        return limpiar(archivo.read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise Falla(f"falta el archivo {archivo}") from None


def limpiar(texto):
    lineas = [linea.rstrip() for linea in texto.replace("\r\n", "\n").split("\n")]
    return "\n".join(lineas).strip("\n")


def declaradas_en(expresion):
    """Todas las licencias que nombra la expresión, elegidas o no."""
    return set(re.findall(r"[^\s()/]+", expresion)) - {"OR", "AND", "WITH"}


def elegir(expresion, nombre):
    """Licencias que se cumplen, según la expresión SPDX: OR elige una, AND las suma todas."""
    piezas = re.findall(r"[()]|[^\s()]+", (expresion or "").replace("/", " OR "))

    def mal():
        return Falla(f"{nombre}: licencia no permitida o no entendida: {expresion}")

    def grupo():
        opciones = [suma()]
        while piezas and piezas[0] == "OR":
            piezas.pop(0)
            opciones.append(suma())
        validas = [o for o in opciones if o]
        orden = list(PERMITIDAS)
        return min(validas, key=lambda o: [orden.index(l) for l in sorted(o, key=orden.index)], default=None)

    def suma():
        partes = [una()]
        while piezas and piezas[0] == "AND":
            piezas.pop(0)
            partes.append(una())
        return None if None in partes else set().union(*partes)

    def una():
        if not piezas:
            raise mal()
        pieza = piezas.pop(0)
        if pieza == "(":
            dentro = grupo()
            if not piezas or piezas.pop(0) != ")":
                raise mal()
            return dentro
        if piezas and piezas[0] == "WITH":
            del piezas[:2]
            return None
        return {pieza} if pieza in PERMITIDAS else None

    elegidas = grupo()
    if piezas or not elegidas:
        raise mal()
    return sorted(elegidas)


def reconocer(texto):
    corrido = " ".join(texto.split())
    return {l for l, frase in (PERMITIDAS | NO_ELEGIDAS).items() if frase in corrido}


def textos_de(carpeta, elegidas, nombre, declaradas=()):
    """Textos que hay que mostrar de la carpeta de un paquete."""
    archivos = [
        (archivo.name, leer(archivo))
        for archivo in sorted(pathlib.Path(carpeta).rglob("*"))
        if archivo.is_file() and re.search("LICEN[SC]E|COPYING|NOTICE|COPYRIGHT", archivo.name.upper())
    ]
    return filtrar(archivos, elegidas, nombre, declaradas)


def filtrar(archivos, elegidas, nombre, declaradas=()):
    """Deja las licencias elegidas y los avisos. Falla ante cualquier texto que no se entienda."""
    elegidas = set(elegidas)
    declaradas = elegidas | set(declaradas)
    textos, halladas = [], set()
    for archivo, texto in archivos:
        licencias = reconocer(texto)
        if licencias - declaradas:
            raise Falla(f"{nombre}: {archivo} trae {', '.join(sorted(licencias - declaradas))}, que no declara")
        es_aviso = re.search("NOTICE|COPYRIGHT|THIRD", archivo.upper())
        if licencias and not licencias & elegidas and not es_aviso:
            continue
        excepcion = EXCEPCIONES.get((nombre, archivo), "")
        resto = " ".join(texto.split()).replace(excepcion, "").strip()
        prohibido = PROHIBIDOS.search(resto)
        if prohibido:
            raise Falla(f"{nombre}: {archivo} nombra «{prohibido[0]}»")
        if resto and not licencias:
            raise Falla(f"{nombre}: no se reconoce el texto de {archivo}")
        if not es_aviso:
            halladas |= licencias
        if texto not in textos:
            textos.append(texto)
    if elegidas - halladas:
        raise Falla(f"{nombre}: falta el texto de {', '.join(sorted(elegidas - halladas))}")
    return textos


def bibliotecas():
    """Lo que `getfactura` enlaza en Linux: sin pruebas, sin compilación y sin macros."""
    # cargo metadata mezcla las opciones que activan las pruebas; cargo tree da la lista exacta.
    arbol = ejecutar(
        "cargo", "tree", "--locked", "--offline", "-p", "getfactura", "-e", "normal,no-proc-macro",
        "--target", PLATAFORMA, "--prefix", "none", "-f", "{p}")
    usadas = {tuple(linea.split()[:2]) for linea in arbol.splitlines() if linea.strip()}
    datos = json.loads(ejecutar(
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", PLATAFORMA))
    nuestras = set(datos["workspace_members"])
    lista = []
    for paquete in datos["packages"]:
        nombre, version = paquete["name"], paquete["version"]
        if (nombre, "v" + version) not in usadas:
            continue
        usadas.remove((nombre, "v" + version))
        if paquete["id"] in nuestras:
            continue
        carpeta = pathlib.Path(paquete["manifest_path"]).parent
        elegidas = elegir(paquete["license"], nombre)
        textos = textos_de(carpeta, elegidas, nombre, declaradas_en(paquete["license"]))
        lista.append((nombre, version, " y ".join(elegidas), textos))
        if nombre == "libsqlite3-sys":
            lista.append(sqlite(carpeta / "sqlite3/sqlite3.c"))
    if usadas:
        raise Falla(f"cargo metadata no trae: {sorted(usadas)}")
    return sorted(lista, key=lambda b: (b[0].lower(), b[1]))


def copiado():
    datos = json.loads(ejecutar("cargo", "metadata", "--locked", "--offline", "--format-version", "1",
                                "--filter-platform", PLATAFORMA))
    lista = []
    for titulo, paquete, version, licencia in COPIADO:
        halladas = [p for p in datos["packages"] if (p["name"], p["version"]) == (paquete, version)]
        if not halladas or licencia not in declaradas_en(halladas[0]["license"]):
            raise Falla(f"{titulo}: no está {paquete} {version} con {licencia}")
        carpeta = pathlib.Path(halladas[0]["manifest_path"]).parent
        lista.append((titulo, version, licencia, textos_de(carpeta, [licencia], paquete)))
    return lista


def sqlite(archivo):
    fuente = leer(archivo)
    version = re.search(r'#define SQLITE_VERSION +"([\d.]+)"', fuente)
    aviso = re.search(r"\*\* (The author disclaims copyright.*?)\n\*\*\n\*{10}", fuente, re.S)
    if not version or not aviso:
        raise Falla("SQLite: no se encontró su versión o su aviso")
    texto = re.sub(r"(?m)^\*\* ?", "", aviso[1])
    return "SQLite", version[1], "dominio público", [limpiar(texto)]


def estandar():
    """Biblioteca estándar, con los avisos que trae la instalación de Rust."""
    version = ejecutar("rustc", "--version").split()[1]
    if version != RUST_REVISADO:
        raise Falla(f"Rust {version}: revisa a mano PIEZAS_DE_STD, hecha para {RUST_REVISADO}")
    carpeta = pathlib.Path(ejecutar("rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    propios = leer(carpeta / "COPYRIGHT-library.html")
    todos = leer(carpeta / "COPYRIGHT.html")

    def buscar(patron, texto, nombre):
        hallado = re.search(patron, texto, re.S)
        if not hallado:
            raise Falla(f"{nombre}: no está en los avisos de Rust")
        return hallado[1]

    def plano(trozo):
        lineas = html.unescape(re.sub("<[^>]+>", "", trozo)).split("\n")
        return "\n".join(l.strip() for l in lineas if l.strip())

    def licencia(nombre):
        return leer(carpeta / "licenses" / f"{nombre}.txt")

    del_arbol = buscar(r'<h2 id="in-tree-files">(.*?)<h2', propios, "std")
    de_llvm = buscar(r"(<b>File/Directory:</b> <code>src/llvm-project</code>.*?)</div>", todos, "compiler-rt")
    lista = [
        ("std", version, "MIT y Unicode-3.0", [plano(del_arbol), licencia("MIT"), licencia("Unicode-3.0")]),
        ("compiler-rt", f"de Rust {version}", "Apache-2.0 con excepción LLVM y NCSA",
         [plano(de_llvm), licencia("Apache-2.0"), licencia("LLVM-exception"), licencia("NCSA")]),
    ]
    for nombre, numero, entrada in PIEZAS_DE_STD:
        bloque = buscar(rf"<h3>📦 {re.escape(entrada)}</h3>(.*?)(?:<h3>|\Z)", todos, nombre)
        expresion = plano(buscar(r"<b>License:</b>(.*?)</p>", bloque, nombre))
        elegidas = elegir(expresion, nombre)
        archivos = re.findall(r"<summary><code>(.*?)</code></summary>\s*<pre>(.*?)</pre>", bloque, re.S)
        archivos = [(archivo, limpiar(html.unescape(texto))) for archivo, texto in archivos]
        textos = filtrar(archivos, elegidas, nombre, declaradas_en(expresion))
        lista.append((nombre, numero, " y ".join(elegidas), textos))
    return lista


def generar():
    numeros, usos = {}, {}

    def fila(biblioteca):
        nombre, version, licencia, textos = biblioteca
        for texto in textos:
            numeros.setdefault(texto, len(numeros) + 1)
            usos.setdefault(texto, []).append(f"{nombre} {version}")
        cuales = ", ".join(str(numeros[t]) for t in textos)
        return f"{nombre} {version} | {licencia} | aviso {cuales}\n"

    salida = "Avisos de las bibliotecas que getfactura lleva dentro.\n"
    salida += "Cada una indica su licencia y el número de su aviso, más abajo.\n\n"
    salida += TITULO_LISTA + "".join(map(fila, bibliotecas()))
    salida += "\n" + TITULO_COPIADO + "".join(map(fila, copiado()))
    salida += "\n" + TITULO_ESTANDAR + "".join(map(fila, estandar()))
    for texto, numero in numeros.items():
        salida += f"{SEPARADOR}Aviso {numero}: {', '.join(usos[texto])}\n\n{texto}\n"
    return salida


def revisar(archivo):
    actual, esperado = leer(archivo), limpiar(generar())
    if actual == esperado:
        return

    def filas(texto):
        return {l.split(" | aviso")[0] for l in texto.splitlines() if " | aviso " in l}

    detalle = [f"  falta: {f}" for f in sorted(filas(esperado) - filas(actual))]
    detalle += [f"  sobra: {f}" for f in sorted(filas(actual) - filas(esperado))]
    raise Falla("\n".join(["licencias.txt no está al día. Corre: python3 herramientas/licencias.py", *detalle]))


def main():
    opciones = sys.argv[1:]
    if opciones not in ([], ["--revisar"]):
        sys.exit("Uso: python3 herramientas/licencias.py [--revisar]")
    try:
        if opciones:
            revisar(SALIDA)
            print("licencias.txt está al día")
        else:
            SALIDA.write_text(generar(), encoding="utf-8")
            print(f"Escrito {SALIDA.relative_to(RAIZ)}")
    except Falla as error:
        sys.exit(f"Error: {error}")


if __name__ == "__main__":
    main()
