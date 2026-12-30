#!/usr/bin/env python3
"""Servidor de EJEMPLO: responde como dice el contrato, con todo en memoria. No es el programa.

    python3 crates/api/ui/ejemplos/servidor.py --puerto 0

Para verlo con datos inventados: node crates/api/ui/ejemplos/programa.mjs
Simplificaciones: revisa cada campo de una vez, no primero la forma de todos y después los límites; de miembros solo
sabe crear cuentas nuevas.
"""
import argparse, hashlib, json, re, secrets, threading, time, unicodedata, uuid
from datetime import date, datetime, timedelta, timezone
from decimal import ROUND_HALF_UP, Decimal
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, unquote, urlsplit

UI = Path(__file__).resolve().parent.parent
ARCHIVOS = {
    "/": ("index.html", "text/html; charset=utf-8"),
    "/estilos.css": ("estilos.css", "text/css; charset=utf-8"),
    "/app.js": ("app.js", "text/javascript; charset=utf-8"),
    "/api.js": ("api.js", "text/javascript; charset=utf-8"),
    "/formato.js": ("formato.js", "text/javascript; charset=utf-8"),
    "/icono.svg": ("icono.svg", "image/svg+xml"),
}
CSP = ("default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; "
       "base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
PERFIL = {"moneda": "CLP", "decimales": 0, "impuestos": [
    {"codigo": "iva", "nombre": "IVA 19 %", "tasa": "19"}, {"codigo": "exento", "nombre": "Exento", "tasa": None}]}
FICHA = ["identificador", "nombre", "actividad", "direccion", "localidad", "correo", "telefono"]


class Falla(Exception):
    def __init__(self, estado, code, mensaje, **encabezados):
        self.estado, self.code, self.mensaje, self.encabezados = estado, code, mensaje, encabezados


def invalido(code, mensaje):
    return Falla(422, code, mensaje)


def no_encontrado():
    return Falla(404, "no_encontrado", "No encontramos lo que buscas.")


def ahora():
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


# ---------- reglas del contrato ----------

def exigir_campos(cuerpo, campos):
    if not isinstance(cuerpo, dict) or set(cuerpo) != set(campos):
        raise invalido("datos_invalidos", "Faltan datos o hay datos que no corresponden.")


def texto(valor, minimo, maximo, code, mensaje, saltos=False):
    if not isinstance(valor, str):
        raise invalido("datos_invalidos", "Un dato tiene un tipo que no corresponde.")
    valor = valor.strip()
    if not minimo <= len(valor) <= maximo or any(ord(c) < 32 and not (saltos and c == "\n") for c in valor):
        raise invalido(code, mensaje)
    return valor


def digito(cuerpo):
    suma = sum(int(c) * (2 + i % 6) for i, c in enumerate(reversed(cuerpo)))
    return "0123456789K0"[11 - suma % 11]


def vendidos(borrador):
    return [item["descripcion"] for item in borrador["items"]]


def sin_tildes(valor):
    return "".join(c for c in unicodedata.normalize("NFD", valor.lower()) if not unicodedata.combining(c))


def rut(valor):
    if not isinstance(valor, str):
        raise invalido("datos_invalidos", "Un dato tiene un tipo que no corresponde.")
    limpio = valor.strip().upper()
    if re.fullmatch(r"\d{1,3}(\.\d{3})+-[\dK]", limpio):
        limpio = limpio.replace(".", "")
    if not re.fullmatch(r"[1-9]\d{0,7}-[\dK]", limpio) or digito(limpio[:-2]) != limpio[-1]:
        raise invalido("identificador_invalido", "El RUT no es válido. Revisa los números y el dígito final.")
    return limpio


def ficha(cuerpo):
    datos = {"identificador": rut(cuerpo["identificador"]),
             "nombre": texto(cuerpo["nombre"], 1, 100, "nombre_invalido", "La razón social debe tener entre 1 y 100 caracteres.")}
    for campo, code, nombre in (("actividad", "actividad_invalida", "El giro"), ("direccion", "direccion_invalida", "La dirección"),
                                ("localidad", "localidad_invalida", "La comuna")):
        datos[campo] = texto(cuerpo[campo], 0, 100, code, f"{nombre} puede tener hasta 100 caracteres.")
    datos["correo"] = texto(cuerpo["correo"], 0, 100, "correo_invalido", "El correo no es válido.")
    if datos["correo"] and not re.fullmatch(r"[^@\s]+@[^@\s]+\.[^@\s]+", datos["correo"]):
        raise invalido("correo_invalido", "El correo no es válido. Ejemplo: nombre@ejemplo.invalid")
    datos["telefono"] = texto(cuerpo["telefono"], 0, 30, "telefono_invalido", "El teléfono no es válido.")
    if not re.fullmatch(r"[\d +\-()]*", datos["telefono"]):
        raise invalido("telefono_invalido", "El teléfono solo puede llevar números, espacios, +, - y paréntesis.")
    return datos


def decimal(valor, decimales, minimo_abierto, maximo, code, mensaje):
    if not isinstance(valor, str):
        raise invalido("datos_invalidos", "Los números van como texto.")
    if not re.fullmatch(r"(0|[1-9]\d*)(\.\d+)?", valor) or len(valor) > 40:
        raise invalido(code, mensaje)
    numero = Decimal(valor)
    if len(valor.partition(".")[2]) > decimales or numero > Decimal(maximo) or (minimo_abierto and numero == 0):
        raise invalido(code, mensaje)
    return numero


def en_texto(numero):
    escrito = format(numero, "f")
    return escrito.rstrip("0").rstrip(".") if "." in escrito else escrito


def redondear(numero):
    return numero.quantize(Decimal(1), rounding=ROUND_HALF_UP)


def calcular(items, descuento_global):
    """Valida ítems y descuento, y devuelve (ítems limpios, descuento limpio, totales)."""
    if descuento_global is not None:
        descuento_global = decimal(descuento_global, 2, True, "100", "descuento_global_invalido",
                                   "El descuento global debe ser mayor que 0 y hasta 100, con 2 decimales.")
    if not isinstance(items, list):
        raise invalido("datos_invalidos", "Los ítems no vienen como lista.")
    if len(items) > 100:
        raise invalido("demasiados_items", "Un borrador puede tener hasta 100 ítems.")
    limpios, lineas, grupos = [], [], {}
    for n, item in enumerate(items, 1):
        exigir_campos(item, ["descripcion", "cantidad", "precio_unitario", "descuento", "impuesto"])
        descripcion = texto(item["descripcion"], 1, 200, "descripcion_invalida",
                            f"Ítem {n}: la descripción debe tener entre 1 y 200 caracteres.")
        cantidad = decimal(item["cantidad"], 4, True, "999999.9999", "cantidad_invalida",
                           f"Ítem {n}: la cantidad debe ser mayor que cero y hasta 999.999,9999.")
        precio = decimal(item["precio_unitario"], 4, False, "9999999999.9999", "precio_invalido",
                         f"Ítem {n}: el precio puede ser hasta 9.999.999.999,9999.")
        bruto = redondear(cantidad * precio)
        descuento, rebaja = item["descuento"], Decimal(0)
        if descuento is not None:
            exigir_campos(descuento, ["tipo", "valor"])
            if descuento["tipo"] == "porcentaje":
                valor = decimal(descuento["valor"], 2, True, "100", "descuento_invalido",
                                f"Ítem {n}: el descuento debe ser mayor que 0 y hasta 100 %.")
                rebaja = redondear(bruto * valor / 100)
            elif descuento["tipo"] == "monto":
                rebaja = valor = decimal(descuento["valor"], 0, True, str(bruto), "descuento_invalido",
                                         f"Ítem {n}: el descuento debe ser mayor que 0 y no puede superar el monto del ítem.")
            else:
                raise invalido("descuento_invalido", f"Ítem {n}: elige un tipo de descuento de la lista.")
            descuento = {"tipo": descuento["tipo"], "valor": en_texto(valor)}
        if item["impuesto"] not in ("iva", "exento"):
            raise invalido("impuesto_invalido", f"Ítem {n}: elige un impuesto de la lista.")
        limpios.append({"descripcion": descripcion, "cantidad": en_texto(cantidad), "precio_unitario": en_texto(precio),
                        "descuento": descuento, "impuesto": item["impuesto"]})
        lineas.append({"bruto": str(bruto), "descuento": str(rebaja), "importe": str(bruto - rebaja)})
        grupos[item["impuesto"]] = grupos.get(item["impuesto"], Decimal(0)) + bruto - rebaja
    rebajas = {g: redondear(s * (descuento_global or 0) / 100) for g, s in grupos.items()}
    bases = {g: s - rebajas[g] for g, s in grupos.items()}
    iva = redondear(bases.get("iva", Decimal(0)) * 19 / 100)
    neto, exento = bases.get("iva", Decimal(0)), bases.get("exento", Decimal(0))
    totales = {"moneda": "CLP", "lineas": lineas, "subtotal": str(sum(grupos.values(), Decimal(0))),
               "descuento_global": str(sum(rebajas.values(), Decimal(0))), "neto": str(neto), "exento": str(exento),
               "impuestos": [{"codigo": "iva", "nombre": "IVA 19 %", "tasa": "19", "base": str(neto), "monto": str(iva)}]
               if "iva" in grupos else [],
               "total": str(neto + exento + iva)}
    return limpios, None if descuento_global is None else en_texto(descuento_global), totales


# ---------- datos en memoria ----------

class Mundo:
    def __init__(self):
        self.candado = threading.RLock()
        self.usuarios, self.sesiones, self.empresas, self.repeticiones = {}, {}, {}, {}

    def crear_usuario(self, nombre, clave):
        nombre = texto(nombre, 3, 40, "usuario_invalido", "El usuario debe tener entre 3 y 40 caracteres.")
        if not re.fullmatch(r"[A-Za-z0-9._-]+", nombre):
            raise invalido("usuario_invalido", "El usuario solo puede llevar letras, números, punto, guion y guion bajo.")
        if not isinstance(clave, str) or not 10 <= len(clave) <= 128:
            raise invalido("clave_invalida", "La clave debe tener entre 10 y 128 caracteres.")
        usuario = {"id": str(uuid.uuid4()), "nombre": nombre, "hash": revolver(clave), "malas": 0, "espera": 0}
        self.usuarios[nombre.lower()] = usuario
        return usuario

    def crear_empresa(self, cuerpo, usuario):
        empresa = {"id": str(uuid.uuid4()), "pais": "CL", **ficha(cuerpo), "version": 1, "creado_en": ahora(),
                   "actualizado_en": ahora(), "miembros": {usuario["id"]: "dueno"}, "clientes": {}, "borradores": {}}
        self.empresas[empresa["id"]] = empresa
        return empresa

    def crear_cliente(self, empresa, cuerpo):
        datos = ficha(cuerpo)
        self.sin_repetir(empresa, datos)
        cliente = {"id": str(uuid.uuid4()), **datos, "version": 1, "creado_en": ahora(), "actualizado_en": ahora()}
        empresa["clientes"][cliente["id"]] = cliente
        return cliente

    def sin_repetir(self, empresa, datos, propio=None):
        if any(c["identificador"] == datos["identificador"] and c["id"] != propio for c in empresa["clientes"].values()):
            raise Falla(409, "cliente_repetido", "Ya tienes un cliente con ese RUT.")

    def contenido(self, empresa, cuerpo):
        if cuerpo["cliente_id"] is not None and cuerpo["cliente_id"] not in empresa["clientes"]:
            raise invalido("cliente_invalido", "Ese cliente no existe en esta empresa.")
        if cuerpo["fecha"] is not None:
            try:
                if not re.fullmatch(r"\d{4}-\d\d-\d\d", cuerpo["fecha"]):
                    raise ValueError
                date.fromisoformat(cuerpo["fecha"])
            except (TypeError, ValueError):
                raise invalido("fecha_invalida", "La fecha no es válida.")
        notas = texto(cuerpo["notas"], 0, 1000, "notas_invalidas", "Las notas pueden tener hasta 1000 caracteres.", True)
        items, descuento, _ = calcular(cuerpo["items"], cuerpo["descuento_global"])
        return {"cliente_id": cuerpo["cliente_id"], "fecha": cuerpo["fecha"], "notas": notas,
                "descuento_global": descuento, "items": items}

    def crear_borrador(self, empresa, cuerpo):
        borrador = {"id": str(uuid.uuid4()), "estado": "borrador", "version": 1, "creado_en": ahora(),
                    "actualizado_en": ahora(), "orden": time.monotonic(), **self.contenido(empresa, cuerpo)}
        empresa["borradores"][borrador["id"]] = borrador
        return borrador


def revolver(clave):
    return hashlib.scrypt(clave.encode(), salt=b"solo-ejemplo", n=1024, r=8, p=1)


def ver_empresa(empresa, usuario):
    return {k: v for k, v in empresa.items() if k not in ("miembros", "clientes", "borradores")} | {
        "rol": empresa["miembros"][usuario["id"]], "perfil": PERFIL}


def ver_borrador(empresa, borrador):
    cliente = empresa["clientes"].get(borrador["cliente_id"])
    faltan = []
    for campo, vacio, mensaje in (
            ("cliente", not cliente, "Falta elegir el cliente."), ("fecha", not borrador["fecha"], "Falta la fecha."),
            ("items", not borrador["items"], "Falta agregar al menos un ítem.")):
        if vacio:
            faltan.append({"campo": campo, "mensaje": mensaje})
    for quien, datos, de in (("empresa", empresa, "de tu empresa"), ("cliente", cliente, "del cliente")):
        for campo, nombre in (("actividad", "el giro"), ("direccion", "la dirección"), ("localidad", "la comuna")):
            if datos and not datos[campo]:
                faltan.append({"campo": f"{quien}.{campo}", "mensaje": f"Falta {nombre} {de}."})
    visto = {k: v for k, v in borrador.items() if k != "orden"}
    visto["cliente"] = cliente and {k: cliente[k] for k in ["id", *FICHA]}
    visto["totales"] = calcular(borrador["items"], borrador["descuento_global"])[2]
    visto["faltantes"] = faltan
    return visto


# ---------- servidor ----------

class Pedido(BaseHTTPRequestHandler):
    server_version, sys_version = "ejemplo", ""

    def log_message(self, *_):
        pass

    def responder(self, estado, cuerpo=None, tipo="application/json", **encabezados):
        datos = b"" if cuerpo is None else cuerpo if isinstance(cuerpo, bytes) else json.dumps(cuerpo, ensure_ascii=False).encode()
        self.send_response(estado)
        if cuerpo is not None:
            self.send_header("Content-Type", tipo)
        self.send_header("Content-Length", str(len(datos)))
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Content-Security-Policy", CSP)
        if self.path.startswith("/api/"):
            self.send_header("Cache-Control", "no-store")
        for nombre, valor in encabezados.items():
            self.send_header(nombre.replace("_", "-"), valor)
        self.end_headers()
        self.wfile.write(datos)

    def atender(self):
        mundo = self.server.mundo
        self.salida = {}
        try:
            puerto = self.server.server_address[1]
            propios = (f"127.0.0.1:{puerto}", f"localhost:{puerto}")
            if self.headers.get("Host") not in propios:
                raise Falla(403, "host_no_permitido", "Esta dirección no está permitida.")
            ruta = urlsplit(self.path).path
            origen = self.headers.get("Origin")
            if origen not in [None, *(f"http://{p}" for p in propios)] or (origen is None and self.command != "GET"):
                raise Falla(403, "origen_no_permitido", "Esta página no puede usar getfactura.")
            if ruta in ARCHIVOS and self.command == "GET":
                nombre, tipo = ARCHIVOS[ruta]
                return self.responder(200, (UI / nombre).read_bytes(), tipo)
            if not ruta.startswith("/api/v1/"):
                raise Falla(404, "ruta_no_existe", "Esta dirección no existe.")
            largo = int(self.headers.get("Content-Length") or 0)
            if largo > 256 * 1024:
                raise Falla(413, "cuerpo_muy_grande", "Son demasiados datos juntos.")
            self.crudo = self.rfile.read(largo)
            with mundo.candado:
                estado, cuerpo = self.api([unquote(p) for p in ruta.split("/")[3:]])
            self.responder(estado, cuerpo, **self.salida)
        except Falla as falla:
            self.responder(falla.estado, {"error": {"code": falla.code, "message": falla.mensaje}}, **falla.encabezados)
        except BrokenPipeError:
            pass

    do_GET = do_POST = do_PUT = do_DELETE = atender

    def json(self, campos=None):
        if self.headers.get("Content-Type", "").split(";")[0] != "application/json":
            raise Falla(415, "tipo_no_soportado", "Los datos deben venir como JSON.")
        try:
            cuerpo = json.loads(self.crudo)
        except ValueError:
            raise Falla(400, "json_invalido", "Los datos vienen mal escritos.")
        if campos:
            exigir_campos(cuerpo, campos)
        return cuerpo

    def abrir_sesion(self, usuario):
        token = secrets.token_hex(32)
        self.server.mundo.sesiones[token] = usuario
        self.salida["Set_Cookie"] = f"getfactura_sesion={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200"
        return self.ver_sesion(usuario)

    def ver_sesion(self, usuario):
        vence = (datetime.now(timezone.utc) + timedelta(hours=12)).strftime("%Y-%m-%dT%H:%M:%SZ")
        return {"usuario": {"id": usuario["id"], "nombre": usuario["nombre"]}, "vence_en": vence}

    def una_vez(self, usuario, buscar, crear):
        """Idempotency-Key: la misma clave con el mismo cuerpo no crea dos veces."""
        clave = self.headers.get("Idempotency-Key")
        if clave is None:
            raise Falla(400, "falta_clave_repeticion", "Falta la clave de repetición.")
        if not re.fullmatch(r"[!-~]{1,64}", clave):
            raise Falla(400, "clave_repeticion_invalida", "La clave de repetición no es válida.")
        recordadas, llave = self.server.mundo.repeticiones, (usuario["id"], self.path, clave)
        if llave in recordadas:
            crudo, recurso = recordadas[llave]
            if crudo != self.crudo:
                raise Falla(409, "clave_repetida_con_otro_cuerpo", "Esta petición ya se usó con otros datos.")
            self.salida["Idempotency_Replayed"] = "true"
            return buscar(recurso)
        creado = crear()
        recordadas[llave] = (self.crudo, creado["id"])
        return creado

    def con_version(self, recurso, version):
        if type(version) is not int:
            raise invalido("datos_invalidos", "Falta la versión.")
        if recurso["version"] != version:
            raise Falla(409, "version_desactualizada", "Alguien cambió estos datos después de que los abriste.")

    def guardar(self, recurso, datos):
        recurso.update(datos, version=recurso["version"] + 1, actualizado_en=ahora())

    def pagina(self, datos, consulta):
        numero = consulta.get("pagina", ["1"])[0]
        if not re.fullmatch(r"[1-9]\d{0,5}", numero):
            raise Falla(400, "consulta_invalida", "La página no es válida.")
        n = int(numero)
        return {"datos": datos[50 * (n - 1):50 * n], "pagina": n, "hay_mas": len(datos) > 50 * n}

    def api(self, partes):
        mundo, metodo = self.server.mundo, self.command
        consulta = parse_qs(urlsplit(self.path).query)
        if partes == ["inicio"] and metodo == "GET":
            return 200, {"configurado": bool(mundo.usuarios)}
        if partes == ["inicio"] and metodo == "POST":
            cuerpo = self.json(["usuario", "clave"])
            if mundo.usuarios:
                raise Falla(409, "ya_configurado", "getfactura ya tiene una cuenta.")
            return 201, self.abrir_sesion(mundo.crear_usuario(cuerpo["usuario"], cuerpo["clave"]))
        if partes == ["sesion"] and metodo == "POST":
            cuerpo = self.json(["usuario", "clave"])
            usuario = mundo.usuarios.get(str(cuerpo["usuario"]).strip().lower())
            if usuario and usuario["espera"] > time.monotonic():
                raise Falla(429, "demasiados_intentos", "Demasiados intentos. Espera 30 segundos y vuelve a probar.", Retry_After="30")
            if not usuario or usuario["hash"] != revolver(str(cuerpo["clave"])):
                if usuario:
                    usuario["malas"] += 1
                    if usuario["malas"] >= 5:
                        usuario["malas"], usuario["espera"] = 0, time.monotonic() + 30
                raise Falla(401, "credenciales_invalidas", "El usuario o la clave no son correctos.")
            usuario["malas"] = 0
            return 200, self.abrir_sesion(usuario)

        galleta = re.search(r"getfactura_sesion=(\w+)", self.headers.get("Cookie", ""))
        usuario = galleta and mundo.sesiones.get(galleta[1])
        if not usuario:
            raise Falla(401, "sesion_requerida", "Tu sesión venció. Vuelve a entrar.")
        if partes == ["sesion"] and metodo == "DELETE":
            del mundo.sesiones[galleta[1]]
            self.salida["Set_Cookie"] = "getfactura_sesion=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0"
            return 204, None
        mias = [{"id": e["id"], "nombre": e["nombre"], "identificador": e["identificador"], "rol": e["miembros"][usuario["id"]]}
                for e in mundo.empresas.values() if usuario["id"] in e["miembros"]]
        if partes == ["sesion"] and metodo == "GET":
            return 200, self.ver_sesion(usuario) | {"empresas": mias}
        if partes == ["empresas"] and metodo == "GET":
            return 200, {"datos": mias}
        if partes == ["empresas"] and metodo == "POST":
            cuerpo = self.json(["pais", *FICHA])
            if cuerpo["pais"] != "CL":
                raise invalido("pais_no_soportado", "Ese país todavía no está disponible.")
            return 201, ver_empresa(self.una_vez(usuario, mundo.empresas.get, lambda: mundo.crear_empresa(cuerpo, usuario)), usuario)

        empresa = mundo.empresas.get(partes[1]) if len(partes) > 1 and partes[0] == "empresas" else None
        if not empresa or usuario["id"] not in empresa["miembros"]:
            raise no_encontrado()
        rol, resto = empresa["miembros"][usuario["id"]], partes[2:]
        if metodo != "GET" and resto != ["calculo"] and (rol == "lector" or (not resto and rol != "dueno")):
            raise Falla(403, "rol_insuficiente", "Tu acceso no permite hacer este cambio.")
        if not resto:
            if metodo == "PUT":
                cuerpo = self.json([*FICHA, "version"])
                datos = ficha(cuerpo)
                self.con_version(empresa, cuerpo["version"])
                self.guardar(empresa, datos)
            return 200, ver_empresa(empresa, usuario)
        if resto == ["calculo"] and metodo == "POST":
            cuerpo = self.json(["items", "descuento_global"])
            return 200, calcular(cuerpo["items"], cuerpo["descuento_global"])[2]
        if resto == ["miembros"] and metodo == "POST":
            if rol != "dueno":
                raise Falla(403, "rol_insuficiente", "Tu acceso no permite hacer este cambio.")
            cuerpo = self.json(["usuario", "clave", "rol"])
            if cuerpo["rol"] not in ("dueno", "editor", "lector"):
                raise invalido("rol_invalido", "Ese rol no existe.")
            if str(cuerpo["usuario"]).lower() in mundo.usuarios:
                raise Falla(409, "usuario_ocupado", "Ese usuario ya existe.")
            nuevo = mundo.crear_usuario(cuerpo["usuario"], cuerpo["clave"])
            empresa["miembros"][nuevo["id"]] = cuerpo["rol"]
            return 201, {"usuario": {"id": nuevo["id"], "nombre": nuevo["nombre"]}, "rol": cuerpo["rol"]}
        if resto[0] not in ("clientes", "borradores"):
            raise Falla(404, "ruta_no_existe", "Esta dirección no existe.")

        guardados = empresa[resto[0]]
        es_cliente = resto[0] == "clientes"
        campos = FICHA if es_cliente else ["cliente_id", "fecha", "notas", "descuento_global", "items"]
        if len(resto) == 1 and metodo == "POST":
            cuerpo = self.json(campos)
            crear = mundo.crear_cliente if es_cliente else mundo.crear_borrador
            creado = self.una_vez(usuario, guardados.get, lambda: crear(empresa, cuerpo))
            return 201, creado if es_cliente else ver_borrador(empresa, creado)
        if len(resto) == 1:
            buscar = sin_tildes(consulta.get("buscar", [""])[0].strip())
            calza = lambda c: not buscar or (c and (buscar in sin_tildes(c["nombre"]) or buscar.replace(".", "") in c["identificador"].lower()))
            if es_cliente:
                return 200, self.pagina(sorted(filter(calza, guardados.values()), key=lambda c: (sin_tildes(c["nombre"]), c["id"])), consulta)
            estado = consulta.get("estado", [None])[0]
            if estado not in (None, "borrador", "completo", "descartado"):
                raise Falla(400, "consulta_invalida", "Ese estado no existe.")
            vistos = [ver_borrador(empresa, b) for b in sorted(guardados.values(), key=lambda b: -b["orden"])
                      if (b["estado"] == estado if estado else b["estado"] != "descartado")]
            return 200, self.pagina([{
                "id": b["id"], "estado": b["estado"], "cliente": b["cliente"] and {k: b["cliente"][k] for k in ("id", "nombre", "identificador")},
                "fecha": b["fecha"], "vendido": next((d for d in vendidos(b) if buscar in sin_tildes(d)), (vendidos(b) or [None])[0]), "items": len(b["items"]),
                "total": b["totales"]["total"], "moneda": "CLP", "actualizado_en": b["actualizado_en"]}
                for b in vistos if calza(b["cliente"]) or any(buscar in sin_tildes(d) for d in vendidos(b))], consulta)

        recurso = guardados.get(resto[1])
        if not recurso:
            raise no_encontrado()
        if metodo == "PUT" and len(resto) == 2:
            cuerpo = self.json([*campos, "version"])
            datos = ficha(cuerpo) if es_cliente else mundo.contenido(empresa, cuerpo)
            self.con_version(recurso, cuerpo["version"])
            if es_cliente:
                mundo.sin_repetir(empresa, datos, recurso["id"])
            if not es_cliente and recurso["estado"] != "borrador":
                raise Falla(409, "borrador_no_editable", "Este borrador ya no se puede editar.")
            self.guardar(recurso, datos | ({} if es_cliente else {"orden": time.monotonic()}))
        elif metodo == "POST" and resto[2:] == ["estado"] and not es_cliente:
            cuerpo = self.json(["estado", "version"])
            self.con_version(recurso, cuerpo["version"])
            if (recurso["estado"], cuerpo["estado"]) not in (("borrador", "completo"), ("completo", "borrador"),
                                                             ("borrador", "descartado"), ("completo", "descartado")):
                raise Falla(409, "transicion_no_permitida", "Ese cambio de estado no se puede hacer.")
            if cuerpo["estado"] == "completo" and ver_borrador(empresa, recurso)["faltantes"]:
                raise Falla(409, "borrador_incompleto", "Al borrador todavía le faltan datos.")
            self.guardar(recurso, {"estado": cuerpo["estado"], "orden": time.monotonic()})
        elif metodo != "GET" or len(resto) != 2:
            raise Falla(404, "ruta_no_existe", "Esta dirección no existe.")
        return 200, recurso if es_cliente else ver_borrador(empresa, recurso)


def main():
    opciones = argparse.ArgumentParser(description="Servidor de ejemplo para la pantalla de getfactura.")
    opciones.add_argument("--puerto", type=int, default=0)
    elegido = opciones.parse_args()
    ThreadingHTTPServer.request_queue_size = 128  # con las 5 de fábrica, muchos pedidos juntos se cortan
    servidor = ThreadingHTTPServer(("127.0.0.1", elegido.puerto), Pedido)
    servidor.mundo = Mundo()
    print(f"http://127.0.0.1:{servidor.server_address[1]}", flush=True)
    try:
        servidor.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
