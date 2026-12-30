# Contrato fiscal, tanda A

Se suma al [contrato](./contrato.md), que manda en todo lo que aquí no se nombra. Alcance: **emisión completa con datos, certificados y folios inventados**. Las reglas del SII y sus enlaces están en [sii.md](./sii.md) y en `paridad.md`. Lo que no tiene fuente oficial dice **SIN CONFIRMAR** y vive en un solo lugar del código, para cambiarlo fácil.

## 1. Lo que nunca pasa

1. El programa no se conecta al SII ni a ningún otro lugar. No hay código que lo haga.
2. Un folio no se repite ni se pierde: sale en un documento guardado entero, o sigue disponible. Única excepción: al recuperar un respaldo o cambiar de equipo se saltan folios, y queda anotado cuáles.
3. Un documento guardado no se edita ni se borra. Se corrige con una nota.
4. Un documento inventado no puede parecer real (sección 2).
5. Ningún texto dice «emitida», «enviada» o «aceptada». Se dice «Documento de prueba», «Firmado en este equipo, sin enviar».
6. Las llaves privadas de timbre y firma nunca quedan en texto plano en la base, en un respaldo, en un registro, en un mensaje de error ni en Git, tampoco las inventadas. En Linux la llave que las abre está en un archivo al lado (sección 5): quien copie la carpeta entera las tiene.

## 2. Solo de prueba, por construcción

- **Se emite solo en una base de prueba.** Se decide al crearla y no cambia nunca. Una base normal no tiene certificado, folios ni documentos: sus tablas quedan vacías y la propia base lo impide. Así ningún documento inventado ocupa el folio 1 del negocio ni usa sus clientes.
  - En Linux: `getfactura --prueba`, que usa `getfactura-prueba.db`. En las apps, «Probar documentos», que abre aparte. Todas sus pantallas dicen «PRUEBA».
  - No hay forma de copiar datos de la base normal. La guía dice que se use con datos inventados.
- Cada base de prueba crea su propia **autoridad de prueba**: un par de llaves inventado que hace el papel del SII. Ella firma los CAF de prueba.
- El programa usa un CAF **solo si lo firmó la autoridad de esa base**, y un certificado solo si lo creó él. Ninguna ruta, opción ni pantalla recibe un CAF o un certificado de afuera. El certificado inventado lleva la marca en su nombre.
- **La marca** la pone el crate fiscal, siempre. Quien lo llama no puede quitarla:
  - En el XML: la razón social del emisor empieza con `DOCUMENTO DE PRUEBA - ` y el nombre del primer ítem con `PRUEBA SIN VALIDEZ - `. Los dos quedan firmados, y el segundo va también en el timbre. Lo que no cabe se corta en la razón social y pasa a la descripción adicional en el ítem.
  - En el PDF: `DOCUMENTO DE PRUEBA, SIN VALIDEZ TRIBUTARIA` arriba de cada hoja y cruzado de fondo, también en la copia cedible y en 80 mm. Bajo el timbre dice «Timbre de prueba. No existe en el SII.», y no lo que pide el manual («Timbre electrónico SII», la resolución y «www.sii.cl»).

## 3. Documentos

| Tipo | Nombre | Pide cliente | Precios | Referencia |
|---|---|---|---|---|
| 33 | Factura | sí | netos | no |
| 34 | Factura exenta | sí | exentos | no |
| 39 | Boleta | no | con IVA | no |
| 41 | Boleta exenta | no | exentos | no |
| 56 | Nota de débito | el del documento que corrige | como el documento que corrige | obligatoria |
| 61 | Nota de crédito | el del documento que corrige | como el documento que corrige | obligatoria |

- El tipo se elige; no se adivina. Una 34 o 41 con un ítem afecto se rechaza, y una 33 o 39 con todos exentos también, con el tipo que corresponde en el mensaje.
- Sin cliente, la boleta usa `66.666.666-6`. Su nota de crédito lleva ese mismo RUT y el nombre «Consumidor final»; que el SII lo quiera así es **SIN CONFIRMAR**. Sobre 135 UF la norma pide los datos del comprador: el valor de la UF no lo sabe el programa, así que en esta tanda solo se avisa en la guía.
- Referencia: tipo, folio y fecha de un documento **guardado en esta base y de la misma empresa**, y qué hace: 1 anula, 2 corrige texto, 3 corrige montos.
- **Lo que el esquema exige y hoy no se pide:** código de actividad económica del emisor (de 1 a 4, de 6 cifras); forma de pago en 33 y 34 (contado o crédito, sin valor supuesto: si falta, error); en boletas, el indicador de servicio, 3 (ventas y servicios).
- **Fecha:** ni anterior a la del CAF ni posterior a hoy, según el reloj del equipo; si no, error que lo explica. El orden de los folios no depende del reloj.
- Anular repite los montos del documento. No se puede anular dos veces. La suma de las notas de crédito menos las de débito no supera lo que se corrige. Cuenta la cadena entera: si una nota se anula deja de contar, y si vuelve a valer cuenta otra vez, y nada de eso puede pasar el tope. **La cuenta va por dos partes:** lo afecto con su IVA (`neto + IVA`) y lo exento. Ninguna baja de cero. Neto e IVA van juntos, porque cada nota redondea su propio IVA: con muchas notas chicas, el IVA devuelto puede pasar al cobrado en unos pesos, pero nunca el total de lo afecto. Si el SII pide otra cosa: **SIN CONFIRMAR**.
- **Si se anula la nota que anuló un documento,** el documento vuelve a valer y se dice: «Anulada por la Nota de crédito N° 1, que después se anuló.» No se puede anular otra vez con una nota de anulación; se rebaja por monto, y el error lo explica.
- **Está anulado solo si la nota que lo anuló conserva todo su monto.** Si después se rebajó con una nota de débito por monto, el documento vuelve a deberse por esa parte: se dice «Anulada por la Nota de crédito N° 1, que después se rebajó», cuenta como hecho al avisar que ya salió, y se le pueden hacer notas.
- Un rechazo por el tope dice qué se puede hacer y por cuánto: «Haz una nota de crédito por monto de $ 833».
- Sobre un documento anulado no se hace una nota de débito. Es una regla nuestra; qué dice el SII: **SIN CONFIRMAR**.
- Largos, letras y topes: los del SII, en la tabla de `sii.md`. Se revisan **antes** de tomar un folio, con el campo en el error. Nada se corta en silencio, salvo la razón social marcada (sección 2).
- Letras fuera de ISO-8859-1: error que dice cuál es. No se reemplaza.

### Cálculo

- 33, 34, y las notas 56 y 61 que las corrigen: las fórmulas de la sección 2 del contrato, sin cambios.
- 41, y las notas que la corrigen: la suma de las líneas, sin IVA y sin `MntBruto`.
- Las notas que corrigen una boleta 39 usan la regla de la 39, y el XML marca que los montos son brutos (`MntBruto`).
- 39: los precios llevan IVA. `total = suma de líneas`; en la parte afecta, `neto = redondear(afecto / 1,19)` e `IVA = afecto − neto`. Así el total es siempre el que se cobró.
- **SIN CONFIRMAR:** cómo redondea el SII el IVA (un ejemplo suyo de 2003 corta en vez de redondear) y ese `neto` de la boleta: el formato dice que el IVA es la tasa por el neto, y `afecto − neto` puede diferir en un peso. Las dos reglas quedan en una función cada una, con esta nota.

## 4. Folios

- Un folio es de un **RUT**, no de una empresa de la base. Dos empresas con el mismo RUT no pueden emitir las dos, y el RUT queda fijo desde el primer CAF.
- Un **CAF** es un rango de folios de un tipo, para un RUT. En esta tanda lo crea la autoridad de prueba: hasta 1.000 folios por vez.
- Se usan de menor a mayor. Dos rangos del mismo RUT y tipo no se pueden cruzar.
- **Emitir es una sola transacción** (`BEGIN IMMEDIATE`): validar → tomar el folio siguiente → armar, timbrar y firmar → guardar el documento → confirmar. Si algo falla o se corta la luz, no quedó nada y el folio sigue libre. Nada sale del programa antes de confirmar.
- La base lo impide además por su cuenta: único (`rut_emisor`, `tipo`, `folio`), y disparadores que rechazan editar o borrar un documento, con `recursive_triggers=ON` para que `INSERT OR REPLACE` tampoco pueda.
- La firma ocurre dentro de la transacción y ocupa la base: menos de 50 ms en 95 de cada 100, midiendo 1.000 seguidas, y la peor bajo 500 ms, en el Mac de referencia. La peor depende del disco, y 500 ms es el tope de «guardar» del sello. Si no se cumple, se dice y se rediseña; no se saca la firma de la transacción en silencio.
- **La marca.** Cada emisión, y cada vez que se reanuda, pone en la base una marca nueva de 16 bytes al azar, dentro de la misma transacción. Contar no alcanza: volver a una copia y emitir otra vez da la misma cuenta.
- **El testigo.** Un archivo aparte lleva el número de la base, la marca vigente y la que se prepara, los últimos folios por tipo, y qué archivo es la base: su inodo, sin el número de disco, que en btrfs puede cambiar solo al reiniciar. Se escribe dos veces por emisión: **antes** de confirmar, «preparando A → B», y **después**, «listo B».
- **El testigo se reconoce a sí mismo.** Se escribe siempre en un archivo nuevo, y lleva adentro el inodo y la fecha de creación de ese archivo. Uno viejo copiado encima conserva la fecha del que estaba, así que no calza: pausa. Si el disco no da la fecha de creación, queda solo el inodo, que puede repetirse: la guía lo dice.
- **No basta la marca: los folios también tienen que calzar.** Al abrir se compara, por RUT y tipo, el último folio del testigo con el de la base y con sus documentos. Con «preparando A → B» y la marca A, se admite uno menos solo en el tipo que se emitía. Cualquier otra diferencia es pausa. Así se nota una base vieja a la que SQLite le aplicó un `-wal` más nuevo.
- **La base de prueba se revisa siempre al abrir,** quede o no un `-wal`: 0,04 s con 10.000 documentos. Si está dañada no abre, y pide recuperar un respaldo.
- **Antes de cada emisión** se vuelve a mirar el testigo, por si cambiaron los archivos con el programa abierto.
- **Si queda la llave y faltan la base o el testigo,** la base nueva nace en pausa.
- Vive en una **carpeta** propia, `<base>.testigo/`. Se escribe un archivo nuevo, se hace `fsync` (el completo en Mac e iPhone), se cambia por el anterior y se hace `fsync` de la carpeta. Así un corte deja el viejo o el nuevo, nunca uno a medias.
- **Al reanudar no hay «preparando».** Primero se confirma la base, con la marca nueva y los folios saltados; después el testigo pasa directo a «listo». Si se corta entre medio, vuelve a pausar.
- **Nada sale hasta «listo».** Mientras el testigo diga «preparando», ese documento no se entrega por ninguna ruta, lista, búsqueda ni PDF, y no se emite otro. Si la segunda escritura falla (disco lleno), se responde que no se pudo terminar y que se reintente con la misma clave; el reintento, o abrir de nuevo, la completa primero. Tampoco se arma un respaldo, ni la copia que guarda `restaurar`, sin completarla antes.
- Repetir la misma clave de emisión devuelve el mismo documento, **para siempre**. La misma clave con otros datos es error `clave_repetida`.

### Al abrir: base y testigo

| Testigo | Marca de la base | Qué pasó | Qué se hace |
|---|---|---|---|
| listo A | A | nada | sigue |
| preparando A → B | A | se cortó antes de confirmar; nadie recibió ese documento | sigue; el folio está libre |
| preparando A → B | B | se cortó después de confirmar | escribe «listo B» y sigue |
| cualquier otra cosa, falta, no se lee, o es otro archivo | | base vieja, copiada o de otro equipo | **pausa** |

- La carpeta del testigo queda fuera de las copias: en Mac e iPhone se marca excluida de Time Machine y de la copia del teléfono, y falta al volver.
- Una carpeta copiada **a otro lugar** en el mismo equipo trae la base con otro inodo: la copia pausa y la original sigue. Copiada **encima** de la que está, la base conserva el inodo, y lo nota el testigo. El mensaje de la pausa agrega: «No sigas si la otra copia todavía se usa: repetirían folios.» En Linux lleva además una huella del equipo (`/etc/machine-id`): si no calza, pausa.
- **Lo que no se detecta, y la guía lo dice:** devolver el disco entero a un estado anterior en el mismo equipo (una instantánea). Tampoco copiar la base a mano justo después de un corte, sin abrir el programa. Tampoco que la persona, en pausa, diga un folio menor al que de verdad usó y que ni la base, ni el testigo, ni la base reemplazada conozcan. Tampoco devolver, junto a la base vieja, el mismo archivo antiguo del testigo sin copiarlo: guardado antes como enlace duro y puesto de vuelta con `mv`.

### La pausa

Se puede ver, buscar e imprimir todo; no se emite. «Esta copia puede no tener tus últimos documentos. Dinos el último folio que usaste de cada tipo.» El mínimo aceptado es el mayor entre lo que sabe la base, lo que dice el testigo y, si la base reemplazada todavía se puede leer, lo que dice ella. Si el folio que dice queda más allá del último CAF, el próximo rango parte después de él. Los folios saltados quedan en `folios_perdidos`, con el motivo. Recuperar un respaldo siempre pausa.

**Quién la ve y quién la levanta.** La pausa es de toda la base, pero cada persona ve solo los RUT y folios de sus empresas. Por la ruta reanuda solo quien es `dueno` de **todas** las empresas con folios conocidos. Si no lo es, o si hay folios de un RUT sin empresa, sale `reanudar_en_el_equipo` (403), que no nombra a nadie, y se hace con la orden `getfactura --prueba reanudar`, que solo puede correr quien tiene el archivo de la base. Tener una empresa con el mismo RUT no da derecho a ver ni a saltar los folios de otra: manda la empresa que los pidió, no el RUT.

Entre los folios conocidos van también los tipos que una empresa pidió y aquí no ha usado, con 0: quizá sí los usó en la copia que se perdió. Para reanudar hay que responder **por cada uno**, aunque la respuesta sea 0. Si falta alguno, sale `folios_sin_responder`, que nombra los tipos que faltan de quien pregunta.

**Sin cruces:** un respaldo de prueba no se recupera sobre la base normal, ni al revés; tampoco se abre una normal con `--prueba` ni una de prueba sin él. Error claro, y ningún byte cambia.

## 5. Llaves

- Se guardan en la base cifradas con ChaCha20-Poly1305, con un nonce nuevo al azar en cada cifrado. El tipo, la empresa y el id van como datos asociados, para que no se puedan cambiar de lugar.
- La **llave maestra**, 32 bytes al azar, la entrega quien abre el motor. En Linux: archivo `<base>.llave`, `0600`. En Mac e iPhone: el Llavero, solo en ese equipo, y tiene que estar antes de A5.
- Nunca se pisa una llave que ya está. Si no abre lo de esta base, se dice y no se crea otra encima.
- El respaldo **no** la lleva y lo dice. **En otro equipo** se ve todo y la emisión queda en pausa. Al reanudar se crean llave, autoridad y certificado nuevos; los folios sin usar de antes quedan como perdidos y se piden otros. Los documentos anteriores no cambian y se siguen pudiendo revisar con su autoridad, que queda guardada como no vigente, sin su llave privada.
- En memoria se borran al soltarlas (`zeroize`). `Debug` de esos tipos no muestra nada.

## 6. Estado

Uno solo: `firmado`, «Documento de prueba, firmado en este equipo. Sin enviar». La base no admite otro. Los demás entran cuando exista la conexión, que todavía no está decidida.

«Anulado por la nota N° …» no es un estado: se mira en las referencias.

## 7. Crate nuevo `getfactura_fiscal`

Puro: no usa disco, red, reloj ni azar propio (se le pasan). Depende de `getfactura-domain`.

```rust
pub enum Tipo { Factura, FacturaExenta, Boleta, BoletaExenta, NotaDebito, NotaCredito } // 33, 34, 39, 41, 56, 61
pub struct Emisor { ficha: Ficha, actividades: Vec<u32> }
pub struct Pedido { tipo, fecha, emisor: Emisor, receptor: Option<Ficha>, forma_de_pago: Option<FormaDePago>, items, descuento_global, referencia: Option<Referencia> }

/// Todo lo que se puede revisar sin folio. Devuelve los montos ya calculados.
pub fn preparar(pedido: Pedido) -> Result<Preparado, ErrorValidacion>;
/// Marca, timbra y firma. Solo recibe un Caf ya revisado.
pub fn firmar(preparado: &Preparado, folio: u32, caf: &Caf, certificado: &Certificado, ahora: PrimitiveDateTime, azar: &mut impl CryptoRng) -> Result<Firmado, ErrorFiscal>;
/// `xml` es el documento (`DTE`) solo; el timbre va adentro.
pub struct Firmado { pub xml: Vec<u8>, pub montos: Montos }
/// El sobre que pide el SII: `EnvioDTE` o `EnvioBOLETA`, firmado. Resolución inventada: número 0 y la fecha en
/// que se creó la base. Una boleta solo se puede validar dentro de su sobre.
pub fn sobre(documentos: &[&[u8]], certificado: &Certificado, base_creada: Date, ahora: PrimitiveDateTime, azar: &mut impl CryptoRng) -> Result<Vec<u8>, ErrorFiscal>;
/// Desde el XML guardado, para que siempre salga igual.
pub fn pdf(xml: &[u8], hoja: Hoja, copia: Copia) -> Result<Vec<u8>, ErrorFiscal>;

pub mod prueba { // la autoridad y lo inventado
    pub fn autoridad(azar: &mut impl CryptoRng) -> Autoridad;
    pub fn caf(&Autoridad, empresa, tipo, desde, hasta, fecha, azar) -> CafCifrable;
    pub fn certificado(nombre, rut, azar) -> Certificado;
}
impl Caf { pub fn leer(xml: &[u8], autoridad: &AutoridadPublica) -> Result<Caf, ErrorFiscal>; } // revisa firma, llaves, tipo, rango y empresa
```

**Que el timbre quepa.** El PDF417 en modo binario y nivel 5 admite 1.034 bytes, y en nuestras dos hojas caben 1.028. Por eso las llaves de los folios inventados son de 512 bits, como las del ejemplo oficial `F60T33`; la autoridad y el certificado siguen en 1.024 o más, porque de ellos depende que no entre nada ajeno. Si aun así no cabe, por muchos `&` o comillas, se acortan el cliente y después el primer ítem **solo en el timbre**, por letras enteras y sin tocar la marca. Bajo 40 letras es **SIN CONFIRMAR**. En el documento van completos. La razón social que va dentro del CAF inventado se limita a 160 bytes al crearlo (**SIN CONFIRMAR**), porque el timbre la lleva entera y no se puede acortar después de firmada.

**El timbre en 80 mm cumple la medida.** El módulo mide 7,08 milésimas de pulgada, con 13 columnas; el SII pide 6,7 o más. Se lee desde la imagen del PDF a 203, 300 y 600 puntos por pulgada. A 203 no calza en puntos exactos, así que en una impresora térmica de esas puede salir borroso: **falta probarlo en papel**. El tope del timbre es de 1.028 bytes, también en carta.

Dependencias permitidas, con versión fija en el Cargo.toml raíz: `rsa`, `sha1`, `x509-cert`, `base64`, `zeroize`, `chacha20poly1305`, `pdf-writer`. El PDF417 se escribe aquí: el crate `pdf417` no declara licencia. `rxing` (Apache-2.0), solo en pruebas, para leerlo de vuelta; de ahí sale también la tabla de patrones, con su aviso de licencia. Como un error de esa tabla no lo vería `rxing`, una muestra se lee además con el lector propio de macOS. `rsa` tiene un aviso conocido sobre medir tiempos (RUSTSEC-2023-0071): se firma con cegado y nunca se responde a un tercero por red en esta tanda; se vuelve a mirar en la tanda D.

## 8. Tablas (migración 3)

`base` (una fila: si es de prueba, su número, la marca vigente y si está en pausa), `autoridades_prueba` (una vigente), `certificados`, `cafs` (rut, tipo, desde, hasta, siguiente, xml público, llave cifrada, autoridad), `documentos` (id, empresa, rut_emisor, tipo, folio, fecha, estado, borrador de origen nulo, receptor, montos, clave de emisión única por empresa, hash del pedido, xml, creado_en), `documento_referencias`, `folios_perdidos`. Todas `STRICT`, con FK compuestas por empresa. A `empresas` se le suman sus códigos de actividad.

El contrato general dice que un respaldo se acepta «sin triggers». Cambia a: con **exactamente** los disparadores de su migración. Uno de más, de menos o distinto se rechaza como dañado.

## 9. Rutas (Linux)

| Método y ruta, bajo `/api/v1/empresas/{e}` | Quién |
|---|---|
| `GET /folios` · `POST /folios/prueba` | miembro · `dueno` |
| `POST /certificado/prueba` | `dueno` |
| `GET /actividades` · `PUT /actividades` (de 1 a 4 códigos de 6 cifras) | miembro · `dueno` |
| `POST /documentos` (clave obligatoria) · `GET /documentos` · `GET /documentos/{d}` | `editor`+ · miembro · miembro |
| `GET /documentos/{d}/xml` · `GET /documentos/{d}/pdf?hoja=carta\|80mm&copia=cedible` | miembro |
| `POST /emision/reanudar` | `dueno` |

`GET /folios` dice también si hay pausa, por qué, y el último folio conocido por tipo, solo de esa empresa. Los códigos de actividad se escriben a mano: que un código exista en la lista del SII **no se revisa**, y la pantalla lo dirá. Si faltan al emitir, el error nombra ese campo.

**La fecha** es la de Chile, con el huso del equipo. Si no se puede leer, es error: nunca se supone uno.

**Errores propios:** `base_normal`, `sin_folios`, `folios_de_otra_empresa` (no la nombra), `llave_no_sirve`, `en_pausa`, `reanudar_en_el_equipo`, `folios_sin_responder` (422), `testigo_no_se_lee` (409: hay que devolverle sus permisos o su disco, y nada cambia; sale también con `confirmar: false`), `testigo_no_se_escribe` (409: el documento no se hizo y el folio sigue libre; revisar permisos y espacio de la carpeta), `clave_repetida`, `identificador_con_folios` (409: el RUT de una empresa que ya pidió folios no se cambia), `sin_terminar` (507: no se sabe todavía si quedó; se repite con la misma clave) y `monto_no_calza`, distinto de los errores de un ítem. Ninguno trae una ruta del equipo, una llave ni SQL.

**Reanudar** recibe `{"folios":[{"rut","tipo","folio"}],"confirmar":false}`. Con `false` solo dice qué folios se saltarían; con `true`, reanuda. Se puede agregar un tipo que no salió en la lista, porque la copia puede ser de antes de pedir esos folios. Reanudar sin pausa, o decir un folio menor al conocido, es `folios` (422).

Si el equipo no está en hora de Chile continental (−3 o −4), se avisa al arrancar y en el error de fecha.

El XML y el PDF salen con `documento-de-prueba-` en el nombre del archivo.

## 9 bis. Las apps (A5)

**El puente** gana una función. Lo demás sigue igual que en la sección 12 del contrato:

```c
typedef struct {
    void *contexto;
    // Escribe 32 bytes. 1: la encontró. 0: no hay ninguna. Otro: falló, y no se sabe.
    int (*leer)(void *contexto, uint8_t *llave);
    // 0: quedó guardada. Otro: no. Nunca pisa una que ya está.
    int (*guardar)(void *contexto, const uint8_t *llave);
} GetfacturaLlavero;
Getfactura *getfactura_abrir_prueba(const char *base, const GetfacturaLlavero *llavero, char **error);
```

- Las dos funciones valen hasta `getfactura_cerrar` y pueden llegar desde cualquier hilo. Un llavero nulo, o con una función nula, es `json_invalido`. «Falló» nunca se toma por «no hay»: da `llave_no_sirve` y no crea otra.
- `abrir` no abre una base de prueba, ni `abrir_prueba` una normal: `base_no_disponible`, con el texto que lo explica.
- La llave no pasa por ningún JSON, registro ni error. El puente la pide directo en su lugar final y la borra al soltarla. En la memoria del proceso puede quedar algún rastro: no se promete lo contrario.
- **Al llavero no se le cree:** una llave nueva se vuelve a leer antes de usarla, y si no es la misma, o son 32 ceros, `llave_no_sirve` y no se crea nada.
- El Llavero puede tardar minutos si macOS pide permiso. La base espera, y la pantalla dice que espera eso.
- **Acciones nuevas,** con las mismas formas, reglas y errores que las rutas. En una base normal dan `base_normal`:

| Acción | `datos` | `ok` |
|---|---|---|
| `folios` | `{"empresa_id"}` | lo de `GET /folios` |
| `pedir_folios` | `{"empresa_id","pedido"}` | lo de `POST /folios/prueba` |
| `crear_certificado` | `{"empresa_id"}` | lo de `POST /certificado/prueba` |
| `actividades` · `guardar_actividades` | `{"empresa_id"}` · más `"actividades"` | los códigos |
| `emitir` | `{"empresa_id","documento","clave"}` | el documento |
| `documentos` · `documento` | `{"empresa_id","pagina"}` · `{"empresa_id","documento_id"}` | la lista · el documento |
| `documento_xml` · `documento_pdf` | `{"empresa_id","documento_id"}` · más `"hoja"` y `"cedible"` | `{"nombre","contenido"}`, en base64 |
| `reanudar` | `{"empresa_id","reanudacion"}` | lo de `POST /emision/reanudar` |

- `documento`, `pedido` y `reanudacion` son el cuerpo de la ruta y llegan tal cual. Reintentar `emitir` pide el mismo texto con la misma clave.
- **Dos diferencias con la ruta:** en la app hay una sola cuenta, dueña de todo, y no hay orden aparte. Por eso `folios` muestra los folios conocidos de **todas** las empresas de la base, y `reanudar` funciona como la orden del equipo. Si no, una copia de antes de pedir folios, que no sabe qué empresa los pidió, quedaría en pausa sin salida.
- El huso se lee del sistema, igual en la API y en las apps, sin lanzar otro programa. Si se cambia con el programa abierto, puede no notarse hasta reiniciarlo.
- **Fuera de A5:** recuperar un respaldo de una base de prueba desde la app. Todo ahí es inventado, y la orden de Linux ya lo hace.

**La llave en el Mac y el iPhone:** en el Llavero, solo en ese equipo y sin iCloud, una por base. **SIN CONFIRMAR:** que el Llavero protegido funcione en una app sin firmar; si no, queda el llavero de inicio de sesión, que entra en Time Machine y puede pedir permiso después de cada compilación. Se prueba y se escribe aquí lo que salga. La llave es de una base inventada: no abre nada real.

- **Las pruebas no tocan el Llavero de la persona.** Usan uno en memoria, o un archivo de llavero propio dentro de la carpeta de la prueba.
- La carpeta del testigo se marca para que Time Machine no la copie. Si igual vuelve de un respaldo, pausa.

**La pantalla del Mac:**

- Se entra por el menú, «Probar documentos». Abre otra ventana, con otra base y otro color, y una franja fija: «PRUEBA. Nada de esto vale ni sale de este equipo.» La ventana de siempre no muestra documentos, folios ni certificados.
- Al abrir se prepara sola: empresa inventada, actividad, certificado, folios y un borrador de ejemplo. Dice que todo es inventado. Si algo falla, queda una pantalla con el motivo y «Reintentar», y lo que ya se hizo no se repite.
- **Hacer un documento:** desde un borrador, «Hacer documento de prueba». Se elige el tipo y, en facturas, la forma de pago: no se supone. Antes de hacerlo se ven tipo, cliente y total. **Boleta:** el borrador tiene precios sin IVA y la boleta los lleva con IVA. El motor pasa cada precio, y si el total cambia se ven los dos: «El borrador decía $ X. La boleta queda en $ Y.» Con descuento en pesos no se ofrece boleta, y se dice por qué.
- **Exento:** cada ítem se puede marcar «Sin IVA (exento)», para llegar a la 34 y la 41. Va guardado, sin sumar un paso a quien no lo usa.
- **Anular** lleva una línea con el mismo monto, o dos si hay parte exenta: «Anula factura N° …».
- Después de hecho no se puede editar, y se dice antes.
- El botón queda quieto mientras trabaja, y dos toques hacen un solo documento. Con `sin_terminar`, «No sabemos si quedó. Revisar» repite la misma clave. Nunca se ofrece «hacer otro» ahí.
- **Lista y ficha:** tipo, folio, fecha, cliente, total, y «Firmado en este equipo. Sin enviar.» Botones: ver el PDF, guardar PDF o XML, y hacer una nota que lo corrija o lo anule.
- **En pausa:** se explica qué pasó en una frase, se pide el último folio que la persona vio de cada tipo, se muestra qué folios se saltarían y recién ahí se confirma.
- Nunca aparecen «emitida», «enviada», «aceptada» ni «válida». Todo se puede hacer con teclado, y con la letra grande no se corta nada.

## 10. Orden y pruebas que cierran

| Paso | Qué | Se cierra con |
|---|---|---|
| A1 | `fiscal`: XML de los seis tipos, marca, timbre y firma | `xmllint` contra los esquemas de 2026 y de boletas; `xmlsec1` revisa la firma; `openssl` revisa el timbre; el ejemplo oficial `F60T33` calza |
| A2 | Almacén: llaves, CAF y folios | **Mil emisiones a la vez, desde varios hilos, con cortes en momentos al azar: ningún folio repetido ni perdido, y cada documento entero.** Cada fila de la tabla de la sección 4, con cortes entre cada escritura del testigo y con el disco lleno en la segunda. Un modelo que prueba todas las secuencias cortas de emitir, copiar, volver, reanudar y cortar, también a mitad de reanudar. Base vieja, copiada, de otro equipo, dos empresas con un RUT: pausa o rechazo |
| A3 | Motor y rutas | Ataques entre empresas, roles, repetición y tamaños |
| A4 | PDF417 y PDF | Se lee de vuelta con otro programa; muestras contra el manual del SII; marca en cada hoja |
| A5 | Pantalla en Mac, y después iPhone | Recorrido con toques, y uso del programa real de punta a punta |

Los esquemas del SII se guardan en `crates/fiscal/esquemas/` con su dirección, fecha y huella. `xmllint`, `xmlsec1` y `openssl` son solo de las pruebas; si faltan, la prueba falla y lo dice.

La revisión lo rompe aparte en cada paso.
