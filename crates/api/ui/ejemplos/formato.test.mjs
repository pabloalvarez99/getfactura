// Pruebas de formato.js. Se corren con: node --test crates/api/ui/ejemplos/
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { hoy, leerCantidad, leerMonto, leerNumero, mostrarDinero, mostrarFecha, mostrarFechaLarga, mostrarMonto, mostrarNumero, mostrarRut, ordenarRut } from '../formato.js';

const sirve = (texto, valor, decimales = 4) =>
  assert.deepEqual(leerNumero(texto, decimales), { valor }, `«${texto}»`);
const falla = (texto, patron, decimales = 4, leer = leerNumero) => {
  const { valor, error } = leer(texto, decimales);
  assert.equal(valor, undefined, `«${texto}» no debe dar un valor`);
  assert.match(error, patron, `«${texto}»`);
};

test('el comerciante escribe con puntos de miles y coma decimal', () => {
  sirve('1.500,5', '1500.5');
  sirve('1500,5', '1500.5');
  sirve('1500', '1500');
  sirve('1.234.567', '1234567');
  sirve('0,5', '0.5');
  sirve(',5', '0.5');
  sirve('0', '0');
  sirve('  3 ', '3');
});

test('1.500 es mil quinientos, y 1,500 es uno y medio', () => {
  sirve('1.500', '1500');
  sirve('1,500', '1.5');
});

test('un punto que no separa miles no se adivina: se pregunta', () => {
  falla('1.5', /1,5/);
  falla('1500.5', /1500,5/);
  falla('0.500', /0,500/);
  falla('1.50', /1,50/);
  falla('1.5000', /1,5000/);
  falla('12.34.567', /miles/);
  falla('1.500.5', /miles/);
  falla('1,500.5', /miles/);
  falla('.500', /miles|coma/);
});

test('una cantidad con punto se entiende cuando no hay duda: igual que en el Mac y el iPhone', () => {
  for (const [texto, valor] of [['2.5', '2.5'], ['.5', '0.5'], ['0.500', '0.5'], ['1500.5', '1500.5'], ['1.50', '1.5'], [' 2.5 ', '2.5'],
    ['1.500', '1500'], ['12.345.678', '12345678'], ['1,500', '1.5'], ['2,5', '2.5'], ['3', '3']]) {
    assert.deepEqual(leerCantidad(texto, 4), { valor }, `«${texto}»`);
  }
  for (const texto of ['1234.500', '1.500.5', '1,500.5', '2.', '.', '1.23456', '1.2.3', '', '$1']) {
    assert.ok(leerCantidad(texto, 4).error, `«${texto}» se pregunta`);
  }
});

test('un monto se entiende como se escribe en Chile', () => {
  for (const texto of ['150.000', '$150.000', '$ 150.000', '150.000.-', '$150.000.-', '$ 150.000 .-', '150000.-',
    ' $ 150.000 ', '\u00a0$\u00a0150.000\u00a0', '\t$150.000.-\n']) {
    assert.deepEqual(leerMonto(texto, 4), { valor: '150000' }, `«${texto}»`);
  }
  assert.deepEqual(leerMonto('$1.500,5', 4), { valor: '1500.5' });
});

test('en un monto, lo dudoso se sigue preguntando', () => {
  falla('$1.5', /1,5/, 4, leerMonto);
  falla('150.00.-', /150,00/, 4, leerMonto);
  falla('$', /Escribe/, 4, leerMonto);
  falla('.-', /Escribe/, 4, leerMonto);
  for (const texto of ['$$150', '150$', '-$150', '$-150', '150-', '150.000.-.-', '150 000', 'US$150', '150.000 pesos']) {
    falla(texto, /solo números/, 4, leerMonto);
  }
});

test('en un monto, coma y tres cifras pueden ser miles: se pregunta', () => {
  falla('150,000', /¿Quisiste escribir 150\.000\?/, 4, leerMonto);
  falla('$ 150,000.-', /¿Quisiste escribir 150\.000\?/, 4, leerMonto);
  falla('1,250', /1\.250.*1,2500/, 4, leerMonto);
  falla('1500,000', /1\.500\.000/, 4, leerMonto);
  falla('10,500', /10\.500/, 0, leerMonto);
  // También con puntos antes.
  falla('1.500,000', /¿Quisiste escribir 1\.500\.000\?/, 4, leerMonto);
  falla('150.000,000', /¿Quisiste escribir 150\.000\.000\?/, 4, leerMonto);
  falla('$1.500,125', /1\.500\.125.*1\.500,1250/, 4, leerMonto);
  falla('12.34,567', /Los miles van con punto y los decimales con coma/, 4, leerMonto);
  for (const [texto, valor] of [['1.500,1250', '1500.125'], ['1.500,00', '1500'], ['0,000', '0'], ['0,125', '0.125'], [',125', '0.125'], ['1,2500', '1.25'], ['1,25', '1.25'], ['1,5', '1.5']]) {
    assert.deepEqual(leerMonto(texto, 4), { valor }, `«${texto}»`);
  }
  // 1,250 kilos es normal.
  sirve('1,250', '1.25');
});

test('un monto guardado se muestra de modo que se vuelve a leer igual', () => {
  for (const valor of ['150.125', '1.125', '0.125', '1500.125', '1234567.125', '150.1255', '150.12', '150', '150000', '0']) {
    assert.deepEqual(leerMonto(mostrarMonto(valor), 4), { valor });
  }
  assert.equal(mostrarMonto('150.125'), '150,1250');
  assert.equal(mostrarMonto('1500.125'), '1.500,1250');
});

test('en una cantidad, el $ no va', () => {
  falla('$3', /solo números/);
  falla('3.-', /solo números/);
});

test('lo que no es un número se rechaza', () => {
  falla('', /Escribe/);
  falla('   ', /Escribe/);
  falla('abc', /solo números/);
  falla('-5', /solo números/);
  falla('1e3', /solo números/);
  falla('1 500', /solo números/);
  falla('٣', /solo números/);
  falla('1,2,3', /una sola coma/);
  falla('5,', /después de la coma/);
  falla(',', /después de la coma/);
  falla('.', /miles|coma/);
});

test('los decimales de más son un error, nunca un recorte', () => {
  sirve('1,2345', '1.2345');
  falla('1,23456', /4 decimales/);
  falla('10,555', /2 decimales/, 2);
  falla('100,5', /sin decimales/, 0);
  sirve('100', '100', 0);
});

test('ceros sobrantes: el valor es el mismo', () => {
  sirve('007', '7');
  sirve('3,00', '3');
  sirve('1,50', '1.5');
  sirve('100,0', '100', 0);
});

test('los números grandes no pierden dígitos', () => {
  sirve('9.999.999.999,9999', '9999999999.9999');
  assert.equal(mostrarNumero('9999999999989999.0001'), '9.999.999.999.989.999,0001');
});

test('mostrar y volver a leer da lo mismo', () => {
  for (const valor of ['0', '0.5', '7', '999', '1000', '1500.5', '999999.9999', '9999999999.9999']) {
    sirve(mostrarNumero(valor), valor);
  }
});

test('dinero, fecha y RUT', () => {
  assert.equal(mostrarNumero('1500.5'), '1.500,5');
  assert.equal(mostrarDinero('67807', 'CLP'), '$67.807');
  assert.equal(mostrarDinero('0', 'CLP'), '$0');
  assert.equal(mostrarDinero('1500.50', 'USD'), 'USD 1.500,50');
  assert.equal(mostrarFecha('2026-12-23'), '23-12-2026');
  assert.equal(mostrarRut('11111111-1'), '11.111.111-1');
  assert.equal(mostrarRut('1-9'), '1-9');
  assert.equal(mostrarRut('1000005-K'), '1.000.005-K');
});

test('hoy usa el día del computador, no el de Londres', () => {
  assert.equal(hoy(new Date(2026, 11, 3, 23, 59)), '2026-12-03');
  assert.equal(hoy(new Date(2026, 0, 9, 0, 1)), '2026-01-09');
});

test('RUT: se ordena si no hay duda; sin guion, con 8 cifras y el dígito, o con 7 y una K', () => {
  for (const texto of ['11.111.111-1', '11111111-1', '111111111', ' 11 111 111 1 ', '11.111.1111']) assert.equal(ordenarRut(texto), '11.111.111-1', texto);
  for (const texto of ['22222229k', '22222229-k', '22.222.229K']) assert.equal(ordenarRut(texto), '22.222.229-K', texto);
  for (const texto of ['1000005-k', '1000005k', '1.000.005K', ' 1 000 005 k ']) assert.equal(ordenarRut(texto), '1.000.005-K', texto);
  // Al que olvida el dígito no se le arma el RUT de otro.
  for (const texto of ['18.914.093', '18914093', '18 914 093', '1.891.4093', '100000K', '1.00.0005K', 'K', '189.140.932', '1.8914.0932', '18.914.09-3',
    '', 'abc', '11-11-1', '1234567890', '012345678', '1.234,5']) assert.equal(ordenarRut(texto), texto);
});

test('la fecha larga dice el mes con letras, y es el mismo día en cualquier zona', () => {
  assert.equal(mostrarFechaLarga('2026-03-04'), '4 de marzo de 2026');
  assert.equal(mostrarFechaLarga('2026-12-31'), '31 de diciembre de 2026');
});
