# Contrato de getfactura

El código se ajusta a este documento. Las pruebas leen varias de sus tablas y ejemplos: un cambio de comportamiento se escribe aquí en el mismo commit.

Alcance: borradores. Los documentos de prueba están en el [contrato fiscal](./contrato-fiscal.md), las planillas en el [contrato de planillas](./contrato-planillas.md) y el envío en el [contrato del envío](./contrato-envio.md). No hay conexión con el SII. Ningún texto, estado o ruta dice «emitida», «enviada» o «aceptada» sin respuesta del SII.

## 1. Reglas generales

- El servidor escucha solo en `127.0.0.1`. Puerto por defecto: `7373`.
- JSON en UTF-8. Nombres de campos en español, minúsculas, sin tildes ni ñ.
- **Números con decimales siempre como texto**: `"1500.5"`. Punto decimal, sin separador de miles, sin exponente, sin espacios. Sin ceros a la izquierda (`007` no, `0.5` sí) y sin `-0`. Los decimales se cuentan como vienen escritos: `1.00000` tiene 5 y `100.0` tiene 1. Un número JSON en esos campos se rechaza con 422. Nunca se usa coma flotante. Un monto puede pasar de 2^53: la pantalla lo trata como texto, nunca como `Number`.
- La API devuelve los decimales sin ceros sobrantes: `"3"`, `"1500.5"`. Los montos calculados llevan los decimales de la moneda (CLP: ninguno).
- Fechas de calendario: `"2026-12-23"`. Instantes: RFC 3339 en UTC, `"2026-12-23T15:00:00Z"`. En la base, segundos Unix.
- Identificadores: UUID v4 en texto. No se adivinan ni se cuentan.
- Campo desconocido, campo faltante o tipo JSON equivocado: 422 `datos_invalidos`. JSON mal escrito: 400 `json_invalido`.
- Texto que no se entiende: el código de su campo. `"abc"` en cantidad, `cantidad_invalida`; `"2026-02-30"`, `fecha_invalida`; `cliente_id` que no es UUID, `cliente_invalido`; `descuento.tipo` desconocido, `descuento_invalido`; `estado` desconocido, `datos_invalidos`. Un id mal formado en la ruta: 404 `no_encontrado`.
- Los textos se guardan sin espacios al inicio ni al final. No se aceptan caracteres de control, salvo salto de línea en `notas`. Los caracteres invisibles de formato (categoría `Cf` de Unicode: espacio de ancho cero, marcas de dirección, BOM, guion suave) se quitan antes de validar, salvo el que une emojis (U+200D): lo que se guarda es lo que se ve. Un texto con solo U+200D cuenta como vacío. Vale para fichas, ítems y notas; la clave no se toca.

## 2. Cálculo y redondeo

### La única regla de redondeo

> **Se redondea a los decimales de la moneda, y la mitad se aleja del cero** (`MidpointAwayFromZero`): en CLP, `0,5` sube a `1` y `2,5` sube a `3`. Se redondea cada monto en el momento de producirlo, y lo que sigue usa el monto ya redondeado.

Existe una sola función que redondea: `redondear`. Así, lo que se ve en pantalla siempre suma.

### Fórmulas, en este orden

`R(x)` es `redondear`.

Por línea:
1. `bruto = R(cantidad × precio_unitario)`
2. `descuento = R(bruto × porcentaje / 100)`, o el monto indicado, o `0`
3. `importe = bruto − descuento`

Por grupo (cada regla de impuesto es un grupo; lo exento es otro):
4. `subtotal_grupo = Σ importe`
5. `descuento_grupo = R(subtotal_grupo × descuento_global / 100)`
6. `base = subtotal_grupo − descuento_grupo`
7. `impuesto = R(base × tasa / 100)`. Se calcula sobre la base del grupo, no línea por línea.

Del documento:
8. `subtotal = Σ subtotal_grupo`; `descuento_global = Σ descuento_grupo`
9. `neto = Σ base` con impuesto; `exento = base` del grupo exento
10. `total = neto + exento + Σ impuesto`

Siempre se cumple: `subtotal − descuento_global = neto + exento`.

Los precios son **netos**, sin impuesto. Sin ítems, todo vale `0`. Los totales nunca se guardan: se calculan al leer. La pantalla no calcula.

### Límites

| Dato | Regla |
|---|---|
| `cantidad` | mayor que 0, hasta `999999.9999`, 4 decimales |
| `precio_unitario` | 0 o más, hasta `9999999999.9999`, 4 decimales |
| descuento en porcentaje (línea y global) | mayor que 0 y hasta 100, 2 decimales |
| descuento en monto (solo línea) | mayor que 0, no supera `bruto`, sin más decimales que la moneda |
| ítems por borrador | de 0 a 100 |
| `descripcion` | de 1 a 200 caracteres |
| `notas` | hasta 1000 caracteres |
| `nombre` | de 1 a 100 caracteres |
| `actividad`, `direccion`, `localidad` | hasta 100 caracteres, pueden ir vacíos |
| `correo` | hasta 100, vacío o con forma `algo@algo.algo` |
| `telefono` | hasta 30, vacío o dígitos, espacios, `+`, `-`, `(`, `)` |

Más decimales de los permitidos es un error. No se recorta en silencio.

### Ejemplo hecho a mano

| Línea | Cálculo | Importe |
|---|---|---|
| Harina 25 kg, 3 × 15990, 10 % dcto., IVA | bruto 47970, dcto. 4797 | 43173 |
| Servicio exento, 1 × 20000 | bruto 20000 | 20000 |

Descuento global 5 %. Con IVA: `R(2158,65) = 2159`, base `41014`. Exento: `1000`, base `19000`. IVA: `R(7792,66) = 7793`. Subtotal 63173, descuento global 3159, neto 41014, exento 19000, **total 67807**.

## 3. Países

El núcleo recibe un `Perfil` y no sabe de qué país es. Primer y único perfil: `CL`.

| Perfil `CL` | Valor |
|---|---|
| Moneda | `CLP`, 0 decimales |
| Impuestos | `iva` «IVA 19 %», tasa `19`; `exento` «Exento», sin tasa |
| Identificador | RUT, módulo 11 |

RUT: se acepta con o sin puntos, con guion, con `k` o `K`. Se guarda sin puntos, con guion y `K` mayúscula: `11111111-1`. Cuerpo de 1 a 8 dígitos, sin ceros a la izquierda. Dígito malo: `identificador_invalido`.

Los nombres neutros se muestran así en Chile: `identificador` = RUT, `nombre` = Razón social, `actividad` = Giro, `localidad` = Comuna. El perfil los trae con su artículo (`el RUT`, `la razón social`, `el giro`, `la comuna`) y **todo mensaje los usa**: «Falta la comuna del cliente.», «El giro puede tener hasta 100 caracteres.»

## 4. Estados de un borrador

| Estado | En pantalla | Se edita |
|---|---|---|
| `borrador` | Borrador | sí |
| `completo` | Borrador completo | no, primero se vuelve a `borrador` |
| `descartado` | Descartado | no, es final |

Transiciones permitidas, y ninguna otra: `borrador → completo` (solo sin faltantes), `completo → borrador`, `borrador → descartado`, `completo → descartado`. Pasar al mismo estado es error.

Un borrador puede guardarse incompleto. Lo que falta sale en `faltantes`. Un dato **inválido** nunca se guarda.

Faltantes posibles (`campo`): `cliente`, `fecha`, `items`, `empresa.actividad`, `empresa.direccion`, `empresa.localidad`, `cliente.actividad`, `cliente.direccion`, `cliente.localidad`.

La vista previa lleva siempre la marca **«BORRADOR, sin validez tributaria»**, en los tres estados. Un borrador usa los datos actuales de la empresa y del cliente.

`faltantes` se calcula en cada lectura. Si después se borra, por ejemplo, la dirección del cliente, un borrador `completo` sigue `completo`, pero muestra lo que falta y la pantalla lo avisa.

Al cambiar de estado se revisa en este orden: `version_desactualizada`, `transicion_no_permitida`, `borrador_incompleto`. Al editar: `version_desactualizada`, `borrador_no_editable`.

## 5. Acceso

- **Primer uso**: sin usuarios, solo sirve `POST /api/v1/inicio`, que crea la primera cuenta. Después queda cerrado para siempre.
- **Usuario**: de 3 a 40 caracteres: letras sin tilde ni ñ (ASCII), números, punto, guion y guion bajo. No distingue mayúsculas.
- **Clave**: de 10 a 128 caracteres. No se recorta: los espacios cuentan. Se guarda con Argon2id. Nunca sale en respuestas, registros ni errores.
- **Sesión**: 32 bytes al azar. En la base solo va su SHA-256.
  - Pantalla: cookie `getfactura_sesion`, `HttpOnly; SameSite=Strict; Path=/`. Dura 12 horas.
  - Otro sistema: `"tipo":"api"` devuelve el `token` una sola vez y se usa como `Authorization: Bearer <token>`. Dura 30 días.
  - Cada token sirve solo por su vía. Si viene `Authorization`, la cookie se ignora, aunque el token sea malo.
- Cinco claves malas seguidas para un usuario: 30 segundos de espera, 429. Al entrar, un usuario o clave que no cumple las reglas de forma recibe el mismo 401 `credenciales_invalidas`. El mensaje no dice si el usuario existe, y el tiempo de respuesta tampoco debe delatarlo.

### Roles, por empresa

| Acción | `dueno` | `editor` | `lector` |
|---|---|---|---|
| Ver empresa, clientes, borradores, calcular | sí | sí | sí |
| Crear y editar clientes y borradores, cambiar estado | sí | sí | no |
| Editar la empresa, ver y manejar miembros | sí | no | no |

- Quien crea una empresa queda como `dueno`. Cualquier cuenta puede crear empresas.
- Empresa ajena o recurso de otra empresa: **404 `no_encontrado`**, igual que si no existiera.
- Empresa propia sin permiso: 403 `rol_insuficiente`.
- Una empresa nunca queda sin `dueno`.

### Defensa contra páginas web ajenas

1. `Host` debe ser `127.0.0.1:<puerto>` o `localhost:<puerto>`. Si no, 403 `host_no_permitido`. Vale para todas las rutas.
2. Si viene `Origin`, debe ser `http://` más uno de esos dos. Si no, 403 `origen_no_permitido`.
3. Toda petición que no sea `GET` y venga sin `Authorization: Bearer` exige `Origin`, también `calculo`; si falta, 403 `origen_no_permitido`. Incluye `inicio` y `sesion`. Única excepción: en `POST /sesion`, si `Origin` falta, se decide después de leer el JSON, y solo pasa con `"tipo":"api"`. Un `Origin` ajeno se rechaza siempre de inmediato.
4. Nunca se envían encabezados CORS. `OPTIONS` responde 405.
5. Toda respuesta lleva `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer` y `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. La API agrega `Cache-Control: no-store`.

Por el punto 5, la pantalla no usa estilos ni scripts dentro del HTML.

### Orden de las revisiones

Host → Origin → ruta y método → tamaño → sesión → pertenencia (404) → rol (403) → tipo de contenido → JSON → `Idempotency-Key` presente y con forma válida → validación → base.

## 6. Repetición

`Idempotency-Key` es obligatoria al crear empresa, cliente o borrador. De 1 a 64 caracteres ASCII visibles. Se recomienda un UUID.

- Se guarda por usuario, ruta completa y clave, con el SHA-256 del cuerpo recibido, en la **misma transacción** que crea el dato.
- Misma clave y mismo cuerpo: no crea nada. Responde 201 con el recurso tal como está hoy y `Idempotency-Replayed: true`.
- Misma clave y otro cuerpo: 409 `clave_repetida_con_otro_cuerpo`.
- Una petición rechazada no gasta la clave.
- Quien ya no tiene acceso al recurso recibe 404, también al repetir `POST /empresas`.
- Dos peticiones iguales a la vez crean un solo registro.
- Se recuerdan 7 días. Las más viejas se borran al arrancar.

Las ediciones usan `version`: se envía la que se leyó. Si alguien cambió el dato antes, 409 `version_desactualizada`. Al guardar sube en 1.

## 7. Errores

Siempre esta forma exacta, sin campos extra: `{"error":{"code":"cantidad_invalida","message":"Ítem 2: la cantidad debe ser mayor que cero."}}`

Se informa un solo error. Se revisa en tres pasos: 1) estructura del JSON (`datos_invalidos`); 2) textos que no se entienden como número, fecha o id; 3) límites. En los pasos 2 y 3, en el orden en que aparecen los campos en los ejemplos. El mensaje lo entiende un comerciante. Todo error de los pasos 2 y 3 que venga de un ítem empieza exactamente con `Ítem N: `, contando desde 1: la pantalla lo usa para marcar la línea. Jamás se muestran rutas de archivo, SQL ni detalles internos: eso va a la salida de error del programa, sin datos personales ni claves.

| HTTP | `code` |
|---|---|
| 400 | `json_invalido`, `falta_clave_repeticion`, `clave_repeticion_invalida`, `consulta_invalida` |
| 401 | `sesion_requerida`, `credenciales_invalidas` |
| 403 | `host_no_permitido`, `origen_no_permitido`, `rol_insuficiente` |
| 404 | `ruta_no_existe`, `no_encontrado` |
| 405 | `metodo_no_permitido` (con encabezado `Allow`) |
| 409 | `ya_configurado`, `usuario_ocupado`, `cliente_repetido`, `version_desactualizada`, `clave_repetida_con_otro_cuerpo`, `transicion_no_permitida`, `borrador_no_editable`, `borrador_incompleto`, `ultimo_dueno` |
| 413 | `cuerpo_muy_grande` (más de 256 KiB) |
| 415 | `tipo_no_soportado` (falta `application/json`) |
| 422 | `datos_invalidos`, `pais_no_soportado`, `identificador_invalido`, `nombre_invalido`, `actividad_invalida`, `direccion_invalida`, `localidad_invalida`, `correo_invalido`, `telefono_invalido`, `usuario_invalido`, `clave_invalida`, `rol_invalido`, `cliente_invalido`, `fecha_invalida`, `notas_invalidas`, `descuento_global_invalido`, `demasiados_items`, `descripcion_invalida`, `cantidad_invalida`, `precio_invalido`, `descuento_invalido`, `impuesto_invalido` |
| 429 | `demasiados_intentos` (con `Retry-After`) |
| 500 | `error_interno` |
| 503 | `base_no_disponible` (en la API, solo en `/health`; en el resto, una falla de la base es 500. En el puente, al abrir) |
| 507 | `sin_espacio`, `disco_no_responde` |

`cliente_invalido`: el `cliente_id` no existe en esa empresa. El mensaje no aclara si existe en otra.

**Cuando no se puede escribir o leer el disco,** la persona sabe qué hacer, y nada queda a medias:
- `sin_espacio`, disco lleno: «No queda espacio en el disco. Libera espacio y vuelve a intentarlo. Lo último no quedó guardado.» En un pedido que solo lee, sin la última frase.
- `disco_no_responde`, error de lectura o escritura; SQLite da así también un cupo agotado: «No se pudo usar el disco. Revisa que esté bien y que le quede espacio. No se sabe si lo último quedó guardado: vuelve a intentarlo.» Si solo lee, sin la última frase. No se afirma más: si falla el último paso, al abrir de nuevo puede estar guardado.
- Al abrir, en la terminal y en el puente, el mismo texto sin la última frase; en el puente, dentro de `base_no_disponible`.
- Límites de SQLite que se aceptan: con el disco lleno, abrir una base que se cerró bien da el texto de `disco_no_responde`, que también pide revisar el espacio; y un error de lectura del disco llega igual que una base dañada, y sigue como `error_interno`.
- Los dos códigos son inciertos, como `error_interno`: el cambio pudo quedar guardado. Quien pide conserva lo escrito y la misma clave de repetición, y reintenta con ella.

## 8. Rutas

Todas bajo `/api/v1`, salvo `/health` y la pantalla.

| Método y ruta | Qué hace | Quién |
|---|---|---|
| `GET /health` | Revisa la base de verdad | libre |
| `GET /inicio` | Dice si ya hay cuenta | libre |
| `POST /inicio` | Crea la primera cuenta y abre sesión | libre, una vez |
| `POST /sesion` | Entrar | libre |
| `GET /sesion` | Quién soy y mis empresas | sesión |
| `DELETE /sesion` | Salir (204) | sesión |
| `GET /empresas` | Mis empresas | sesión |
| `POST /empresas` | Crear | sesión, clave de repetición |
| `GET /empresas/{e}` | Ver, con perfil del país | miembro |
| `PUT /empresas/{e}` | Editar | `dueno` |
| `GET /empresas/{e}/miembros` | Lista | `dueno` |
| `POST /empresas/{e}/miembros` | Agrega una cuenta, nueva o existente | `dueno` |
| `DELETE /empresas/{e}/miembros/{u}` | Quita el acceso (204) | `dueno` |
| `GET /empresas/{e}/clientes` | Lista: `?buscar=`, `?pagina=` | miembro |
| `POST /empresas/{e}/clientes` | Crear | `editor`+, clave de repetición |
| `GET /empresas/{e}/clientes/{c}` | Ver | miembro |
| `PUT /empresas/{e}/clientes/{c}` | Editar | `editor`+ |
| `POST /empresas/{e}/calculo` | Totales sin guardar | miembro |
| `GET /empresas/{e}/borradores` | Lista: `?estado=`, `?buscar=`, `?pagina=` | miembro |
| `POST /empresas/{e}/borradores` | Crear | `editor`+, clave de repetición |
| `GET /empresas/{e}/borradores/{b}` | Ver | miembro |
| `PUT /empresas/{e}/borradores/{b}` | Editar | `editor`+ |
| `POST /empresas/{e}/borradores/{b}/estado` | Cambiar estado | `editor`+ |

Listas: 50 por página, desde `pagina=1`. Clientes por nombre; borradores por última edición, lo más nuevo primero. Sin `estado`, los descartados no salen. `buscar` mira nombre e identificador del cliente y, en borradores, también la descripción de cualquiera de sus ítems, sin distinguir mayúsculas ni tildes, y ñ vale como n; el identificador se busca con o sin puntos. `%` y `_` son caracteres comunes. Los empates se ordenan por `id`. Forma: `{"datos":[],"pagina":1,"hay_mas":false}`.

En esta versión no se borran empresas ni clientes: se editan. Los borradores se descartan.

### Ejemplos

`GET /health` → 200
```json
{"estado":"ok","base":"ok","version":"0.1.0"}
```
Si la base falla: 503 `base_no_disponible`.

`GET /inicio` → 200 `{"configurado":false}`

`POST /inicio` → 201 y cookie. Repetido: 409 `ya_configurado`.
```json
{"usuario":"ana","clave":"una clave larga"}
```
`POST /sesion` → 200. `tipo` es opcional: `pantalla` (por defecto, cookie) o `api`.
```json
{"usuario":"ana","clave":"una clave larga","tipo":"api"}
```
```json
{"usuario":{"id":"5b0c6c0e-6a55-4a53-8f3c-2f1d3c1d0a01","nombre":"ana"},"vence_en":"2027-01-22T15:00:00Z","token":"solo-con-tipo-api"}
```
Con `pantalla` no viene `token`. `POST /inicio` responde igual, sin `token`.

`GET /sesion` → 200
```json
{"usuario":{"id":"5b0c6c0e-6a55-4a53-8f3c-2f1d3c1d0a01","nombre":"ana"},"vence_en":"2026-12-24T03:00:00Z",
 "empresas":[{"id":"0d9f7a52-0d0e-4b0e-9d5b-6a1f0f7f1b02","nombre":"Panadería Ejemplo SpA","identificador":"11111111-1","rol":"dueno"}]}
```
`GET /empresas` → 200 `{"datos":[…]}`, con los mismos elementos de `empresas`.

`POST /empresas` → 201. `pais` no se edita después.
```json
{"pais":"CL","identificador":"11.111.111-1","nombre":"Panadería Ejemplo SpA","actividad":"Panadería",
 "direccion":"Calle Inventada 123","localidad":"Ñuñoa","correo":"","telefono":""}
```
```json
{"id":"0d9f7a52-0d0e-4b0e-9d5b-6a1f0f7f1b02","pais":"CL","identificador":"11111111-1","nombre":"Panadería Ejemplo SpA",
 "actividad":"Panadería","direccion":"Calle Inventada 123","localidad":"Ñuñoa","correo":"","telefono":"",
 "version":1,"creado_en":"2026-12-23T15:00:00Z","actualizado_en":"2026-12-23T15:00:00Z","rol":"dueno",
 "perfil":{"moneda":"CLP","decimales":0,"impuestos":[{"codigo":"iva","nombre":"IVA 19 %","tasa":"19"},{"codigo":"exento","nombre":"Exento","tasa":null}]}}
```
`PUT /empresas/{e}` recibe los mismos campos sin `pais` y con `version`. Responde 200 con la misma forma.

`POST …/clientes` → 201. Mismos campos que empresa, sin `pais`. Mismo identificador en la misma empresa: 409 `cliente_repetido`.
```json
{"id":"a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03","identificador":"22222222-2","nombre":"Almacén Inventado Ltda.",
 "actividad":"Almacén","direccion":"Pasaje Falso 45","localidad":"Maipú","correo":"compras@ejemplo.invalid","telefono":"",
 "version":1,"creado_en":"2026-12-23T15:05:00Z","actualizado_en":"2026-12-23T15:05:00Z"}
```
`PUT` igual, con `version`. La lista devuelve estos mismos objetos.

`POST …/miembros` → 201. Con `clave`, crea la cuenta; si el nombre ya existe, 409 `usuario_ocupado`. Con `"clave":null`, suma una cuenta que ya existe (un contador con dos empresas, o alguien que vuelve); si no existe, 422 `usuario_invalido`; si ya es miembro, 409 `usuario_ocupado`. Para cambiar un rol se quita y se vuelve a sumar. Quitar al último dueño: 409 `ultimo_dueno`.
```json
{"usuario":"beto","clave":"otra clave larga","rol":"editor"}
```
```json
{"usuario":{"id":"c3a2b7d4-1b1e-4c57-9a52-7f0f2f6a4d04","nombre":"beto"},"rol":"editor"}
```
`GET …/miembros` → 200 `{"datos":[…]}`, con esa forma.

`POST …/borradores` → 201. Todos los campos son obligatorios, pero `cliente_id`, `fecha` y `descuento_global` aceptan `null`, e `items` puede ir vacío. `descuento` acepta `null`.
```json
{"cliente_id":"a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03","fecha":"2026-12-23","notas":"","descuento_global":"5",
 "items":[
  {"descripcion":"Harina 25 kg","cantidad":"3","precio_unitario":"15990","descuento":{"tipo":"porcentaje","valor":"10"},"impuesto":"iva"},
  {"descripcion":"Servicio exento","cantidad":"1","precio_unitario":"20000","descuento":null,"impuesto":"exento"}]}
```
```json
{"id":"e1f0a9b8-7c6d-4e5f-8a9b-0c1d2e3f4a05","estado":"borrador","version":1,
 "creado_en":"2026-12-23T15:10:00Z","actualizado_en":"2026-12-23T15:10:00Z",
 "cliente_id":"a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03",
 "cliente":{"id":"a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03","identificador":"22222222-2","nombre":"Almacén Inventado Ltda.","actividad":"Almacén","direccion":"Pasaje Falso 45","localidad":"Maipú","correo":"compras@ejemplo.invalid","telefono":""},
 "fecha":"2026-12-23","notas":"","descuento_global":"5",
 "items":[
  {"descripcion":"Harina 25 kg","cantidad":"3","precio_unitario":"15990","descuento":{"tipo":"porcentaje","valor":"10"},"impuesto":"iva"},
  {"descripcion":"Servicio exento","cantidad":"1","precio_unitario":"20000","descuento":null,"impuesto":"exento"}],
 "totales":{"moneda":"CLP",
  "lineas":[{"bruto":"47970","descuento":"4797","importe":"43173"},{"bruto":"20000","descuento":"0","importe":"20000"}],
  "subtotal":"63173","descuento_global":"3159","neto":"41014","exento":"19000",
  "impuestos":[{"codigo":"iva","nombre":"IVA 19 %","tasa":"19","base":"41014","monto":"7793"}],
  "total":"67807"},
 "faltantes":[]}
```
`faltantes` con contenido: `[{"campo":"cliente","mensaje":"Falta elegir el cliente."}]`. `cliente` es `null` si no hay. `totales.impuestos` trae solo las reglas usadas, en el orden del perfil.

`PUT …/borradores/{b}`: mismo cuerpo más `version`. Reemplaza todo. Responde 200 con la misma forma. Si no está en `borrador`: 409 `borrador_no_editable`.

`POST …/borradores/{b}/estado` → 200 con el borrador entero.
```json
{"estado":"completo","version":1}
```
Con faltantes: 409 `borrador_incompleto`. Otra transición: 409 `transicion_no_permitida`.

`GET …/borradores` → 200, resumido:
```json
{"datos":[{"id":"e1f0a9b8-7c6d-4e5f-8a9b-0c1d2e3f4a05","estado":"borrador","cliente":{"id":"a7c1d1de-52c8-4f0e-8a53-0c5f3f0f2c03","nombre":"Almacén Inventado Ltda.","identificador":"22222222-2"},"fecha":"2026-12-23","vendido":"Harina 25 kg","items":2,"total":"67807","moneda":"CLP","actualizado_en":"2026-12-23T15:10:00Z"}],"pagina":1,"hay_mas":false}
```
`vendido` es la descripción del primer ítem, entera, tal como se guardó; `null` si no hay ítems o está vacía. Al buscar, si calza algún ítem, es la del primero que calza: así se ve por qué salió. `items` es cuántos hay.

`POST …/calculo` recibe `{"items":[…],"descuento_global":null}` y responde 200 con el objeto `totales`.

### Pantalla

El binario sirve, desde `crates/api/ui`, solo esta lista: `/` (`index.html`), `/estilos.css`, `/app.js`, `/api.js`, `/formato.js`, `/icono.svg`. Nada más de esa carpeta entra al binario. Las vistas usan `#/…`.

## 9. Tablas

SQLite, tablas `STRICT`. `application_id = 0x47464143` («GFAC»). `user_version` es el número de migración. Una migración publicada no se cambia nunca, ni en un espacio: `restaurar` compara el esquema exacto y un respaldo viejo saldría como dañado. Todo cambio va en una migración nueva.

| Tabla | Columnas |
|---|---|
| `usuarios` | `id` PK, `nombre` único sin distinguir mayúsculas, `clave_hash`, `creado_en` |
| `sesiones` | `token_hash` BLOB PK, `usuario_id` → usuarios (cascada), `tipo` (`pantalla`,`api`), `creada_en`, `vence_en` |
| `empresas` | `id` PK, `pais`, `identificador`, `nombre`, `actividad`, `direccion`, `localidad`, `correo`, `telefono`, `version`, `creado_en`, `actualizado_en` |
| `miembros` | PK (`empresa_id` → empresas, `usuario_id` → usuarios), `rol` (`dueno`,`editor`,`lector`) |
| `clientes` | `id` PK, `empresa_id` → empresas, los datos de ficha, `nombre_busqueda` (en minúsculas, sin tildes, ñ como n; para buscar y ordenar), `version`, `creado_en`, `actualizado_en`; únicos (`empresa_id`,`identificador`) y (`empresa_id`,`id`) |
| `borradores` | `id` PK, `empresa_id` → empresas, `cliente_id` nulo, `estado`, `fecha` nula, `notas`, `descuento_global` nulo, `version`, `creado_en`, `actualizado_en`; FK (`empresa_id`,`cliente_id`) → clientes(`empresa_id`,`id`) |
| `borrador_items` | PK (`borrador_id` → borradores, `posicion`), `descripcion`, `cantidad`, `precio_unitario`, `descuento_tipo` nulo (`porcentaje`,`monto`), `descuento_valor` nulo, `impuesto` |
| `repeticiones` | PK (`usuario_id` → usuarios, `ruta`, `clave`), `cuerpo_hash` BLOB, `recurso_id`, `creada_en` |
| `borrador_inicial` (migración 2) | `usuario_id` PK → usuarios, `pais`, `contenido` nulo (el JSON recibido y ya validado; nulo = ya pasó a una empresa), `version`, `creado_en`, `actualizado_en` |

Los decimales se guardan como TEXT. La FK compuesta impide, en la propia base, que un borrador apunte a un cliente de otra empresa.

Ajustes: `foreign_keys=ON`, `journal_mode=WAL`, `synchronous=FULL`, `busy_timeout=5000`, y `fullfsync=ON` y `checkpoint_fullfsync=ON`, que solo actúan en Mac e iPhone. Escrituras con `BEGIN IMMEDIATE`.

La ruta de la base se resuelve antes de abrir y de tomar el candado, también si es un enlace. Un enlace roto da `NoSePuede`. Al arrancar y en las órdenes, el programa muestra ese texto tal cual y termina con 1.

Archivos en Linux: carpeta `0700` al crearla. Si ya existía y otras personas del equipo pueden escribir en ella, el programa se niega y explica cómo arreglarlo; base, `-wal`, `-shm`, candado y respaldos `0600`.

Al abrir:
- Archivo que no es de getfactura, o base más nueva que el programa: error claro y **ningún byte cambia**.
- Base más antigua: primero una copia `getfactura.db.antes-de-v<N>`, donde N es la versión nueva, y después migra dentro de una transacción. Si la copia ya existe no se pisa: se agrega `-2`, `-3`…
- Otro getfactura usando la misma base: error claro (candado con `File::try_lock`).
- El servidor anota su puerto en `getfactura.db.puerto`, `0600`, y deja tomado un candado sobre esa nota mientras atiende. `--abrir` solo cree una nota con su candado tomado: sin él, es vieja. `cambiar-clave` y `restaurar` usan la base sin anotar nada.

## 10. Programa

Binario: `getfactura`.

| Orden | Qué hace |
|---|---|
| `getfactura` | Levanta el servidor y muestra `Abre http://127.0.0.1:7373 en tu navegador` |
| `getfactura --abrir` | Lo mismo, y además abre el navegador con `xdg-open`. Si ya está abierto con esos datos y ese puerto, solo abre el navegador y termina con 0. La usa el ícono del menú |
| `getfactura respaldar <archivo>` | Copia completa y revisada. No pisa un archivo que ya existe |
| `getfactura restaurar <archivo>` | Revisa el respaldo, guarda la base actual como `getfactura.db.antes-de-restaurar-<fecha>` y recién entonces la cambia. Se niega con el programa abierto |
| `getfactura cambiar-clave <usuario>` | Pide la clave nueva por la entrada estándar y cierra las sesiones de ese usuario. Se niega con el programa abierto. En una terminal, lo que se escribe no se ve |
| `getfactura --version`, `--ayuda` | |
| `getfactura --licencias` | Muestra los avisos de las bibliotecas que usa, guardados en `crates/api/licencias.txt` dentro del binario |

Opciones: `--datos <carpeta>`, `--puerto <n>` (0 = libre, muestra el real), `--direccion <ip>`: solo acepta `127.0.0.1`; con cualquier otra termina con código 2 y no abre nada.

Carpeta por defecto: `$XDG_DATA_HOME/getfactura`, o `~/.local/share/getfactura`. Archivo: `getfactura.db`. Salida: 0 bien, 1 falla, 2 orden mal escrita. Ctrl+C, `SIGTERM` y `SIGHUP` (cerrar la ventana) cierran limpio.

`respaldar` sí funciona con el programa abierto.

Un respaldo se arma como `<nombre>.a-medias` y recibe su nombre cuando ya está entero en el disco. `restaurar` se niega con un archivo que termine en `.a-medias`: está incompleto. Por eso `respaldar` tampoco acepta un nombre con ese final. Tampoco los nombres que getfactura usa junto a su propia base: `-wal`, `-shm`, `-journal`, `.nueva` y `.puerto`.

**Huella.** `respaldar` agrega al final del archivo, después de la base, 48 bytes: la marca `GETFACTURAHUELLA` (16 bytes) y el SHA-256 de todo lo anterior a la marca (32 bytes). También la llevan las copias `antes-de-v<N>`. SQLite usa el tamaño escrito en su encabezado y no mira lo que sobra; así el respaldo sigue siendo un solo archivo.

Al restaurar, sobre la copia y antes de abrirla con SQLite:
- Con marca y huella que calza: se quita la cola y se revisa como siempre.
- Con marca y huella que no calza, o sin marca y con un tamaño distinto del que dice el encabezado: `RespaldoDanado`. No se cambia nada.
- Sin marca y con tamaño justo: es una copia de antes de la huella. Se revisa y se restaura como siempre, y el programa avisa: «Este respaldo no trae huella: no se puede asegurar que sus datos estén iguales. Revísalos antes de seguir». Pasa también con las copias `antes-de-restaurar`, y si al archivo le falta justo la cola.

Un respaldo con huella está entero en su archivo: un `-wal` que esté al lado se ignora. Sin huella, se usa.

La huella nota un daño, no un cambio hecho a propósito: quien edita el archivo puede calcularla de nuevo.

Revisar un respaldo significa: `application_id`, versión no mayor que la del programa, `integrity_check`, `foreign_key_check` y el mismo esquema que crea esa versión, sin triggers, vistas ni tablas de más. El esquema se compara antes que `integrity_check`. Además tiene que poder abrirse para escribir. Todo se revisa sobre una copia: `restaurar` nunca cambia ni borra el archivo que le dan, aunque esté en la carpeta de datos.

Al restaurar se borran todas las sesiones del respaldo: hay que entrar de nuevo.

## 11. Interfaces en Rust

Las firmas son el acuerdo entre crates. Lo privado no es parte del contrato.

Todos los tipos de datos son `Debug, Clone, PartialEq`, salvo `Perfil` (`Debug, Clone`). `Estado`, `Rol`, `Accion` y `TipoSesion` además `Copy, Eq`. `como_texto(self) -> &'static str` y `desde_texto(&str) -> Option<Self>`. Los errores implementan `std::error::Error`.

### `getfactura_domain`

```rust
pub struct ErrorValidacion { pub codigo: &'static str, pub mensaje: String }

pub struct Moneda { pub codigo: &'static str, pub decimales: u32 }
pub struct ReglaImpuesto { pub codigo: &'static str, pub nombre: &'static str, pub tasa: Option<Decimal> } // None = exento
pub struct Nombres { pub identificador: &'static str, pub nombre: &'static str, pub actividad: &'static str, pub localidad: &'static str } // con artículo: "el giro"
pub struct Perfil {
    pub pais: &'static str,
    pub nombres: Nombres,
    pub moneda: Moneda,
    pub impuestos: &'static [ReglaImpuesto],
    pub validar_identificador: fn(&str) -> Result<String, ErrorValidacion>, // devuelve la forma guardada
}
pub fn perfil(pais: &str) -> Result<&'static Perfil, ErrorValidacion>; // pais_no_soportado

pub fn leer_decimal(texto: &str) -> Option<Decimal>;   // solo la forma de la sección 1, exacto
pub fn escribir_decimal(valor: Decimal) -> String;     // sin ceros sobrantes
pub fn redondear(valor: Decimal, moneda: &Moneda) -> Decimal;

pub fn validar_usuario(nombre: &str) -> Result<(), ErrorValidacion>;
pub fn validar_clave(clave: &str) -> Result<(), ErrorValidacion>;

pub struct Ficha { pub identificador: String, pub nombre: String, pub actividad: String, pub direccion: String,
                   pub localidad: String, pub correo: String, pub telefono: String }
impl Ficha { pub fn validar(self, perfil: &Perfil) -> Result<Ficha, ErrorValidacion>; } // limpia y normaliza

pub enum Descuento { Porcentaje(Decimal), Monto(Decimal) }
pub struct Item { pub descripcion: String, pub cantidad: Decimal, pub precio_unitario: Decimal,
                  pub descuento: Option<Descuento>, pub impuesto: String }
pub struct Contenido { pub cliente_id: Option<String>, pub fecha: Option<time::Date>, pub notas: String,
                       pub descuento_global: Option<Decimal>, pub items: Vec<Item> }
impl Contenido { pub fn validar(self, perfil: &Perfil) -> Result<Contenido, ErrorValidacion>; }

pub struct Linea { pub bruto: Decimal, pub descuento: Decimal, pub importe: Decimal }
pub struct ImpuestoCalculado { pub codigo: &'static str, pub nombre: &'static str, pub tasa: Decimal, pub base: Decimal, pub monto: Decimal }
pub struct Totales { pub lineas: Vec<Linea>, pub subtotal: Decimal, pub descuento_global: Decimal, pub neto: Decimal,
                     pub exento: Decimal, pub impuestos: Vec<ImpuestoCalculado>, pub total: Decimal }
pub fn calcular(perfil: &Perfil, items: &[Item], descuento_global: Option<Decimal>) -> Result<Totales, ErrorValidacion>; // valida primero

pub enum Estado { Borrador, Completo, Descartado }     // como_texto(), desde_texto()
impl Estado { pub fn pasar_a(self, nuevo: Estado) -> Result<Estado, ErrorValidacion>; }
pub struct Faltante { pub campo: &'static str, pub mensaje: String }
pub fn faltantes(perfil: &Perfil, empresa: &Ficha, cliente: Option<&Ficha>, contenido: &Contenido) -> Vec<Faltante>;

pub enum Rol { Dueno, Editor, Lector }                 // como_texto(), desde_texto()
pub enum Accion { Ver, Editar, Administrar }
impl Rol { pub fn puede(self, accion: Accion) -> bool; }
```

### `getfactura_storage`

`Almacen` es `Send + Sync`, con una conexión tras un `Mutex`. Es síncrono: `api` lo llama con `spawn_blocking`. `ahora` son segundos Unix y lo entrega quien llama. Los id los crea `storage`.

```rust
pub enum ErrorAlmacen { NoEncontrado, YaConfigurado, UsuarioOcupado, UsuarioNoExiste, ClienteRepetido, ClienteInvalido, UltimoDueno,
    VersionDesactualizada, ClaveConOtroCuerpo, NoEditable, BaseMasNueva { base: u32, programa: u32 },
    NoEsGetfactura, EnUso, DestinoExiste, RespaldoDanado, OtroPais,
    NoSePuede(String),   // texto para la persona: qué pasa y cómo arreglarlo. Carpeta insegura, enlace roto, restaurar la base sobre sí misma
    Interno(String) }    // solo para el registro

pub struct Repeticion { pub usuario_id: String, pub ruta: String, pub clave: String, pub cuerpo_hash: [u8; 32] }
pub struct Creado<T> { pub valor: T, pub repetido: bool }
pub struct Pagina<T> { pub datos: Vec<T>, pub hay_mas: bool }

pub struct Usuario { pub id: String, pub nombre: String }
pub enum TipoSesion { Pantalla, Api }
pub struct Sesion { pub usuario: Usuario, pub tipo: TipoSesion, pub vence_en: i64 }
pub struct Empresa { pub id: String, pub pais: String, pub ficha: Ficha, pub version: i64, pub creado_en: i64, pub actualizado_en: i64 }
pub struct Cliente { pub id: String, pub ficha: Ficha, pub version: i64, pub creado_en: i64, pub actualizado_en: i64 }
pub struct Borrador { pub id: String, pub estado: Estado, pub contenido: Contenido, pub cliente: Option<Cliente>,
                      pub version: i64, pub creado_en: i64, pub actualizado_en: i64 }

impl Almacen {
    pub fn abrir(ruta: &Path) -> Result<Almacen, ErrorAlmacen>;      // crea, migra o rechaza
    pub fn revisar(&self) -> Result<(), ErrorAlmacen>;               // lee y prueba escribir sin dejar rastro
    pub fn limpiar(&self, ahora: i64) -> Result<(), ErrorAlmacen>;   // sesiones vencidas y repeticiones de más de 7 días
    pub fn respaldar(&self, destino: &Path) -> Result<(), ErrorAlmacen>;
    pub fn respaldar_archivo(origen: &Path, destino: &Path) -> Result<(), ErrorAlmacen>; // para la orden, sin tomar el candado
    pub fn restaurar(respaldo: &Path, ruta: &Path, ahora: i64) -> Result<Restaurado, ErrorAlmacen>; // Restaurado { anterior: Option<PathBuf>, con_huella: bool }

    pub fn hay_usuarios(&self) -> Result<bool, ErrorAlmacen>;
    pub fn crear_primer_usuario(&self, nombre: &str, clave_hash: &str, ahora: i64) -> Result<Usuario, ErrorAlmacen>;
    pub fn usuario_y_clave(&self, nombre: &str) -> Result<Option<(Usuario, String)>, ErrorAlmacen>;
    pub fn cambiar_clave(&self, nombre: &str, clave_hash: &str) -> Result<(), ErrorAlmacen>; // y cierra sus sesiones
    pub fn crear_sesion(&self, usuario_id: &str, tipo: TipoSesion, token_hash: [u8; 32], ahora: i64, vence_en: i64) -> Result<(), ErrorAlmacen>;
    pub fn sesion(&self, token_hash: [u8; 32], ahora: i64) -> Result<Option<Sesion>, ErrorAlmacen>;
    pub fn cerrar_sesion(&self, token_hash: [u8; 32]) -> Result<(), ErrorAlmacen>;

    pub fn rol(&self, usuario_id: &str, empresa_id: &str) -> Result<Option<Rol>, ErrorAlmacen>;
    pub fn empresas_de(&self, usuario_id: &str) -> Result<Vec<(Empresa, Rol)>, ErrorAlmacen>;
    pub fn crear_empresa(&self, pais: &str, ficha: &Ficha, repeticion: &Repeticion, ahora: i64) -> Result<Creado<Empresa>, ErrorAlmacen>;
    pub fn empresa(&self, empresa_id: &str) -> Result<Empresa, ErrorAlmacen>;
    pub fn editar_empresa(&self, empresa_id: &str, ficha: &Ficha, version: i64, ahora: i64) -> Result<Empresa, ErrorAlmacen>;
    pub fn miembros(&self, empresa_id: &str) -> Result<Vec<(Usuario, Rol)>, ErrorAlmacen>;
    pub fn agregar_miembro(&self, empresa_id: &str, nombre: &str, clave_hash: Option<&str>, rol: Rol, ahora: i64) -> Result<Usuario, ErrorAlmacen>; // None = cuenta que ya existe
    pub fn quitar_miembro(&self, empresa_id: &str, usuario_id: &str) -> Result<(), ErrorAlmacen>;

    pub fn crear_cliente(&self, empresa_id: &str, ficha: &Ficha, repeticion: &Repeticion, ahora: i64) -> Result<Creado<Cliente>, ErrorAlmacen>;
    pub fn cliente(&self, empresa_id: &str, cliente_id: &str) -> Result<Cliente, ErrorAlmacen>;
    pub fn editar_cliente(&self, empresa_id: &str, cliente_id: &str, ficha: &Ficha, version: i64, ahora: i64) -> Result<Cliente, ErrorAlmacen>;
    pub fn clientes(&self, empresa_id: &str, buscar: &str, pagina: u32) -> Result<Pagina<Cliente>, ErrorAlmacen>;

    pub fn crear_borrador(&self, empresa_id: &str, contenido: &Contenido, repeticion: &Repeticion, ahora: i64) -> Result<Creado<Borrador>, ErrorAlmacen>;
    pub fn borrador(&self, empresa_id: &str, borrador_id: &str) -> Result<Borrador, ErrorAlmacen>;
    pub fn editar_borrador(&self, empresa_id: &str, borrador_id: &str, contenido: &Contenido, version: i64, ahora: i64) -> Result<Borrador, ErrorAlmacen>;
    pub fn cambiar_estado(&self, empresa_id: &str, borrador_id: &str, nuevo: Estado, version: i64, ahora: i64) -> Result<Borrador, ErrorAlmacen>;
    pub fn borradores(&self, empresa_id: &str, estado: Option<Estado>, buscar: &str, pagina: u32) -> Result<Pagina<Borrador>, ErrorAlmacen>;
}
```

Toda función que recibe `empresa_id` lo pone en su consulta. `storage` guarda lo que `domain` ya validó: `motor` valida la transición y los faltantes, y `version` asegura que nada cambió entre medio.

### `getfactura_motor`

Lo que hace getfactura, sin servidor ni red. Lo usan la API y las apps de Mac e iPhone: **una regla se escribe una sola vez**. No depende de `axum`, `tokio` ni `argon2`. Es síncrono y `Send + Sync`.

Recibe el mismo JSON de la sección 8 y devuelve las mismas formas, con los mismos `code` y mensajes de la sección 7. No sabe de HTTP: la API pone el número de estado y los encabezados.

```rust
pub struct ErrorMotor { pub codigo: &'static str, pub mensaje: String, pub detalle: Option<String> } // detalle: solo para el registro
pub struct Acceso { .. }    // privado: usuario, empresa y rol. Solo lo crea Motor::acceso
pub struct Clave<'a> { pub ruta: &'a str, pub clave: Option<&'a str> } // None = falta_clave_repeticion

impl Motor {
    pub fn nuevo(almacen: Arc<Almacen>) -> Motor;
    pub fn acceso(&self, usuario_id: &str, empresa_id: &str, accion: Accion) -> Result<Acceso, ErrorMotor>; // no_encontrado o rol_insuficiente

    pub fn empresas(&self, usuario_id: &str) -> Result<Lista<EmpresaResumida>, ErrorMotor>;
    pub fn crear_empresa(&self, usuario_id: &str, cuerpo: &[u8], clave: Clave, ahora: i64) -> Result<Creado<EmpresaVista>, ErrorMotor>;
    pub fn empresa(&self, acceso: &Acceso) -> Result<EmpresaVista, ErrorMotor>;
    pub fn editar_empresa(&self, acceso: &Acceso, cuerpo: &[u8], ahora: i64) -> Result<EmpresaVista, ErrorMotor>;

    pub fn clientes(&self, acceso: &Acceso, buscar: &str, pagina: u32) -> Result<ListaPaginada<ClienteVisto>, ErrorMotor>;
    pub fn crear_cliente(&self, acceso: &Acceso, cuerpo: &[u8], clave: Clave, ahora: i64) -> Result<Creado<ClienteVisto>, ErrorMotor>;
    pub fn cliente(&self, acceso: &Acceso, id: &str) -> Result<ClienteVisto, ErrorMotor>;
    pub fn editar_cliente(&self, acceso: &Acceso, id: &str, cuerpo: &[u8], ahora: i64) -> Result<ClienteVisto, ErrorMotor>;

    pub fn calcular(&self, acceso: &Acceso, cuerpo: &[u8]) -> Result<TotalesVistos, ErrorMotor>;
    pub fn borradores(&self, acceso: &Acceso, estado: Option<&str>, buscar: &str, pagina: u32) -> Result<ListaPaginada<BorradorResumido>, ErrorMotor>;
    pub fn crear_borrador(&self, acceso: &Acceso, cuerpo: &[u8], clave: Clave, ahora: i64) -> Result<Creado<BorradorVisto>, ErrorMotor>;
    pub fn borrador(&self, acceso: &Acceso, id: &str) -> Result<BorradorVisto, ErrorMotor>;
    pub fn editar_borrador(&self, acceso: &Acceso, id: &str, cuerpo: &[u8], ahora: i64) -> Result<BorradorVisto, ErrorMotor>;
    pub fn cambiar_estado(&self, acceso: &Acceso, id: &str, cuerpo: &[u8], ahora: i64) -> Result<BorradorVisto, ErrorMotor>;
}
```

**Primer borrador, antes de conocer la empresa.** Solo lo usan las apps: no tiene ruta en la API.

```rust
pub struct BorradorInicial { pub version: i64, pub contenido: .., pub totales: TotalesVistos } // Serialize; el contenido, con la forma de la sección 8

impl Motor {
    pub fn cuenta_local(&self, ahora: i64) -> Result<Usuario, ErrorMotor>; // la crea o devuelve la que hay
    pub fn calcular_sin_empresa(&self, pais: &str, cuerpo: &[u8]) -> Result<TotalesVistos, ErrorMotor>;
    pub fn borrador_inicial(&self, usuario_id: &str) -> Result<Option<BorradorInicial>, ErrorMotor>;
    pub fn guardar_inicial(&self, usuario_id: &str, pais: &str, cuerpo: &[u8], version: Option<i64>, ahora: i64) -> Result<BorradorInicial, ErrorMotor>; // None = es nuevo
    pub fn empezar(&self, usuario_id: &str, cuerpo: &[u8], clave: Option<&str>, ahora: i64) -> Result<Creado<Empezado>, ErrorMotor>; // None = falta_clave_repeticion
}
pub struct Empezado { pub empresa: EmpresaVista, pub borrador: Option<BorradorVisto> }
```

- Uno por persona. Mismo cuerpo y mismas reglas que un borrador, pero `cliente_id` va siempre `null`. Si ya hay uno y `version` es `None`, o no es la vigente: `version_desactualizada`. La versión nunca vuelve atrás: después de `empezar`, el siguiente inicial sigue la cuenta. Así una ventana vieja no pisa uno nuevo.
- Todo cambio en la forma del borrador tiene que seguir leyendo un inicial guardado con la forma anterior.
- `empezar` recibe el cuerpo de `POST /empresas`. En **una sola transacción** crea la empresa, crea su primer borrador con ese contenido y vacía el inicial. Si algo falla, no cambia nada y el inicial sigue ahí. Repetir con la misma clave devuelve la misma empresa y el mismo borrador: nunca dos. La ruta de la repetición la pone el motor: la app no puede confundirla con la de crear empresa. Sin inicial, solo crea la empresa.
- Si el país de la empresa no es el del inicial: `pais_no_soportado`, y no cambia nada.
- `cuenta_local` existe solo en una base sin claves: su `clave_hash` no corresponde a ninguna clave, y nadie puede entrar con ella por la API. En una base con otra cuenta: `ya_configurado`.

Reglas para las dos partes:

- `Creado` es el de `storage`. Las formas implementan `Serialize`.
- Nadie llega a los datos de una empresa sin un `Acceso`. La repetición se anota a nombre de quien lo tiene. Un `Acceso` guarda el rol de ese momento: se pide uno por cada acción y no se conserva. Además, cada función que cambia algo revisa que el rol alcance.
- El orden de las revisiones de la sección 5 no cambia. Con JSON malo y sin clave de repetición, primero sale el error del JSON.
- Cuentas, claves, sesiones y miembros siguen en `crates/api`: las apps no los usan.

### SQLite

Se usa `rusqlite` con SQLite incluido: menos dependencias, transacciones directas y respaldo nativo.

## 12. Puente para las apps

`crates/puente`: lo único que Swift conoce. Seis funciones en C, con su encabezado `crates/puente/getfactura.h`. Todo texto es UTF-8 terminado en cero.

```c
typedef struct Getfactura Getfactura;
Getfactura *getfactura_abrir(const char *base, char **error); // base: ruta del archivo. NULL = no abrió, y *error dice por qué
char *getfactura_pedir(Getfactura *app, const char *pedido);  // JSON de ida y de vuelta. Nunca devuelve NULL
void getfactura_soltar(char *texto);                          // todo texto que devuelve el puente se suelta con esto
void getfactura_cerrar(Getfactura *app);
char *getfactura_revisar_respaldo(const char *base, const char *respaldo);   // dice qué trae. No cambia nada
char *getfactura_recuperar_respaldo(const char *base, const char *respaldo); // con la app ya cerrada
```

- **Pedido:** `{"accion":"guardar","datos":{..}}`. **Respuesta:** `{"ok":..}`, o el mismo `{"error":{"code","message"}}` de la sección 7, sin campos extra.
- `abrir` abre la base, borra lo vencido, deja lista la cuenta local y la guarda adentro. `*error` trae el mismo JSON de error que `pedir`. Base en uso, carpeta sin permiso, archivo ajeno o base más nueva: `base_no_disponible`, con el texto para la persona; puede traer la ruta de la carpeta. El `usuario_id` nunca sale a Swift ni se recibe de él.
- `pedir` se puede llamar desde varios hilos a la vez. `cerrar`, una sola vez y sin pedidos en curso. `NULL` en `soltar` o `cerrar` no hace nada.
- Nada de Rust cruza roto: un puntero nulo, un texto que no es UTF-8 o un JSON torcido dan `json_invalido`; una acción que no existe, `ruta_no_existe`; un pánico se atrapa y da `error_interno`.
- El detalle de un error interno va a la salida de errores, sin datos de la persona. A Swift solo llega el mensaje.
- `borrador` y `empresa` llegan al motor tal como los mandó la app, sin pasar por otra lectura: un campo repetido se rechaza igual que en la API.
- Reintentar `empezar` con la misma clave pide el mismo texto exacto: la app lo guarda y lo repite, no lo arma de nuevo.
- La app ignora `SIGPIPE` al partir. Si no, una falla interna podría cerrarla cuando ya nadie lee su salida de errores.
- La hora la pone el puente.

| Acción | `datos` | `ok` |
|---|---|---|
| `inicio` | `{}` | `{"empresas":[..],"inicial":BorradorInicial o null}` |
| `calcular` | `{"pais","borrador"}` | `TotalesVistos`, sin guardar |
| `quitar_iva` | `{"pais","con_iva"}`, texto | `{"exacto":Opcion o null,"cercanos":[Opcion]}`, sin guardar |
| `guardar` | `{"pais","borrador","version"}`; `version` `null` si es nuevo | `BorradorInicial` |
| `empezar` | `{"empresa","clave"}`; `empresa` es el cuerpo de `POST /empresas` | `Empezado` |

**`quitar_iva`: un precio que se acordó con IVA incluido.** Los precios se siguen guardando netos; esto solo ayuda a encontrar el neto.

- `Opcion` es `{"precio","total"}`: ese precio neto, solo y con cantidad 1, da ese total según las fórmulas de la sección 2, con el impuesto general del país: el primero del perfil que tiene tasa. En Chile, el IVA. `precio` no lleva más decimales que la moneda.
- Si algún neto da justo `con_iva`, va en `exacto` y `cercanos` queda vacío. En CLP es uno solo.
- Si no existe, `exacto` es `null` y `cercanos` trae los dos totales vecinos, primero el menor. En CLP pasa con uno de cada seis: `34000` da `33999` (`28571`) y `34001` (`28572`). No se elige por la persona ni se cambia el total en silencio. Si el vecino menor no existe o es cero, o el mayor pasa del límite de precio, va solo el otro.
- `con_iva` es mayor que 0, con los decimales de la moneda y un neto dentro del límite de `precio_unitario`. Si no, `precio_invalido`.

Con la empresa ya creada, las mismas operaciones de la API, con las mismas formas, reglas y errores (secciones 7 y 8):

| Acción | `datos` | `ok` |
|---|---|---|
| `empresa` | `{"empresa_id"}` | Lo de `GET /empresas/{id}` |
| `editar_empresa` | `{"empresa_id","empresa"}` | La empresa |
| `clientes` | `{"empresa_id","buscar","pagina"}` | La lista paginada |
| `cliente` | `{"empresa_id","cliente_id"}` | El cliente |
| `crear_cliente` | `{"empresa_id","cliente","clave"}` | El cliente |
| `editar_cliente` | `{"empresa_id","cliente_id","cliente"}` | El cliente |
| `calcular_borrador` | `{"empresa_id","borrador"}` | `TotalesVistos`, sin guardar |
| `borradores` | `{"empresa_id","estado","buscar","pagina"}`; `estado` `null` es la lista de siempre | La lista paginada |
| `borrador` | `{"empresa_id","borrador_id"}` | El borrador |
| `crear_borrador` | `{"empresa_id","borrador","clave"}` | El borrador |
| `editar_borrador` | `{"empresa_id","borrador_id","borrador"}` | El borrador |
| `cambiar_estado` | `{"empresa_id","borrador_id","cambio"}` | El borrador |
| `respaldar` | `{"archivo"}`, ruta completa | `{}` |
| `resumen` | `{}` | Lo mismo que `revisar_respaldo`, sin `con_huella`, pero de la base abierta |

- `empresa`, `cliente`, `borrador` y `cambio` son el cuerpo del pedido de la API, y llegan al motor tal como los mandó la app. Reintentar algo con `clave` pide el mismo texto exacto, como en `empezar`.
- Una `pagina` que no puede existir (cero, negativa o enorme) da `consulta_invalida`.
- Mientras se respalda, los demás pedidos esperan: la app llama siempre fuera del hilo de la ventana.
- Todo pasa por `Acceso`: una empresa que no es de esta cuenta da `no_encontrado`, igual que una que no existe.
- `respaldar` es la orden de la sección 10, con su huella. Si no se puede, `respaldo_no_disponible` con el texto para la persona. Una ruta que no es completa se rechaza igual.

**Recuperar un respaldo.** Las dos funciones reciben rutas completas, no piden un `Getfactura` y responden con la misma forma que `pedir`.

- `revisar_respaldo` → `{"empresas":[{"nombre","clientes","borradores"}],"primer_borrador":bool,"ultimo_cambio":fecha o null,"con_huella":bool}`. `empresas` son las de la cuenta local, y `borradores` cuenta todos los estados. Revisa igual que `restaurar`, sobre una copia que borra al terminar. Funciona con la app abierta. El archivo de la persona y la base no cambian ni un byte.
- `recuperar_respaldo` → `{"anterior":ruta o null,"con_huella":bool}`. Es `restaurar` de la sección 10, con sus mismas garantías, y vuelve a revisar: no confía en la revisión anterior. Con la base en uso no hace nada y da `base_no_disponible`. Después, la app abre como siempre.
- Las dos se niegan antes de cambiar nada si el respaldo no lo podría abrir la app: dañado, más nuevo, de otro programa o con cuentas con clave, como los de la pantalla web. El código es `respaldo_no_disponible`, con el texto para la persona; una ruta nula o que no es UTF-8 da `json_invalido`. Una base actual dañada no impide recuperar: se guarda al lado, como siempre.
- Si el disco falla al recuperar, la base queda como estaba o como el respaldo. Si no se pudo ninguna de las dos, `respaldo_no_disponible` dice en qué archivo está todo lo que había. Vale igual para la orden `restaurar`.
- `ultimo_cambio` es un instante, como `actualizado_en`. Si el proceso muere mientras revisa, la copia queda en la carpeta de datos hasta la próxima revisión, que la borra.
- La app muestra lo que trae y pide confirmar. Si después no logra abrir, dice dónde quedó la base anterior.
