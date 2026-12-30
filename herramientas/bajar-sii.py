#!/usr/bin/env python3
"""Baja del sitio del SII lo que usan las pruebas y comprueba su suma. No va en el repositorio.

    python3 herramientas/bajar-sii.py

Son archivos del SII: la licencia de getfactura no los cubre. Si no hay red, o si el SII
cambió un archivo, termina con error: ninguna prueba pasa sin ellos.
"""

import hashlib
import io
import os
import pathlib
import sys
import urllib.request
import zipfile

DIRECCION = "https://www.sii.cl/factura_electronica/factura_mercado/"
RAIZ = pathlib.Path(__file__).resolve().parent.parent / "crates/fiscal"

# zip: (suma del zip, {archivo de dentro: (dónde queda, suma)})
ARCHIVOS = {
    "schema_dte.zip": ("59429e27879824e9eecb0942cee733f7cf93cb61f8b80d5f5a34bcd22b6c5bee", {
        "DTE_v10.xsd": ("esquemas/dte/DTE_v10.xsd", "85518401b7dddac1bc0b7b99646a1ce353a4afa645344ea5f10af3a2e6676b37"),
        "EnvioDTE_v10.xsd": ("esquemas/dte/EnvioDTE_v10.xsd", "33ea8dd38c895c359dddbcd21feb5acf8a4717f7f67524a6b0dd9a83d76920eb"),
        "SiiTypes_v10.xsd": ("esquemas/dte/SiiTypes_v10.xsd", "ce9a84bde70aa9d0f9269d99acd3b0ea81d868022517ac31064b6cdfa0c45bdf"),
        "xmldsignature_v10.xsd": ("esquemas/dte/xmldsignature_v10.xsd", "427e3225cd379ae92bae464b892dbf964665af92d453ac61774cffab38b95edb"),
    }),
    "schema_envio_bol.zip": ("8ae0bda6fc86a7656f4b5a18e6e5664ae463422c9786d9e6893c57efa150ac8e", {
        "EnvioBOLETA_v11.xsd": ("esquemas/boleta/EnvioBOLETA_v11.xsd", "e0fbbaf70b0ac8ea2c0ac2310edac41bdd3773cef20fccf6d97e5b92ebeedaa9"),
        "xmldsignature_v10.xsd": ("esquemas/boleta/xmldsignature_v10.xsd", "427e3225cd379ae92bae464b892dbf964665af92d453ac61774cffab38b95edb"),
    }),
    # Del ejemplo solo se guarda el timbre: el resto trae el certificado de una persona.
    "ejemplo_xml.zip": ("30080a3551b0c57916a8ac448c844bcafea6b2ce4ce65c4c2f88cd8d2c1b1406", {
        "F60T33-ejemplo.xml": ("tests/oficial/F60T33-timbre.xml", "663bbf1c756d67f538542450626eb4162cdd6b3a9c5f0db35f24016edf604252"),
    }),
}


def suma(datos):
    return hashlib.sha256(datos).hexdigest()


def timbre(datos):
    return datos[datos.index(b"<TED"):datos.index(b"</TED>") + len(b"</TED>")]


def al_dia(ruta, esperada):
    return ruta.is_file() and suma(ruta.read_bytes()) == esperada


def main():
    for nombre, (suma_zip, dentro) in ARCHIVOS.items():
        if all(al_dia(RAIZ / destino, s) for destino, s in dentro.values()):
            continue
        pedido = urllib.request.Request(DIRECCION + nombre, headers={"User-Agent": "Mozilla/5.0"})
        try:
            with urllib.request.urlopen(pedido, timeout=60) as respuesta:
                datos = respuesta.read(5_000_000)
        except OSError as error:
            sys.exit(f"No se pudo bajar {DIRECCION}{nombre} (¿hay red?): {error}")
        if suma(datos) != suma_zip:
            sys.exit(f"{nombre} no calza con su suma: el SII lo cambió o la bajada llegó mal.")
        with zipfile.ZipFile(io.BytesIO(datos)) as comprimido:
            for miembro, (destino, esperada) in dentro.items():
                contenido = comprimido.read(miembro)
                if nombre == "ejemplo_xml.zip":
                    contenido = timbre(contenido)
                if suma(contenido) != esperada:
                    sys.exit(f"{miembro} no calza con su suma.")
                ruta = RAIZ / destino
                ruta.parent.mkdir(parents=True, exist_ok=True)
                # Varias pruebas a la vez: cada una escribe aparte y cambia el nombre.
                parte = ruta.with_name(f"{ruta.name}.{os.getpid()}")
                parte.write_bytes(contenido)
                os.replace(parte, ruta)


if __name__ == "__main__":
    main()
