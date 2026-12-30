// Habla con la API. Todo lo que sale mal llega como ErrorApi.

const ESPERA_MAXIMA = 30_000;

export class ErrorApi extends Error {
  constructor(code, mensaje, estado = 0) {
    super(mensaje);
    this.code = code;
    // No se sabe si el servidor alcanzó a guardar: hay que repetir con la misma clave.
    this.incierto = estado === 0 || estado === 401 || estado >= 500;
  }
}

export async function pedir(metodo, ruta, { cuerpo, clave, comoArchivo } = {}) {
  const encabezados = {};
  if (cuerpo !== undefined) encabezados['Content-Type'] = 'application/json';
  if (clave) encabezados['Idempotency-Key'] = clave;

  let respuesta;
  let datos = null;
  try {
    respuesta = await fetch(`/api/v1${ruta}`, {
      method: metodo,
      headers: encabezados,
      body: cuerpo === undefined ? undefined : JSON.stringify(cuerpo),
      signal: AbortSignal.timeout(ESPERA_MAXIMA),
    });
    if (comoArchivo && respuesta.ok) return { archivo: await respuesta.blob(), encabezados: respuesta.headers };
    const texto = await respuesta.text();
    if (texto) datos = JSON.parse(texto);
  } catch {
    throw new ErrorApi('sin_respuesta', 'getfactura no respondió. Revisa que el programa siga abierto y vuelve a intentar.');
  }
  if (!respuesta.ok) {
    throw new ErrorApi(datos?.error?.code, datos?.error?.message ?? 'Algo salió mal. Vuelve a intentar.', respuesta.status);
  }
  return datos;
}
