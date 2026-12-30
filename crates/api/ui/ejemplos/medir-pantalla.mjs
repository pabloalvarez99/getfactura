// Mide cuánto espera la persona con 1.000 clientes y 10.000 borradores inventados, en Chromium de verdad y con el programa real.
// Uso, sin otra compilación corriendo:  GETFACTURA_BIN=<ruta> node crates/api/ui/ejemplos/medir-pantalla.mjs [freno]
// `freno` 4 deja el procesador del navegador cuatro veces más lento. El programa no se frena.
// Cada cosa se mide diez veces y vale la peor: desde que se suelta el botón o entra la tecla, hasta que el resultado está pintado.
// Los datos son los de herramientas/medir-rapidez.py. Todo queda en una carpeta temporal, que se borra al terminar.
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as dormir } from 'node:timers/promises';
import { BINARIO, CLAVE } from './programa.mjs'; // además deja HOME en una carpeta temporal

const VECES = 10;
const FRENO = Number(process.argv[2] ?? 1);
const LLENAR = resolve(import.meta.dirname, '../../../../herramientas/medir-rapidez.py');
assert.ok(BINARIO, 'Falta GETFACTURA_BIN');
const carpeta = mkdtempSync('/var/tmp/getfactura-pantalla-'); // un disco de verdad, no la memoria
const datos = join(carpeta, 'datos');
const tiempos = new Map();
const anotar = (que, ms) => tiempos.set(que, [...(tiempos.get(que) ?? []), ms]);

let programa;
async function abrirPrograma() {
  programa = spawn(BINARIO, ['--puerto', '0', '--datos', datos], { stdio: ['ignore', 'pipe', 'inherit'] });
  programa.fin = new Promise((resolver) => programa.on('exit', resolver));
  for await (const dato of programa.stdout) return /http:\/\/127\.0\.0\.1:\d+/.exec(dato)[0];
}
const cerrarPrograma = () => { programa.kill(); return programa.fin; };

async function preparar() {
  const base = await abrirPrograma();
  let galleta;
  const pedir = async (ruta, cuerpo) => {
    const respuesta = await fetch(`${base}/api/v1${ruta}`, { method: 'POST', body: JSON.stringify(cuerpo),
      headers: { Origin: base, 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID(), ...(galleta && { Cookie: galleta }) } });
    assert.ok(respuesta.ok, `${ruta}: ${respuesta.status}`);
    galleta ??= respuesta.headers.get('set-cookie').split(';')[0];
    return respuesta.json();
  };
  await pedir('/inicio', { usuario: 'ana', clave: CLAVE });
  const { id } = await pedir('/empresas', { pais: 'CL', identificador: '11111111-1', nombre: 'Empresa Inventada SpA',
    actividad: 'Comercio', direccion: 'Calle Falsa 1', localidad: 'Maipú', correo: '', telefono: '' });
  await cerrarPrograma();
  const visibles = execFileSync('python3', ['-B', '-c', `
import importlib.util, sqlite3, sys
guia = importlib.util.spec_from_file_location('medir', sys.argv[1])
medir = importlib.util.module_from_spec(guia)
guia.loader.exec_module(medir)
medir.llenar(sys.argv[2], sys.argv[3])
print(sqlite3.connect(sys.argv[2]).execute("SELECT count(*) FROM borradores WHERE estado <> 'descartado'").fetchone()[0])`,
  LLENAR, join(datos, 'getfactura.db'), id]);
  return { galleta, empresa: id, ultima: Math.ceil(Number(visibles) / 50) };
}

let chromium;
/** Un navegador nuevo, con una pestaña vacía y la sesión ya abierta. */
async function abrirNavegador(galleta) {
  const perfil = mkdtempSync(join(carpeta, 'chromium-'));
  chromium = spawn(process.env.CHROMIUM ?? 'chromium', ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${perfil}`,
    '--no-first-run', '--disable-gpu', '--lang=es-CL', 'about:blank'],
  { stdio: ['ignore', 'ignore', 'pipe'], env: { ...process.env, TMPDIR: carpeta } }); // lo que Chromium deja botado se borra con ella
  const fin = new Promise((resolver) => chromium.on('exit', resolver));
  let salida = '';
  const direccion = await new Promise((resolver) => chromium.stderr.on('data', (dato) => {
    salida += dato;
    const hallada = /DevTools listening on (ws:\S+)/.exec(salida);
    if (hallada) resolver(hallada[1]);
  }));
  const canal = new WebSocket(direccion);
  await new Promise((resolver) => { canal.onopen = resolver; });
  const esperas = new Map();
  let numero = 0;
  let sesion;
  canal.onmessage = ({ data }) => {
    const { id, result, error } = JSON.parse(data);
    if (!id) return;
    if (error) esperas.get(id)[1](new Error(error.message));
    else esperas.get(id)[0](result);
    esperas.delete(id);
  };
  const cdp = (method, params = {}) => new Promise((...espera) => {
    esperas.set(++numero, espera);
    canal.send(JSON.stringify({ id: numero, method, params, sessionId: sesion }));
  });
  const { targetId } = (await cdp('Target.getTargets')).targetInfos.find(({ type }) => type === 'page');
  sesion = (await cdp('Target.attachToTarget', { targetId, flatten: true })).sessionId;
  await cdp('Page.enable');
  await cdp('Emulation.setDeviceMetricsOverride', { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  await cdp('Emulation.setFocusEmulationEnabled', { enabled: true });
  await cdp('Emulation.setCPUThrottlingRate', { rate: FRENO });
  await cdp('Page.addScriptToEvaluateOnNewDocument', { source: AYUDANTES });
  const [name, value] = galleta.split('=');
  await cdp('Network.setCookie', { name, value, domain: '127.0.0.1', path: '/', httpOnly: true });
  const cerrar = async () => { canal.close(); chromium.kill(); await fin; };
  return { cdp, cerrar };
}

// Dentro de la página. `__pintado` espera a que se cumpla algo y a que ese cuadro esté dibujado.
// No pregunta cuadro por cuadro: si nada cambia en la página, Chromium baja a un cuadro por segundo y la medida miente.
const AYUDANTES = `
  for (const tipo of ['click', 'input']) addEventListener(tipo, (e) => { if (e.isTrusted) window.__inicio = e.timeStamp; }, true);
  window.__pintado = (listo, inicio) => new Promise((resolver, rechazar) => {
    const vigia = new MutationObserver(mirar);
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => resolver(performance.now() - (inicio ?? window.__inicio));
    const limite = setTimeout(() => { vigia.disconnect(); rechazar(new Error('No pasó: ' + listo + document.body.innerText.slice(0, 600))); }, 20000);
    vigia.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
    mirar();
    function mirar() {
      try { if (!listo()) return; } catch { return; }
      vigia.disconnect();
      clearTimeout(limite);
      requestAnimationFrame(() => port2.postMessage(0));
    }
  });
  window.__q = (s) => document.querySelector(s);
  window.__campo = (texto, n = 0) => [...document.querySelectorAll('label')].filter((e) => e.textContent.startsWith(texto) && e.checkVisibility())[n].control;
  window.__texto = (s, texto) => [...document.querySelectorAll(s)].find((e) => e.textContent.trim().startsWith(texto));
  window.__estado = () => __q('.resultados')?.previousElementSibling.textContent ?? '';`;

/** Los toques y las esperas de un navegador. Anota en `medidas`. */
function crearManos(cdp, medidas) {
  const js = async (expression) => {
    const { result, exceptionDetails } = await cdp('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(`${expression}\n${exceptionDetails.exception?.description}`);
    return result.value;
  };
  // Si la página pasa un rato quieta, Chromium sin ventana puede bajar a un cuadro por segundo: esa medida no sirve.
  const comprobarRitmo = async () => {
    const demora = await js(`new Promise((resolver) => { const antes = performance.now(); requestAnimationFrame(() => requestAnimationFrame(() => resolver(performance.now() - antes))); setTimeout(() => resolver(9999), 1500); })`);
    if (demora > 150) throw new SinRitmo(`dos cuadros en ${Math.round(demora)} ms`);
  };
  const tocar = async (elemento) => {
    const { x, y } = await js(`(() => { const e = ${elemento}; e.scrollIntoView({ block: 'center' }); const r = e.getBoundingClientRect(); return { x: r.x + Math.min(r.width / 2, 40), y: r.y + r.height / 2 }; })()`);
    for (const type of ['mousePressed', 'mouseReleased']) await cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  };
  return {
    js, tocar, comprobarRitmo,
    listo: (condicion) => js(`__pintado(() => ${condicion}, 0)`),
    insertar: (text) => cdp('Input.insertText', { text }),
    elegirTodo: () => cdp('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'a', code: 'KeyA', windowsVirtualKeyCode: 65, modifiers: 2, commands: ['selectAll'] }),
    /** Hace algo y anota cuánto pasa entre ese toque o tecla y cada resultado, ya pintado. */
    async cronometrar(accion, resultados) {
      await dormir(150); // que lo anterior termine de pintarse
      await comprobarRitmo();
      // Primero queda puesto el vigía y después se toca: la tecla va por otro camino y puede llegar antes.
      await js(`void (window.__vigia = new Promise((resolver, rechazar) => {
        const partir = () => {
          for (const tipo of ['click', 'input']) removeEventListener(tipo, partir, true);
          Promise.all([${Object.values(resultados).map((c) => `__pintado(() => ${c})`)}]).then(resolver, rechazar);
        };
        for (const tipo of ['click', 'input']) addEventListener(tipo, partir, true);
      }))`);
      await accion();
      const vistas = await js('__vigia');
      await comprobarRitmo();
      Object.keys(resultados).forEach((que, i) => medidas.push([que, vistas[i]]));
    },
  };
}
class SinRitmo extends Error {}

const HAY_LISTA = `__q('.lista li')`;
let base;

async function tramoListas({ empresa, ultima }, vez, cdp, medidas) {
  const { js, tocar, listo, insertar, elegirTodo, cronometrar, comprobarRitmo } = crearManos(cdp, medidas);
  await cerrarPrograma();
  const inicio = performance.now();
  base = await abrirPrograma();
  await cdp('Page.navigate', { url: base });
  const pagina = await listo(HAY_LISTA);
  medidas.push(['Abrir el programa y ver la lista', performance.now() - inicio], ['De eso, cargar la página y ver la lista', pagina]);
  await comprobarRitmo();

  await tocar(`__texto('nav a', 'Clientes')`);
  await listo(`__q('h1').textContent === 'Clientes' && ${HAY_LISTA}`);
  await cronometrar(() => tocar(`__texto('nav a', 'Borradores')`), { 'Ir a la lista de borradores': `__q('h1').textContent === 'Borradores' && ${HAY_LISTA}` });

  const numero = String(vez * 97).padStart(4, '0');
  await tocar(`__campo('Buscar por cliente')`);
  await cronometrar(() => insertar(`inventado ${numero}`), { 'Buscar un borrador': `__q('.lista li strong').textContent.includes('${numero}')` });

  // El programa anterior busca solo por cliente: con él, estas no sirven.
  const buscando = (texto) => `new URLSearchParams(location.hash.split('?')[1]).get('buscar') === '${texto}' && !__estado().includes('Buscando')`;
  const cambiarA = async (texto) => { await tocar(`__campo('Buscar por cliente')`); await elegirTodo(); await insertar(texto); };
  for (const [que, texto, resultado] of [['Buscar lo vendido, está en pocos', `vendido 4${String(vez).padStart(3, '0')}`, HAY_LISTA],
    ['Buscar algo que no está', 'noexiste', `__q('.resultados .caja')`], ['Buscar una sola letra', 'o', HAY_LISTA]]) {
    await cronometrar(() => cambiarA(texto), { [que]: `${buscando(texto)} && ${resultado}` });
  }

  await js(`void (location.hash = '#/e/${empresa}/borradores?pagina=${ultima - 1}')`);
  await listo(`__estado().includes('página ${ultima - 1}.') && ${HAY_LISTA}`);
  await cronometrar(() => tocar(`__texto('button', 'Página siguiente')`), { 'Pasar a la última página': `__estado().includes('página ${ultima}.') && ${HAY_LISTA}` });
}

async function tramoBorrador({ empresa }, vez, cdp, medidas) {
  const { js, tocar, listo, insertar, elegirTodo, cronometrar } = crearManos(cdp, medidas);
  await cdp('Page.navigate', { url: `${base}/#/e/${empresa}/borradores` });
  await listo(HAY_LISTA);
  // Los cien últimos llevan 60 ítems. Se toma uno que siga en borrador.
  const fila = `[...document.querySelectorAll('.lista a')].filter((e) => e.textContent.includes('Borrador ·') && !e.textContent.includes('Sin cliente'))[${vez}]`;
  await cronometrar(() => tocar(fila), { 'Abrir un borrador de 60 ítems': `document.querySelectorAll('.item').length === 60 && __q('.total').textContent.startsWith('Total:')` });

  const precio = `__campo('Precio sin IVA', ${vez * 5})`;
  await tocar(precio);
  await elegirTodo();
  await insertar(`${1000 + vez}`);
  await listo(`__q('.total').textContent.startsWith('Total:')`);
  await js(`void (window.__total = __q('.total').textContent)`);
  await cronometrar(() => insertar('7'), {
    'Escribir un precio: ver la cifra': `${precio}.value === '${1000 + vez}7'`,
    'Escribir un precio: ver el total': `__q('.total').textContent.startsWith('Total:') && __q('.total').textContent !== __total`,
  });

  await tocar(`__texto('button', 'Cambiar cliente')`);
  await listo(`__q('.opcion')`);
  await tocar(`__campo('Buscar cliente')`);
  const otro = String(vez * 89 + 5).padStart(4, '0');
  await cronometrar(() => insertar(`inventado ${otro}`), { 'Buscar un cliente entre 1.000': `__q('.opcion strong').textContent.includes('${otro}')` });
  await cronometrar(() => tocar(`__q('.opcion')`), { 'Elegir ese cliente': `!__q('.opcion') && __q('.elegir strong').textContent.includes('${otro}')` });
  await cronometrar(() => tocar(`__texto('button', 'Guardar borrador')`), { 'Guardar el borrador de 60 ítems': `document.body.textContent.includes('Borrador guardado.')` });
}

async function medir() {
  const preparado = await preparar();
  base = await abrirPrograma();
  let repetidos = 0;
  for (const tramo of [tramoListas, tramoBorrador]) {
    for (let vez = 0; vez < VECES; vez++) {
      const medidas = [];
      const { cdp, cerrar } = await abrirNavegador(preparado.galleta);
      try {
        await tramo(preparado, vez, cdp, medidas);
        medidas.forEach(([que, ms]) => anotar(que, ms));
      } catch (fallo) {
        if (!(fallo instanceof SinRitmo) || ++repetidos > 5) throw fallo;
        vez--;
      } finally {
        await cerrar();
      }
    }
  }

  console.log(`Freno del procesador: ${FRENO}. Tramos repetidos porque Chromium dejó de dibujar a ritmo normal: ${repetidos}.\n\n| Qué | Peor de ${VECES} | Del medio |\n|---|---:|---:|`);
  for (const [que, lista] of tiempos) {
    assert.equal(lista.length, VECES);
    lista.sort((a, b) => a - b);
    console.log(`| ${que} | ${lista.at(-1).toFixed(0)} ms${lista.at(-1) > 200 ? ' **más de 200**' : ''} | ${lista[VECES / 2].toFixed(0)} ms |`);
  }
}

try {
  await medir();
} finally {
  await cerrarPrograma();
  await dormir(500); // los procesos de Chromium terminan de escribir un poco después
  rmSync(carpeta, { recursive: true, force: true });
}
