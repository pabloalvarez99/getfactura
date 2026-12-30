// Recorre la pantalla en Chromium de verdad. Se corre con: node --test crates/api/ui/ejemplos/*.test.mjs
// Con GETFACTURA_BIN=<ruta> prueba el programa real; sin ella, el servidor de ejemplo. Los casos son los mismos,
// salvo los dos que cierran el programa y lo abren de nuevo: el ejemplo no guarda nada y ahí salen omitidos, con su razón. El recorrido completo va directo al programa; los demás pasan por intermediario.mjs.
// CHROMIUM=<ruta> usa otro navegador. Las capturas y los PDF quedan en /tmp/getfactura-pantalla.
import { after, before, describe, test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as dormir } from 'node:timers/promises';
import { abrirIntermediario } from './intermediario.mjs';
import { BINARIO, CLAVE, cerrarTodo, levantar } from './programa.mjs';

const CAPTURAS = join(tmpdir(), 'getfactura-pantalla');
const MARCA = 'BORRADOR, sin validez tributaria';
const intermediarios = [];
let chromium;
let navegador;
let carpeta;

before(async () => {
  mkdirSync(CAPTURAS, { recursive: true });
  carpeta = mkdtempSync(join(tmpdir(), 'getfactura-chromium-'));
  chromium = spawn(process.env.CHROMIUM ?? 'chromium', ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${carpeta}`,
    '--no-first-run', '--disable-gpu', '--lang=es-CL', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
  const direccion = await new Promise((resolver, rechazar) => {
    let salida = '';
    chromium.stderr.on('data', (dato) => {
      salida += dato;
      const hallada = /DevTools listening on (ws:\S+)/.exec(salida);
      if (hallada) resolver(hallada[1]);
    });
    chromium.on('exit', () => rechazar(new Error(`Chromium no partió: ${salida}`)));
  });
  const canal = new WebSocket(direccion);
  await new Promise((resolver, rechazar) => { canal.onopen = resolver; canal.onerror = rechazar; });
  const esperas = new Map();
  let numero = 0;
  navegador = {
    oyentes: new Map(),
    pedir: (method, params = {}, sessionId) => new Promise((resolver, rechazar) => {
      esperas.set(++numero, { resolver, rechazar, method });
      canal.send(JSON.stringify({ id: numero, method, params, sessionId }));
    }),
  };
  canal.onmessage = ({ data }) => {
    const mensaje = JSON.parse(data);
    if (!mensaje.id) return navegador.oyentes.get(mensaje.sessionId)?.(mensaje);
    const { resolver, rechazar, method } = esperas.get(mensaje.id);
    esperas.delete(mensaje.id);
    if (mensaje.error) rechazar(new Error(`${method}: ${mensaje.error.message}`));
    else resolver(mensaje.result);
  };
});

after(async () => {
  const cierre = new Promise((resolver) => chromium.on('exit', resolver));
  navegador.pedir('Browser.close').catch(() => chromium.kill());
  await cierre;
  intermediarios.forEach((medio) => medio.cerrar());
  await cerrarTodo();
  await dormir(500); // sus procesos hijos terminan de escribir el perfil un poco después
  rmSync(carpeta, { recursive: true, force: true });
});

// Corre dentro de la página: busca por el nombre que ve o escucha la persona.
const AYUDANTES = `
  window.__nombre = (e) => (e.getAttribute('aria-label') ?? e.labels?.[0]?.textContent ?? e.textContent).trim();
  window.__visible = (e) => e.checkVisibility() && e.getClientRects().length > 0;
  window.__buscar = (nombre, n = 0) => {
    const raiz = [...document.querySelectorAll('dialog[open]')].at(-1) ?? document;
    const todos = [...raiz.querySelectorAll('a,button,input,select,textarea,summary')].filter(__visible);
    const iguales = todos.filter((e) => __nombre(e) === nombre);
    return (iguales.length ? iguales : todos.filter((e) => __nombre(e).startsWith(nombre))).at(n);
  };`;

class Pagina {
  static async abrir({ datos = false, ancho = 1280, teclado = false, dedo = false, usuario, directo = false } = {}) {
    const p = new Pagina();
    Object.assign(p, { ancho, teclado, dedo, errores: [], dialogos: [] });
    p.programa = await levantar({ datos });
    p.base = p.programa.base;
    if (!directo) {
      p.medio = await abrirIntermediario(p.base);
      intermediarios.push(p.medio);
      p.base = p.medio.base;
    }
    p.perfil = (await navegador.pedir('Target.createBrowserContext')).browserContextId;
    await p.abrirPestana();
    if (usuario) {
      await p.entrar(usuario);
      if (usuario === 'ana') {
        await p.apretar('Panadería Ejemplo SpA');
        await p.titulo('Borradores');
      }
    }
    return p;
  }

  /** Otra pestaña del mismo navegador: comparte la sesión con la primera. */
  async otraPestana() {
    const p = Object.assign(new Pagina(), this, { errores: [], dialogos: [] });
    await p.abrirPestana();
    return p;
  }

  async abrirPestana() {
    const p = this;
    const { targetId } = await navegador.pedir('Target.createTarget', { url: 'about:blank', browserContextId: p.perfil });
    p.pestana = targetId;
    p.sesion = (await navegador.pedir('Target.attachToTarget', { targetId, flatten: true })).sessionId;
    navegador.oyentes.set(p.sesion, (evento) => p.anotar(evento));
    for (const dominio of ['Page', 'Runtime', 'Log', 'Network']) await p.cdp(`${dominio}.enable`);
    await p.cdp('Page.addScriptToEvaluateOnNewDocument', { source: AYUDANTES });
    await p.medir();
    if (p.dedo) await p.cdp('Emulation.setTouchEmulationEnabled', { enabled: true });
    await p.cdp('Emulation.setFocusEmulationEnabled', { enabled: true });
    await p.cdp('Page.navigate', { url: p.base });
  }

  async entrar(usuario) {
    await this.titulo('Entrar');
    await this.escribir('Usuario', usuario);
    await this.escribir('Clave', CLAVE);
    await this.apretar('Entrar');
    await this.titulo(usuario === 'ana' ? 'Mis empresas' : 'Borradores');
    this.errores = this.errores.filter((texto) => !/401.*\/api\/v1\/sesion$/.test(texto)); // el navegador anota la consulta «¿hay sesión?»
  }

  cdp(metodo, parametros) { return navegador.pedir(metodo, parametros, this.sesion); }

  anotar({ method, params }) {
    if (method === 'Page.fileChooserOpened') this.ventana(params);
    if (method === 'Runtime.exceptionThrown') this.errores.push(`excepción: ${params.exceptionDetails.exception?.description ?? params.exceptionDetails.text}`);
    if (method === 'Runtime.consoleAPICalled' && ['error', 'warning'].includes(params.type)) this.errores.push(`consola: ${params.args.map((a) => a.description ?? a.value)}`);
    if (method === 'Log.entryAdded' && params.entry.level !== 'verbose') this.errores.push(`${params.entry.source}: ${params.entry.text} ${params.entry.url ?? ''}`);
    if (method === 'Page.javascriptDialogOpening') {
      this.dialogos.push(params.type);
      this.cdp('Page.handleJavaScriptDialog', { accept: false });
    }
  }

  async js(expresion) {
    const { result, exceptionDetails } = await this.cdp('Runtime.evaluate', { expression: expresion, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(`${expresion}\n${exceptionDetails.exception?.description ?? exceptionDetails.text}`);
    return result.value;
  }

  async hasta(expresion, que = expresion, maximo = 6000) {
    const limite = Date.now() + maximo;
    while (Date.now() < limite) {
      if (await this.js(expresion).catch(() => false)) return;
      await dormir(25);
    }
    throw new Error(`No pasó: ${que}\nEn pantalla:\n${await this.js('document.body.innerText')}`);
  }

  titulo(texto) { return this.hasta(`document.querySelector('h1')?.textContent === ${JSON.stringify(texto)}`, `título «${texto}»`); }
  ve(texto) { return this.hasta(`document.body.innerText.includes(${JSON.stringify(texto)})`, `se ve «${texto}»`); }
  texto() { return this.js('document.body.innerText'); }
  hay(nombre) { return this.js(`!!__buscar(${JSON.stringify(nombre)})`); }

  async tecla(key, { code = key, numero, texto, modificador = 0, comandos } = {}) {
    const base = { key, code, windowsVirtualKeyCode: numero, modifiers: modificador, text: texto, commands: comandos };
    await this.cdp('Input.dispatchKeyEvent', { type: texto ? 'keyDown' : 'rawKeyDown', ...base });
    await this.cdp('Input.dispatchKeyEvent', { type: 'keyUp', ...base, text: undefined });
  }
  enter() { return this.tecla('Enter', { numero: 13, texto: '\r' }); }
  abajo() { return this.tecla('ArrowDown', { numero: 40 }); }

  /** Llega a un control como lo haría la persona: con Tab o con el ratón. */
  async llegar(nombre, n = 0) {
    const buscado = `__buscar(${JSON.stringify(nombre)}, ${n})`;
    await this.hasta(`${buscado} && !${buscado}.matches(':disabled')`, `hay un control «${nombre}»`);
    if (this.teclado) {
      for (let i = 0; i < 400; i++) {
        if (await this.js(`document.activeElement === ${buscado}`)) {
          const foco = await this.js(`(() => { const s = getComputedStyle(document.activeElement); return s.outlineStyle + ' ' + s.outlineWidth; })()`);
          assert.equal(foco, 'solid 3px', `foco visible en «${nombre}»`);
          assert.ok(await this.js(`(() => {
            const e = document.activeElement, r = e.getBoundingClientRect();
            return e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
          })()`), `nada tapa el foco en «${nombre}»`);
          return;
        }
        await this.tecla('Tab', { numero: 9 });
      }
      throw new Error(`Con Tab no se llega a «${nombre}»`);
    }
    const punto = await this.js(`(() => {
      const e = ${buscado};
      e.scrollIntoView({ block: 'center' });
      const r = e.getBoundingClientRect();
      const x = r.x + Math.min(r.width / 2, 40), y = r.y + r.height / 2;
      return { x, y, libre: e.contains(document.elementFromPoint(x, y)) };
    })()`);
    assert.ok(punto.libre, `nada tapa «${nombre}»`);
    if (await this.js(`${buscado}.matches('select')`)) return this.js(`${buscado}.focus()`);
    await (await this.pulsar(punto))();
  }

  /** Aprieta en un punto, con el ratón o con el dedo. Devuelve cómo soltar. */
  async pulsar({ x, y }) {
    if (this.dedo) {
      // Dos toques en menos de 300 ms son un doble toque: Chromium no deja seleccionar todo y el texto nuevo se suma al viejo.
      await dormir((this.ultimoToque ?? 0) + 400 - Date.now());
      await this.cdp('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
      return async () => {
        await this.cdp('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
        this.ultimoToque = Date.now();
      };
    }
    const raton = (type) => this.cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
    await raton('mousePressed');
    return () => raton('mouseReleased');
  }

  /** Aprieta un control y no lo suelta. */
  async hundir(nombre) {
    const punto = await this.js(`(() => { const r = __buscar(${JSON.stringify(nombre)}).getBoundingClientRect(); return { x: r.x + 20, y: r.y + r.height / 2 }; })()`);
    return this.pulsar(punto);
  }

  /** Recuerda dónde está cada botón, enlace y campo; después dice cuáles se corrieron. */
  recordar() {
    return this.js(`void (window.__antes = [...document.querySelectorAll('a,button,input,select,textarea')].filter(__visible)
      .map((e) => ({ e, nombre: __nombre(e), r: e.getBoundingClientRect() })))`);
  }
  async quietos(cuando) {
    assert.deepEqual(await this.js(`__antes.flatMap(({ e, nombre, r }) => {
      const ahora = e.getBoundingClientRect();
      return Math.abs(ahora.x - r.x) + Math.abs(ahora.y - r.y) + Math.abs(ahora.height - r.height) < 1 ? [] : [nombre + ': ' + (ahora.y - r.y) + ' px'];
    })`), [], `nada se corre ${cuando}`);
  }

  async apretar(nombre, n) {
    await this.llegar(nombre, n);
    if (this.teclado) await this.enter();
  }

  async escribir(nombre, texto, n) {
    await this.llegar(nombre, n);
    await this.hasta(`document.activeElement === __buscar(${JSON.stringify(nombre)}, ${n ?? 0})`, `el foco llega a «${nombre}»`);
    await this.tecla('a', { code: 'KeyA', numero: 65, modificador: 2, comandos: ['selectAll'] });
    if (texto) await this.cdp('Input.insertText', { text: texto });
    else await this.tecla('Delete', { numero: 46, comandos: ['deleteForward'] });
  }

  valor(nombre, n = 0) { return this.js(`__buscar(${JSON.stringify(nombre)}, ${n}).value`); }
  /** Provoca una falla en el próximo pedido que calce. */
  falla(falla) { this.medio.fallas.push(falla); }
  pedidos(metodo, final) {
    return this.medio.registro.filter((p) => p.metodo === metodo && new RegExp(`${final}$`).test(p.ruta));
  }
  /** Entrega lo retenido, cuando el programa ya respondió. */
  async liberar() {
    for (let i = 0; i < 240; i++) {
      if (this.medio.liberar()) return;
      await dormir(25);
    }
    throw new Error('No había nada retenido');
  }
  /** Espera un rechazo con ese código y que su mensaje, el que sea, se vea en pantalla. */
  async rechazo(code) {
    let pedido;
    for (let i = 0; !pedido && i < 240; i++) {
      pedido = this.medio.registro.find((p) => p.error?.code === code && !p.visto);
      if (!pedido) await dormir(25);
    }
    assert.ok(pedido, `la API responde ${code}`);
    pedido.visto = true;
    await this.ve(pedido.error.message);
    return pedido.error.message;
  }
  /** Otra pestaña u otra persona cambia algo por la API. */
  api(metodo, ruta, cuerpo) {
    return this.js(`fetch('/api/v1${ruta}', { method: '${metodo}', headers: { 'Content-Type': 'application/json', 'Idempotency-Key': crypto.randomUUID() },
      body: ${cuerpo ? `JSON.stringify(${JSON.stringify(cuerpo)})` : 'undefined'} }).then((r) => r.json())`);
  }
  async empresa() { return /#\/e\/([^/]+)/.exec(await this.js('location.hash'))[1]; }

  /** Lo que sale con Ctrl+P, página por página, como texto. */
  async imprimir(nombre) {
    const { data } = await this.cdp('Page.printToPDF', { preferCSSPageSize: false });
    const archivo = join(CAPTURAS, `30-impreso-${nombre}.pdf`);
    writeFileSync(archivo, data, 'base64');
    return execFileSync('pdftotext', ['-layout', archivo, '-']).toString().split('\f').slice(0, -1);
  }

  medir(alto = this.ancho < 500 ? 844 : 900) {
    return this.cdp('Emulation.setDeviceMetricsOverride', { width: this.ancho, height: alto, deviceScaleFactor: 1, mobile: this.ancho < 500 });
  }

  async captura(nombre, completa = false) {
    if (completa) await this.medir(await this.js('document.documentElement.scrollHeight')); // la ventana entera, para que la barra fija no tape nada
    const { data } = await this.cdp('Page.captureScreenshot', { format: 'png', captureBeyondViewport: false });
    if (completa) await this.medir();
    writeFileSync(join(CAPTURAS, `${nombre}-${this.ancho}${this.teclado ? '-teclado' : this.dedo ? '-dedo' : ''}.png`), data, 'base64');
  }

  /** Lo que debe cumplir toda vista: ancho, tamaño de botones, etiquetas y contraste AA. */
  async revisar(nombre) {
    const fallas = await this.js(`(() => {
      const fallas = [];
      const ancho = document.documentElement.scrollWidth;
      if (ancho > innerWidth) fallas.push('ancho ' + ancho + ' > ' + innerWidth);
      for (const e of document.querySelectorAll('a,button,input,select,textarea,summary')) {
        if (!__visible(e)) continue;
        const r = (e.closest('label') ?? e).getBoundingClientRect(); // una casilla se aprieta en todo su texto
        if (r.height < 44 || r.width < 44) fallas.push('chico: ' + __nombre(e) + ' ' + r.width + 'x' + r.height);
        if (!__nombre(e)) fallas.push('sin nombre: ' + e.outerHTML);
        if (r.right > innerWidth + 1) fallas.push('se sale: ' + __nombre(e));
      }
      if (/^(false|null|undefined)$/m.test(document.body.innerText)) fallas.push('se ve un valor suelto');
      if (/[^.]\\.\\.(?!\\.)/.test(document.querySelector('main').innerText)) fallas.push('dos puntos seguidos');
      if (document.querySelector('[style]')) fallas.push('hay un atributo style');
      if (document.querySelectorAll('h1').length !== 1) fallas.push('debe haber un h1');
      const luz = (c) => { const [r, g, b] = c.map((v) => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4); return .2126 * r + .7152 * g + .0722 * b; };
      const color = (t) => t.match(/[\\d.]+/g).map(Number);
      for (const e of document.querySelectorAll('body *')) {
        if (!__visible(e) || ![...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim())) continue;
        let f = e;
        while (f && color(getComputedStyle(f).backgroundColor)[3] === 0) f = f.parentElement;
        const [a, b] = [luz(color(getComputedStyle(e).color)), luz(f ? color(getComputedStyle(f).backgroundColor) : [255, 255, 255])].sort((x, y) => y - x);
        if ((a + .05) / (b + .05) < 4.5) fallas.push('contraste ' + ((a + .05) / (b + .05)).toFixed(2) + ': ' + e.textContent.slice(0, 40));
      }
      return fallas;
    })()`);
    assert.deepEqual(fallas, [], `vista ${nombre} a ${this.ancho} px`);
  }

  limpio(...esperados) {
    assert.deepEqual(this.errores.filter((texto) => !esperados.some((patron) => patron.test(texto))), [], 'consola sin errores ni bloqueos de CSP');
  }
}

async function borradorNuevo(p) {
  await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/nuevo'`);
  await p.titulo('Borrador');
  await p.ve('Buscar cliente');
}

/** Llena el último ítem si está en blanco, como el que trae un borrador nuevo; si no, agrega otro. */
async function llenarItem(p, descripcion, cantidad, precio) {
  const enBlanco = await p.js(`(() => { const d = __buscar('Descripción', -1), c = __buscar('Precio sin IVA', -1); return !!d && !d.value && !c.value; })()`);
  if (!enBlanco) await p.apretar('Agregar ítem');
  await p.escribir('Descripción', descripcion, -1);
  await p.escribir('Cantidad', cantidad, -1);
  await p.escribir('Precio sin IVA', precio, -1);
}

/** Del primer uso al borrador del ejemplo del contrato, sin guardarlo todavía. */
async function crearTodo(p, mirar = () => {}) {
  await p.titulo('Te damos la bienvenida');
  await mirar('01-primer-uso');
  await p.escribir('Usuario', 'ana');
  await p.escribir('Clave', CLAVE);
  await p.escribir('Repite la clave', CLAVE);
  await p.apretar('Crear mi cuenta');

  await p.titulo('Mis empresas');
  await mirar('02-sin-empresas');
  await p.apretar('Crear mi empresa');
  await p.titulo('Crear empresa');
  for (const [campo, valor] of [['RUT', '11.111.111-1'], ['Razón social', 'Panadería Ejemplo SpA'], ['Giro', 'Panadería'],
    ['Dirección', 'Calle Inventada 123'], ['Comuna', 'Ñuñoa']]) await p.escribir(campo, valor);
  await mirar('03-empresa');
  await p.apretar('Guardar');

  await p.titulo('Borradores');
  await p.ve('Todavía no tienes borradores');
  await mirar('04-sin-borradores');
  await p.apretar('Clientes');
  await p.titulo('Clientes');
  await p.apretar('Crear cliente');
  await p.titulo('Crear cliente');
  for (const [campo, valor] of [['RUT', '22222222-2'], ['Razón social', 'Almacén Inventado Ltda.'], ['Giro', 'Almacén'],
    ['Dirección', 'Pasaje Falso 45'], ['Comuna', 'Maipú']]) await p.escribir(campo, valor);
  await mirar('05-cliente');
  await p.apretar('Guardar');
  await p.titulo('Clientes');
  await p.ve('Almacén Inventado Ltda.');
  await mirar('06-clientes');

  await p.apretar('Borradores');
  await p.titulo('Borradores');
  await p.apretar('Crear borrador');
  await p.titulo('Borrador');
  await p.apretar('Almacén Inventado Ltda.');
  await llenarItem(p, 'Harina 25 kg', '3', '15.990');
  await p.llegar('Descuento');
  await p.abajo();
  await p.escribir('Valor del descuento', '10');
  await llenarItem(p, 'Servicio exento', '1', '20000');
  await p.llegar('Impuesto', -1);
  await p.abajo();
  await p.escribir('Descuento global', '5');
  await p.ve('Total: $67.807');
  await p.ve('Importe: $43.173');
  await mirar('07-editor');
  await p.js(`document.querySelector('.resumen').scrollIntoView()`);
  await p.captura('08-totales');
}

/** Todo lo que hay escrito en el borrador, y su total. */
const escrito = (p) => p.js(`JSON.stringify([...document.querySelectorAll('main input, main select, main textarea')].map((e) => [__nombre(e), e.value])
  .concat([document.querySelector('.resumen').innerText]))`);

const SIN_DISCO = !BINARIO && 'el servidor de ejemplo no guarda en disco: usa GETFACTURA_BIN';

// Cada caso tiene su propio servidor y su propio perfil: pueden ir a la vez.
describe(`pantalla contra ${BINARIO ?? 'el servidor de ejemplo'}`, { concurrency: 4 }, () => {
for (const ancho of [390, 1280]) {
  for (const modo of ancho === 390 ? ['raton', 'teclado', 'dedo'] : ['raton', 'teclado']) {
    test(`recorrido completo a ${ancho} px, con ${modo}`, async () => {
      const p = await Pagina.abrir({ ancho, [modo]: true, directo: true });
      const mirar = async (nombre) => { await p.revisar(nombre); await p.captura(nombre); };
      await crearTodo(p, mirar);
      await p.apretar('Guardar y ver vista previa');

      await p.titulo('Vista previa');
      await p.ve(MARCA);
      for (const texto of ['$63.173', '−$3.159', '$41.014', '$19.000', '$7.793', '$67.807', '22.222.222-2']) await p.ve(texto);
      await mirar('09-vista-previa');
      await p.apretar('Marcar como completo');
      await p.ve('Estado: Borrador completo');
      await p.ve(MARCA);

      await p.apretar('Borradores');
      await p.titulo('Borradores');
      await p.ve('$67.807');
      await mirar('10-borradores');
      await p.apretar('Mi empresa');
      await p.titulo('Mi empresa');
      await mirar('11-mi-empresa');
      await p.apretar('Cambiar empresa');
      await p.titulo('Mis empresas');
      await mirar('12-empresas');
      p.limpio();
      await p.apretar('Salir');
      await p.titulo('Entrar');
      await mirar('13-entrar');
      p.limpio(/401.*\/sesion$/);
    });
  }

  test(`textos hostiles y enormes a ${ancho} px`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, usuario: 'ana' });
    await p.ve('<img src=x onerror=alert(1)>');
    await p.revisar('borradores con textos largos');
    await p.captura('20-textos-largos');
    await p.apretar('<img src=x');
    await p.titulo('Borrador');
    await p.ve('<img src=x onerror=alert(1)>');
    await p.apretar('Guardar y ver vista previa');
    await p.titulo('Vista previa');
    await p.ve('<img src=x onerror=alert(1)>');
    assert.equal(await p.js(`document.querySelectorAll('img').length`), 0);

    const e = await p.empresa();
    const { datos } = await p.api('GET', `/empresas/${e}/borradores?buscar=xxx`);
    await p.js(`location.hash = '#/e/${e}/borradores/${datos[0].id}'`);
    await p.titulo('Borrador');
    assert.equal(await p.js(`document.querySelectorAll('.item').length`), 100);
    assert.equal(await p.js(`__buscar('Agregar ítem').disabled`), true, 'con 100 ítems no se agregan más');
    await p.revisar('editor con 100 ítems');
    await p.captura('21-cien-items');
    const { totales } = await p.api('GET', `/empresas/${e}/borradores/${datos[0].id}`);
    assert.ok(BigInt(totales.total) > 2n ** 53n);
    await p.apretar('Guardar y ver vista previa');
    await p.titulo('Vista previa');
    assert.equal(await p.js(`document.querySelector('.totales .total dd').textContent.replace(/\\D/g, '')`), totales.total, 'ningún dígito perdido');
    await p.revisar('vista previa con 100 ítems');
    await p.captura('22-vista-cien-items');
    p.limpio();
  });

  test(`nada se corre por lo que llega tarde, a ${ancho} px`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, usuario: 'ana' });
    const lento = (metodo, ruta) => p.falla({ metodo, ruta, accion: 'demora', segundos: 0.8 });
    const salio = async (metodo, final, cuantos) => { while (p.pedidos(metodo, final).length < cuantos) await dormir(20); };

    lento('GET', '/clientes$');
    await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/nuevo'`);
    await p.titulo('Borrador');
    await p.ve('Buscando…');
    await p.recordar();
    await p.ve('Resultados: 50');
    await p.quietos('cuando llegan los clientes');

    await llenarItem(p, 'Pan', '2', '1000');
    await p.ve('$2.380');
    await llenarItem(p, 'Queso', '1', '1000');
    await p.ve('$3.570');
    const calcular = async (nombre, valor, n, llega, cuando) => {
      const antes = p.pedidos('POST', '/calculo').length;
      lento('POST', '/calculo$');
      await p.escribir(nombre, valor, n);
      await p.ve('Calculando…');
      await salio('POST', '/calculo', antes + 1);
      await p.recordar();
      if (llega.code) await p.rechazo(llega.code);
      else await p.ve(llega);
      await p.quietos(cuando);
    };
    await calcular('Cantidad', '3', 0, '$4.760', 'cuando llega el total');
    await calcular('Cantidad', '999999', 0, '$1.190.000.000', 'con un total largo');
    await calcular('Precio sin IVA', '9999999999', 0, 'Total', 'con un total enorme');
    await calcular('Cantidad', '0', 0, { code: 'cantidad_invalida' }, 'cuando el cálculo trae un error');
    assert.equal(await p.js(`__buscar('Cantidad').getAttribute('aria-invalid')`), 'true');
    await calcular('Cantidad', '3', 0, 'Total: $', 'cuando el error se corrige');
    p.falla({ metodo: 'POST', ruta: '/calculo$', accion: 'cortar_antes' });
    await p.escribir('Precio sin IVA', '1000', 0);
    await p.ve('Calculando…');
    await p.recordar();
    await p.ve('No se pudo calcular el total');
    await p.quietos('cuando el cálculo falla');

    // El caso del revisor: apretar mientras calcula y soltar cuando ya llegó el total.
    const antes = p.pedidos('POST', '/calculo').length;
    lento('POST', '/calculo$');
    await p.escribir('Cantidad', '5', 0);
    await p.js(`__buscar('Guardar borrador').scrollIntoView({ block: 'center' })`);
    await salio('POST', '/calculo', antes + 1);
    const soltar = await p.hundir('Guardar borrador');
    await p.ve('$7.140');
    await soltar();
    await p.ve('Borrador guardado.');
    assert.equal(p.pedidos('POST', '/borradores').length, 1);

    // Apretar un enlace de la cabecera mientras termina de cargar otra vista.
    lento('GET', '/empresas/[^/]+$');
    await p.apretar('Mi empresa');
    await p.ve('Cargando…');
    const soltarEnlace = await p.hundir('Clientes');
    await dormir(1200);
    await soltarEnlace();
    await p.titulo('Clientes');
    p.limpio(/ERR_EMPTY_RESPONSE/, /422/);
  });
}

test('con el dedo a 390 px: el toque vale aunque el total llegue entre medio', async () => {
  const p = await Pagina.abrir({ datos: true, ancho: 390, dedo: true, usuario: 'ana' });
  await p.js(`(window.__toques = [], addEventListener('pointerdown', (e) => __toques.push(e.pointerType), true))`);
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '2', '1000');
  await p.ve('Total: $2.380');

  // Guardar, con el dedo puesto mientras llega el total.
  p.falla({ metodo: 'POST', ruta: '/calculo$', accion: 'retener' });
  const antes = p.pedidos('POST', '/calculo').length;
  await p.escribir('Cantidad', '3', 0);
  while (p.pedidos('POST', '/calculo').length === antes) await dormir(10);
  await p.ve('Calculando…');
  const levantarDedo = await p.hundir('Guardar borrador');
  await p.liberar();
  await p.ve('Total: $3.570');
  assert.equal(p.pedidos('POST', '/borradores').length, 0, 'todavía no levanta el dedo');
  await levantarDedo();
  await p.ve('Borrador guardado.');
  assert.equal(p.pedidos('POST', '/borradores').length, 1);

  // Un número dudoso se marca al salir del campo y corre lo de abajo: el toque en «Agregar ítem» vale igual.
  await p.escribir('Precio sin IVA', '1.5', 0);
  await p.apretar('Agregar ítem');
  await p.hasta(`document.querySelectorAll('.item').length === 2`);
  await p.ve('¿Quisiste escribir 1,5?');
  assert.deepEqual(await p.js('[...new Set(__toques)]'), ['touch'], 'todo fue con el dedo');
  p.limpio();
});

test('con el dedo se escribe lo pedido, aunque el toque anterior sea reciente', async () => {
  const p = await Pagina.abrir({ datos: true, ancho: 390, dedo: true, usuario: 'ana' });
  await borradorNuevo(p);
  const escritas = [];
  for (let i = 0; i < 4; i++) {
    await p.apretar('Agregar ítem');
    await p.escribir('Cantidad', '3', -1);
    escritas.push(await p.valor('Cantidad', -1));
  }
  assert.deepEqual(escritas, ['3', '3', '3', '3']);
  p.limpio();
});

test('GETFACTURA_BIN vacía falla: nunca se prueba el ejemplo creyendo que es el programa', () => {
  const { status, stderr } = spawnSync(process.execPath, [join(import.meta.dirname, 'programa.mjs'), '--vacio'],
    { env: { ...process.env, GETFACTURA_BIN: '' }, timeout: 5000, encoding: 'utf8' });
  assert.equal(status, 1);
  assert.match(stderr, /GETFACTURA_BIN está vacía/);
});

test('la marca sale en cada página impresa, en los tres estados', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const e = await p.empresa();
  for (const estado of ['borrador', 'completo', 'descartado']) {
    const { datos } = await p.api('GET', `/empresas/${e}/borradores?estado=${estado}`);
    const vistos = await Promise.all(datos.map(({ id }) => p.api('GET', `/empresas/${e}/borradores/${id}`)));
    const largo = vistos.sort((a, b) => b.items.length - a.items.length)[0];
    await p.js(`location.hash = '#/e/${e}/borradores/${largo.id}/vista'`);
    await p.hasta(`document.querySelectorAll('.detalle tbody tr').length === ${largo.items.length}`);
    // Rojo y grueso recuerda al recuadro de la factura electrónica: va en gris, oscuro para el papel sin color.
    const marca = await p.js(`(({ color, borderTopColor, borderTopWidth }) => ({ color, borderTopColor, borderTopWidth }))(getComputedStyle(document.querySelector('.marca')))`);
    assert.deepEqual(marca, { color: 'rgb(51, 51, 51)', borderTopColor: 'rgb(51, 51, 51)', borderTopWidth: '3px' });
    const paginas = await p.imprimir(estado);
    assert.ok(paginas.length > 1, `${estado}: más de una página`);
    paginas.forEach((texto, i) => assert.ok(texto.includes(MARCA), `${estado}: página ${i + 1} de ${paginas.length} con la marca`));
    assert.ok(!paginas.join().includes('Imprimir'), 'los botones no se imprimen');
  }
  p.limpio();
});

test('Ctrl+P: ninguna vista sale en blanco ni como borrador sin marca', async () => {
  const p = await Pagina.abrir({ datos: true });
  const nota = async (vista) => {
    const paginas = await p.imprimir(`nota-${vista}`);
    assert.equal(paginas.length, 1, `${vista}: una sola hoja`);
    assert.match(paginas[0], /Esta vista no se imprime/, vista);
    assert.doesNotMatch(paginas[0], /Almacén|Harina|\$/, `${vista}: sin datos de un borrador`);
  };
  await p.titulo('Entrar');
  await nota('entrar');
  await p.entrar('ana');
  await nota('empresas');
  await p.apretar('Panadería Ejemplo SpA');
  await p.ve('Resultados:');
  await nota('borradores');
  for (const [enlace, titulo] of [['Clientes', 'Clientes'], ['Almacén Inventado Ltda.', 'Cliente'], ['Mi empresa', 'Mi empresa'], ['Borradores', 'Borradores']]) {
    await p.apretar(enlace);
    await p.titulo(titulo);
    await nota(titulo.toLowerCase().replace(' ', '-'));
  }
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');
  await nota('editor');
  await p.escribir('Notas', 'Algo');
  await p.apretar('Clientes');
  await p.ve('¿Salir sin guardar?');
  await nota('editor-con-pregunta');
  await p.apretar('Cancelar');

  p.falla({ metodo: 'GET', ruta: '/borradores/[^/]+$', accion: 'retener' });
  await p.apretar('Guardar y ver vista previa');
  await p.ve('Cargando…');
  await nota('cargando');
  await p.liberar();
  await p.titulo('Vista previa');
  await p.apretar('Descartar');
  await p.ve('¿Descartar este borrador?');
  const paginas = await p.imprimir('vista-con-pregunta');
  paginas.forEach((texto) => assert.ok(texto.includes(MARCA)));
  assert.match(paginas.join(), /Harina 25 kg/);
  assert.doesNotMatch(paginas.join(), /¿Descartar|no se imprime/, 'solo el documento');
  p.limpio();
});

test('si se corta la respuesta al crear, reintentar no duplica', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '2', '1000');
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'cortar_despues' });
  await p.apretar('Guardar borrador');
  await p.ve('getfactura no respondió');
  await p.ve('no está guardado');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  let envios = p.pedidos('POST', '/borradores');
  assert.equal(envios.length, 2);
  assert.equal(envios[0].clave, envios[1].clave, 'misma clave al reintentar');

  // Lo mismo, pero la persona cambia algo antes de reintentar.
  await borradorNuevo(p);
  await llenarItem(p, 'Queso', '2', '1000');
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'cortar_despues' });
  await p.apretar('Guardar borrador');
  await p.ve('getfactura no respondió');
  await p.escribir('Cantidad', '5');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  envios = p.pedidos('POST', '/borradores').slice(2);
  assert.equal(envios.length, 2);
  assert.deepEqual(envios[0], envios[1], 'repite lo mismo con la misma clave');
  const [edicion] = p.pedidos('PUT', '/borradores/[^/]+');
  assert.equal(JSON.parse(edicion.cuerpo).items[0].cantidad, '5');
  const { datos } = await p.api('GET', `/empresas/${await p.empresa()}/borradores?estado=borrador`);
  assert.equal(datos.filter(({ total }) => ['2380', '5950'].includes(total)).length, 2, 'dos borradores nuevos, no cuatro');
  p.limpio(/ERR_EMPTY_RESPONSE/);
});

test('sin espacio en el disco se dice, y lo escrito sigue ahí para reintentar', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '2', '1000');
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'sin_espacio' });
  await p.apretar('Guardar borrador');
  await p.ve('No queda espacio en el disco. Libera espacio y vuelve a intentarlo. Lo último no quedó guardado.');
  await p.ve('Lo que escribiste sigue en la pantalla');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  const envios = p.pedidos('POST', '/borradores');
  assert.equal(envios.length, 2);
  assert.equal(JSON.parse(envios[0].cuerpo).items[0].descripcion, 'Pan');
  assert.equal(envios[0].cuerpo, envios[1].cuerpo);
  assert.equal(envios[0].clave, envios[1].clave, 'misma clave al reintentar');
  p.limpio(/507/);
});

test('si se corta la respuesta al editar, no se culpa a otra persona', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const cortar = (metodo, ruta) => p.falla({ metodo, ruta, accion: 'cortar_despues' });
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');
  cortar('PUT', '/borradores/[^/]+$');
  await p.escribir('Notas', '  Primera nota ');
  await p.apretar('Guardar borrador');
  await p.ve('getfactura no respondió');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');

  // Igual, pero la persona sigue escribiendo antes de reintentar.
  cortar('PUT', '/borradores/[^/]+$');
  await p.escribir('Notas', 'Segunda nota');
  await p.apretar('Guardar borrador');
  await p.ve('getfactura no respondió');
  await p.escribir('Notas', 'Tercera nota');
  await p.apretar('Guardar y ver vista previa');
  await p.titulo('Vista previa');
  await p.ve('Tercera nota');

  cortar('POST', '/estado$');
  await p.apretar('Marcar como completo');
  await p.ve('getfactura no respondió');
  await p.apretar('Marcar como completo');
  await p.ve('Estado: Borrador completo');

  await p.apretar('Mi empresa');
  await p.titulo('Mi empresa');
  cortar('PUT', '/empresas/[^/]+$');
  await p.escribir('Giro', 'Pastelería ');
  await p.apretar('Guardar');
  await p.ve('getfactura no respondió');
  await p.apretar('Guardar');
  await p.ve('Datos guardados.');
  p.limpio(/ERR_EMPTY_RESPONSE/, /409/);
});

test('si en otra pestaña entra otra cuenta, esta lo muestra al volver', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const cuenta = () => p.js(`document.querySelector('.cuenta').textContent`);
  await p.cdp('Emulation.setFocusEmulationEnabled', { enabled: false });
  const otra = await p.otraPestana();
  await otra.titulo('Mis empresas');
  await otra.apretar('Salir');
  await otra.entrar('caro');
  assert.equal(await cuenta(), 'ana');
  await navegador.pedir('Target.activateTarget', { targetId: p.pestana });
  await p.hasta(`document.querySelector('.cuenta')?.textContent === 'caro'`);
  await p.ve('Otra pestaña entró con la cuenta caro.');
  await p.titulo('Borradores');
  assert.equal(await p.hay('Crear borrador'), false, 'los permisos también son los de caro');

  // Con algo a medio escribir, avisa y no lo borra.
  await navegador.pedir('Target.activateTarget', { targetId: otra.pestana });
  await otra.apretar('Salir');
  await otra.entrar('beto');
  await navegador.pedir('Target.activateTarget', { targetId: p.pestana });
  await p.hasta(`document.querySelector('.cuenta')?.textContent === 'beto'`);
  await p.apretar('Crear borrador');
  await p.titulo('Borrador');
  await p.escribir('Notas', 'A medias');
  await navegador.pedir('Target.activateTarget', { targetId: otra.pestana });
  await otra.apretar('Salir');
  await otra.entrar('caro');
  await navegador.pedir('Target.activateTarget', { targetId: p.pestana });
  await p.hasta(`document.querySelector('.cuenta')?.textContent === 'caro'`);
  assert.equal(await p.valor('Notas'), 'A medias');
  p.limpio();
});

test('un rechazo gasta el intento: el siguiente lleva otra clave, y dos clics crean uno', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.js(`location.hash = '#/e/${await p.empresa()}/clientes/nuevo'`);
  await p.titulo('Crear cliente');
  await p.escribir('RUT', '12345678-0');
  await p.escribir('Razón social', 'Otro cliente');
  await p.apretar('Guardar');
  await p.rechazo('identificador_invalido');
  assert.equal(await p.js(`document.activeElement === __buscar('RUT') && document.activeElement.getAttribute('aria-invalid')`), 'true');
  assert.ok(await p.js(`document.getElementById(document.activeElement.getAttribute('aria-describedby').split(' ').at(-1)).textContent.includes('RUT')`));
  await p.captura('40-error-en-campo');
  await p.escribir('RUT', '22.222.222-2');
  await p.apretar('Guardar');
  await p.rechazo('cliente_repetido');
  assert.equal(await p.js(`document.activeElement === __buscar('RUT')`), true);
  await p.escribir('RUT', '12345678-5');
  p.falla({ metodo: 'POST', ruta: '/clientes$', accion: 'demora', segundos: 0.6 });
  await p.js(`(() => { const b = __buscar('Guardar'); b.click(); b.click(); })()`);
  await p.ve('Guardando…');
  assert.equal(await p.js(`__buscar('Guardando…').matches(':disabled')`), true);
  await p.titulo('Clientes');
  const envios = p.pedidos('POST', '/clientes');
  assert.equal(envios.length, 3);
  assert.equal(new Set(envios.map(({ clave }) => clave)).size, 3);
  p.limpio(/422/, /409/);
});

test('totales: nunca se ve uno viejo, y lo que llega tarde se ignora', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '1', '1000');
  await p.ve('Total: $1.190');
  p.falla({ metodo: 'POST', ruta: '/calculo$', accion: 'demora', segundos: 2 });
  await p.escribir('Cantidad', '2');
  assert.ok(!(await p.texto()).includes('$1.190'), 'el total viejo desaparece al escribir');
  await p.ve('Calculando…');
  await dormir(700); // el primer cálculo ya salió y viene lento
  await p.escribir('Cantidad', '3');
  await p.ve('Total: $3.570');
  await dormir(2000);
  await p.ve('Total: $3.570');
  assert.equal(p.pedidos('POST', '/calculo').length >= 3, true);

  p.falla({ metodo: 'POST', ruta: '/calculo$', accion: 'error' });
  await p.escribir('Cantidad', '4');
  await p.ve('No se pudo calcular el total');
  assert.ok(!(await p.texto()).includes('$3.570'));
  await p.captura('41-error-de-calculo');
  await p.apretar('Calcular de nuevo');
  await p.ve('Total: $4.760');

  await p.llegar('Descuento');
  await p.abajo();
  await p.abajo();
  await p.escribir('Valor del descuento', '5000');
  const rechazo = await p.rechazo('descuento_invalido');
  assert.equal(await p.js(`__buscar('Valor del descuento').getAttribute('aria-invalid')`), 'true');
  await p.escribir('Valor del descuento', '1000');
  await p.ve('Total: $3.570');
  assert.ok(!(await p.texto()).includes(rechazo));
  p.limpio(/500/, /422/);
});

test('números: se ve cómo se entendió y lo dudoso no se guarda', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '1.500', '1500,50');
  await p.llegar('Descripción');
  assert.equal(await p.valor('Cantidad'), '1.500');
  await p.hasta(`__buscar('Precio sin IVA').value === '1.500,5'`);
  await p.escribir('Cantidad', '2.5');
  await p.llegar('Descripción');
  await p.hasta(`__buscar('Cantidad').value === '2,5'`, 'dos y medio, y se ve cómo se entendió');
  await p.ve('Total: $4.464');
  await p.escribir('Precio sin IVA', '1.5');
  await p.apretar('Guardar borrador');
  await p.ve('¿Quisiste escribir 1,5?');
  await p.escribir('Precio sin IVA', '1500,50');
  await p.escribir('Cantidad', '1234.500');
  await p.apretar('Guardar borrador');
  await p.ve('¿Quisiste escribir 1234,500?');
  assert.equal(await p.valor('Cantidad'), '1234.500', 'no se cambia lo escrito');
  await p.hasta(`document.activeElement === __buscar('Cantidad')`);
  assert.equal(p.pedidos('POST', '/borradores').length, 0);
  await p.escribir('Cantidad', '1.500');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  const [envio] = p.pedidos('POST', '/borradores');
  assert.deepEqual(JSON.parse(envio.cuerpo).items[0], { descripcion: 'Pan', cantidad: '1500', precio_unitario: '1500.5', descuento: null, impuesto: 'iva' });

  await llenarItem(p, 'Queso', '0', '10');
  await p.apretar('Guardar borrador');
  assert.match(await p.rechazo('cantidad_invalida'), /^Ítem 2: /);
  await p.hasta(`document.activeElement === __buscar('Cantidad', 1)`, 'el foco va al ítem 2');
  p.limpio(/422/);
});

test('si alguien cambió el borrador, avisa y no pierde lo escrito', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');
  const ruta = `/empresas/${await p.empresa()}/borradores/${(await p.js('location.hash')).split('/').at(-1)}`;
  const { cliente_id, fecha, descuento_global, items, version } = await p.api('GET', ruta);
  await p.api('PUT', ruta, { cliente_id, fecha, descuento_global, items, version, notas: 'De otra persona' });
  await p.escribir('Notas', 'Lo mío');
  await p.apretar('Guardar borrador');
  await p.rechazo('version_desactualizada');
  await p.ve('no está guardado');
  assert.equal(await p.valor('Notas'), 'Lo mío');
  await p.captura('42-version-desactualizada');
  await p.apretar('Cargar lo último guardado');
  await p.ve('Se perderá lo que escribiste');
  await p.apretar('Cancelar');
  assert.equal(await p.valor('Notas'), 'Lo mío');
  await p.apretar('Cargar lo último guardado');
  await p.apretar('Sí, cargar');
  await p.hasta(`__buscar('Notas')?.value === 'De otra persona'`);
  p.limpio(/409/);
});

// Se pierde la respuesta al crear, otra persona edita lo creado, y se vuelve a guardar en el mismo formulario.
const FICHA_MIA = { identificador: '12345678-5', nombre: 'Nuevo Inventado', actividad: 'Lo mío', direccion: '', localidad: '', correo: '', telefono: '' };
const CREACIONES = {
  borrador: { nuevo: (e) => `#/e/${e}/borradores/nuevo`, titulo: 'Borrador', campo: 'Notas', dato: 'notas', guardar: 'Guardar borrador', ruta: (e) => `/empresas/${e}/borradores`, otro: 'Borrador' },
  cliente: { nuevo: (e) => `#/e/${e}/clientes/nuevo`, titulo: 'Crear cliente', campo: 'Giro', dato: 'actividad', guardar: 'Guardar', ruta: (e) => `/empresas/${e}/clientes`, otro: 'Cliente' },
  empresa: { nuevo: () => '#/empresas/nueva', titulo: 'Crear empresa', campo: 'Giro', dato: 'actividad', guardar: 'Guardar', ruta: () => '/empresas', otro: 'Mi empresa' },
};
/** Llena el formulario, pierde la respuesta y deja lo creado con un cambio ajeno. Devuelve su ruta en la API y cómo quedó. */
async function creadoYTocado(p, { campo, dato, guardar, ruta }) {
  const lugar = ruta(await p.empresa());
  if (dato === 'actividad') {
    await p.escribir('RUT', FICHA_MIA.identificador);
    await p.escribir('Razón social', FICHA_MIA.nombre);
  }
  await p.escribir(campo, 'Lo mío');
  p.falla({ metodo: 'POST', ruta: `${lugar}$`, accion: 'cortar_despues' });
  await p.apretar(guardar);
  await p.ve('getfactura no respondió');
  let creado;
  for (const { id } of (await p.api('GET', `${lugar}${dato === 'actividad' && lugar !== '/empresas' ? '?buscar=Nuevo' : ''}`)).datos) {
    const uno = await p.api('GET', `${lugar}/${id}`);
    if (uno[dato] === 'Lo mío') creado = uno;
  }
  assert.equal(creado.version, 1);
  const editable = dato === 'notas' ? { cliente_id: null, fecha: creado.fecha, descuento_global: null, items: [] } : FICHA_MIA;
  const tocado = await p.api('PUT', `${lugar}/${creado.id}`, { ...editable, [dato]: 'De otra persona', version: 1 });
  return { lugar: `${lugar}/${creado.id}`, tocado };
}

for (const [que, forma] of Object.entries(CREACIONES)) {
  test(`crear ${que} y perder la respuesta: reintentar no pisa lo que cambió otra persona`, async () => {
    const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
    const e = await p.empresa();
    await p.js(`location.hash = ${JSON.stringify(forma.nuevo(e))}`);
    await p.titulo(forma.titulo);
    // La empresa del formulario nuevo no está en la dirección: se da la que se conoce.
    p.empresa = async () => e;
    const { lugar, tocado } = await creadoYTocado(p, forma);
    for (const escrito of ['Lo mío', 'Lo mío, y más', 'Lo mío, otra vez']) {
      if (escrito !== 'Lo mío') await p.escribir(forma.campo, escrito);
      await p.apretar(forma.guardar);
      await p.rechazo('version_desactualizada');
      await p.ve('no está guardado');
      assert.equal(await p.valor(forma.campo), escrito, 'lo escrito sigue ahí');
      assert.deepEqual(await p.api('GET', lugar), tocado, 'lo de la otra persona también');
    }
    await p.apretar('Cargar lo último guardado');
    await p.ve('Se perderá lo que escribiste');
    await p.apretar('Sí, cargar');
    await p.titulo(forma.otro);
    await p.hasta(`__buscar('${forma.campo}')?.value === 'De otra persona'`);
    // Ya cargado, se guarda como siempre.
    await p.escribir(forma.campo, 'De los dos');
    await p.apretar(forma.guardar);
    await p.hasta(`document.getElementById('aviso').textContent.includes('guardado')`);
    const final = await p.api('GET', lugar);
    assert.deepEqual([final[forma.dato], final.version], ['De los dos', 3]);
    p.limpio(/ERR_EMPTY_RESPONSE|409/);
  });
}

test('crear un cliente desde el borrador y perder la respuesta: no pisa, y cargarlo no bota el borrador', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.escribir('Notas', 'Nota del borrador');
  await p.apretar('Crear cliente');
  await p.ve('Razón social');
  const { lugar, tocado } = await creadoYTocado(p, CREACIONES.cliente);
  await p.apretar('Guardar');
  await p.rechazo('version_desactualizada');
  assert.equal(await p.valor('Giro'), 'Lo mío');
  assert.deepEqual(await p.api('GET', lugar), tocado);
  await p.apretar('Cargar lo último guardado');
  await p.ve('Se perderá lo que escribiste');
  await p.apretar('Cancelar');
  assert.equal(await p.valor('Giro'), 'Lo mío');
  await p.apretar('Cargar lo último guardado');
  await p.apretar('Sí, cargar');
  await p.hasta(`!document.querySelector('dialog')`);
  await p.ve('Nuevo Inventado');
  assert.equal(await p.valor('Notas'), 'Nota del borrador');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  assert.equal((await leerBorrador(p, await abierto(p))).cliente_id, tocado.id);
  assert.deepEqual(await p.api('GET', lugar), tocado);
  p.limpio(/ERR_EMPTY_RESPONSE|409/);
});

test('se guarda con la versión que el formulario conoce, nunca con una recién leída', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.escribir('Notas', 'Primera');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  const lugar = `/empresas/${await p.empresa()}/borradores/${await abierto(p)}`;
  const { cliente_id, fecha, descuento_global, items } = await p.api('GET', lugar);
  const poner = (notas, version) => p.api('PUT', lugar, { cliente_id, fecha, descuento_global, items, notas, version });
  p.falla({ metodo: 'PUT', ruta: '/borradores/[^/]+$', accion: 'cortar_despues' });
  await p.escribir('Notas', 'Segunda');
  await p.apretar('Guardar borrador');
  await p.ve('getfactura no respondió');
  // Dos cambios ajenos, y el último deja lo mismo que se había enviado: igual no es la versión que se conoce.
  await poner('De otra persona', 2);
  const ajena = await poner('Segunda', 3);
  assert.equal(ajena.version, 4);
  await p.escribir('Notas', 'Tercera');
  await p.apretar('Guardar borrador');
  await p.rechazo('version_desactualizada');
  assert.deepEqual(await p.api('GET', lugar), ajena);
  assert.equal(await p.valor('Notas'), 'Tercera');
  p.limpio(/ERR_EMPTY_RESPONSE|409/);
});

test('salir con cambios sin guardar pide confirmar', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.escribir('Notas', 'Algo');
  await p.apretar('Clientes');
  await p.ve('¿Salir sin guardar?');
  await p.captura('43-salir-sin-guardar');
  await p.tecla('Escape', { numero: 27 });
  await p.hasta(`!document.querySelector('dialog')`);
  assert.equal(await p.valor('Notas'), 'Algo');
  assert.match(await p.js('location.hash'), /borradores\/nuevo$/);
  await p.apretar('Salir');
  await p.ve('¿Salir sin guardar?');
  await p.apretar('Cancelar');
  p.cdp('Page.reload').catch(() => {});
  for (let i = 0; i < 100 && !p.dialogos.length; i++) await dormir(25);
  assert.deepEqual(p.dialogos, ['beforeunload'], 'recargar también avisa');
  assert.equal(await p.valor('Notas'), 'Algo');
  await p.apretar('Clientes');
  await p.apretar('Salir sin guardar');
  await p.titulo('Clientes');
  p.limpio();
});

test('sesión vencida: se entra de nuevo sin perder lo escrito', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '1', '1000');
  await p.ve('Total: $1.190');
  await p.cdp('Network.clearBrowserCookies');
  await p.apretar('Guardar borrador');
  await p.ve('Tu sesión venció');
  await p.captura('44-sesion-vencida');
  await p.escribir('Clave', 'otra clave mala');
  await p.apretar('Entrar');
  await p.rechazo('credenciales_invalidas');
  await p.escribir('Clave', CLAVE);
  await p.apretar('Entrar');
  await p.ve('Borrador guardado.');
  assert.equal(await p.valor('Descripción'), 'Pan');
  const envios = p.pedidos('POST', '/borradores');
  assert.equal(new Set(envios.map(({ clave }) => clave)).size, 1);
  p.limpio(/401/);
});

test('a 390 px y con teclado: se cierra el programa, se abre de nuevo y se sigue editando', { skip: SIN_DISCO }, async () => {
  const p = await Pagina.abrir({ ancho: 390, teclado: true, directo: true });
  await crearTodo(p);
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await p.apretar('Guardar y ver vista previa');
  await p.titulo('Vista previa');
  await p.ve('$67.807');
  await p.apretar('Borradores');
  await p.titulo('Borradores');
  await p.apretar('Almacén Inventado Ltda.');
  await p.ve('Total: $67.807');
  const antes = await escrito(p);
  await p.captura('50-borrador-guardado', true);
  p.limpio();

  assert.equal(await p.programa.cerrar(), 0, 'SIGTERM cierra bien');
  const { base } = await p.programa.reabrir();
  await p.cdp('Network.clearBrowserCookies');
  await p.cdp('Page.navigate', { url: base });
  await p.titulo('Entrar');
  await p.escribir('Usuario', 'ana');
  await p.escribir('Clave', CLAVE);
  await p.apretar('Entrar');
  await p.titulo('Borradores'); // con una sola empresa entra directo
  await p.apretar('Almacén Inventado Ltda.');
  await p.ve('Total: $67.807');
  p.limpio(/401.*\/sesion$/);
  p.errores = [];
  assert.equal(await escrito(p), antes, 'vuelve todo lo guardado');
  await p.captura('51-borrador-reabierto', true);

  await p.escribir('Cantidad', '4', 0);
  await p.ve('Importe: $57.564');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  const e = await p.empresa();
  const { datos } = await p.api('GET', `/empresas/${e}/borradores`);
  assert.equal(datos.length, 1);
  assert.equal((await p.api('GET', `/empresas/${e}/borradores/${datos[0].id}`)).items[0].cantidad, '4');
  p.limpio();
});

test('programa cerrado con la pantalla abierta: avisa, no pierde lo escrito y al abrirlo se guarda una vez', { skip: SIN_DISCO }, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'Pan', '1', '1000');
  await p.ve('Total: $1.190');
  await p.programa.cerrar();
  await p.escribir('Notas', 'Escrito con el programa cerrado');
  await p.apretar('Guardar borrador');
  await p.ve('Revisa que el programa siga abierto');
  await p.ve('no está guardado');
  assert.equal(await p.valor('Descripción'), 'Pan');
  await p.captura('52-programa-cerrado');
  p.medio.apuntar((await p.programa.reabrir()).base);
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  assert.equal(await p.valor('Notas'), 'Escrito con el programa cerrado');
  const { datos } = await p.api('GET', `/empresas/${await p.empresa()}/borradores`);
  assert.equal(datos.length, 7, 'los 6 que no están descartados y este');
  p.limpio(/ERR_EMPTY_RESPONSE|ERR_CONNECTION/);
});

test('el papel no lleva filas que sobran: «Exento» en cero ni «Subtotal» sin descuento global', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  const filas = () => p.js(`[...document.querySelectorAll('.hoja .totales dt')].map((dt) => dt.textContent)`);
  const ver = async () => {
    await p.apretar('Guardar y ver vista previa');
    await p.titulo('Vista previa');
  };
  await p.escribir('Descripción', 'Asesoría');
  await p.escribir('Precio sin IVA', '50.000');
  await ver();
  assert.deepEqual(await filas(), ['Neto', 'IVA 19 %', 'Total']);
  await p.apretar('Seguir editando');
  await p.titulo('Borrador');
  await p.escribir('Descuento global', '5');
  await ver();
  assert.deepEqual(await filas(), ['Subtotal', 'Descuento global', 'Neto', 'IVA 19 %', 'Total']);
  p.limpio();
});

test('guía: cliente desde Clientes, guardar incompleto y seguir después, botón Imprimir', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Clientes');
  await p.titulo('Clientes');
  await p.apretar('Crear cliente');
  await p.titulo('Crear cliente');
  await borradorNuevo(p);
  await p.escribir('Notas', 'Sigo otro día');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await p.cdp('Page.reload');
  await p.hasta(`__buscar('Notas')?.value === 'Sigo otro día'`);
  await p.js('window.print = () => { window.__impresa = true; }');
  await p.apretar('Guardar y ver vista previa');
  await p.titulo('Vista previa');
  await p.apretar('Imprimir');
  assert.equal(await p.js('window.__impresa'), true);
  p.limpio();
});

test('dos ventanas con el mismo borrador: la segunda no pisa a la primera', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');
  const otra = await p.otraPestana();
  await otra.titulo('Mis empresas');
  await otra.js(`location.hash = ${JSON.stringify(await p.js('location.hash'))}`);
  await otra.titulo('Borrador');
  await otra.escribir('Notas', 'De la otra ventana');
  await otra.apretar('Guardar borrador');
  await otra.ve('Borrador guardado.');
  await p.escribir('Notas', 'Lo mío');
  await p.apretar('Guardar borrador');
  await p.rechazo('version_desactualizada');
  await p.ve('no está guardado');
  await p.ve('Cargar lo último guardado');
  assert.equal(await p.valor('Notas'), 'Lo mío');
  await otra.cdp('Page.reload');
  await otra.hasta(`__buscar('Notas')?.value === 'De la otra ventana'`);
  p.limpio(/409/);
  otra.limpio();
});

test('sesión cerrada en otra ventana a mitad de una edición: se entra y se guarda', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');
  await p.escribir('Notas', 'A medio escribir');
  const otra = await p.otraPestana();
  await otra.titulo('Mis empresas');
  await otra.apretar('Salir');
  await otra.titulo('Entrar');
  await p.apretar('Guardar borrador');
  await p.ve('Tu sesión venció');
  await p.escribir('Clave', CLAVE);
  await p.apretar('Entrar');
  await p.ve('Borrador guardado.');
  assert.equal(await p.valor('Notas'), 'A medio escribir');
  const id = (await p.js('location.hash')).split('/').at(-1);
  assert.equal((await p.api('GET', `/empresas/${await p.empresa()}/borradores/${id}`)).notas, 'A medio escribir');
  p.limpio(/401/);
});

for (const demora of [0, 0.6]) {
  test(`guardar con doble toque crea un solo borrador${demora ? ', aunque el programa tarde' : ''}`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho: 390, dedo: true, usuario: 'ana' });
    await borradorNuevo(p);
    await llenarItem(p, 'Pan', '1', '1000');
    await p.ve('Total: $1.190');
    if (demora) p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'demora', segundos: demora });
    await dormir(400); // que el primero no se junte con el toque anterior
    for (let i = 0; i < 2; i++) {
      p.ultimoToque = 0; // sin la espera entre toques: este sí es un doble toque
      await (await p.hundir('Guard'))();
    }
    await p.ve('Borrador guardado.');
    await dormir(300);
    assert.equal(p.pedidos('POST', '/borradores').length, 1);
    const { datos } = await p.api('GET', `/empresas/${await p.empresa()}/borradores`);
    assert.equal(datos.length, 7, 'los 6 que no están descartados y este');
    assert.equal(await p.valor('Descripción'), 'Pan');
    p.limpio();
  });
}

for (const ancho of [390, 1280]) {
  test(`primera vez, a ${ancho} px: crear el cliente desde el borrador no pierde lo escrito`, async () => {
    const p = await Pagina.abrir({ datos: true, usuario: 'ana', ancho, teclado: ancho === 1280 });
    await borradorNuevo(p);
    await llenarItem(p, 'Asesoría en diseño', '1', '50.000');
    await p.escribir('Notas', 'Pagan a 30 días');
    await p.apretar('Crear cliente');
    await p.ve('Crear cliente');
    await p.revisar('crear cliente en el borrador');
    // Cerrar con datos a medias pregunta. Volver atrás con el navegador, también.
    await p.escribir('Razón social', 'Cliente Nuevo Ltda.');
    await p.apretar('Cancelar');
    await p.ve('¿Salir sin guardar?');
    await p.apretar('Cancelar');
    assert.equal(await p.valor('Razón social'), 'Cliente Nuevo Ltda.');
    await p.js('history.back()');
    await p.ve('¿Salir sin guardar?');
    await p.apretar('Cancelar');
    assert.equal(await p.valor('Razón social'), 'Cliente Nuevo Ltda.');
    // Un error se ve ahí mismo, y nada se da por guardado.
    await p.escribir('RUT', '12.345.678-9');
    await p.apretar('Guardar');
    await p.rechazo('identificador_invalido');
    assert.doesNotMatch(await p.texto(), /Cliente guardado/);
    await p.escribir('RUT', '12.345.678-5');
    await p.apretar('Guardar');
    await p.hasta(`!document.querySelector('dialog')`);
    await p.ve('Cliente Nuevo Ltda. · RUT 12.345.678-5');
    assert.equal(await p.valor('Descripción'), 'Asesoría en diseño');
    assert.equal(await p.valor('Notas'), 'Pagan a 30 días');
    assert.equal(p.pedidos('POST', '/clientes').length, 2); // el rechazado y el bueno
    await p.apretar('Guardar borrador');
    await p.ve('Borrador guardado.');
    await p.cdp('Page.reload');
    await p.ve('Cliente Nuevo Ltda.');
    p.limpio(/422.*\/clientes$/);
  });
}

test('primera vez: Escape, de 1 a 5 veces, no bota la ficha del cliente', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.apretar('Crear cliente');
  await p.escribir('Razón social', 'Cliente Nuevo Ltda.');
  const escape = () => p.tecla('Escape', { numero: 27 });
  for (let veces = 1; veces <= 5; veces++) {
    for (let i = 0; i < veces; i++) { await escape(); await dormir(60); }
    const pregunta = veces % 2 === 1;
    await p.hasta(`document.querySelectorAll('dialog[open]').length === ${pregunta ? 2 : 1}`, `la ficha sigue después de ${veces} Escape`);
    if (pregunta) await p.apretar('Cancelar');
    assert.equal(await p.valor('Razón social'), 'Cliente Nuevo Ltda.');
  }
  await escape();
  await p.apretar('Salir sin guardar');
  await p.hasta(`!document.querySelector('dialog')`);
  await p.apretar('Crear cliente');
  await escape(); // vacía, se cierra sin preguntar
  await p.hasta(`!document.querySelector('dialog')`);
  p.limpio();
});

/** Cuenta lo que se anuncia: cada texto nuevo en una zona viva, y cuánto después de la última tecla. Devuelve cómo leerlo y partir de cero. */
async function contarAvisos(p) {
  await p.js(`(() => {
    let tecla = 0;
    window.__avisos = [];
    addEventListener('input', () => { tecla = performance.now(); }, true);
    new MutationObserver((cambios) => {
      for (const zona of new Set(cambios.map(({ target }) => (target.closest ? target : target.parentElement)?.closest('[role=status], [role=alert], [aria-live]')))) {
        if (zona?.textContent) __avisos.push({ texto: zona.textContent, espera: performance.now() - tecla });
      }
    }).observe(document.body, { subtree: true, childList: true, characterData: true });
  })()`);
  return async () => { const vistos = await p.js('__avisos'); await p.js('void (__avisos = [])'); return vistos; };
}

test('el lector de pantalla no oye un aviso por letra: espera a que se deje de escribir', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await llenarItem(p, 'P', '1', '1000');
  await p.ve('Total: $1.190');
  await dormir(1500);
  const avisos = await contarAvisos(p);
  const teclear = async (texto, pausa) => {
    for (const letra of texto) { await p.cdp('Input.insertText', { text: letra }); await dormir(pausa); }
  };

  await p.llegar('Descripción', -1);
  await teclear('an amasado de campo, a mano.', 200);
  await dormir(1500);
  assert.deepEqual(await avisos(), [], '28 letras y el mismo total: nada que decir');

  await p.escribir('Precio sin IVA', '2', -1);
  await teclear('000', 200);
  await p.ve('Total: $2.380');
  await dormir(1500);
  const total = await avisos();
  assert.deepEqual(total.map(({ texto }) => texto), ['Total: $2.380'], 'un total nuevo se dice una vez');
  assert.ok(total[0].espera > 900, `después de un silencio: ${total[0].espera} ms`);

  await p.llegar('Buscar cliente por nombre o RUT');
  await teclear('inventado 01', 250);
  await p.ve('Cliente inventado 01');
  await dormir(1500);
  const busqueda = await avisos();
  assert.equal(busqueda.length, 1, `12 letras, un aviso: ${JSON.stringify(busqueda)}`);
  assert.match(busqueda[0].texto, /^Resultados: \d+\.$/);

  // Una falla se dice apenas se sabe.
  p.falla({ metodo: 'POST', ruta: '/calculo$', accion: 'error' });
  await p.escribir('Cantidad', '2', -1);
  await p.ve('No se pudo calcular el total');
  await dormir(200);
  const falla = await avisos();
  assert.equal(falla.length, 1);
  assert.match(falla[0].texto, /^No se pudo calcular el total/);
  assert.ok(falla[0].espera < 900, `sin esperar el silencio: ${falla[0].espera} ms`);
});

test('el lector de pantalla oye cada búsqueda y cada «Calcular de nuevo», aunque el texto sea el mismo', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await dormir(1500);
  const avisos = await contarAvisos(p);
  const textos = async () => (await avisos()).map(({ texto }) => texto);
  for (const [buscado, dicho] of [['inventado 33', 'Resultados: 1.'], ['inventado 34', 'Resultados: 1.'],
    ['noexiste', 'Nada calza con lo que buscas. Prueba con otro nombre o RUT.'], ['tampoco', 'Nada calza con lo que buscas. Prueba con otro nombre o RUT.']]) {
    await p.escribir('Buscar cliente por nombre o RUT', buscado);
    await dormir(1600);
    assert.deepEqual(await textos(), [dicho], `al buscar «${buscado}»`);
  }

  for (let i = 0; i < 2; i++) p.falla({ metodo: 'POST', ruta: '/calculo$', accion: 'error' });
  await llenarItem(p, 'Pan', '1', '1000'); // sin precio no se pide el cálculo
  await p.ve('No se pudo calcular el total');
  await dormir(1500);
  const primera = await textos();
  assert.match(primera.at(-1), /^No se pudo calcular el total/);
  await p.apretar('Calcular de nuevo');
  await dormir(1600);
  assert.deepEqual(await textos(), [primera.at(-1)], 'la misma falla se dice otra vez');
  await p.apretar('Calcular de nuevo');
  await p.ve('Total: $1.190');
  await dormir(1500);
  assert.deepEqual(await textos(), ['Total: $1.190']);
});

test('un borrador nuevo trae un ítem puesto, y si nadie lo toca no estorba', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const enviado = (final) => JSON.parse(p.pedidos('POST', final).at(-1).cuerpo).items.map(({ descripcion }) => descripcion);
  await borradorNuevo(p);
  assert.equal(await p.js(`document.querySelectorAll('.item').length`), 1);
  await p.ve('Escribe lo que vendes para ver el total.');

  // Salir sin haber tocado nada no pregunta.
  await p.apretar('Clientes');
  await p.titulo('Clientes');

  // Solo con el cliente se guarda, y el ítem sigue ahí para llenarlo.
  await borradorNuevo(p);
  await p.apretar('Almacén Inventado Ltda.');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  assert.deepEqual(enviado('/borradores'), []);
  assert.equal(await p.js(`document.querySelectorAll('.item, [aria-invalid]').length`), 1);
  await p.apretar('Clientes');
  await p.titulo('Clientes');

  // Uno en blanco al principio: el total, el importe y el error de la API van al ítem que corresponde.
  await borradorNuevo(p);
  await p.apretar('Agregar ítem');
  await p.escribir('Descripción', 'Asesoría', 1);
  await p.escribir('Precio sin IVA', '50.000', 1);
  await p.ve('Total: $59.500');
  assert.deepEqual(await p.js(`[...document.querySelectorAll('.importe')].map((e) => e.textContent)`), ['Importe: —', 'Importe: $50.000']);
  await p.escribir('Cantidad', '0', 1);
  await p.apretar('Guardar borrador');
  await p.hasta(`__buscar('Cantidad', 1).getAttribute('aria-invalid') === 'true' && document.activeElement === __buscar('Cantidad', 1)`);
  await p.ve('Ítem 2:');
  assert.equal(await p.js(`__buscar('Cantidad', 0).hasAttribute('aria-invalid')`), false);
  await p.escribir('Cantidad', '2', 1);
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  assert.deepEqual(enviado('/borradores'), ['Asesoría']);
  p.limpio(/422/);
});

test('al guardar se marcan juntos todos los errores que la pantalla ve, con el foco en el primero', async () => {
  const marcados = (p) => p.js(`[...document.querySelectorAll('[aria-invalid]')].map((e) => __nombre(e))`);
  const enFoco = (p) => p.js(`__nombre(document.activeElement)`);
  const p = await Pagina.abrir({ ancho: 390 });
  await p.titulo('Te damos la bienvenida');
  await p.escribir('Clave', 'corta');
  await p.apretar('Crear mi cuenta');
  await p.ve('Las dos claves no son iguales.');
  assert.deepEqual(await marcados(p), ['Usuario', 'Clave', 'Repite la clave']);
  assert.equal(await enFoco(p), 'Usuario');
  assert.equal(p.pedidos('POST', '/inicio').length, 0);
  await p.escribir('Usuario', 'ana');
  await p.escribir('Clave', CLAVE);
  await p.escribir('Repite la clave', CLAVE);
  await p.apretar('Crear mi cuenta');
  await p.titulo('Mis empresas');

  await p.apretar('Crear mi empresa');
  await p.titulo('Crear empresa');
  await p.apretar('Guardar');
  await p.ve('Falta el RUT.');
  await p.ve('Falta la razón social.');
  assert.deepEqual(await marcados(p), ['RUT', 'Razón social']);
  assert.equal(await enFoco(p), 'RUT');
  assert.ok(await p.js(`document.activeElement.labels[0].getBoundingClientRect().top >= 0`), 'se ve el nombre del campo, no solo la caja');
  await p.escribir('RUT', '11.111.111-1');
  await p.escribir('Razón social', 'Empresa Inventada SpA');
  await p.apretar('Guardar');
  await p.titulo('Borradores');

  await borradorNuevo(p);
  await p.escribir('Precio sin IVA', '1.5', 0); // falta qué se vende, y el precio es dudoso
  await p.apretar('Agregar ítem');
  await p.escribir('Descripción', 'Pan', 1); // falta el precio
  await p.escribir('Descuento global', 'abc');
  await p.apretar('Guardar borrador');
  await p.ve('Escribe qué vendes, o quita este ítem.');
  assert.deepEqual(await marcados(p), ['Descripción', 'Precio sin IVA', 'Precio sin IVA', 'Descuento global en % (opcional)']);
  assert.equal(await enFoco(p), 'Descripción');
  assert.equal(p.pedidos('POST', '/borradores').length, 0);

  // Corregir uno no borra los demás.
  await p.escribir('Descripción', 'Queso', 0);
  await dormir(300);
  assert.deepEqual(await marcados(p), ['Precio sin IVA', 'Precio sin IVA', 'Descuento global en % (opcional)']);
  await p.escribir('Precio sin IVA', '1.500', 0);
  await p.escribir('Precio sin IVA', '1.000', 1);
  await p.escribir('Descuento global', '');
  assert.deepEqual(await marcados(p), []);
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await p.ve('Total: $2.975');
  p.limpio();
});

test('el precio se entiende con $ y con .-, y la cantidad no', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.escribir('Descripción', 'Asesoría', 0);
  for (const precio of ['$ 150.000', '150.000.-']) {
    await p.escribir('Precio sin IVA', precio, 0);
    await p.escribir('Cantidad', '$1', 0);
    await p.apretar('Guardar borrador');
    await p.ve('Usa solo números.');
    assert.equal(await p.js(`document.activeElement === __buscar('Cantidad', 0)`), true);
    assert.equal(await p.valor('Precio sin IVA'), '150.000');
  }
  await p.escribir('Cantidad', '1', 0);
  // Coma y tres cifras: antes se guardaba $150 sin avisar.
  await p.escribir('Precio sin IVA', '150,000', 0);
  await p.apretar('Guardar borrador');
  await p.ve('¿Quisiste escribir 150.000? Los miles van con punto.');
  await p.escribir('Precio sin IVA', '150.000', 0);
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await p.ve('Total: $178.500');
  p.limpio();
});

test('«Razón social» y «Giro» explican qué poner', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Mi empresa');
  await p.titulo('Mi empresa');
  for (const [campo, explica] of [['Razón social', /nombre legal/], ['Giro', /según el SII/]]) {
    const ayuda = await p.js(`__buscar('${campo}').getAttribute('aria-describedby').split(' ').map((id) => document.getElementById(id).textContent).join(' ')`);
    assert.match(ayuda, explica);
    assert.match(ayuda, /Ejemplo: /);
  }
  p.limpio();
});

for (const ancho of [390, 1280]) test(`el total se ve al escribir el precio y ningún aviso tapa nada, a ${ancho} px`, async () => {
  const p = await Pagina.abrir({ datos: true, ancho, usuario: 'ana' });
  /** Lo que se ve de un texto: dentro de la ventana y sin nada encima. */
  const aLaVista = (texto) => p.js(`[...document.querySelectorAll('p')].some((e) => {
    const r = e.getBoundingClientRect();
    return e.textContent === ${JSON.stringify(texto)} && r.height > 5 && r.top >= 0 && r.bottom <= innerHeight && e.contains(document.elementFromPoint(r.x + 5, r.y + r.height / 2));
  })`);
  /** Un aviso no puede estar encima de un control, esté donde esté la página. */
  const nadaTapado = async (texto) => {
    await p.ve(texto);
    assert.ok(await aLaVista(texto), `se ve «${texto}»`);
    assert.deepEqual(await p.js(`(() => {
      const tapados = [];
      const cajas = [...document.querySelectorAll('p')].filter((e) => e.textContent === ${JSON.stringify(texto)} && !e.classList.contains('voz') && __visible(e)).map((e) => e.getBoundingClientRect());
      const barra = document.querySelector('.barra')?.getBoundingClientRect();
      for (const e of document.querySelectorAll('main a, main button, main input, main select, main textarea')) {
        if (!__visible(e)) continue;
        const r = e.getBoundingClientRect();
        for (const c of cajas) {
          const enBarra = barra && c.top >= barra.top; // la barra tiene su propio lugar: lo que hay detrás se alcanza bajando
          if (enBarra && !e.closest('.barra')) continue;
          if (r.left < c.right && r.right > c.left && r.top < c.bottom && r.bottom > c.top) tapados.push(__nombre(e));
        }
      }
      return tapados;
    })()`), [], `nada queda bajo «${texto}»`);
  };
  const altoBarra = () => p.js(`document.querySelector('.barra').getBoundingClientRect().height`);

  await borradorNuevo(p);
  await llenarItem(p, 'Asesoría', '1', '50.000');
  await p.ve('Total: $59.500');
  assert.equal(await p.js(`__nombre(document.activeElement)`), 'Precio sin IVA');
  assert.ok(await aLaVista('Total: $59.500'), 'el total está a la vista con el foco en el precio');
  const alto = await altoBarra();

  await p.apretar('Crear cliente');
  await p.escribir('RUT', '12.345.678-5');
  await p.escribir('Razón social', 'Cliente Nuevo Ltda.');
  await p.apretar('Guardar');
  await nadaTapado('Cliente guardado. Falta guardar el borrador.');
  assert.equal(await altoBarra(), alto, 'el aviso cabe en el lugar del total');
  await p.apretar('Guardar borrador');
  await nadaTapado('Borrador guardado.');
  assert.equal(await altoBarra(), alto);
  await p.escribir('Precio sin IVA', '60.000');
  await p.ve('Total: $71.400');
  assert.ok(await aLaVista('Total: $71.400'), 'al escribir, el total vuelve');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');

  await p.apretar('Mi empresa');
  await p.titulo('Mi empresa');
  await p.apretar('Guardar');
  await nadaTapado('Datos guardados.');
  await p.recordar();
  await dormir(6300);
  assert.equal(await p.js(`document.getElementById('aviso').textContent`), '');
  await p.quietos('cuando el aviso se va');
  p.limpio();
});

test('Escape mientras la ficha dice «Guardando…» no la cierra', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.apretar('Crear cliente');
  await p.escribir('RUT', '12.345.678-5');
  await p.escribir('Razón social', 'Cliente Lento Ltda.');
  const abiertos = () => p.js(`document.querySelectorAll('dialog[open]').length`);
  const escape = async () => { for (let i = 0; i < 3; i++) { await p.tecla('Escape', { numero: 27 }); await dormir(60); } };

  p.falla({ metodo: 'POST', ruta: '/clientes$', accion: 'demora', segundos: 1 });
  p.falla({ metodo: 'POST', ruta: '/clientes$', accion: 'cortar_antes' });
  await p.apretar('Guardar');
  await p.ve('Guardando…');
  await escape();
  assert.equal(await abiertos(), 1, 'sigue la ficha, sin preguntas encima');
  await p.hasta(`!document.querySelector('dialog')`, 'el cliente se guarda y la ficha se cierra sola');
  await p.ve('Cliente Lento Ltda.');
  await p.ve('Cliente guardado. Falta guardar el borrador.');

  // Si el guardado falla, lo escrito sigue ahí, y Escape vuelve a preguntar.
  await p.apretar('Cambiar cliente');
  await p.apretar('Crear cliente');
  await p.escribir('RUT', '1.000.005-K');
  await p.escribir('Razón social', 'Cliente Cortado Ltda.');
  await p.apretar('Guardar');
  await p.ve('no está guardado');
  await p.tecla('Escape', { numero: 27 });
  await p.ve('¿Salir sin guardar?');
  await p.apretar('Cancelar');
  assert.equal(await p.valor('Razón social'), 'Cliente Cortado Ltda.');
});

test('primera vez: completar los datos que faltan devuelve al mismo borrador', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Cliente sin dirección');
  await p.titulo('Vista previa');
  const lugar = await p.js('location.hash');
  await p.apretar('Ir a los datos del cliente');
  await p.titulo('Cliente');
  await p.escribir('Dirección', 'Calle Inventada 9');
  await p.apretar('Guardar');
  await p.titulo('Vista previa');
  await p.ve('Datos guardados.');
  assert.equal(await p.js('location.hash'), lugar);
  assert.doesNotMatch(await p.texto(), /Falta la dirección/);

  // Desde el editor, por los datos de la empresa.
  await p.apretar('Cambiar empresa');
  await p.apretar('Empresa Sin Datos');
  await borradorNuevo(p);
  await p.apretar('Guardar borrador');
  await p.apretar('Ir a los datos de mi empresa');
  await p.titulo('Mi empresa');
  for (const [campo, valor] of [['Giro', 'Diseño'], ['Dirección', 'Calle Inventada 1'], ['Comuna', 'Ñuñoa']]) await p.escribir(campo, valor);
  await p.apretar('Guardar');
  await p.titulo('Borrador');
  await p.ve('Falta elegir el cliente.');
  assert.doesNotMatch(await p.texto(), /de la empresa/);
  // Entrando por el menú no hay a dónde volver.
  await p.apretar('Mi empresa');
  await p.titulo('Mi empresa');
  await p.apretar('Guardar');
  await p.ve('Datos guardados.');
  await p.titulo('Mi empresa');
  p.limpio();
});

test('primera vez: el RUT se entiende sin puntos ni guion, y se ve cómo se entendió', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Clientes');
  await p.titulo('Clientes');
  await p.apretar('Crear cliente');
  await p.titulo('Crear cliente');
  await p.escribir('RUT', '123456785');
  await p.escribir('Razón social', 'Abarrotes Inventados');
  await p.hasta(`__buscar('RUT').value === '12.345.678-5'`);
  // Con Enter, sin salir del campo. Uno malo se rechaza igual.
  await p.escribir('RUT', '123456784');
  await p.enter();
  await p.rechazo('identificador_invalido');
  assert.equal(await p.valor('RUT'), '12.345.678-4');
  // Sin guion y corto puede ser uno al que le falta el dígito: se pide, no se adivina.
  const enviados = p.pedidos('POST', '/clientes').length;
  for (const texto of ['18.914.093', '18914093', '100000K']) {
    await p.escribir('RUT', texto);
    await p.enter();
    await p.ve('Escribe el RUT con guion y su último dígito');
    assert.equal(await p.valor('RUT'), texto);
  }
  assert.equal(p.pedidos('POST', '/clientes').length, enviados);
  await p.escribir('RUT', '123456785');
  await p.enter();
  await p.titulo('Clientes');
  await p.ve('RUT 12.345.678-5');
  p.limpio(/422.*\/clientes$/);
});

test('«Borrador guardado.» no queda a la vista cuando ya hay algo sin guardar', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await borradorNuevo(p);
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await p.apretar('Agregar ítem');
  assert.doesNotMatch(await p.texto(), /guardado\./);
  await p.apretar('Quitar');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await p.escribir('Notas', 'Algo más');
  assert.doesNotMatch(await p.texto(), /guardado\./);
  p.limpio();
});

test('solo lectura: el lector mira y no tiene cómo cambiar', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'caro' });
  assert.equal(await p.hay('Crear borrador'), false);
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Vista previa');
  await p.ve('solo de lectura');
  for (const nombre of ['Marcar como completo', 'Volver a editar', 'Descartar', 'Seguir editando']) assert.equal(await p.hay(nombre), false, nombre);
  await p.captura('45-solo-lectura');
  await p.apretar('Mi empresa');
  await p.ve('Solo el dueño puede');
  assert.equal(await p.hay('Guardar'), false);
  await p.apretar('Clientes');
  await p.titulo('Clientes');
  assert.equal(await p.hay('Crear cliente'), false);
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Cliente');
  assert.equal(await p.hay('Guardar'), false);
  p.limpio();
});

test('faltantes y estados', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Cliente sin dirección');
  await p.titulo('Vista previa');
  await p.ve('Está marcado como completo, pero ahora le faltan datos');
  await p.ve('Falta la dirección del cliente.');
  await p.captura('46-completo-con-faltantes');
  await p.apretar('Ir a los datos del cliente');
  await p.titulo('Cliente');
  await p.apretar('Borradores');
  await p.titulo('Borradores');

  await p.apretar('Sin cliente');
  await p.ve('Falta elegir el cliente.');
  await p.ve('Falta agregar al menos un ítem.');
  await p.apretar('Guardar y ver vista previa');
  await p.titulo('Vista previa');
  assert.equal(await p.hay('Marcar como completo'), false);
  await p.apretar('Descartar');
  await p.ve('¿Descartar este borrador?');
  await p.apretar('Sí, descartar');
  await p.ve('Estado: Descartado');
  await p.ve(MARCA);
  assert.equal(await p.hay('Seguir editando'), false);
  assert.equal(await p.hay('Descartar'), false);

  await p.apretar('Borradores');
  await p.titulo('Borradores');
  await p.llegar('Mostrar');
  await p.abajo();
  await p.abajo();
  await p.hasta(`document.querySelectorAll('.lista li').length === 2 && location.hash.includes('estado=completo')`);
  await p.apretar('Cliente inventado 01');
  await p.titulo('Vista previa');
  await p.apretar('Volver a editar');
  await p.titulo('Borrador');
  assert.equal(await p.hay('Guardar borrador'), true);
  p.limpio();
});

test('listas: buscar, páginas, vacío, lentitud y error con reintento', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Clientes');
  await p.ve('Resultados: 50, página 1.');
  await p.apretar('Página siguiente');
  await p.ve('Resultados: 14, página 2.');
  p.falla({ metodo: 'GET', ruta: '/clientes$', accion: 'demora', segundos: 1.5 });
  await p.escribir('Buscar por nombre o RUT', 'inventado 0');
  await p.ve('Buscando…');
  await dormir(600); // la primera búsqueda ya salió y viene lenta
  await p.escribir('Buscar por nombre o RUT', 'ALMACEN');
  await p.ve('Resultados: 1.');
  await dormir(1500);
  await p.ve('Resultados: 1.');
  assert.match(await p.js('location.hash'), /clientes\?buscar=ALMACEN$/);
  await p.escribir('Buscar por nombre o RUT', 'nada de nada');
  await p.ve('Nada calza con lo que buscas');
  p.falla({ metodo: 'GET', ruta: '/clientes$', accion: 'cortar_antes' });
  await p.escribir('Buscar por nombre o RUT', 'zzz');
  await p.ve('getfactura no respondió');
  await p.apretar('Reintentar');
  await p.ve('Nada calza');

  p.falla({ metodo: 'GET', ruta: '/empresas/[^/]+$', accion: 'demora', segundos: 1 });
  await p.apretar('Borradores');
  await p.ve('Cargando…');
  await p.titulo('Borradores');
  p.falla({ metodo: 'GET', ruta: '/empresas/[^/]+$', accion: 'cortar_antes' });
  await p.apretar('Mi empresa');
  await p.titulo('No se pudo cargar');
  await p.captura('47-error-al-cargar');
  await p.apretar('Reintentar');
  await p.titulo('Mi empresa');
  p.limpio(/ERR_EMPTY_RESPONSE/);
});

for (const ancho of [320, 1280]) {
  test(`la lista dice qué se vendió y se busca por eso, a ${ancho} px`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, usuario: 'ana' });
    await p.ve('Resultados: 6.');
    const e = await p.empresa();
    const item = { cantidad: '1', precio_unitario: '1000', descuento: null, impuesto: 'iva' };
    for (const descripciones of [['<img src=x onerror=alert(2)>', 'Leña', 'Piñón', 'Leña seca'], ['Una mesa'],
      [`Reparación ${'de una descripción muy larga '.repeat(6)}`.trim(), 'Otra']]) {
      await p.api('POST', `/empresas/${e}/borradores`, { cliente_id: null, fecha: null, notas: '', descuento_global: null,
        items: descripciones.map((descripcion) => ({ ...item, descripcion })) });
    }
    const buscar = 'Buscar por cliente, RUT o lo que vendiste';
    const vendidos = () => p.js(`[...document.querySelectorAll('.vendido')].map((e) => e.textContent)`);
    const busca = async (texto, resultados) => {
      await p.escribir(buscar, texto);
      await p.hasta(`new URLSearchParams(location.hash.split('?')[1]).get('buscar') === ${JSON.stringify(texto)} && document.body.innerText.includes(${JSON.stringify(resultados)})`);
    };
    await busca('LENA', 'Resultados: 1.');
    assert.deepEqual(await vendidos(), ['Leña y 3 más'], 'lo que calzó, no lo primero');
    await busca('<img', 'Resultados: 2.');
    assert.ok((await vendidos()).includes('<img src=x onerror=alert(2)> y 3 más'));
    assert.equal(await p.js(`document.querySelectorAll('img').length`), 0, 'entra como texto');
    await busca('mesa', 'Resultados: 1.');
    assert.deepEqual(await vendidos(), ['Una mesa']);
    await busca('reparacion', 'Resultados: 1.');
    assert.match((await vendidos())[0], /^Reparación .*larga y 1 más$/);
    await busca('nada de nada', 'Nada calza con lo que buscas. Prueba con otra palabra o RUT.');

    await p.escribir(buscar, '');
    await p.ve('Resultados: 9.');
    assert.ok((await vendidos()).includes('Sin ítems'));
    assert.ok((await vendidos()).includes('Harina 25 kg'));
    // Lo largo se corta con puntos en un solo renglón, y «y 99 más» se sigue viendo entero.
    assert.deepEqual(await p.js(`[...document.querySelectorAll('.vendido')].filter((fila) => {
      const alto = parseFloat(getComputedStyle(fila).lineHeight);
      const caja = fila.closest('a').getBoundingClientRect(), mas = fila.children[1]?.getBoundingClientRect();
      return fila.getBoundingClientRect().height > alto + 1 || (mas && (mas.right > caja.right || mas.width < 20 || mas.height > alto + 1));
    }).map((e) => e.textContent)`), []);
    assert.ok((await vendidos()).includes(`${'W'.repeat(200)} y 99 más`));
    await p.revisar('lista con lo vendido');
    await p.captura('48-lo-vendido', true);
    p.limpio();
  });
}

// ---------- duplicar ----------

const COPIA = 'Es una copia, con fecha de hoy.';
const HOY = "[new Date().getFullYear(), new Date().getMonth() + 1, new Date().getDate()].map((n) => String(n).padStart(2, '0')).join('-')";
const abierto = async (p) => /borradores\/([^/]+)/.exec(await p.js('location.hash'))[1];
const leerBorrador = async (p, id) => p.api('GET', `/empresas/${await p.empresa()}/borradores/${id}`);
const listar = async (p, consulta = '') => (await p.api('GET', `/empresas/${await p.empresa()}/borradores${consulta}`)).datos;
const conCliente = async (p, nombre, estado) => (await listar(p, `?estado=${estado}`)).find(({ cliente }) => cliente?.nombre === nombre).id;
async function irABorradores(p, estado = '') {
  await p.js(`location.hash = '#/e/${await p.empresa()}/borradores${estado && `?estado=${estado}`}'`);
  await p.titulo('Borradores');
  await p.ve('Resultados:');
}

/** Quedó abierta la copia de `original`: lo mismo, de hoy, en borrador y con otro id. */
async function esCopia(p, original) {
  await p.titulo('Borrador');
  await p.ve(COPIA);
  assert.ok(await p.js(`(() => {
    const aviso = document.getElementById('aviso'), r = aviso.getBoundingClientRect();
    return aviso.textContent === '${COPIA}' && document.elementFromPoint(r.x + 5, r.y + r.height / 2) === aviso;
  })()`), 'nada tapa el aviso');
  const copia = await leerBorrador(p, await abierto(p));
  assert.notEqual(copia.id, original.id);
  assert.equal(copia.estado, 'borrador');
  assert.equal(copia.fecha, await p.js(HOY));
  for (const campo of ['cliente_id', 'items', 'descuento_global', 'notas', 'totales']) assert.deepEqual(copia[campo], original[campo], campo);
  assert.equal(await p.valor('Fecha'), copia.fecha);
  assert.deepEqual(await leerBorrador(p, original.id), original, 'el original queda igual');
  return copia;
}

for (const [ancho, modo] of [[390, 'dedo'], [1280, 'teclado']]) {
  test(`duplicar en la lista y dentro del borrador, en los tres estados, a ${ancho} px, con ${modo}`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, [modo]: true, usuario: 'ana' });
    let hechas = 0;
    for (const [nombre, estado] of [['Almacén Inventado Ltda.', 'borrador'], ['Cliente inventado 01', 'completo'], ['Cliente inventado 02', 'descartado']]) {
      const original = await leerBorrador(p, await conCliente(p, nombre, estado));
      await irABorradores(p, estado);
      await p.revisar(`lista ${estado}`);
      if (estado !== 'borrador') await p.captura(`60-duplicar-lista-${estado}`);
      await p.apretar(`Duplicar, ${nombre}`);
      await esCopia(p, original);
      await p.captura(`61-copia-de-${estado}`);
      assert.equal(p.pedidos('POST', '/borradores').length, ++hechas, 'un toque, una copia');

      await dormir(1100); // recién abierta una copia, otro toque en «Duplicar» no cuenta
      await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/${original.id}'`);
      await p.titulo(estado === 'borrador' ? 'Borrador' : 'Vista previa');
      await p.revisar(`dentro ${estado}`);
      await p.apretar('Duplicar');
      await esCopia(p, original);
      assert.equal(p.pedidos('POST', '/borradores').length, ++hechas);
      await dormir(1100);
    }
    p.limpio();
  });
}

for (const demora of [0, 0.5]) {
  test(`duplicar con toques seguidos hace una sola copia${demora ? ', aunque el programa tarde' : ''}`, async () => {
    const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
    const veces = async (cuantas) => {
      for (let i = 0; i < 6; i++) {
        await p.js(`__buscar('Duplicar')?.click()`); // el botón que haya: el del original o, ya abierta, el de la copia
        await dormir(60);
      }
      await p.titulo('Borrador');
      await p.ve(COPIA);
      await p.js(`__buscar('Duplicar')?.click()`);
      await dormir(700);
      assert.equal(p.pedidos('POST', '/borradores').length, cuantas);
      await dormir(600);
    };
    const id = await conCliente(p, 'Almacén Inventado Ltda.', 'borrador');
    const completo = await conCliente(p, 'Cliente inventado 01', 'completo');
    const lento = () => demora && p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'demora', segundos: demora });
    await irABorradores(p, 'completo');
    lento();
    await veces(1);
    for (const [n, uno, titulo] of [[2, id, 'Borrador'], [3, completo, 'Vista previa']]) {
      await irABorradores(p);
      await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/${uno}'`);
      await p.titulo(titulo);
      lento();
      await veces(n);
    }
    // Pasado ese rato, la copia también se puede duplicar.
    const copia = await leerBorrador(p, await abierto(p));
    await p.apretar('Duplicar');
    await p.hasta(`!location.hash.includes('${copia.id}')`);
    await esCopia(p, copia);
    p.limpio();
  });
}

test('duplicar: si se corta la respuesta se dice, y reintentar no hace otra copia', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const id = await conCliente(p, 'Almacén Inventado Ltda.', 'borrador');
  const original = await leerBorrador(p, id);
  const antes = (await listar(p)).length;
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'cortar_despues' });
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await p.ve('getfactura no respondió');
  await p.titulo('Borradores');
  assert.deepEqual(await leerBorrador(p, id), original);
  await p.captura('62-duplicar-sin-respuesta');
  // Desde otra vista del mismo borrador sigue siendo el mismo intento.
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');
  await p.apretar('Duplicar');
  await esCopia(p, original);
  let envios = p.pedidos('POST', '/borradores');
  assert.equal(envios.length, 2);
  assert.deepEqual(envios[0], envios[1], 'lo mismo, con la misma clave');
  assert.equal((await listar(p)).length, antes + 1);

  // Entre medio cambia el original: la copia es una sola y lleva lo que se ve.
  await dormir(1100);
  await irABorradores(p);
  await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/${id}'`);
  await p.ve('Total: $67.807');
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'cortar_despues' });
  await p.apretar('Duplicar');
  await p.ve('getfactura no respondió');
  await p.escribir('Notas', 'Entregar el lunes');
  await p.apretar('Duplicar');
  await p.ve(COPIA);
  assert.equal(await p.valor('Notas'), 'Entregar el lunes');
  envios = p.pedidos('POST', '/borradores').slice(2);
  assert.deepEqual(envios[0], envios[1]);
  assert.equal((await listar(p)).length, antes + 2);
  p.limpio(/ERR_EMPTY_RESPONSE/);
});

/** Se duplica desde la lista y se pierde la respuesta. Devuelve el original y la copia que sí quedó hecha. */
async function copiaPerdida(p) {
  const id = await conCliente(p, 'Almacén Inventado Ltda.', 'borrador');
  const antes = new Set((await listar(p)).map((uno) => uno.id));
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'cortar_despues' });
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await p.ve('getfactura no respondió');
  return { id, copia: (await listar(p)).find((uno) => !antes.has(uno.id)).id, antes: antes.size };
}
async function abrirBorrador(p, id) {
  await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/${id}'`);
  await p.hasta(`location.hash.endsWith('${id}') && document.querySelector('h1')?.textContent === 'Borrador' && __buscar('Guardar borrador')`);
}

for (const cambia of [true, false]) {
  test(`duplicar: reintentar no toca la copia en que ya se trabajó, ${cambia ? 'y el original cambió' : 'y el original sigue igual'}`, async () => {
    const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
    const { id, copia, antes } = await copiaPerdida(p);
    await abrirBorrador(p, copia);
    await p.escribir('Notas', 'Trabajo sobre la copia');
    await p.apretar('Guardar borrador');
    await p.ve('Borrador guardado.');
    const trabajada = await leerBorrador(p, copia);
    await abrirBorrador(p, id);
    if (cambia) await p.escribir('Notas', 'Nota del original');
    await p.apretar('Duplicar');
    await p.ve(COPIA);
    await esCopia(p, await leerBorrador(p, id));
    assert.notEqual(await abierto(p), copia);
    assert.deepEqual(await leerBorrador(p, copia), trabajada, 'lo escrito en la copia sigue ahí');
    assert.equal((await listar(p)).length, antes + 2);
    const claves = p.pedidos('POST', '/borradores').map(({ clave }) => clave);
    assert.equal(claves[0], claves[1], 'primero repite');
    assert.notEqual(claves[1], claves[2], 'después, clave nueva');
    p.limpio(/ERR_EMPTY_RESPONSE/);
  });
}

test('duplicar: si la copia perdida se descartó, reintentar hace otra', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const { id, copia } = await copiaPerdida(p);
  await p.api('POST', `/empresas/${await p.empresa()}/borradores/${copia}/estado`, { estado: 'descartado', version: 1 });
  await abrirBorrador(p, id);
  await p.escribir('Notas', 'Nota del original');
  await p.apretar('Duplicar');
  await p.ve(COPIA);
  await esCopia(p, await leerBorrador(p, id));
  assert.equal((await leerBorrador(p, copia)).estado, 'descartado');
  p.limpio(/ERR_EMPTY_RESPONSE/);
});

test('duplicar: si alguien toca la copia justo antes de corregirla, no se pisa', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const { id, copia, antes } = await copiaPerdida(p);
  await abrirBorrador(p, id);
  await p.escribir('Notas', 'Nota del original');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  p.falla({ metodo: 'PUT', ruta: `/borradores/${copia}$`, accion: 'demora', segundos: 1.5 });
  await p.apretar('Duplicar');
  for (let i = 0; !p.pedidos('PUT', `/borradores/${copia}`).length && i < 100; i++) await dormir(10);
  const { cliente_id, fecha, descuento_global, items } = await leerBorrador(p, copia);
  // Va directo al programa: por el intermediario gastaría la demora, que es para el de la pantalla.
  const tocada = await p.api('PUT', `/empresas/${await p.empresa()}/borradores/${copia}`, { cliente_id, fecha, descuento_global, items, notas: 'De otra persona', version: 1 });
  assert.equal(tocada.version, 2);
  await p.ve(COPIA);
  assert.notEqual(await abierto(p), copia);
  await esCopia(p, await leerBorrador(p, id));
  assert.deepEqual(await leerBorrador(p, copia), tocada);
  assert.equal((await listar(p)).length, antes + 2);
  p.limpio(/ERR_EMPTY_RESPONSE|409/);
});

for (const otra of [false, true]) {
  test(`duplicar: si se pierde también la corrección de la copia, reintentar no hace otra${otra ? ', aunque el original cambie de nuevo' : ''}`, async () => {
    const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
    const { id, copia, antes } = await copiaPerdida(p);
    await abrirBorrador(p, id);
    await p.escribir('Notas', 'Nota del original');
    await p.apretar('Guardar borrador');
    await p.ve('Borrador guardado.');
    p.falla({ metodo: 'PUT', ruta: `/borradores/${copia}$`, accion: 'cortar_despues' });
    await p.apretar('Duplicar');
    await p.ve('getfactura no respondió');
    if (otra) {
      await p.escribir('Notas', 'Otra nota del original');
      await p.apretar('Guardar borrador');
      await p.ve('Borrador guardado.');
    }
    await p.apretar('Duplicar');
    await p.ve(COPIA);
    assert.equal(await abierto(p), copia);
    await esCopia(p, await leerBorrador(p, id));
    assert.equal((await listar(p)).length, antes + 1);
    p.limpio(/ERR_EMPTY_RESPONSE/);
  });
}

test('duplicar: al otro día, reintentar corrige la fecha de la copia que nadie tocó', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const { id, copia, antes } = await copiaPerdida(p);
  const original = await leerBorrador(p, id);
  await p.js(`void (Date.prototype.getFullYear = () => 2027)`);
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await esCopia(p, original);
  assert.equal(await abierto(p), copia);
  assert.match((await leerBorrador(p, copia)).fecha, /^2027-/);
  assert.equal((await listar(p)).length, antes + 1);
  p.limpio(/ERR_EMPTY_RESPONSE/);
});

test('duplicar y cambiar de vista: se avisa cómo terminó, también si otro toque llega entre medio', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const id = await conCliente(p, 'Almacén Inventado Ltda.', 'borrador');
  const antes = (await listar(p)).length;
  const HECHA = 'La copia quedó hecha. Está en Borradores.';
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'retener' });
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await abrirBorrador(p, id);
  await p.apretar('Duplicar');
  await p.ve('Todavía se está haciendo la otra copia.');
  await p.liberar();
  await p.ve(HECHA);
  assert.equal(await abierto(p), id, 'nadie saca a la persona de donde está');
  assert.equal((await listar(p)).length, antes + 1);

  // Termina mientras la otra vista todavía carga: el aviso espera.
  await dormir(1100);
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'demora', segundos: 0.3 });
  p.falla({ metodo: 'GET', ruta: '/empresas/[^/]+$', accion: 'demora', segundos: 1 });
  await p.apretar('Duplicar');
  await p.apretar('Clientes');
  await p.titulo('Clientes');
  await p.ve(HECHA);

  await dormir(1100);
  await irABorradores(p);
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'sin_espacio' });
  await p.js(`(() => { const real = fetch; window.fetch = async (...a) => { if (a[1]?.method === 'POST') await new Promise((r) => setTimeout(r, 500)); return real(...a); }; })()`);
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await dormir(100);
  await p.apretar('Clientes');
  await p.titulo('Clientes');
  await p.ve('No se pudo duplicar. No queda espacio en el disco.');
  p.limpio(/507/);
});

test('duplicar sigue andando si el reloj del equipo se atrasa', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await p.ve(COPIA);
  await dormir(1100);
  await p.js(`(() => { const real = Date.now.bind(Date); Date.now = () => real() - 3600_000; })()`);
  await p.apretar('Duplicar');
  await dormir(700);
  assert.equal(p.pedidos('POST', '/borradores').length, 2);
  p.limpio();
});

test('duplicar: si falla se dice, el original queda igual y se puede reintentar', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const id = await conCliente(p, 'Cliente inventado 01', 'completo');
  const original = await leerBorrador(p, id);
  const antes = (await listar(p)).length;
  await irABorradores(p);
  const alLado = async (cuando) => assert.deepEqual(await p.js(`[...document.querySelectorAll('.lista li')].filter((fila) => {
    const [a, b] = [fila.querySelector('a'), fila.querySelector('button')].map((e) => e.getBoundingClientRect());
    return b.left < a.right || b.top > a.bottom;
  }).map((fila) => fila.innerText.slice(0, 40))`), [], `cada «Duplicar» queda al lado de su borrador, ${cuando}`);
  await alLado('también con textos largos');
  p.falla({ metodo: 'GET', ruta: `/borradores/${id}$`, accion: 'error' });
  await p.apretar('Duplicar, Cliente inventado 01');
  await p.ve('Algo falló por dentro.');
  p.falla({ metodo: 'POST', ruta: '/borradores$', accion: 'sin_espacio' });
  await p.apretar('Duplicar, Cliente inventado 01');
  await p.ve('No queda espacio en el disco.');
  await alLado('también si falla');
  assert.equal((await listar(p)).length, antes);
  await p.captura('63-duplicar-sin-espacio');
  await p.revisar('duplicar sin espacio');
  await p.apretar('Duplicar, Cliente inventado 01');
  await esCopia(p, original);
  assert.equal((await listar(p)).length, antes + 1);
  p.limpio(/50[07]/);
});

test('duplicar con cambios sin guardar: primero se guardan, y se copia lo que se ve', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const id = await conCliente(p, 'Almacén Inventado Ltda.', 'borrador');
  await p.apretar('Almacén Inventado Ltda.');
  await p.titulo('Borrador');

  // Lo que no se puede guardar no se copia.
  await p.escribir('Cantidad', '1234.500');
  await p.apretar('Duplicar');
  await p.ve('¿Quisiste escribir 1234,500?');
  await p.escribir('Cantidad', '7');
  p.falla({ metodo: 'PUT', ruta: '/borradores/[^/]+$', accion: 'sin_espacio' });
  await p.apretar('Duplicar');
  await p.ve('no está guardado');
  assert.equal(p.pedidos('POST', '/borradores').length, 0, 'ninguna copia');
  assert.equal((await leerBorrador(p, id)).items[0].cantidad, '3');

  await p.apretar('Duplicar');
  await p.ve(COPIA);
  assert.equal(await p.valor('Cantidad'), '7');
  assert.equal((await leerBorrador(p, id)).items[0].cantidad, '7', 'el original quedó guardado');
  await esCopia(p, await leerBorrador(p, id));

  // Uno nuevo no tiene qué duplicar hasta que se guarda.
  await borradorNuevo(p);
  assert.equal(await p.hay('Duplicar'), false);
  await llenarItem(p, 'Pan', '1', '1000');
  await p.apretar('Guardar borrador');
  await p.ve('Borrador guardado.');
  await dormir(1100);
  const pan = await leerBorrador(p, await abierto(p));
  await p.apretar('Duplicar');
  await p.hasta(`!location.hash.includes('${pan.id}')`);
  await esCopia(p, pan);
  p.limpio(/507/);
});

test('duplicar desde una lista vieja: si el borrador cambió, se avisa y no se copia', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const id = await conCliente(p, 'Almacén Inventado Ltda.', 'borrador');
  await p.ve('$67.807');
  const { version, cliente_id, fecha, descuento_global, items } = await leerBorrador(p, id);
  await dormir(1100); // la hora del cambio va en segundos
  await p.api('PUT', `/empresas/${await p.empresa()}/borradores/${id}`, { version, cliente_id, fecha, descuento_global, items: [items[0]], notas: '' });
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await p.ve('Este borrador cambió después de cargar la lista.');
  assert.equal(p.pedidos('POST', '/borradores').length, 0);
  await p.apretar('Cargar lo último guardado');
  await p.hasta(`!document.body.innerText.includes('$67.807')`);
  await p.apretar('Duplicar, Almacén Inventado Ltda.');
  await esCopia(p, await leerBorrador(p, id));
  p.limpio();
});

test('un lector no ve «Duplicar»', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'caro' });
  for (const [nombre, estado] of [['Almacén Inventado Ltda.', 'borrador'], ['Cliente inventado 01', 'completo'], ['Cliente inventado 02', 'descartado']]) {
    await irABorradores(p, estado);
    assert.equal(await p.hay('Duplicar'), false, `lista ${estado}`);
    await p.apretar(nombre);
    await p.titulo('Vista previa');
    assert.equal(await p.hay('Duplicar'), false, `dentro ${estado}`);
  }
  p.limpio();
});

for (const ancho of [390, 1280]) {
  test(`duplicar con la letra al doble y el equipo en oscuro, con teclado, a ${ancho} px`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, teclado: true, usuario: 'ana' });
    await p.cdp('Page.setFontSizes', { fontSizes: { standard: 32, fixed: 26 } });
    await p.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
    assert.equal(await p.js(`getComputedStyle(document.documentElement).fontSize + matchMedia('(prefers-color-scheme: dark)').matches`), '32pxtrue');
    const original = await leerBorrador(p, await conCliente(p, 'Cliente inventado 01', 'completo'));
    await irABorradores(p, 'completo');
    await p.revisar('lista grande');
    await p.captura('64-grande-oscuro-lista');
    await p.apretar('Duplicar, Cliente inventado 01');
    await esCopia(p, original);
    await p.captura('65-grande-oscuro-copia');
    await dormir(1100);
    await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/${original.id}'`);
    await p.titulo('Vista previa');
    await p.revisar('vista previa grande');
    await p.captura('66-grande-oscuro-dentro');
    await p.apretar('Duplicar');
    await esCopia(p, original);
    p.limpio();
  });
}

// ---------- planilla ----------

const TITULOS = 'documento;rut;fecha;descripcion;cantidad;exento;notas;precio';
const VENTAS = ['1;22222222-2;24-12-2026;Harina 25 kg;3;no;Entregar en la mañana;15.990', '1;22222222-2;24-12-2026;Arriendo;1;sí;;20.000',
  '2;22222222-2;25-12-2026;Azúcar;2,5;no;;1.000'];
const AMBAS = '2 borradores, $80.059 en total. Precios sin IVA; total con IVA.';
let planillas = 0;

async function irAPlanilla(p) {
  await irABorradores(p);
  await p.apretar('Cargar planilla…');
  await p.titulo('Cargar planilla');
}
/** Elige el archivo con el botón, como la persona: se abre la ventana del navegador y ahí se escoge. */
async function elegir(p, filas, { con = 'Elegir planilla…', archivo = join(carpeta, `ventas-${++planillas}.csv`) } = {}) {
  writeFileSync(archivo, typeof filas === 'string' ? filas : [TITULOS, ...filas].join('\r\n'));
  await p.cdp('Page.setInterceptFileChooserDialog', { enabled: true });
  const abierta = new Promise((resolver) => { p.ventana = resolver; });
  await p.apretar(con);
  const { backendNodeId } = await abierta;
  await p.cdp('DOM.setFileInputFiles', { files: [archivo], backendNodeId });
  return archivo;
}
async function bajarEjemplo(p) {
  const bajadas = mkdtempSync(join(carpeta, 'bajadas-'));
  await navegador.pedir('Browser.setDownloadBehavior', { behavior: 'allow', browserContextId: p.perfil, downloadPath: bajadas });
  await p.apretar('Guardar planilla de ejemplo');
  await p.ve('Planilla de ejemplo guardada.');
  for (let i = 0; i < 200; i++) {
    try {
      const texto = readFileSync(join(bajadas, 'planilla-de-ejemplo.csv'), 'utf8');
      if (texto) return texto;
    } catch { /* todavía no llega */ }
    await dormir(25);
  }
  throw new Error('El ejemplo no se guardó');
}
const conFoco = (p, texto) => p.hasta(`document.activeElement.matches('h2') && document.activeElement.textContent === ${JSON.stringify(texto)}`, `el foco va a «${texto}»`);
const totalAbajo = (p) => p.js(`(() => {
  const barra = document.querySelector('.barra'), r = barra.getBoundingClientRect(), b = barra.querySelector('button').getBoundingClientRect();
  return { texto: barra.querySelector('p').innerText, entera: r.top >= 0 && r.bottom <= innerHeight && b.bottom <= innerHeight, alto: r.height / innerHeight };
})()`);
const deEmpresa = async (p) => (await p.api('GET', `/empresas/${await p.empresa()}/borradores`)).datos;
const SIN_PLANILLA = { skip: !BINARIO && 'el servidor de ejemplo no lee planillas: usa GETFACTURA_BIN' };

for (const [ancho, letra, modo] of [[390, 16, 'dedo'], [390, 32, 'teclado'], [1280, 16, 'teclado'], [1280, 16, 'raton']]) {
  test(`planilla: ejemplo, errores, corregir, crear y descartar, a ${ancho} px, letra de ${letra}, con ${modo}`, SIN_PLANILLA, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, [modo]: true, usuario: 'ana' });
    const oscuro = letra === 32;
    await p.cdp('Page.setFontSizes', { fontSizes: { standard: letra, fixed: letra } });
    if (oscuro) await p.cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
    const mirar = async (nombre) => { await p.revisar(nombre); await p.captura(`${nombre}-letra-${letra}`); };
    const antes = (await deEmpresa(p)).length;
    await irAPlanilla(p);
    await p.ve('Crea muchos borradores de una vez, desde una planilla de Excel.');
    await p.ve('un precio mostrado sin decimales llega sin ellos');
    assert.equal(await p.hay('Crear cliente'), false, 'ya tiene clientes');
    await mirar('70-planilla');

    const ejemplo = await bajarEjemplo(p);
    assert.match(ejemplo, /^\ufeffdocumento;.*;precio\r\n/, 'llega tal cual, con la marca que Excel necesita');

    // Con errores no hay cómo crear. Se corrige el mismo archivo y se elige de nuevo.
    const archivo = await elegir(p, [VENTAS[0], VENTAS[1].replace('20.000', '2.5'), VENTAS[2].replace('2,5', '2.5')]);
    await p.hasta(`document.activeElement.matches('h2') && document.activeElement.textContent.startsWith('Hay 2 errores en ventas-')`);
    const { errores } = JSON.parse(await p.js(`fetch('/api/v1/empresas/${await p.empresa()}/planilla/revisar', { method: 'POST', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(${p.pedidos('POST', '/planilla/revisar')[0].cuerpo}) }).then((r) => r.text())`));
    assert.deepEqual(await p.js(`[...document.querySelectorAll('.caja.falla li')].map((e) => e.textContent)`), errores.map(({ mensaje }) => mensaje), 'tal como vienen');
    assert.equal(await p.js(`document.querySelectorAll('.barra').length`), 0);
    await mirar('71-planilla-errores');
    await elegir(p, VENTAS, { con: 'Elegir el archivo corregido', archivo });
    await conFoco(p, '2 borradores por crear');
    await p.ve('Panadería Ejemplo SpA, desde ventas-');
    assert.equal(await p.js(`document.querySelectorAll('.caja.falla:not([hidden])').length`), 0, 'los errores de antes ya no están');
    assert.ok(await p.js(`document.activeElement.getBoundingClientRect().top < innerHeight / 4 || scrollY + innerHeight >= document.documentElement.scrollHeight - 1`), 'el resultado queda arriba, a la vista');

    const barra = await totalAbajo(p);
    assert.equal(barra.texto, AMBAS);
    assert.ok(barra.entera && barra.alto < 0.5, JSON.stringify(barra));
    assert.equal((await deEmpresa(p)).length, antes, 'revisar no crea');
    await mirar('72-planilla-revisar');
    await p.apretar('Almacén Inventado Ltda.');
    await p.ve('3 × $15.990 · IVA 19 %');
    await p.ve('1 × $20.000 · Exento');
    await p.ve('Notas: Entregar en la mañana');
    await p.ve('24 de diciembre de 2026');
    await mirar('73-planilla-abierto');

    if (modo === 'teclado') {
      await p.llegar('Crear 2 borradores');
      await p.enter();
      await p.ve('Para crear, aprieta la barra espaciadora.');
      assert.equal(p.pedidos('POST', '/planilla').length, 0, 'Enter no crea');
      assert.equal((await totalAbajo(p)).texto, AMBAS, 'el total sigue a la vista');
      await p.tecla(' ', { code: 'Space', numero: 32, texto: ' ' });
    } else await p.apretar('Crear 2 borradores');
    await conFoco(p, 'Se crearon 2 borradores');
    assert.equal((await deEmpresa(p)).length, antes + 2);
    await mirar('74-planilla-lista');

    // La misma otra vez: lo dice, no ofrece crear, y deja descartar.
    await elegir(p, VENTAS, { con: 'Cargar otra planilla', archivo });
    await conFoco(p, 'Nada nuevo por crear');
    await p.ve('Todo lo de esta planilla ya se cargó antes.');
    assert.equal(await p.js(`document.querySelectorAll('.barra').length`), 0);
    await mirar('75-planilla-ya-cargada');
    await p.apretar('Descartar lo que cargué');
    await p.ve('¿Descartar lo que cargaste?');
    await p.apretar('Sí, descartar');
    await p.ve('Se descartaron 2 borradores.');
    await p.ve('No se crea: ya se cargó el');
    await p.ve('y se descartó.');
    assert.equal((await deEmpresa(p)).length, antes);
    p.limpio();
  });
}

test('planilla: solo lo nuevo, y repetir lo ya cargado se elige aparte', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await irAPlanilla(p);
  const archivo = await elegir(p, VENTAS);
  await p.apretar('Crear 2 borradores');
  await conFoco(p, 'Se crearon 2 borradores');
  await elegir(p, [...VENTAS, '3;22222222-2;25-12-2026;Sal;1;no;;100', '1;22222222-2;25-12-2026;Otra cosa;1;no;;100'].toSpliced(4, 1), { archivo });
  await conFoco(p, '1 borrador por crear');
  await p.ve('De los 3 de la planilla, 2 ya se cargaron antes.');
  assert.equal(await p.hay('Crear 1 borrador nuevo'), true);
  assert.match((await totalAbajo(p)).texto, /^1 borrador, \$119 en total/);
  await p.captura('76-planilla-solo-lo-nuevo');
  await p.apretar('Crear también los que ya se cargaron');
  await conFoco(p, '3 borradores por crear');
  assert.equal(await p.js(`document.querySelector('input[type=checkbox]').checked`), true);
  await p.ve('Se crea otra vez: ya se cargó el');
  await p.apretar('Crear 3 borradores');
  await conFoco(p, 'Se crearon 3 borradores');
  assert.equal(JSON.parse(p.pedidos('POST', '/planilla').at(-1).cuerpo).repetir, true);
  await elegir(p, ['1;22222222-2;25-12-2026;Otra cosa;1;no;;100']);
  await p.ve('El 1 de este cliente ya se cargó con otros datos. Se crea.');
  p.limpio();
});

test('planilla: el botón de crear parte apagado un segundo, y dos toques crean una vez', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await irAPlanilla(p);
  const antes = (await deEmpresa(p)).length;
  await p.js(`void new MutationObserver(() => {
    const crear = document.querySelector('.barra button');
    if (!crear || window.__nacio) return;
    window.__nacio = performance.now();
    window.__apagado = crear.disabled;
    new MutationObserver(() => { window.__demora ??= performance.now() - window.__nacio; }).observe(crear, { attributes: true });
  }).observe(document.body, { childList: true, subtree: true })`);
  await elegir(p, VENTAS);
  await p.hasta('window.__demora > 0');
  assert.equal(await p.js('window.__apagado'), true);
  assert.ok(await p.js('window.__demora') >= 950);
  p.falla({ metodo: 'POST', ruta: '/planilla$', accion: 'demora', segundos: 0.5 });
  await p.js(`document.querySelector('.barra button').click(); document.querySelector('.barra button').click()`);
  await conFoco(p, 'Se crearon 2 borradores');
  assert.equal(p.pedidos('POST', '/planilla').length, 1);
  assert.equal((await deEmpresa(p)).length, antes + 2);
  p.limpio();
});

for (const accion of ['cortar_antes', 'cortar_despues', 'sin_espacio']) {
  test(`planilla: si falla la respuesta al crear (${accion}), se repite igual y no se crea dos veces`, SIN_PLANILLA, async () => {
    const p = await Pagina.abrir({ datos: true, ancho: 390, usuario: 'ana' });
    await irAPlanilla(p);
    const antes = (await deEmpresa(p)).length;
    await elegir(p, VENTAS);
    p.falla({ metodo: 'POST', ruta: '/planilla$', accion });
    await p.apretar('Crear 2 borradores');
    await p.ve(accion === 'sin_espacio' ? 'No queda espacio en el disco.' : 'getfactura no respondió');
    await p.hasta(`document.activeElement.matches('.caja.falla')`);
    await p.captura(`77-planilla-${accion}`);
    await p.apretar('Crear 2 borradores');
    await conFoco(p, 'Se crearon 2 borradores');
    const [uno, otro] = p.pedidos('POST', '/planilla');
    assert.equal(uno.clave, otro.clave);
    assert.equal(uno.cuerpo, otro.cuerpo);
    assert.equal((await deEmpresa(p)).length, antes + 2);
    p.limpio(/ERR_EMPTY_RESPONSE/, /507/);
  });
}

test('planilla: si algo cambió entre revisar y crear, no se crea, se revisa de nuevo y se dice', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await irAPlanilla(p);
  const e = await p.empresa();
  const antes = (await deEmpresa(p)).length;
  await elegir(p, VENTAS);
  await conFoco(p, '2 borradores por crear');
  const { datos } = await p.api('GET', `/empresas/${e}/clientes?buscar=22222222-2`);
  const cliente = await p.api('GET', `/empresas/${e}/clientes/${datos[0].id}`);
  const { id, creado_en, actualizado_en, ...ficha } = cliente;
  await p.api('PUT', `/empresas/${e}/clientes/${id}`, { ...ficha, nombre: 'Almacén Con Otro Nombre' });
  await p.apretar('Crear 2 borradores');
  await p.ve('No se creó nada. Desde que revisaste cambió');
  await conFoco(p, '2 borradores por crear');
  await p.ve('Almacén Con Otro Nombre');
  assert.equal((await deEmpresa(p)).length, antes);
  await p.captura('78-planilla-cambio');
  // Y si además se pierde la segunda revisión, lo viejo no queda a la vista.
  await p.api('PUT', `/empresas/${e}/clientes/${id}`, { ...ficha, version: ficha.version + 1, nombre: 'Almacén Tercero' });
  p.falla({ metodo: 'POST', ruta: '/planilla/revisar$', accion: 'cortar_antes' });
  await p.apretar('Crear 2 borradores');
  await p.ve('getfactura no respondió');
  assert.equal(await p.hay('Crear 2 borradores'), false);
  assert.equal((await p.texto()).includes('Almacén Con Otro Nombre'), false);
  await p.apretar('Revisar otra vez');
  await conFoco(p, '2 borradores por crear');
  await p.ve('Almacén Tercero');
  await p.apretar('Crear 2 borradores');
  await conFoco(p, 'Se crearon 2 borradores');
  const claves = p.pedidos('POST', '/planilla').map(({ clave }) => clave);
  assert.equal(new Set(claves).size, 3, 'cada revisión tiene su clave');
  p.limpio(/ERR_EMPTY_RESPONSE/, /409/);
});

test('planilla: al cambiar de empresa, lo que se veía ya no sirve', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const primera = await p.empresa();
  const otra = (await p.api('GET', '/empresas')).datos.find(({ nombre }) => nombre === 'Empresa Sin Datos').id;
  const ir = async (e) => { await p.js(`location.hash = '#/e/${e}/borradores/planilla'`); await p.hasta(`document.querySelector('.nombre').textContent === ${JSON.stringify(e === otra ? 'Empresa Sin Datos' : 'Panadería Ejemplo SpA')} && __buscar('Elegir planilla…')`); };
  await irAPlanilla(p);
  // A medio revisar.
  p.falla({ metodo: 'POST', ruta: '/planilla/revisar$', accion: 'retener' });
  await elegir(p, VENTAS);
  await ir(otra);
  await p.liberar();
  await dormir(300);
  assert.equal(await p.js(`document.querySelectorAll('.barra, .por-crear li').length`), 0, 'lo de la otra empresa no aparece aquí');
  await p.ve('Todavía no tienes clientes');
  await p.captura('79-planilla-sin-clientes');
  // Ya revisada, y de vuelta: se parte de nuevo.
  await ir(primera);
  await elegir(p, VENTAS);
  await conFoco(p, '2 borradores por crear');
  await ir(otra);
  await ir(primera);
  assert.equal(await p.js(`document.querySelectorAll('.barra, .por-crear li').length`), 0);
  // A medio crear: se dice dónde quedaron.
  await elegir(p, VENTAS);
  await conFoco(p, '2 borradores por crear');
  p.falla({ metodo: 'POST', ruta: '/planilla$', accion: 'retener' });
  await p.apretar('Crear 2 borradores');
  await ir(otra);
  await p.liberar();
  await p.ve('Se crearon 2 borradores en Panadería Ejemplo SpA.');
  assert.equal((await deEmpresa(p)).length, 0);
  p.limpio();
});

test('planilla: sin clientes el ejemplo lleva RUT inventados; se dice, se crea uno, y el ejemplo ya sirve', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const otra = (await p.api('GET', '/empresas')).datos.find(({ nombre }) => nombre === 'Empresa Sin Datos').id;
  const FALTA = 'Todavía no tienes clientes, y el ejemplo lleva RUT inventados. Primero crea el cliente.';
  await p.js(`location.hash = '#/e/${otra}/borradores'`);
  await p.ve('Todavía no tienes borradores');
  await p.apretar('Cargar planilla…');
  await p.ve(FALTA);
  await p.revisar('planilla sin clientes');
  assert.equal(p.pedidos('GET', `${otra}/clientes`).length, 0, 'lo dice el ejemplo, no otra consulta');
  await elegir(p, await bajarEjemplo(p));
  await p.ve('no hay un cliente con ese RUT. Créalo primero.');
  await p.ve(FALTA);
  await p.apretar('Crear cliente');
  await p.titulo('Crear cliente');
  await p.escribir('RUT', '22222222-2');
  await p.escribir('Razón social', 'Primera Clienta');
  await p.apretar('Guardar');
  await p.titulo('Cargar planilla');
  assert.equal((await p.texto()).includes('Todavía no tienes clientes'), false);
  await elegir(p, await bajarEjemplo(p));
  await conFoco(p, '2 borradores por crear');
  p.limpio();
});

test('planilla: si el cliente se creó en otra ventana, al guardar el ejemplo el aviso se va', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  const otra = (await p.api('GET', '/empresas')).datos.find(({ nombre }) => nombre === 'Empresa Sin Datos').id;
  await p.js(`location.hash = '#/e/${otra}/borradores/planilla'`);
  await p.ve('Todavía no tienes clientes, y el ejemplo');
  await p.api('POST', `/empresas/${otra}/clientes`, { identificador: '22222222-2', nombre: 'De otra ventana', actividad: '', direccion: '', localidad: '', correo: '', telefono: '' });
  assert.match(await bajarEjemplo(p), /22222222-2/);
  assert.equal((await p.texto()).includes('Todavía no tienes clientes'), false);
  p.limpio();
});

test('planilla: descartar no toca lo que ya se cambió, y si se corta la respuesta se puede repetir', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await irAPlanilla(p);
  await elegir(p, VENTAS);
  await p.apretar('Crear 2 borradores');
  await conFoco(p, 'Se crearon 2 borradores');
  const e = await p.empresa();
  const [uno] = await deEmpresa(p);
  const { version } = await p.api('GET', `/empresas/${e}/borradores/${uno.id}`);
  await p.api('POST', `/empresas/${e}/borradores/${uno.id}/estado`, { estado: 'completo', version });
  p.falla({ metodo: 'POST', ruta: '/descartar$', accion: 'cortar_antes' });
  await p.apretar('Descartar lo que cargué');
  await p.apretar('Sí, descartar');
  await p.ve('getfactura no respondió');
  await p.apretar('Descartar lo que cargué');
  await p.apretar('Sí, descartar');
  await conFoco(p, 'Se descartó 1 borrador. Queda 1 borrador: alguien lo cambió o ya tiene un documento.');
  assert.equal(await p.hay('Descartar lo que cargué'), false);
  await p.captura('80-planilla-descartada');
  p.limpio(/ERR_EMPTY_RESPONSE/);
});

for (const [nombre, contenido, dice] of [['vacío', '', 'El archivo está vacío.'], ['un Excel', 'PK\u0003\u0004\u0000algo', null],
  ['de más de 2 MB', 'x'.repeat(2 * 1024 * 1024 + 1), 'El archivo pasa de 2 MB. Divídelo en dos.']]) {
  test(`planilla: un archivo que no sirve se dice, ${nombre}`, SIN_PLANILLA, async () => {
    const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
    await irAPlanilla(p);
    await elegir(p, contenido || '');
    if (dice) await p.ve(dice);
    else await p.hasta(`document.querySelectorAll('.caja.falla li').length > 0`);
    assert.equal(await p.js(`document.querySelectorAll('.barra').length`), 0);
    await elegir(p, VENTAS);
    await conFoco(p, '2 borradores por crear');
    p.limpio();
  });
}

test('planilla: sesión vencida, se entra de nuevo y sigue con el mismo archivo', SIN_PLANILLA, async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'ana' });
  await irAPlanilla(p);
  await elegir(p, VENTAS);
  await conFoco(p, '2 borradores por crear');
  await p.api('DELETE', '/sesion').catch(() => {});
  await p.apretar('Crear 2 borradores');
  await p.ve('Tu sesión venció');
  await p.escribir('Clave', CLAVE);
  await p.apretar('Entrar');
  await conFoco(p, 'Se crearon 2 borradores');
  p.limpio(/401/);
});

test('un lector no ve «Cargar planilla…», ni por la dirección', async () => {
  const p = await Pagina.abrir({ datos: true, usuario: 'caro' });
  await irABorradores(p);
  assert.equal(await p.hay('Cargar planilla'), false);
  await p.js(`location.hash = '#/e/${await p.empresa()}/borradores/planilla'`);
  await p.ve('Tu acceso es solo de lectura');
  assert.equal(await p.hay('Elegir planilla'), false);
  p.limpio();
});

for (const [ancho, letra] of [[390, 16], [390, 32]]) {
  test(`planilla: 500 borradores y 5.000 filas no se traban, a ${ancho} px y letra de ${letra}`, SIN_PLANILLA, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, teclado: true, usuario: 'ana' });
    await p.cdp('Page.setFontSizes', { fontSizes: { standard: letra, fixed: letra } });
    await irAPlanilla(p);
    await p.js(`window.__trabas = []; new PerformanceObserver((l) => __trabas.push(...l.getEntries().map((e) => e.duration))).observe({ type: 'longtask' })`);
    await elegir(p, Array.from({ length: 5000 }, (_, n) => `${Math.floor(n / 10) + 1};22222222-2;;Venta ${n};1;no;;1.000`));
    await p.hasta(`document.querySelectorAll('.por-crear li').length === 500`, 'los 500', 20000);
    assert.equal(await p.js(`document.querySelectorAll('.por-crear li li').length`), 0, 'los ítems se arman al abrir');
    await p.js(`scrollTo(0, document.documentElement.scrollHeight)`);
    await dormir(200);
    assert.ok((await totalAbajo(p)).entera, 'el total sigue a la vista al final de la lista');
    assert.ok(await p.js(`document.querySelector('.por-crear').getBoundingClientRect().bottom <= document.querySelector('.barra').getBoundingClientRect().top`), 'la barra no tapa el último');
    await p.captura(`81-planilla-500-letra-${letra}`);
    // Con Tab se llega al botón sin pasar por los 500.
    await p.hasta(`!document.querySelector('.barra button').disabled`);
    await p.js(`document.querySelector('main h2[tabindex]').focus()`);
    let pasos = 0;
    while (!(await p.js(`document.activeElement === document.querySelector('.barra button')`)) && pasos < 10) { await p.tecla('Tab', { numero: 9 }); pasos++; }
    assert.ok(pasos < 10, `${pasos} Tab`);
    const peor = Math.max(0, ...await p.js('__trabas'));
    console.log(`500 borradores a ${ancho} px, letra ${letra}: la traba más larga fue de ${Math.round(peor)} ms`);
    assert.ok(peor < 500, `traba de ${peor} ms`);
    await p.tecla(' ', { code: 'Space', numero: 32, texto: ' ' });
    await p.hasta(`document.activeElement.textContent === 'Se crearon 500 borradores'`, 'se crean', 20000);
    p.limpio();
  });
}

for (const [ancho, letra] of [[390, 16], [390, 32], [1280, 32]]) {
  test(`el nombre de la empresa no se parte en medio de una palabra, a ${ancho} px y letra de ${letra}`, async () => {
    const p = await Pagina.abrir({ datos: true, ancho, usuario: 'ana' });
    await p.cdp('Page.setFontSizes', { fontSizes: { standard: letra, fixed: letra } });
    assert.deepEqual(await p.js(`(() => {
      const texto = document.querySelector('.linea .nombre').firstChild, partidas = [];
      for (const { 0: palabra, index } of texto.data.matchAll(/\\S+/g)) {
        const zona = new Range();
        zona.setStart(texto, index);
        zona.setEnd(texto, index + palabra.length);
        if (zona.getClientRects().length > 1) partidas.push(palabra);
      }
      return partidas;
    })()`), []);
    await p.revisar('cabecera');
    await p.captura(`67-nombre-letra-${letra}`);
    p.limpio();
  });
}

test('los archivos del programa no saben que hay ejemplos y no traen nada de afuera', () => {
  for (const nombre of ['index.html', 'estilos.css', 'app.js', 'api.js', 'formato.js', 'icono.svg']) {
    const texto = readFileSync(join(import.meta.dirname, '..', nombre), 'utf8').replace('${ruta}/ejemplo', ''); // la planilla de ejemplo sí es del programa
    assert.doesNotMatch(texto, /ejemplos\/|\/ejemplo|innerHTML|outerHTML|insertAdjacentHTML|document\.write|parseFloat|\bstyle=/, nombre);
    assert.doesNotMatch(texto.replace('http://www.w3.org/2000/svg', ''), /https?:\/\//, nombre);
    assert.doesNotMatch(texto, /emitid|emitir|factura hecha|enviad|aceptad/i, nombre);
  }
});
});
