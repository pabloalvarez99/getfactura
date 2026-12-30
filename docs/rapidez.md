# Rapidez con 10.000 borradores

## Buscar también por lo vendido

Medido el 2026-12-24, antes (`12f5ff4`) y después de buscar en la descripción de los ítems. Mismo aparato y mismos tamaños que abajo. Diez veces cada cosa; vale la peor. El tope de este cambio es 500 ms contando la pantalla. «Después» son dos corridas del programa y una de la pantalla.

| Qué | Programa, antes | Programa, después | Pantalla, antes | Pantalla, después | Pantalla con freno, después |
|---|---:|---:|---:|---:|---:|
| Buscar un cliente que está | 29 ms | 187 y 193 ms | 151 ms | 210 ms | 234 ms |
| Buscar algo vendido, que está en pocos | no se podía | 75 y 76 ms | no se podía | 214 ms | 249 ms |
| Buscar algo que no está | 17 ms | 75 y 71 ms | sin medir | 214 ms | 214 ms |
| Buscar una sola letra | 8 ms | 8 y 7 ms | sin medir | 148 ms | 180 ms |

- **Por qué demora más:** si el cliente no calza hay que leer sus ítems, hasta los 96.426. Son unos 55 ms más, y crece con la cantidad de ítems. Los 190 ms son una sola vez de las diez; la del medio es 70 ms. No se buscó la causa.
- **Sin migración:** alcanza con una función del programa que SQLite usa al buscar. Guardar el texto ya preparado sería más rápido, pero pide cambiar la base.
- Las tablas de abajo son de antes de este cambio: para buscar borradores valen estos números. La huella de lo leído cambió, porque la lista trae dos datos nuevos y los ítems de prueba se llaman distinto. La de hoy, que ya muestra el ítem que calzó: `d68636b54b07374129aa76e5fe0955a3eada4fca70fba935edf21c22ceeef6e2`

## Lo medido antes

Medido el 2026-12-24 sobre `89a98bc`, en release, con `herramientas/medir-rapidez.py`.

- **Aparato:** Intel Core i3-10105F, 8 hilos, disco SSD con btrfs, Linux 7.3.
- **Base:** 20,7 MB, 1.000 clientes, 10.000 borradores y 96.426 ítems, todo inventado. Los cien borradores más nuevos llevan 60 ítems.
- **Límite:** 200 ms. Cada cosa se mide diez veces y vale la peor.

**Ninguna consulta ni guardado pasa de 200 ms, así que no se cambió el programa.** No hay un «antes y después»: son dos corridas del mismo programa.

| Qué | Peor, corrida 1 | Peor, corrida 2 |
|---|---:|---:|
| Primera lista, recién abierto | 89 ms | 139 ms |
| Primera lista | 7 ms | 7 ms |
| Última página | 13 ms | 14 ms |
| Buscar borrador, con resultado | 17 ms | 22 ms |
| Buscar borrador, sin resultado | 16 ms | 15 ms |
| Buscar borrador, muchos resultados | 19 ms | 22 ms |
| Ver solo los descartados | 16 ms | 18 ms |
| Buscar cliente, con o sin resultado | 1 ms | 1 ms |
| Abrir borrador de 60 ítems | 1 ms | 1 ms |
| Guardar nuevo, 60 ítems | 9 ms | 13 ms |
| Guardar cambios, 60 ítems | 13 ms | 13 ms |

Aparte. Abrir tiene su propio límite: 2 segundos. Entrar y respaldar no tienen uno fijado.

| Qué | Peor, corrida 1 | Peor, corrida 2 |
|---|---:|---:|
| Abrir el programa | 27 ms | 31 ms |
| Entrar a la cuenta | 45 ms | 45 ms |
| Respaldar, con el programa abierto | 263 ms | 237 ms |

## Por qué

- **Listas y búsquedas:** la lista usa el índice `borradores_por_edicion`, que ya viene en el orden pedido. Buscar sin resultado recorre los 10.000 borradores, y aun así toma unos 15 ms. Crece con la cantidad de borradores.
- **Primera lista, recién abierto:** antes de cada apertura se saca la base de la memoria, así que hay que leerla del disco.
- **Entrar:** es lento a propósito, por la clave. No se debilita.
- **Respaldar:** copia la base entera y la revisa entera. Los mismos pasos hechos aparte, con el SQLite de Python: copiar, unos 85 ms; dejarla en un solo archivo, 29 ms; revisar que esté sana, 74 ms; revisar las referencias, 22 ms. Quitar la revisión lo haría más rápido, pero menos seguro.

## Repetirlo

`herramientas/medir-rapidez.py`, sin otra compilación corriendo. Demora unos seis segundos, más la compilación. Usa una carpeta temporal y la borra al terminar.

Al final muestra una huella de lo que respondieron las listas y los borradores. Un cambio de rapidez no puede cambiarla. La de entonces, igual en las dos corridas:
`e2591d0d3ec7f95dd1bcaeec939dc8e9c18b924335a3701caa429b829ac6a6b8`

No se midió en Mac ni en un disco lento. Es el tiempo del programa; el de la pantalla va aparte, aquí abajo.

## Lo que espera la persona, en la pantalla

Medido el 2026-12-24 con los mismos datos y el mismo aparato, en Chromium 159 sin ventana, a 1280 px. Va desde que se suelta el botón, o entra la última tecla, hasta que el resultado está dibujado. Diez veces, vale la peor. «Con freno» es el procesador del navegador cuatro veces más lento, para parecerse a un aparato viejo; el programa no se frena.

«Ahora» son dos corridas.

| Qué | Antes | Ahora | Con freno, antes | Con freno, ahora |
|---|---:|---:|---:|---:|
| Abrir el programa y ver la lista | 97 ms | 99 y 105 ms | 224 ms | 224 y 259 ms |
| De eso, cargar la página | 67 ms | 67 y 74 ms | 192 ms | 194 y 221 ms |
| Ir a la lista de borradores | 67 ms | 66 y 67 ms | 91 ms | 94 y 108 ms |
| Pasar a la última página | 66 ms | 66 y 66 ms | 67 ms | 67 y 67 ms |
| **Buscar un borrador** | **434 ms** | **151 y 151 ms** | 437 ms | 157 y 157 ms |
| **Buscar un cliente entre 1.000** | **418 ms** | **135 y 135 ms** | 440 ms | 160 y 157 ms |
| Elegir ese cliente | 17 ms | 16 y 16 ms | 27 ms | 27 y 27 ms |
| Abrir un borrador de 60 ítems | 87 ms | 79 y 93 ms | 199 ms | 196 y 197 ms |
| Escribir un precio ahí: ver la cifra | 18 ms | 18 y 19 ms | 28 ms | 29 y 29 ms |
| **Escribir un precio ahí: ver el total** | **408 ms** | **129 y 130 ms** | 433 ms | 152 y 153 ms |
| Guardar ese borrador | 67 ms | 39 y 45 ms | 136 ms | 127 y 115 ms |

- **Qué pasaba de 200 ms, y por qué:** buscar y ver el total. La pantalla esperaba 400 ms sin teclas antes de pedir; el trabajo de verdad toma entre 10 y 35 ms.
- **El cambio:** esa espera bajó a 120 ms. A cambio hay más pedidos, de unos 20 ms cada uno: con más de 120 ms entre teclas, un ritmo corriente, sale uno por letra, y «Buscando…» o «Calculando…» se ven en cada una.
- **El lector de pantalla** no sigue ese ritmo: dice el total o los resultados tras un segundo sin escribir, y solo si cambiaron. Las fallas las dice apenas ocurren. Se contó en la página, sin un lector de verdad.
- **Con freno,** lo único que pasa de 200 ms es abrir, muy por debajo de sus 2 segundos. Con la espera en 150 ms, una prueba anterior dio un guardado de 417 ms y un borrador abierto en 218; no se repitieron aquí, y del primero no se encontró la causa.
- **No se midió** en un teléfono, en Safari ni en Firefox, ni cuánto demora en partir el navegador.

Repetirlo, sin otra compilación corriendo; toma menos de un minuto, y el 4 es el freno:
`GETFACTURA_BIN=<ruta> node crates/api/ui/ejemplos/medir-pantalla.mjs 4`

## App de Mac, con 1.000 clientes y 5.000 borradores

`apps/mac/armar.sh medir`, el 2026-12-24, en `ff5e10e`. MacBook Air M1 (`MacBookAir10,1`), macOS 27.2. Diez veces cada acción, en milisegundos. Cuenta hasta que la ventana está dibujada.

| Acción | La peor | Tope |
|---|---|---|
| Abrir, hasta ver la lista y poder escribir | 497 | 2.000 |
| Buscar un cliente | 227 | 500 |
| Buscar algo vendido | 262 | 500 |
| Buscar algo que no está | 205 | 500 |
| Guardar un borrador nuevo | 54 | 500 |
| Guardar uno de la lista, de 60 ítems | 349 | 500 |

- Al buscar, 120 ms son la pausa a propósito, para no buscar en cada letra.
- La base recién copiada estaba en memoria: después de prender el Mac, abrir puede demorar más. Falta medirlo.
- Un trabajo ajeno pesado lo cambia todo: con otra compilación corriendo, abrir con un solo borrador llegó a 2.475 ms, contra unos 285 sin ella.
- Falta decidir cuál es el aparato más viejo que se acepta. Este es el primer Mac con chip de Apple; en uno con Intel no se ha probado.
