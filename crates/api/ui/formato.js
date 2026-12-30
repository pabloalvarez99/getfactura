// Pasa del modo de escribir en Chile (1.500,5) al de la API ("1500.5") y al revés.
// Todo se hace con texto: un monto puede no caber en un Number.

const EJEMPLO = 'Los miles van con punto y los decimales con coma. Ejemplo: 1.500,5';

/** Lee lo que escribió la persona. Devuelve { valor } para la API o { error } para mostrar. Lo dudoso no se adivina. */
export function leerNumero(texto, decimales) {
  const limpio = texto.trim();
  if (limpio === '') return { error: 'Escribe un número.' };
  if (!/^[0-9.,]+$/.test(limpio)) return { error: 'Usa solo números. Ejemplo: 1.500,5' };

  const partes = limpio.split(',');
  if (partes.length > 2) return { error: 'Usa una sola coma, para los decimales.' };
  const [entero, decimal] = partes;
  if (decimal === '') return { error: 'Falta el número después de la coma.' };
  if (entero.includes('.') && !/^[1-9][0-9]{0,2}(\.[0-9]{3})+$/.test(entero)) {
    const parecido = decimal === undefined && /^([0-9]+)\.([0-9]+)$/.exec(entero);
    return { error: parecido ? `¿Quisiste escribir ${parecido[1]},${parecido[2]}? Los decimales van con coma.` : EJEMPLO };
  }
  if (decimal?.includes('.')) return { error: EJEMPLO };

  const enteros = entero.replaceAll('.', '').replace(/^0+(?=[0-9])/, '') || '0';
  const fraccion = (decimal ?? '').replace(/0+$/, '');
  if (fraccion.length > decimales) {
    return { error: decimales === 0 ? 'Escribe un monto sin decimales.' : `Usa hasta ${decimales} decimales.` };
  }
  return { valor: fraccion ? `${enteros}.${fraccion}` : enteros };
}

/** Una cantidad también se entiende con punto, «2.5», cuando no puede separar miles. «1.500» sigue siendo mil quinientos. */
export function leerCantidad(texto, decimales) {
  const [, antes, despues] = /^([0-9]*)\.([0-9]+)$/.exec(texto.trim()) ?? [];
  const esDecimal = despues !== undefined && (despues.length !== 3 || /^0*$/.test(antes));
  return leerNumero(esDecimal ? `${antes},${despues}` : texto, decimales);
}

const COMA_Y_TRES = /^([1-9][0-9]*|[1-9][0-9]{0,2}(?:\.[0-9]{3})+),([0-9]{3})$/;

/** Un monto también puede venir como se escribe en Chile: «$ 150.000» o «150.000.-». */
export function leerMonto(texto, decimales) {
  const limpio = texto.trim().replace(/^\$/, '').replace(/\.-$/, '').trim();
  // «150,000» puede ser 150 o 150 mil, y «1.500,000» también.
  const partes = COMA_Y_TRES.exec(limpio);
  if (partes) {
    const otra = partes[2] === '000' ? '' : ` Si son decimales, escribe ${limpio}0.`;
    return { error: `¿Quisiste escribir ${conMiles(partes[1].replaceAll('.', '') + partes[2])}? Los miles van con punto.${otra}` };
  }
  return leerNumero(limpio, decimales);
}

const conMiles = (entero) => entero.replace(/\B(?=([0-9]{3})+$)/g, '.');

export function mostrarNumero(valor) {
  const [entero, decimal] = valor.split('.');
  return decimal === undefined ? conMiles(entero) : `${conMiles(entero)},${decimal}`;
}

/** Para un campo: como lo entiende `leerMonto`. Con tres decimales justos se agrega un cero. */
export const mostrarMonto = (valor) => mostrarNumero(valor).replace(COMA_Y_TRES, '$&0');

export const mostrarDinero = (valor, moneda) => (moneda === 'CLP' ? '$' : `${moneda} `) + mostrarNumero(valor);

export const mostrarFecha = (fecha) => fecha.split('-').reverse().join('-');

// Se arman una vez: hacerlo en cada una de 500 filas se nota.
const LARGA = new Intl.DateTimeFormat('es-CL', { dateStyle: 'long', timeZone: 'UTC' });
const MOMENTO = new Intl.DateTimeFormat('es-CL', { dateStyle: 'short', timeStyle: 'short' });

/** «24 de diciembre de 2026»: así no se confunde el día con el mes. */
export const mostrarFechaLarga = (fecha) => LARGA.format(new Date(`${fecha}T00:00:00Z`));

export const mostrarMomento = (instante) => MOMENTO.format(new Date(instante));

export function mostrarRut(rut) {
  const [cuerpo, digito] = rut.split('-');
  return `${conMiles(cuerpo)}-${digito}`;
}

/**
 * Pone los puntos y el guion que falten. Lo dudoso queda como se escribió: sin guion, solo se ordena con 8 cifras y el dígito,
 * o con 7 y una K, que solo puede ser el dígito. Si no, no se sabe si lo olvidaron, y saldría el RUT de otra persona.
 * Si es válido lo decide la API.
 */
export function ordenarRut(texto) {
  const junto = texto.replace(/\s/g, '').toUpperCase();
  const partes = /^([1-9][0-9]{0,7}|[1-9][0-9]{0,2}(?:\.[0-9]{3}){1,2})-([0-9K])$/.exec(junto)
    ?? /^([1-9][0-9]{7}|[1-9][0-9]\.[0-9]{3}\.[0-9]{3})([0-9K])$/.exec(junto)
    ?? /^([1-9][0-9]{6}|[1-9]\.[0-9]{3}\.[0-9]{3})(K)$/.exec(junto);
  return partes ? mostrarRut(`${partes[1].replaceAll('.', '')}-${partes[2]}`) : texto;
}

/** La fecha de hoy en este computador, como la pide la API. */
export function hoy(ahora = new Date()) {
  const dos = (numero) => String(numero).padStart(2, '0');
  return `${ahora.getFullYear()}-${dos(ahora.getMonth() + 1)}-${dos(ahora.getDate())}`;
}
