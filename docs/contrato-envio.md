# Contrato del envío al SII (etapa 2, sin conectarse)

2026-12-25. Manda sobre el código de envío. Se programa contra un **servidor falso local**. Conectarse al SII, también a su ambiente de prueba, pide una decisión aparte. Fuentes al final; lo que no está en ellas dice **SIN CONFIRMAR**.

## 1. Lo que nunca pasa

1. El programa se conecta fuera de este equipo.
2. Un documento sale dos veces sin que antes se haya preguntado por él. Aun preguntando, por su cuenta sale **dos veces como máximo**; más, solo si lo pide la persona (sección 5).
3. Se dice «enviado», «aceptado» o «rechazado» sin una respuesta que lo diga.
4. Una respuesta que no se entiende se toma por buena.
5. La llave o la clave de un certificado, la semilla o el token aparecen en un archivo nuestro, la base, un respaldo, un registro, un error o la pantalla.

Este contrato reemplaza dos frases de [contrato-fiscal.md](./contrato-fiscal.md): que no hay código que se conecte a ningún lugar (ahora sí, solo a este equipo), y que ningún texto dice «aceptado» (ahora sí, diciendo siempre que fue el servidor de prueba).

## 2. Apagado por construcción

- El destino es un tipo que solo se crea con `127.0.0.1` o `[::1]` y un puerto. No recibe nombres, no sigue redirecciones y no usa proxy; si la biblioteca los trae encendidos, se apagan a mano.
- **El puerto** lo pone solo el programa de pruebas, que no se entrega. El que se entrega no tiene opción, variable ni pantalla para ponerlo, y no envía.
- El motor **no trae TLS**. El SII exige TLS 1.2 o más [E6], así que ni cambiando el destino se podría hablar con él. Las apps lo tienen por el sistema: por eso no llevan código de envío, solo lo piden al motor.
- **Límite:** si la persona armó un túnel en su propio equipo, lo que llega a `127.0.0.1` puede salir. No lo vemos.
- `maullin` y `palena`, los servidores del SII, no están en el código ni en el binario. `www.sii.cl` sí, porque es parte del XML. Los manuales los usan también como nombre de espacio en los mensajes; aquí ese texto lo pone el destino. Una prueba busca esos nombres en el binario y falla si aparecen.
- Solo sale lo que está en una base de prueba, con su marca. Una base normal no tiene estas funciones.
- Encenderlo es otro cambio, con su revisión y una decisión aparte.

## 3. La conversación, según los manuales

| Paso | Qué se manda | Qué vuelve | Fuente |
|---|---|---|---|
| Semilla | `getSeed`, por SOAP | un número que dura 2 minutos | [E1] |
| Token | la semilla firmada con el certificado | el token. Cuánto dura: **SIN CONFIRMAR** | [E1] |
| Envío | `POST` multiparte: RUT de quien envía, RUT de la empresa y el sobre `EnvioDTE`, con el token en la cookie y `PROG 1.0` en el `User-Agent`, que hace que la respuesta venga en XML | `STATUS`, y si es 0 un `TRACKID` | [E2] |
| Estado del envío | `getEstUp` con RUT y `TRACKID` | un código de estado | [E3] |
| Estado de un documento | `getEstDte` con quien consulta, emisor, receptor, tipo, folio, fecha (`DDMMAAAA`), total y token | un código de estado | [E4] |

- El manual escribe `multipart/form-data:` con dos puntos [E2]; usamos punto y coma, como el estándar. Cuál acepta el SII: **SIN CONFIRMAR**.
- Tope: 2.000 documentos por envío [E6]. **Nosotros mandamos uno por envío:** el estado del envío solo da cantidades, y con uno se sabe de quién es la respuesta.
- **Boletas (39 y 41): fuera por ahora.** Usan otros servidores, otro token y otro protocolo [E5]. Su documentación está en una página que no hemos abierto.
- Los manuales son de 2003 a 2021. Que sigan igual hoy: **SIN CONFIRMAR**. Sus ejemplos traen errores (`PRD` por `PDR`, `SDK` por `SOK`): mandan las listas, no los ejemplos.
- El SII puede cortar el acceso y dice que no es para uso masivo [E6]. Uno por envío y preguntar seguido tienen ese costo: se revisa antes de conectar.

## 4. Estados de un documento

| Estado | Qué significa | Sale de ahí |
|---|---|---|
| `firmado` | nunca se pidió enviarlo | cuando la persona lo pide |
| `por_enviar` | en la fila | solo |
| `enviando` | la intención ya está guardada | con la respuesta, o a `sin_saber` |
| `sin_saber` | pudo haber llegado | preguntando |
| `recibido` | hay `TRACKID` | preguntando |
| `recibido_sin_resultado` | el SII lo tiene, y no podemos saber si lo aceptó | no: «Míralo en sii.cl» |
| `detenido` | no sigue solo, con su motivo | la persona, según la sección 5 |
| `envio_rechazado` | rechazaron el sobre, no el documento | la persona, según la sección 5 |
| `aceptado`, `con_reparos`, `rechazado` | respuesta final sobre ese documento | nunca |

- Cada cambio queda guardado con su hora y la respuesta, **sin la semilla, el token ni la cookie**. Nada se borra.
- Si después de una respuesta final llega algo distinto, se guarda y se avisa; no se pisa.
- La pantalla dice siempre de quién es la respuesta: «Servidor de prueba: aceptado». Nunca «el SII».
- Ningún documento queda sin una explicación y un paso siguiente en la pantalla.

**La respuesta tiene que ser de este documento.** Al enviar, `RUTSENDER` y `RUTCOMPANY` son los nuestros. Al preguntar por el envío, calzan el `TRACKID` y el `TIPO_DOCTO`, e `INFORMADOS` es 1. Si algo no calza o falta, no cuenta como respuesta y no cambia el estado. La respuesta por un documento **no dice de cuál habla** [E4]: se toma solo por la conexión en que se preguntó, una pregunta por conexión, y `ESTADO` y `ERR_CODE` tienen que calzar entre sí. Los ejemplos de `RSC`, `RFR` y `RCT` no traen `TRACKID` y la tabla lo exige [E3]: se exige. Que el SII lo mande siempre: **SIN CONFIRMAR**; si no, ese rechazo no se lee y a las 24 horas queda `detenido`.

**Respuesta al envío** [E2]:

| `STATUS` | Significa | Qué se hace |
|---|---|---|
| 0, con `TRACKID` | recibido | `recibido` |
| 5 | sin autenticar, o «error interno» según otra figura del mismo manual: **SIN CONFIRMAR** cuál | `sin_saber`. El token se pide justo antes de enviar, para no llegar a esto |
| 3 | archivo cortado | `sin_saber` |
| 1, 2, 6, 7, 8 | sin permiso, tamaño, empresa no autorizada, esquema, firma: no se recibió | `detenido` |
| 9, otro, 0 sin número, o no se entiende | bloqueado o error interno | `sin_saber` |

**Estado del envío** [E3]:

| Código | Qué se hace |
|---|---|
| `SOK`, `CRT`, `FOK`, `PDR` | sigue en proceso. Si pasan 24 horas con el programa andando, `detenido`: «El SII no termina de revisarlo». Preguntar a mano sigue sirviendo. Las 24 horas son nuestras |
| `RSC`, `RFR`, `RCT` | `envio_rechazado` |
| `EPR` | uno solo entre aceptados, rechazados y reparos es 1 y los otros 0: ese es el resultado. Cualquier otra cuenta no cambia nada |
| otro | no cambia nada |

El límite de 24 horas vale también para un `EPR` con cuentas raras y para un código desconocido: nada queda en `recibido` para siempre.

## 5. Reintentar sin duplicar

1. **Antes de abrir la conexión** se guardan juntos el sobre exacto, su huella y `enviando`, y la base recibe **una marca nueva que también va al testigo**, igual que al emitir. Así una copia de la base hecha antes ya no calza, y pausa. La conexión se abre solo con el testigo en «listo». Si algo de esto no se pudo guardar, no se envía. Enviar no toma folio: al abrir con «preparando A → B» y la marca A, si lo pendiente era un envío no se admite ninguna diferencia de folios, y ningún documento se oculta.
2. Si se corta **antes** de mandar el primer byte del cuerpo, vuelve a `por_enviar`.
3. Si se corta **después**, o el programa muere en `enviando`, pasa a `sin_saber`. No se reenvía: se pregunta con `getEstDte` [E4].

| Respuesta | Qué se hace |
|---|---|
| `DOK`, `TMD`, `TMC`, `MMD`, `MMC`, `AND`, `ANC` | llegó. `recibido_sin_resultado`, y no se reenvía nunca. Si `DOK` alcanza para darlo por aceptado: **SIN CONFIRMAR**; no se da |
| `FAU` | no llegó, **por ahora**. También puede ser un envío en cola o uno rechazado entero |
| `DNK` | los datos no coinciden. `detenido`, y aviso fuerte: puede ser un folio repetido, o una pregunta mal hecha |
| `FNA`, `FAN`, `EMP` | `detenido`, con lo que dijo |
| error, token malo o no se entiende | no cuenta como respuesta |

4. **Un solo reenvío automático por documento, para siempre.** Solo después de tres `FAU` seguidos que cubran al menos una hora **con el programa andando**, medida con un reloj que no salta, no con la fecha. Van los mismos bytes. Si después de ese vuelve a haber tres `FAU` en una hora, `detenido`. La hora y los tres son nuestros: cuánto tarda el SII está **SIN CONFIRMAR**.
**Qué `TRACKID` cuenta:** «tiene `TRACKID`» es el de la última salida. Al volver a salir, o si rechazan el sobre, el anterior queda solo en la historia.

5. **La persona puede reintentar,** preguntando antes y siempre con los mismos bytes, salvo el último caso de esta lista:
   - si la respuesta dijo claramente que no se recibió (`STATUS` 1, 2, 6, 7 u 8) o es `envio_rechazado`: después de un `FAU`, solo si el documento nunca estuvo en `sin_saber` ni viene de recuperar; si no, como en el punto siguiente. Un esquema o una firma malos salen igual de malos: ahí se explica que es una falla del programa;
   - en otro `detenido`: después de **otros tres `FAU` en una hora**, y con el aviso «Podría llegar dos veces».
   - Nunca con `DNK`, `FAN`, `DOK`, sus notas, ni con lo que tiene `TRACKID`, salvo `envio_rechazado`. Ahí la pantalla ofrece «Preguntar ahora» y «Míralo en sii.cl».
   - **Otro sobre, solo con el envío rechazado.** En `envio_rechazado`, con las mismas preguntas antes, se arma un sobre nuevo con la hora de ahora y **los mismos bytes del documento**, que no se vuelve a firmar ni cambia de folio. Sirve si la fecha del equipo estaba mala. Se guarda antes de salir, como el primero, y el anterior queda en la historia. En cualquier otro estado siguen siendo los mismos bytes. Si lo malo es la fecha del documento mismo, otro sobre no lo arregla, y se dice.
6. **En pausa no se envía nada; solo se pregunta.** Al detectar que la base es una copia, venga de un respaldo o de un `cp`, se hace **una sola vez** este cambio, junto con la pausa. Reanudar no lo repite: lo que se supo durante la pausa se conserva. **Lo anotado vale solo para esa pausa:** se borra cuando termina, también si termina sin reanudar, porque volvió el testigo. Una copia nueva hace el cambio otra vez.
   - Lo que tiene `TRACKID` sigue igual y pregunta por él; `envio_rechazado`, `recibido_sin_resultado`, lo detenido por `DNK` o `FAN` y las respuestas finales no cambian de estado.
   - Lo demás, también lo `firmado` y lo `por_enviar`, pasa a `sin_saber`: esta copia no sabe qué salió desde la otra. Tras los tres `FAU` queda `detenido` y decide la persona. Lo que nadie pidió enviar nunca sale solo.
   - **Todo lo que no tenga respuesta final pierde para siempre su reenvío automático,** también `recibido` y `envio_rechazado`: la copia no sabe si ya se gastó. Y cuenta como «viene de recuperar» en el punto anterior.
   - Si al notar la copia hay un envío en curso, pasa a `sin_saber`. Si su respuesta llega después y es de ese documento, se guarda: con `TRACKID`, queda `recibido`.
   - La pausa por falta de llave no es una copia, y no hace este cambio.
   - Si uno no se puede leer, **no frena a los demás**: queda sin reenvío automático y con duda, para que no salga solo aunque un día se repare; se dice cuál es, y que la salida es recuperar un respaldo bueno. Los otros hacen el cambio, y se puede reanudar y emitir.
7. Qué hace el SII si le llega dos veces el mismo documento: **SIN CONFIRMAR**. No se cuenta con que lo ordene él.
8. Un documento rechazado no libera su folio. Si el SII permite usarlo otra vez: **SIN CONFIRMAR**. Aquí no se usa.
9. Un solo envío a la vez por empresa. Uno que no puede salir por su propia culpa (un sobre dañado) queda `detenido`, se dice, y **no tapa a los demás ni a otras empresas**; el ciclo nunca repite sin pausa. Espera entre preguntas: 1, 2, 4… minutos, hasta una hora, con algo de azar. Apagar el programa no pierde la cuenta ni la adelanta.

## 6. El servidor falso

Solo para pruebas y para mirar el programa. Escucha en `127.0.0.1`, no va dentro del binario que se entrega, y lleva la cuenta de lo que recibió: eso prueba que nada llegó dos veces.

Tiene que saber hacer, a pedido: aceptado, con reparos, rechazado (esquema, firma y carátula), sin permiso, bloqueado; semilla y token vencidos; no contestar; cortar antes, durante y **después de recibir todo pero antes de responder**; responder tarde; aparecer atrasado (`FAU` y luego `DOK`); **recibir siempre y nunca contestar**; no terminar nunca de revisar; responder algo cortado, vacío, enorme, en otra codificación o con otro folio; y mandar a otra dirección.

## 7. El certificado de verdad (Mac)

- Lo carga **la persona dueña, en su Mac**. Nadie más lo ve, y nadie lo pide por chat ni por correo.
- Elige el archivo (`.p12` o `.pfx`) y escribe la clave en un campo oculto. La app lo lee en memoria y guarda la identidad en el **Llavero**, solo en ese equipo. No copia el archivo ni guarda la clave, y suelta las dos cosas apenas termina. Que no quede rastro en la memoria **no se puede asegurar** en Swift. Avisa que el archivo original sigue donde estaba.
- La llave **no pasa al motor.** Cuando toque firmar, el motor entrega el resumen y el Llavero firma.
- Se muestra solo el nombre del titular y hasta cuándo sirve. Se puede quitar con un botón.
- **Cargarlo no enciende nada.** Dice: «Guardado en el Llavero de este Mac. Todavía no se usa: falta conectar con el SII.» Una base de prueba sigue aceptando solo su propio certificado.
- Clave mala, archivo dañado, vencido, sin llave o con varios certificados: cada uno con su mensaje, sin repetir la clave.
- **SIN CONFIRMAR:** si el Llavero protegido sirve en una app sin firmar por Apple, y si al importar la identidad queda en el llavero de inicio de sesión, que entra en Time Machine: eso no sería «solo en ese equipo». Se prueba primero; si no sirve, se dice y se decide, no se rodea con un archivo.
- Todo se prueba con certificados inventados.

## 8. Orden y pruebas que cierran

| Paso | Qué | Se cierra con |
|---|---|---|
| E1 | Destino apagado y servidor falso | la prueba del binario; redirección, nombre, proxy y variables no logran salir |
| E2 | Mensajes y lectura de respuestas | cada código de las listas; una respuesta rota, ajena o de otro envío no cambia el estado; el token no aparece en ningún lado |
| E3 | Estados y reintentos en el almacén | mil envíos con cortes al azar en cada paso: **sin que la persona lo pida, el servidor falso nunca recibe un documento más de dos veces, y la segunda solo después de decir tres veces que no lo tenía**. Lo pedido por la persona se cuenta aparte. Los caminos del modelo de la revisión (`envio/modelo.py --casos`) corren contra el código. El modelo busca con más de cuatro salidas: con cuatro no se veía un segundo reenvío; ninguno queda sin estado ni sin salida. También: recuperar un respaldo, volver la base con `cp`, cambiar el reloj, y morir entre la respuesta y guardarla |
| E4 | Certificado en el Llavero | buscar la llave y la clave en la carpeta, la base, el respaldo, los registros y las capturas: nada |
| E5 | Pantalla | recorrido completo en el Mac, con cada estado |

La revisión lo rompe aparte en cada paso.

## Fuentes

Leídas el 2026-12-25, todas de `www.sii.cl/factura_electronica/factura_mercado/`:
- [E1] [Autenticación automática](https://www.sii.cl/factura_electronica/factura_mercado/autenticacion.pdf), 1.9 · [E2] [Envío automático](https://www.sii.cl/factura_electronica/factura_mercado/envio.pdf), 1.5, 2003 · [E3] [Estado del envío](https://www.sii.cl/factura_electronica/factura_mercado/estado_envio.pdf), 1.10, 2004
- [E4] [Estado de un documento](https://www.sii.cl/factura_electronica/factura_mercado/estado_dte.pdf), 1.10, 2010 · [E5] [Boleta electrónica](https://www.sii.cl/factura_electronica/factura_mercado/Instructivo_Emision_Boleta_Elect.pdf), 2021-10-28 · [E6] [Instructivo técnico](https://www.sii.cl/factura_electronica/factura_mercado/instructivo_emision.pdf), 2021-10-28
