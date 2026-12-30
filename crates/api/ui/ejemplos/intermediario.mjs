// Intermediario de prueba: se pone entre el navegador y el programa para anotar lo que pasa
// y provocar demoras y cortes. Sirve igual para el servidor de ejemplo y para el programa real.
import http from 'node:http';
import { setTimeout as dormir } from 'node:timers/promises';

const FALLAS = {
  error: [500, 'error_interno', 'Algo falló por dentro.'],
  sin_espacio: [507, 'sin_espacio', 'No queda espacio en el disco. Libera espacio y vuelve a intentarlo. Lo último no quedó guardado.'],
};

/**
 * Cada falla se usa una vez: { metodo, ruta (expresión regular), accion, ... }.
 *   demora          espera `segundos` y sigue
 *   retener         no entrega la respuesta hasta llamar a `liberar()`
 *   cortar_antes    corta sin que el programa se entere
 *   cortar_despues  el programa responde, pero la respuesta no llega
 *   error           contesta 500 sin pasar por el programa
 *   sin_espacio     contesta 507, como con el disco lleno, sin pasar por el programa
 */
export async function abrirIntermediario(destino) {
  let { hostname, port, host } = new URL(destino);
  const fallas = [];
  const registro = [];
  let liberar = null;

  const pasar = (pedido, cuerpo) => new Promise((resolver, rechazar) => {
    // Para el programa, la página viene de su propia dirección. Un Origin ajeno pasa tal cual.
    const headers = { ...pedido.headers, host, connection: 'close' };
    if (headers.origin === `http://${pedido.headers.host}`) headers.origin = `http://${host}`;
    const salida = http.request({ hostname, port, method: pedido.method, path: pedido.url, headers }, async (respuesta) => {
      try {
        resolver({ estado: respuesta.statusCode, encabezados: respuesta.headers, cuerpo: Buffer.concat(await respuesta.toArray()) });
      } catch (error) {
        rechazar(error);
      }
    });
    salida.on('error', rechazar);
    salida.end(cuerpo);
  });

  /** El programa se abrió de nuevo en otro puerto; para la página sigue siendo la misma dirección. */
  const apuntar = (nuevo) => { ({ hostname, port, host } = new URL(nuevo)); };

  const servidor = http.createServer(async (pedido, respuesta) => {
    try {
      const cuerpo = Buffer.concat(await pedido.toArray());
      const ruta = pedido.url.split('?')[0];
      const anotado = { metodo: pedido.method, ruta, clave: pedido.headers['idempotency-key'],
        cuerpo: /\/(inicio|sesion|miembros)$/.test(ruta) ? '(oculto)' : cuerpo.toString() };
      if (ruta.startsWith('/api/')) registro.push(anotado);
      const lugar = fallas.findIndex((falla) => falla.metodo === pedido.method && new RegExp(falla.ruta).test(ruta));
      const falla = lugar < 0 ? {} : fallas.splice(lugar, 1)[0];

      if (falla.accion === 'cortar_antes') return pedido.socket.destroy();
      if (falla.accion === 'demora') await dormir(falla.segundos * 1000);
      const [estado, code, message] = FALLAS[falla.accion] ?? [];
      const contestado = estado
        ? { estado, encabezados: { 'content-type': 'application/json' }, cuerpo: Buffer.from(JSON.stringify({ error: { code, message } })) }
        : await pasar(pedido, cuerpo);
      if (falla.accion === 'cortar_despues') return pedido.socket.destroy();
      if (falla.accion === 'retener') await new Promise((resolver) => { liberar = resolver; });

      if (contestado.estado >= 400 && ruta.startsWith('/api/')) anotado.error = JSON.parse(contestado.cuerpo).error;
      const { 'transfer-encoding': _, ...encabezados } = contestado.encabezados;
      // Sin conexiones reutilizadas: en ellas el navegador repite solo un pedido cortado y taparía la falla.
      respuesta.writeHead(contestado.estado, { ...encabezados, connection: 'close' });
      respuesta.end(contestado.cuerpo);
    } catch {
      pedido.socket.destroy();
    }
  });
  /** Entrega lo retenido. Dice si había algo. */
  const soltar = () => {
    const habia = liberar !== null;
    liberar?.();
    liberar = null;
    return habia;
  };
  await new Promise((resolver) => servidor.listen(0, '127.0.0.1', resolver));
  return { base: `http://127.0.0.1:${servidor.address().port}`, fallas, registro, apuntar, liberar: soltar, cerrar: () => servidor.close() };
}
