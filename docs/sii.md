# Qué pide el SII para facturar de verdad

Documento para decidir la etapa 4. La emisión se programa **solo con datos inventados**; getfactura no se conecta al SII. La recomendación 1 quedó reemplazada por eso.
Todas las fuentes se miraron el **2026-12-23**; están al final, con su fecha de publicación. Lo que no se pudo confirmar en una fuente oficial dice **SIN CONFIRMAR**. Lo que dice **Opinión** es nuestro.

## 1. Resumen para decidir

1. **Recomendación (opinión): no hacer la etapa 4 todavía.** Terminar las etapas 1 a 3 y facturar mientras tanto en el sistema gratuito del SII.
2. Se puede hacer con software propio: la ley lo permite y el camino es público [F1][F2].
3. En plata cuesta poco: el certificado digital es el único pago que encontramos. El costo grande es construir y mantener.
4. La autorización es **por contribuyente**: cada empresa postula, prueba y recibe su propia resolución [F3]. Con dos negocios, el trámite se hace dos veces.
5. Depende del SII: postulación, folios, revisión de cada prueba y resolución. No publica un plazo total que hayamos encontrado.
6. Depende del dueño: certificado, inicio de actividades, no tener pendientes con el SII y guardar todo seis años.
7. Nuestro cálculo calza, salvo tres casos por confirmar: el redondeo del IVA, el descuento que redondea a 0 y el precio 0. Hay que achicar largos, bajar de 100 a 60 ítems y agregar datos que hoy no existen.
8. Las reglas se están moviendo: formato nuevo en febrero, validaciones nuevas en septiembre y más datos de transporte, con plazos en noviembre de 2026, enero y mayo de 2027 (sección 4) [F4][F5][F6].
9. No informar o no entregar documentos tiene multa y clausura de hasta 20 días. Repetirlo tiene además **pena de presidio o relegación** [F7]. No es una función más.
10. Convendría reconsiderar si el negocio factura tanto que copiar a mano al sitio del SII sale más caro que mantener esto.

## 2. Qué necesita el negocio

| Qué | Quién lo da | Costo | Fuente |
|---|---|---|---|
| Inicio de actividades vigente, en primera categoría | SII, por internet | No vimos cobro publicado. **SIN CONFIRMAR** | [F3][F8] |
| Ser contribuyente de IVA, con verificación positiva de actividades | SII | Igual que arriba | [F3][F9] |
| Representante legal y firmantes sin situaciones pendientes con el SII | El dueño | — | [F3] |
| Certificado digital, uno por persona que firma | Empresa acreditada por el SII. La lista oficial nombra 8 | Ver abajo | [F10][F2] |
| Autorización para facturar con software propio | SII, por resolución, después de certificar | Solo el certificado y el software | [F3][F9] |
| Folios (archivo CAF), por tipo de documento | SII, por internet y con certificado | No vimos cobro publicado. **SIN CONFIRMAR** | [F2][F11] |

- **Precio del certificado: SIN CONFIRMAR.** El SII no lo publica. Según resultados de búsqueda de sitios comerciales ([ejemplo](https://granloop.com/blog/certificado-digital-sii)), va de $8.000 a $16.000 más IVA por un año. No lo verificamos con los vendedores.
- **Folios:** el SII puede dar menos de los pedidos [F2]. Los que dan derecho a crédito fiscal **vencen a los seis meses**. Los vencidos se rechazan y hay que anularlos [F11].
- **El CAF trae una llave privada.** Quien la tenga puede timbrar. El SII exige guardarla con acceso restringido [F2].

**La alternativa gratuita.** El SII ofrece su propio sistema. Pide inicio de actividades vigente, primera categoría, certificado y un computador con internet [F12]. No exige certificar un software.

## 3. Certificación: de la prueba al real
Postula el representante legal, con certificado digital [F3]. Después vienen seis pasos en el ambiente de prueba [F3][F13]:

1. **Set de prueba.** El SII entrega datos únicos para cada postulante y hay que enviarle los documentos sin rechazos ni reparos. Plazo: 2 meses desde que se baja el set; si vence, se pide otro.
2. **Simulación.** Un envío que imite la facturación real: de 10 a 100 documentos.
3. **Intercambio.** El SII manda documentos por correo y hay que responder con acuse y con aceptación o rechazo.
4. **Muestras impresas,** con el timbre en código de barras PDF417. La página de postulación dice máximo 20 documentos; el manual de 2009 pide todo el set más 10. Hay que preguntar cuál vale.
5. **Declaración de cumplimiento.** El representante legal declara que hay procedimientos, que el SII puede auditar, para folios, respaldo, envío, intercambio, cuadratura y contingencias.
6. **Autorización.** El SII dicta la resolución y registra a la empresa en el ambiente real.

Seis meses sin actividad en el ambiente de prueba, y hay que postular de nuevo [F13].

**Qué cambia al pasar al real:**
- Los documentos tienen efecto legal desde el período que fija la resolución [F3].
- Se piden folios reales, y cada folio se usa una sola vez [F14].
- El documento impreso lleva número y año de la resolución [F15].
- Un error ya no se borra: se corrige con nota de crédito o de débito [F4][F14].

Quien ya está autorizado y cambia a software propio no postula de nuevo, pero puede usar los sets de prueba [F16].

## 4. Formato y comparación con nuestro contrato

Tipos: **33** factura, **34** factura exenta, **56** nota de débito, **61** nota de crédito [F4]. El documento es un XML con folio, timbre electrónico y firma [F2]. La versión vigente del formato es la 2.5, de febrero de 2026.

### Cálculo

| Tema | SII | Nosotros | ¿Calza? |
|---|---|---|---|
| Línea | precio × cantidad − descuento + recargo [F4] | igual, sin recargos | Sí |
| Montos en pesos | enteros, hasta 18 dígitos [F17] | CLP sin decimales | Sí. Con 60 ítems caben; con 100 al máximo, no |
| Neto y exento | suma de líneas menos descuentos globales, por separado [F4] | igual, por grupo | Sí |
| IVA | neto × tasa, sobre el total [F4] | igual, sobre la base del grupo | Sí |
| **Redondeo del IVA** | el formato no dice cómo redondear | la mitad se aleja del cero | **SIN CONFIRMAR.** Se resuelve con el set de prueba |
| Descuento global con líneas afectas y exentas | una línea de descuento para cada grupo [F4] | un solo porcentaje, calculado por grupo | Sí, se escribe como dos líneas |
| Descuento de línea en porcentaje | debe ir también el monto [F4]; el esquema no admite 0 [F17] | puede redondearse a 0 | Falta decidir ese caso |

El formato dice que un IVA que no cuadra no se rechaza, sino que se corrige con nota [F4]. La resolución de septiembre de 2026 define los estados «aceptado con reparos» (por ejemplo, por decimales que no cuadran) y «rechazado», que ya se usaban [F3], y anuncia más validaciones por fases [F5]. No hay que confiar en la tolerancia.

### Límites

Los del SII salen del formato 2.5 [F4]; el mínimo del precio, del esquema [F17].

| Dato | SII | Nosotros | Cambio |
|---|---|---|---|
| Ítems | 1 a 60, y que quepan en una hoja | 0 a 100 | Bajar a 60 |
| Cantidad | 12 enteros, 6 decimales | 6 enteros, 4 decimales | Ninguno |
| Precio | 12 enteros, 6 decimales; si se informa, mayor que 0 | 10 enteros, 4 decimales; acepta 0 | Definir qué se informa con precio 0 |
| Porcentaje | 2 decimales | 2 decimales | Ninguno |
| Descripción | nombre de 80, más descripción adicional de 1000 | 200 en un campo | Repartir en dos campos |
| Razón social | 100 | 100 | Ninguno |
| Giro | 80 emisor, 40 cliente | 100 | Achicar |
| Dirección | 60 emisor, 70 cliente | 100 | Achicar |
| Comuna | 20 | 100 | Achicar |
| Correo | 80 | 100 | Achicar |
| Teléfono del emisor | 20 | 30 | Achicar |
| RUT | cuerpo entre 100.000 y 99 millones | de 1 a 8 dígitos | Subir el mínimo |
| Fecha | 2003-04-01 a 2050-12-31 | sin límite | Agregar el rango |
| Letras | ISO-8859-1 [F2] | cualquiera, con emojis | Rechazar o reemplazar |

El nombre del ítem debe ser claro, en castellano y sin abreviaturas confusas. Si pasa de 80 caracteres, sigue en la descripción adicional [F18].

### Lo que no tenemos

- Código de actividad económica del emisor, forma de pago y tipo de venta [F4].
- Tipo de documento. Si todos los ítems son exentos, debe ser 34 y no 33 [F4].
- **Notas 56 y 61.** Son documentos nuevos. Deben nombrar el documento que corrigen y decir si lo anulan, corrigen un texto o corrigen montos [F4].
- Datos de transporte si la factura acompaña mercadería: origen, destino, chofer, transportista y patente. No se exigen si el comprador la retira en el local [F6]. **Las dos fuentes de F6 no dicen lo mismo sobre el plazo:**
  - Resolución 144: rige desde el **1 de noviembre de 2026**. Solo aplaza al 1 de mayo de 2027 la guía tercerizada y la integración entre sistemas (N° 18). Si falta un dato, el documento debe decirlo.
  - Aviso del SII: desde noviembre, solo quien ya tenga los datos. El plazo para adaptar los sistemas es el **1 de mayo de 2027**, también si falta información.
  - Ambas: hasta el **31 de enero de 2027** hay que informar al SII el modelo de transporte. Si no se informa, queda como autogestionado (N° 16). Corre aunque no se use getfactura.
- Folios, timbre, firma, envío, estados del SII e impresión oficial con copia «CEDIBLE» [F2][F15].

## 5. Lo que sigue después de facturar

| Obligación | Plazo o regla | Fuente |
|---|---|---|
| Enviar al SII | **Antes** de mover la mercadería y de enviar o entregar el documento al cliente | [F14] |
| Entregar al cliente | XML si recibe documentos electrónicos; impreso si no | [F14] |
| Recibir | Quien emite también debe recibir documentos y responder con acuse | [F14][F2] |
| Aceptación o reclamo del cliente | 8 días corridos. Sin reclamo, queda aceptada sin vuelta atrás | [F19][F20] |
| Pago | Máximo 30 días corridos desde que se recibe, salvo acuerdos especiales | [F19] |
| Fecha de la factura | En bienes, al entregarlos. En servicios, en el período en que se pagan | [F21] |
| Anular | Con nota de crédito, en el mismo período tributario o el siguiente | [F14] |
| Registro de Compras y Ventas | Lo arma el SII. El negocio lo completa antes de declarar el F29 | [F22] |
| Conservar | El XML, **seis años** | [F23][F21] |
| Mostrar al SII | De inmediato los del período y los dos anteriores; 10 días hábiles los demás | [F14] |

No informar o no entregar documentos se multa con 50 % a 500 % de la operación, con un mínimo de 2 UTM y un máximo de 40 UTA, más clausura de hasta 20 días. Durante la clausura tampoco se permite emitir. **Si se repite, se suma presidio o relegación menor en su grado máximo:** basta con dos infracciones separadas por tres años o menos [F7].

## 6. Riesgos y dudas abiertas (opinión)
- **Mantenerlo es para siempre.** Un cambio del SII puede impedir facturar hasta que alguien actualice el programa.
- **Un solo computador.** Hoy el programa es local. Si se pierde el disco, se pierden folios, llaves y documentos: habría que tener respaldo cifrado fuera del equipo.
- **Folio repetido o perdido.** Restaurar un respaldo viejo podría usar un folio dos veces. Hay que resolverlo antes de escribir código.
- **Sin internet no se envía.** Solo vimos una excepción: mercadería en tránsito sin cobertura [F6].
- **Datos delicados.** Con el certificado y su clave, otra persona puede firmar por el dueño.

Dudas para el SII o el contador:
1. ¿Cómo se redondea el IVA y cuánta diferencia se tolera?
2. Si el mismo programa lo usan varias empresas, ¿cada una repite toda la certificación? Lo publicado apunta a que sí.
3. ¿Cuánto demora hoy la autorización completa? El manual disponible es de 2009.
4. ¿Cuántas muestras impresas se piden hoy?
5. ¿Qué esquema XML rige? El que pudimos leer es de 2011 y no trae los campos de 2026.
6. ¿El negocio despacha mercadería con la factura? Si es así, ¿qué plazo vale para los datos de transporte: el de la resolución o el del aviso?

## Fuentes

- [F1] SII, [ley de factura electrónica, preguntas](https://www.sii.cl/servicios_online/1039-ley_fe_20727-1182.html), sin fecha · [F2] SII, [instructivo técnico](https://www.sii.cl/factura_electronica/factura_mercado/instructivo_emision.pdf), 2021-10-28 · [F3] SII, [requisitos y pasos de postulación](https://maullin.sii.cl/cvc/dte/pe_condiciones.html), sin fecha
- [F4] SII, [formato de documentos 2.5](https://www.sii.cl/factura_electronica/factura_mercado/formato_dte_202602.pdf), 2026-02 · [F5] SII, [Resolución 121](https://www.sii.cl/normativa_legislacion/resoluciones/2026/reso121.pdf), 2026-09-04 · [F6] SII, [Resolución 144](https://www.sii.cl/normativa_legislacion/resoluciones/2026/reso144.pdf), 2026-10-23, y [aviso de plazos](https://www.sii.cl/noticias/2026/291026noti01aav.htm), 2026-10-29
- [F7] BCN, [Código Tributario, art. 97 N° 10](https://www.bcn.cl/leychile/navegar?idNorma=6374) · [F8] ChileAtiende, [inicio de actividades](https://www.chileatiende.gob.cl/fichas/3025-inicio-de-actividades-persona-natural) · [F9] ChileAtiende, [inscripción en facturación electrónica](https://www.chileatiende.gob.cl/fichas/3007-inscripcion-de-un-sistema-de-facturacion-electronica)
- [F10] SII, [certificados autorizados](https://www.sii.cl/preguntas_frecuentes/factura_electronica/001_003_0539.htm), 2025-04-24 · [F11] SII, [Resolución 58](https://www.sii.cl/documentos/resoluciones/2017/reso58.pdf), 2017-07-05, y [vigencia de folios](https://www.sii.cl/preguntas_frecuentes/factura_electronica/001_003_6968.htm), 2025-05-20 · [F12] SII, [requisitos del sistema gratuito](https://www.sii.cl/preguntas_frecuentes/factura_electronica/001_003_3532.htm), 2025-06-25
- [F13] SII, [manual de certificación](https://www.sii.cl/servicios_online/docs/manual_certificacion.pdf), 2009-02-02, y [proceso](https://www.sii.cl/factura_electronica/factura_mercado/proceso_certificacion.htm), sin fecha · [F14] SII, [Resolución 45](https://www.sii.cl/documentos/resoluciones/2003/reso45.htm), 2003-09-01 · [F15] SII, [manual de muestras impresas](https://www.sii.cl/factura_electronica/manual_muestras_impresas.pdf), 2013-12
- [F16] SII, [cambio a software propio](https://www.sii.cl/preguntas_frecuentes/factura_electronica/001_003_6529.htm), 2025-02-28 · [F17] SII, [esquema XML](https://www.sii.cl/factura_electronica/schema_dte.zip), archivos de 2011; puede no ser el vigente · [F18] SII, [Resolución 36](https://www.sii.cl/normativa_legislacion/resoluciones/2024/reso36.pdf), 2024-03-15
- [F19] BCN, [Ley 19.983, arts. 2 a 4](https://www.bcn.cl/leychile/navegar?idNorma=233421) · [F20] SII, [guía de aceptación o reclamo](https://www.sii.cl/servicios_online/guia_aceptacion_reclamo_dte_2.pdf) · [F21] BCN, [Ley del IVA, arts. 55 y 58](https://www.bcn.cl/leychile/navegar?idNorma=6369)
- [F22] SII, [Resolución 61](https://www.sii.cl/normativa_legislacion/resoluciones/2017/reso61.pdf), 2017-07-12 · [F23] SII, [cuánto tiempo guardar](https://www.sii.cl/preguntas_frecuentes/factura_electronica/001_003_2356.htm), 2025-06-25
