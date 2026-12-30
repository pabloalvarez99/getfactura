# Guía de getfactura

getfactura te ayuda a preparar borradores de factura en tu propio computador. Es gratis, sin cobro por documento.

> **Un borrador no es una factura.** Sirve para ordenar y revisar una venta. No tiene validez tributaria y no llega al SII.

## 1. Abrir

1. Busca **getfactura** en el menú de aplicaciones y ábrelo. Se abre una ventana de terminal y, después, tu navegador.
2. Si el navegador no se abre solo, escribe en él la dirección que muestra esa ventana: `http://127.0.0.1:7373`.
3. Deja la ventana abierta mientras trabajas. Para cerrar getfactura, aprieta Ctrl+C en ella o ciérrala.

También puedes abrirlo desde una terminal: escribe `getfactura --abrir`.

Solo se puede entrar desde este mismo computador.

## 2. Crear tu cuenta

La primera vez, elige un usuario y una clave de 10 caracteres o más, y aprieta **Crear mi cuenta**.

Guarda la clave en un lugar seguro. Si la olvidas, cierra getfactura y escribe en la terminal `getfactura cambiar-clave tu-usuario`. Te pide la clave nueva; al escribirla no se ve. Si te dice que no encuentra `getfactura`, escribe `~/.local/bin/getfactura` en su lugar.

## 3. Crear tu empresa

Aprieta **Crear mi empresa** y escribe el RUT y la razón social. El RUT escríbelo con guion y su último dígito; los puntos se ponen solos. Agrega también el giro, la dirección y la comuna: harán falta para completar un borrador.

## 4. Crear un cliente

Puedes crearlo mientras haces el borrador: no pierdes lo que llevas escrito. También puedes entrar a **Clientes** y apretar **Crear cliente**. Pide los mismos datos que tu empresa.

## 5. Hacer un borrador

1. En **Borradores**, aprieta **Crear borrador** y elige el cliente. Si es nuevo, créalo ahí mismo.
2. Escribe lo que vendes y su precio, **sin IVA**. Para sumar otra cosa, aprieta **Agregar ítem**.
3. Los miles van con punto y los decimales con coma: `1.500` es mil quinientos y `1,5` es uno y medio. En la cantidad, `2.5` también se entiende como dos y medio.
4. Revisa el total y aprieta **Guardar borrador**. Puedes guardarlo incompleto y seguir otro día.

La lista de **Borradores** muestra lo primero que vendiste en cada uno y cuántos ítems más tiene. Para encontrar uno, escribe el cliente, su RUT o cualquier cosa que le vendiste. No importan las mayúsculas ni las tildes. Al buscar algo que vendiste, cada línea muestra el ítem que calzó.

### Muchos de una vez, desde una planilla

1. En **Borradores**, aprieta **Cargar planilla…** y guarda la planilla de ejemplo.
2. Ábrela en Excel, cambia las ventas inventadas por las tuyas y guárdala como «CSV UTF-8». El RUT de cada venta tiene que ser de un cliente que ya creaste.
3. Aprieta **Elegir planilla…**. Si hay errores, corrige el archivo y elígelo otra vez.
4. Revisa los borradores y el total, y confirma. Hasta ahí no se crea nada.

Si te equivocaste, usa **Descartar lo que cargué**. No toca los que ya cambiaste.

## 6. Imprimir

Aprieta **Guardar y ver vista previa** y después **Imprimir**. Cada hoja dice «BORRADOR, sin validez tributaria».

Si no falta nada, puedes usar **Marcar como completo**. Para cambiarlo después, aprieta **Volver a editar**.

## 7. Dónde quedan tus datos

En este computador, en el archivo `getfactura.db` de la carpeta `.local/share/getfactura`, dentro de tu carpeta personal.

No copies ese archivo a mano mientras getfactura está abierto: usa el respaldo.

## 8. Respaldar

Se hace desde una terminal. Si te dice que no encuentra `getfactura`, escribe `~/.local/bin/getfactura` en su lugar.

Hazlo seguido y guarda la copia fuera de este computador, por ejemplo en un pendrive. El respaldo tiene los datos de tus clientes: cuídalo.

- **Respaldar:** en otra terminal, escribe `getfactura respaldar respaldo-2026-12-24.db`. Puedes hacerlo con getfactura abierto. Usa un nombre nuevo cada vez: no reemplaza un archivo que ya existe.
- **Recuperar:** cierra getfactura y escribe `getfactura restaurar respaldo-2026-12-24.db`. Lo que tenías antes no se borra: queda guardado en la misma carpeta, con otro nombre. Después hay que entrar de nuevo, con la clave que usabas cuando hiciste ese respaldo. Si el archivo se dañó, getfactura lo dice y no cambia nada: prueba con otro respaldo. Con una copia que no hizo `respaldar`, solo puede avisarte que revises los datos.
- **Si ves un archivo que termina en `.a-medias`:** es un respaldo que se cortó. No sirve; haz otro.
