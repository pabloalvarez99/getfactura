// Levanta el programa que se va a probar, vacío o con datos inventados.
// Con GETFACTURA_BIN=<ruta> es el programa real, siempre con --puerto 0 y una carpeta temporal. Sin ella, servidor.py.
//
// Para mirar la pantalla a mano:   node crates/api/ui/ejemplos/programa.mjs [--vacio]
// Cuentas con datos: ana (dueña), beto (editor) y caro (solo lectura).
import { spawn } from 'node:child_process';
import { cpSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

export const CLAVE = 'clave de ejemplo';
// Ni el programa ni el navegador ven las carpetas reales de la persona: todo lo que se abre de aquí en adelante hereda esto.
const HOGAR = mkdtempSync(join(tmpdir(), 'getfactura-hogar-'));
process.on('exit', () => rmSync(HOGAR, { recursive: true, force: true }));
process.env.HOME = HOGAR;
for (const nombre of ['XDG_DATA_HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME']) delete process.env[nombre];

if (process.env.GETFACTURA_BIN === '') throw new Error('GETFACTURA_BIN está vacía. Pon la ruta del programa, o quítala para usar el servidor de ejemplo.');
export const BINARIO = process.env.GETFACTURA_BIN && resolve(process.env.GETFACTURA_BIN);
const abiertos = [];
const carpetas = [];
let modelo; // carpeta del programa real ya sembrada: se copia para cada caso

const carpetaTemporal = () => {
  const carpeta = mkdtempSync(join(tmpdir(), 'getfactura-datos-'));
  carpetas.push(carpeta);
  return carpeta;
};

async function lanzar(carpeta) {
  const proceso = BINARIO
    ? spawn(BINARIO, ['--puerto', '0', '--datos', carpeta], { stdio: ['ignore', 'pipe', 'pipe'] })
    : spawn('python3', ['-B', join(import.meta.dirname, 'servidor.py'), '--puerto', '0'], { stdio: ['ignore', 'pipe', 'pipe'] });
  const fin = new Promise((resolver) => { proceso.on('exit', resolver); proceso.on('error', resolver); });
  const cerrar = () => { proceso.kill(); return fin; };
  abiertos.push(cerrar);
  const base = await new Promise((resolver, rechazar) => {
    let escrito = '';
    const leer = (dato) => {
      escrito += dato;
      const hallada = /http:\/\/127\.0\.0\.1:\d+/.exec(escrito);
      if (hallada) resolver(hallada[0]);
    };
    proceso.stdout.on('data', leer);
    proceso.stderr.on('data', (dato) => { escrito += dato; });
    fin.then((motivo) => rechazar(new Error(`${BINARIO ?? 'servidor.py'} no partió: ${motivo?.message ?? motivo}. ${escrito}`)));
  });
  return { base, cerrar };
}

export async function levantar({ datos = false } = {}) {
  if (!BINARIO) {
    const programa = await lanzar();
    if (datos) await sembrar(programa.base);
    return programa;
  }
  const carpeta = carpetaTemporal();
  if (datos) {
    modelo ??= (async () => {
      const molde = carpetaTemporal();
      const programa = await lanzar(molde);
      await sembrar(programa.base);
      await programa.cerrar();
      return molde;
    })();
    cpSync(await modelo, carpeta, { recursive: true });
  }
  return { ...await lanzar(carpeta), reabrir: () => lanzar(carpeta) };
}

export async function cerrarTodo() {
  await Promise.all(abiertos.map((cerrar) => cerrar()));
  carpetas.forEach((carpeta) => rmSync(carpeta, { recursive: true, force: true }));
}

function conDigito(cuerpo) {
  const suma = [...String(cuerpo)].reverse().reduce((total, c, i) => total + Number(c) * (2 + (i % 6)), 0);
  return `${cuerpo}-${'0123456789K0'[11 - (suma % 11)]}`;
}

/** Todo entra por la API, como lo haría una persona. */
async function sembrar(base) {
  let galleta;
  const pedir = async (metodo, ruta, cuerpo) => {
    const respuesta = await fetch(`${base}/api/v1${ruta}`, {
      method: metodo, body: JSON.stringify(cuerpo),
      headers: { Origin: base, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID(), ...(galleta && { Cookie: galleta }) },
    });
    if (!respuesta.ok) throw new Error(`No se pudo sembrar: ${metodo} ${ruta} → ${respuesta.status} ${await respuesta.text()}`);
    galleta ??= respuesta.headers.get('set-cookie').split(';')[0];
    return respuesta.json();
  };
  await pedir('POST', '/inicio', { usuario: 'ana', clave: CLAVE });
  const lugar = { actividad: 'Panadería', direccion: 'Calle Inventada 123', localidad: 'Ñuñoa', correo: '', telefono: '' };
  const { id } = await pedir('POST', '/empresas', { pais: 'CL', identificador: conDigito(11111111), nombre: 'Panadería Ejemplo SpA', ...lugar });
  await pedir('POST', '/empresas', { pais: 'CL', identificador: conDigito(33333333), nombre: 'Empresa Sin Datos', actividad: '', direccion: '', localidad: '', correo: '', telefono: '' });
  for (const [usuario, rol] of [['beto', 'editor'], ['caro', 'lector']]) await pedir('POST', `/empresas/${id}/miembros`, { usuario, clave: CLAVE, rol });

  const numerados = Array.from({ length: 60 }, (_, n) => `Cliente inventado ${String(n + 1).padStart(2, '0')}`);
  const nombres = ['Almacén Inventado Ltda.', '<img src=x onerror=alert(1)>', 'X'.repeat(100), 'Cliente sin dirección', ...numerados];
  const clientes = {};
  await Promise.all(nombres.map(async (nombre, n) => {
    clientes[nombre] = await pedir('POST', `/empresas/${id}/clientes`, { identificador: conDigito(22222222 + n), nombre, ...lugar });
  }));

  const harina = { descripcion: 'Harina 25 kg', cantidad: '3', precio_unitario: '15990', descuento: { tipo: 'porcentaje', valor: '10' }, impuesto: 'iva' };
  const servicio = { descripcion: 'Servicio exento', cantidad: '1', precio_unitario: '20000', descuento: null, impuesto: 'exento' };
  const enorme = { ...harina, descripcion: 'W'.repeat(200), cantidad: '999999.9999', precio_unitario: '9999999999.9999' };
  const muchos = Array(60).fill(harina);
  // Un cliente distinto en cada uno: así ninguna prueba depende del orden de la lista.
  for (const [nombre, items, estado] of [['Almacén Inventado Ltda.', [harina, servicio]], ['Cliente inventado 01', muchos, 'completo'],
    ['Cliente inventado 02', muchos, 'descartado'], ['<img src=x onerror=alert(1)>', [harina]], ['X'.repeat(100), Array(100).fill(enorme)],
    ['Cliente sin dirección', [harina], 'completo'], [null, []]]) {
    const borrador = await pedir('POST', `/empresas/${id}/borradores`, {
      cliente_id: nombre && clientes[nombre].id, fecha: nombre && '2026-12-23', notas: items.length === 100 ? 'N'.repeat(1000) : '',
      descuento_global: nombre && '5', items,
    });
    if (estado) await pedir('POST', `/empresas/${id}/borradores/${borrador.id}/estado`, { estado, version: borrador.version });
  }
  const { id: cliente, version, identificador, nombre } = clientes['Cliente sin dirección'];
  await pedir('PUT', `/empresas/${id}/clientes/${cliente}`, { identificador, nombre, ...lugar, direccion: '', version });
}

if (import.meta.main) {
  const { base } = await levantar({ datos: !process.argv.includes('--vacio') });
  console.log(`Abre ${base} en tu navegador. Cuentas: ana, beto y caro. Clave: ${CLAVE}. Ctrl+C para cerrar.`);
  process.on('SIGINT', async () => { await cerrarTodo(); process.exit(); });
}
