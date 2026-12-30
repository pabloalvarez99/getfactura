"""Pruebas de licencias.py: python3 herramientas/probar_licencias.py"""

import pathlib
import subprocess
import tempfile
import unittest

import licencias

MIT = "Copyright (c) 2020 Ana\n\nPermission is hereby granted, free of charge, to any\nperson obtaining a copy"
APACHE = "Apache License\nVersion 2.0, January 2004"
GPL = "GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007"
COMMONS = "The Software is provided to you under the License, subject to the\n\"Commons Clause\" condition"
BSL = "Boost Software License - Version 1.0"


def arbol(*opciones):
    salida = subprocess.check_output(
        ["cargo", "tree", "--locked", "--offline", "-e", "normal", "-p", "getfactura",
         "--target", licencias.PLATAFORMA, "--prefix", "none", "-f", "{p}", *opciones],
        cwd=licencias.RAIZ, text=True)
    return {linea for linea in salida.splitlines() if linea and not linea.startswith("getfactura")}


class Elegir(unittest.TestCase):
    def test_prefiere_mit_y_luego_apache(self):
        for expresion, esperado in [
            ("Apache-2.0 OR MIT", ["MIT"]),
            ("MIT/Apache-2.0", ["MIT"]),
            ("Unlicense OR MIT", ["MIT"]),
            ("Apache-2.0 OR BSL-1.0", ["Apache-2.0"]),
            ("GPL-3.0-only OR Apache-2.0", ["Apache-2.0"]),
            ("MIT AND BSD-3-Clause", ["BSD-3-Clause", "MIT"]),
            ("(MIT OR Apache-2.0) AND Unicode-3.0", ["MIT", "Unicode-3.0"]),
        ]:
            self.assertEqual(licencias.elegir(expresion, "x"), esperado, expresion)

    def test_licencia_prohibida_falla(self):
        for expresion in ["GPL-3.0-only", "MIT AND LGPL-2.1-or-later", "MPL-2.0", "", None, "MIT OR", "MIT WITH rara"]:
            with self.assertRaises(licencias.Falla, msg=expresion):
                licencias.elegir(expresion, "x")


class Textos(unittest.TestCase):
    def setUp(self):
        temporal = tempfile.TemporaryDirectory()
        self.addCleanup(temporal.cleanup)
        self.carpeta = pathlib.Path(temporal.name)

    def poner(self, nombre, texto):
        archivo = self.carpeta / nombre
        archivo.parent.mkdir(parents=True, exist_ok=True)
        archivo.write_text(texto, encoding="utf-8")

    def falla(self, razon, nombre="x"):
        with self.assertRaisesRegex(licencias.Falla, razon):
            licencias.textos_de(self.carpeta, ["MIT"], nombre)

    def test_toma_la_elegida_y_los_avisos(self):
        terceros = "Copyright (c) 2019 Eva\n\n" + APACHE
        self.poner("LICENSE-MIT", MIT)
        self.poner("LICENSE-APACHE", APACHE)
        self.poner("LICENSE-THIRD-PARTY", terceros)
        textos = licencias.textos_de(self.carpeta, ["MIT"], "x", {"MIT", "Apache-2.0"})
        self.assertEqual(textos, [MIT, terceros])

    def test_gpl_en_una_subcarpeta_falla(self):
        self.poner("LICENSE", MIT)
        self.poner("vendor/x/COPYING", GPL)
        self.falla("COPYING")

    def test_gpl_en_copyright_falla(self):
        self.poner("LICENSE", MIT)
        self.poner("COPYRIGHT", GPL)
        self.falla("COPYRIGHT")

    def test_commons_clause_falla(self):
        self.poner("LICENSE", MIT)
        self.poner("LICENSE-COMMONS", COMMONS)
        self.falla("LICENSE-COMMONS")

    def test_gpl_a_continuacion_de_mit_falla(self):
        self.poner("LICENSE", MIT + "\n\n" + GPL)
        self.falla("GNU")

    def test_licencia_no_declarada_falla(self):
        self.poner("LICENSE", MIT)
        self.poner("vendor/x/LICENSE-BSL", BSL)
        self.falla("BSL-1.0")

    def test_aviso_que_no_se_reconoce_falla(self):
        self.poner("LICENSE", MIT)
        self.poner("NOTICE", "Hecho por Ana")
        self.falla("NOTICE")

    def test_otras_restricciones_fallan(self):
        for frase in ["Mozilla Public License", "for non-commercial\nuse only", "under the LGPL", "Commons\nClause"]:
            self.poner("LICENSE", MIT + "\n" + frase)
            self.falla("LICENSE")

    def test_la_excepcion_vale_solo_para_su_texto_y_su_paquete(self):
        self.poner("LICENSE-MIT", "Copyright (c) 2009-2013 Mozilla Foundation\n" + MIT)
        self.assertEqual(len(licencias.textos_de(self.carpeta, ["MIT"], "sha2")), 1)
        self.falla("Mozilla")
        self.poner("LICENSE-MIT", "Copyright (c) 2009-2013 Mozilla Foundation\n" + MIT + "\n" + GPL)
        self.falla("GNU", "sha2")

    def test_sin_texto_falla(self):
        with self.assertRaises(licencias.Falla):
            licencias.textos_de(self.carpeta, ["MIT"], "x")

    def test_con_texto_de_otra_licencia_falla(self):
        self.poner("LICENSE", APACHE)
        with self.assertRaises(licencias.Falla):
            licencias.textos_de(self.carpeta, ["MIT"], "x")

    def test_si_falta_una_de_dos_falla(self):
        self.poner("LICENSE", MIT)
        with self.assertRaises(licencias.Falla):
            licencias.textos_de(self.carpeta, ["BSD-3-Clause", "MIT"], "x")


class Archivo(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.texto = licencias.generar()

    def test_sale_siempre_igual_y_sin_rutas(self):
        self.assertEqual(self.texto, licencias.generar())
        self.assertNotIn(str(pathlib.Path.home()), self.texto)

    def test_lista_igual_a_cargo_tree(self):
        # Lo único que sobra en cargo tree son las macros, que corren al compilar.
        macros = {l for l in arbol() if "(proc-macro)" in l}
        solo_de_macros = {"proc-macro2", "quote", "syn", "unicode-ident"}
        esperadas = {
            tuple(l.replace(" (*)", "").replace(" v", " ").split())
            for l in arbol() - macros if l.split()[0] not in solo_de_macros
        }
        lista = self.texto.split(licencias.TITULO_LISTA)[1].split(licencias.TITULO_COPIADO)[0]
        listadas = {tuple(l.split()[:2]) for l in lista.splitlines() if " | " in l}
        sqlite = {l for l in listadas if l[0] == "SQLite"}
        self.assertEqual(len(sqlite), 1)
        self.assertEqual(listadas - sqlite, esperadas)

    def test_la_tabla_copiada_lleva_su_licencia(self):
        partes = self.texto.split(licencias.TITULO_COPIADO)[1].split(licencias.TITULO_ESTANDAR)[0]
        self.assertRegex(partes, r"(?m)^Tabla de PDF417, de rxing 0\.9\.4 \| Apache-2\.0 \| aviso \d+$")

    def test_cada_texto_una_sola_vez(self):
        textos = self.texto.split(licencias.SEPARADOR)[1:]
        cuerpos = [t.split("\n\n", 1)[1].strip() for t in textos]
        self.assertGreater(len(cuerpos), 10)
        self.assertEqual(len(cuerpos), len(set(cuerpos)))

    def test_revisar(self):
        with tempfile.TemporaryDirectory() as carpeta:
            archivo = pathlib.Path(carpeta) / "licencias.txt"
            with self.assertRaises(licencias.Falla):
                licencias.revisar(archivo)
            archivo.write_text(self.texto, encoding="utf-8")
            licencias.revisar(archivo)
            sin_axum = [l for l in self.texto.splitlines(True) if not l.startswith("axum 0")]
            archivo.write_text("".join(sin_axum), encoding="utf-8")
            with self.assertRaisesRegex(licencias.Falla, "axum"):
                licencias.revisar(archivo)
            archivo.write_text(self.texto + "x", encoding="utf-8")
            with self.assertRaises(licencias.Falla):
                licencias.revisar(archivo)

    def test_entregado_al_dia(self):
        licencias.revisar(licencias.SALIDA)


if __name__ == "__main__":
    unittest.main()
