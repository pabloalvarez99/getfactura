# Contrato de la tanda B, primera parte: repetir y cargar

Dos piezas que ahorran escribir: **duplicar** un borrador y **cargar una planilla**. Las dos terminan en borradores. Ninguna hace un documento, gasta un folio ni se conecta a nada.

Rige `contrato.md`: mismos límites, errores, roles, claves de repetición y caracteres invisibles. Aquí va solo lo nuevo. Quedan para después: plantillas con nombre, clientes nuevos desde la planilla, logo y guía 52. Anular ya está en la tanda A.

## 1. Duplicar un borrador

- «Duplicar» está en cualquier borrador, también uno completo o descartado. Es un toque, y en Mac ⌘D.
- Copia cliente, ítems, descuentos y notas. **La fecha es la de hoy** y el estado, `borrador`. No copia si ya tuvo un documento.
- Los datos del cliente son los de hoy de su ficha. Los precios, los del borrador copiado.
- No hay acción nueva en el motor: se lee uno y se crea otro, con clave de repetición. Dos toques seguidos hacen uno solo.
- **Reintentar nunca cambia una copia que la persona ya tocó.** Se repite el mismo pedido con la misma clave. Si lo que vuelve sigue en versión 1 y en `borrador`, es la copia: se abre, o se corrige si el original o el día cambiaron. Si no, no se toca, y se hace otra con clave nueva.
- La copia queda abierta para editar, con un aviso al abrir: «Es una copia, con fecha de hoy.»

## 2. Cargar una planilla

La persona guarda su planilla como CSV, la elige y **ve lo que se va a crear antes de crearlo**. Solo `editor` y `dueno`, también para revisar.

### El archivo

Una fila por ítem. La primera fila trae los títulos, en cualquier orden, sin distinguir mayúsculas ni tildes.

| Columna | |
|---|---|
| `documento` | Obligatoria. Junta filas en un borrador. Es solo para juntar: **no es un folio** |
| `rut` | Obligatoria. De un cliente que ya existe; si no existe, error |
| `descripcion`, `precio` | Obligatorias. Precio neto, sin IVA |
| `cantidad` | Vacía es 1 |
| `exento` | `sí` o `no`. Vacía es no |
| `fecha` | Vacía es hoy |
| `notas` | |

- **Una columna que no está en la lista y trae algún dato es un error que detiene,** y el error dice los nombres que valen. Si está entera vacía, se salta. Una repetida, o una obligatoria que falta, también detiene.
- **Separador:** `;`, `,` o tabulador, el único con el que aparecen las cuatro obligatorias. Si no hay exactamente uno, error.
- **Cada fila trae tantas celdas como títulos.** De más o de menos, error, y el mensaje aconseja dejar `precio` como última columna. Una fila entera vacía se salta.
- **Comillas** como en Excel, con saltos de línea adentro. Una sin cerrar, texto después de cerrarla, o una en medio de una celda sin comillas (`Tubo 3" PVC`), es error, y el mensaje dice cómo arreglarlo.
- Un error de Excel en cualquier celda (`#N/A`, `#¡REF!`, `#REF!`, `#VALOR!` y los demás) es error.
- **UTF-8,** con o sin BOM. Si no lo es, error: «Guárdala como CSV UTF-8». Los finales de línea, de Windows o Unix.
- Una celda es texto siempre: si empieza con `=`, `+`, `-` o `@`, no se calcula.
- Hasta 2 MB, 5.000 filas y 500 borradores.

**Números.** Solo valen estas formas, con o sin `$` delante y espacios en las orillas o tras el `$`:
- `1500`; `1.500` y `1.234.567`, con punto en grupos completos de tres, sin partir en cero: **es siempre miles, por decisión**;
- decimales con coma: `1,5`, `1.500,25`, `0,500`, `1,2550`.
- Lo demás es error, entre otros `1.5`, `1,500.00`, `0.500`, `1,23E+13`, y **la coma seguida de exactamente tres cifras** (`1,500`), porque puede ser miles, salvo que parta en cero. El mensaje dice cómo escribirlo: «Si es 1 coma 500, escribe 1,5000».

**Fechas.** `AAAA-MM-DD`, o día-mes-año con `-` o `/` y año de cuatro cifras. **Siempre se lee día primero, por decisión,** y se muestra al revisar con el mes en letras. Una fecha a más de un año de hoy lleva aviso.

### Juntar filas

- Las filas de un documento van **seguidas**. Si el mismo nombre reaparece más abajo, error: pueden ser dos meses pegados.
- Se compara el texto exacto, sin espacios en las orillas. Si dos se diferencian solo en mayúsculas, ceros a la izquierda, espacios de cualquier tipo, guiones o en cómo está escrita la tilde, error. Si se diferencian solo en llevar o no tilde, aviso. Un guion entre dos cifras sí cuenta: `1-11` y `11-1` son dos nombres distintos. Un número con `E+`, error.
- `rut`, `fecha` y `notas` son del documento: vacío no cuenta, y dos valores distintos son error.

### Revisar

`POST /empresas/{e}/planilla/revisar`, acción `revisar_planilla`. No guarda nada. Siempre responde 200, con errores o sin ellos:

- `filas` leídas, `borradores`, cuántos se crearían, y suma de sus totales;
- `documentos`, la lista: cada uno con `se_crea`, `situacion.tipo` (`nuevo`, `ya_cargado` o `parecido`), cliente, RUT, fecha, ítems, notas y total, y si es nuevo, ya cargado o parecido;
- las cargas anteriores que tocan a estos, con su `planilla_id`, fecha y cuántos borradores, para poder descartarlas;
- avisos: unas `notas` con un salto de línea y un separador adentro pueden traer una comilla suelta. En `descripcion` un salto de línea es error, como en `contrato.md`, y si además trae un separador el mensaje nombra la comilla;
- `errores`: los primeros 100, cada uno con su fila contada como en Excel, la de títulos es la 1, y su columna: «Fila 7, precio: escribe 1500 o 1,5». Un error de todo el archivo lleva fila y columna en `null`; y `mas_errores`, cuántos quedan;
- `huella`, solo si no hay errores: SHA-256 de todo lo que saldría, con empresa, versión y datos del cliente, fecha ya resuelta, notas, ítems, totales, qué es nuevo y si se eligió repetir. Por eso revisar también recibe `repetir`.

### Crear

`POST /empresas/{e}/planilla`, acción `crear_de_planilla`, con clave de repetición. Recibe el archivo, la `huella` y `repetir`.

- **Todo o nada,** en una sola transacción. Adentro se arma otra vez lo que saldría y se compara con la `huella`. Si no es idéntica, `planilla_cambio` (409) y se revisa de nuevo: cambió el archivo, un cliente, el día o lo ya cargado.
- **Lo ya cargado.** Por cada borrador se guarda el nombre del documento y una huella de lo **ya leído**: RUT, cantidades y precios por su valor, `exento`, descripción, notas y fecha como día. Una fecha vacía se guarda como vacía, no como hoy. Así no cambia por guardar otra vez en Excel. La huella no vence.
- **Lo normal es crear solo lo nuevo:** «Crear 1 borrador nuevo. 40 ya los cargaste el 25-12-2026». Se marcan en la lista, y se dice si se descartaron. Con `repetir: true` se crean todos, y hay que elegirlo. **Dos iguales con distinto nombre dentro del mismo archivo son dos ventas:** se crean los dos, con un aviso que nombra sus filas. Contra lo ya cargado se cuentan: si antes se cargó uno igual y ahora vienen dos, uno es nuevo. Así no se pierde una venta repetida ni se duplica al volver a cargar.
- **Parecido:** mismo cliente y mismo nombre de documento, con otros datos. Avisa «el 12 de este cliente ya se cargó con otros datos» y cuenta como nuevo, porque la numeración puede repetirse cada mes.
- Si no queda nada nuevo y no se eligió repetir, `planilla_repetida` (409).
- Responde `{"planilla_id","borradores":[id]}`. Repetir la misma clave da lo mismo y no crea.

`POST /empresas/{e}/planillas/{p}/descartar`, acción `descartar_planilla`: descarta los que siguen con la versión con que se crearon, en estado `borrador`, y **sin ningún documento hecho desde ellos**. Responde cuántos descartó y cuántos dejó. Repetirla no cambia nada más.

Tablas, en una migración nueva: `planillas` (`id` PK, `empresa_id`, `usuario_id`, `creada_en`) y `planilla_borradores` (`empresa_id`, `planilla_id`, `borrador_id`, `version`, `documento`, `huella`), con índice por empresa y huella. No se guarda el archivo. El número lo pone la que llegue primero a `main`: el envío tiene reservada la 4.

`GET /empresas/{e}/planilla/ejemplo`, acción `planilla_de_ejemplo`: la planilla de ejemplo, con ventas inventadas y `precio` al final. Usa los RUT de hasta dos clientes de la empresa, para que al revisarla no dé error; si no hay ninguno, lleva RUT inventados y la pantalla dice que primero hay que crear el cliente. Se sabe por `rut_inventados: true` en la app, y por el encabezado `rut-inventados: true` en la API.

`mensaje` viene entero en cada error y aviso: la pantalla no lo arma.

En la API el archivo va en base64 dentro del JSON, y esas dos rutas aceptan hasta 3 MiB. En la app pasa por el puente, nunca por la red.

Errores nuevos: `planilla_invalida` (422, el primero de la lista, al crear), `planilla_cambio` y `planilla_repetida` (409).

## 3. En pantalla

- «Cargar planilla…» ofrece primero guardar una **planilla de ejemplo** ya llena, con datos inventados y `precio` al final. La ayuda dice que Excel guarda lo que se ve: un precio mostrado sin decimales llega sin ellos.
- Al revisar se ven la empresa abierta, cada borrador con su fecha y total, y se puede abrir para ver sus ítems. Junto al botón, siempre a la vista: «40 borradores, $ 4.760.000 en total. Precios sin IVA; total con IVA.»
- Con errores no hay botón de crear: hay lista de errores. Sin errores dice «Crear 40 borradores»; si algunos ya se cargaron, «Crear 1 borrador nuevo», y repetirlos todos es una casilla aparte.
- Ese botón no tiene Enter y parte apagado un segundo, como en la pausa de folios.
- «Descartar lo que cargué» se ofrece al terminar, y también al revisar una planilla ya cargada.
- En el iPhone va duplicar. La planilla, no.
- Ninguna pantalla dice «emitir» ni «factura hecha».

## 4. Pruebas que la cierran

1. Duplicar da los mismos totales que el original, con descuentos y exentos, y la fecha de hoy.
2. Planillas guardadas por Excel y LibreOffice en español, con datos inventados: tildes, ñ, comillas, saltos de línea y los tres separadores.
3. Cada forma de número y de fecha de este contrato, y todas las demás se rechazan.
4. Cada título con una letra cambiada: error, nunca otro monto.
5. Una comilla suelta, un separador de más y uno de menos en cada celda de una planilla buena: o sale error, o el resultado es el mismo.
6. Entre revisar y crear: cruzar dos RUT, cambiar una descripción, editar el cliente y cambiar de día. Siempre `planilla_cambio`.
7. El mismo contenido guardado otra vez por Excel, con otro separador, con un documento más, con un documento cambiado, dos meses pegados y dos cargas a la vez: nada se duplica sin que se diga.
8. Matar el programa en cualquier momento de crear: están todos o ninguno.
9. 5.000 filas y 500 borradores: revisar y crear en menos de 2 s cada uno en este equipo.
10. Un archivo binario, enorme o con cien mil comillas da un error claro, sin colgarse.
11. Empresa ajena, `lector` y cliente de otra empresa: nada pasa.
12. «Descartar lo que cargué» no toca lo que se editó ni lo que ya tuvo un documento.
