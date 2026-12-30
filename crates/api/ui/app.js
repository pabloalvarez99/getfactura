// Las vistas de getfactura. La pantalla no calcula montos: los pide y los muestra.
// Todo texto entra al documento como texto, nunca como HTML.
import { ErrorApi, pedir } from './api.js';
import { hoy, leerCantidad, leerMonto, leerNumero, mostrarDinero, mostrarFecha, mostrarFechaLarga, mostrarMomento, mostrarMonto, mostrarNumero, mostrarRut, ordenarRut } from './formato.js';

const MARCA = 'BORRADOR, sin validez tributaria';
const PAIS = 'CL';
const MAXIMO_ITEMS = 100;
const PAUSA = 120; // milisegundos sin escribir antes de pedir los totales o buscar
const SILENCIO = 1000; // milisegundos sin escribir antes de que el lector de pantalla diga lo que cambió
const ESTADOS = { borrador: 'Borrador', completo: 'Borrador completo', descartado: 'Descartado' };
const CAMPOS_FICHA = [
  { nombre: 'identificador', etiqueta: 'RUT', code: 'identificador_invalido', ayuda: 'Ejemplo: 11.111.111-1' },
  { nombre: 'nombre', etiqueta: 'Razón social', code: 'nombre_invalido', ayuda: 'El nombre legal de la empresa o de la persona. Ejemplo: Comercial Inventada SpA' },
  { nombre: 'actividad', etiqueta: 'Giro', code: 'actividad_invalida', ayuda: 'A qué se dedica, según el SII. Ejemplo: Diseño gráfico' },
  { nombre: 'direccion', etiqueta: 'Dirección', code: 'direccion_invalida' },
  { nombre: 'localidad', etiqueta: 'Comuna', code: 'localidad_invalida' },
  { nombre: 'correo', etiqueta: 'Correo (opcional)', code: 'correo_invalido', tipo: 'email' },
  { nombre: 'telefono', etiqueta: 'Teléfono (opcional)', code: 'telefono_invalido', tipo: 'tel' },
];
const CAMPO_DE_ITEM = {
  descripcion_invalida: 'descripcion', cantidad_invalida: 'cantidad', precio_invalido: 'precio',
  descuento_invalido: 'rebaja', impuesto_invalido: 'impuesto',
};
const SIN_ITEMS = 'Escribe lo que vendes para ver el total.';
const SE_ARREGLA_RECARGANDO = ['version_desactualizada', 'borrador_no_editable', 'transicion_no_permitida', 'borrador_incompleto'];

const app = document.getElementById('app');
const cabecera = document.getElementById('cabecera');
const aviso = document.getElementById('aviso');

let usuario = null; // la cuenta con sesión abierta
let vuelta = 0; // número del último dibujo: lo que llega tarde se ignora
let dibujada = 0; // la última vuelta que terminó de cargar
let rutaActual = location.hash;
let hayCambios = () => false; // lo define la vista que se está mostrando
let avisoSiguiente = '';
let relojAviso;
let avisoCerca = null;

// ---------- piezas ----------

class ErrorCampo extends Error {
  constructor(campo, mensaje) {
    super(mensaje);
    this.campo = campo;
    this.todos = [this]; // los demás errores que se vieron en la misma pasada, en orden
  }
}

/** Hace todas las lecturas antes de fallar, para marcar juntos todos los errores. Devuelve lo leído, en el mismo orden. */
function leerTodo(...lecturas) {
  const errores = [];
  const leido = lecturas.map((leer) => {
    try {
      return leer();
    } catch (fallo) {
      if (!(fallo instanceof ErrorCampo)) throw fallo;
      errores.push(...fallo.todos);
    }
  });
  if (!errores.length) return leido;
  errores[0].todos = errores;
  throw errores[0];
}
/** Una lectura que solo exige algo. */
const exigir = (campo, bien, mensaje) => () => { if (!bien(campo.control.value)) throw new ErrorCampo(campo, mensaje); };

function h(etiqueta, atributos = {}, ...hijos) {
  const nodo = document.createElement(etiqueta);
  for (const [nombre, valor] of Object.entries(atributos)) {
    if (nombre.startsWith('on')) nodo.addEventListener(nombre.slice(2), valor);
    else if (valor === true) nodo.setAttribute(nombre, '');
    else if (valor !== false && valor != null) nodo.setAttribute(nombre, valor);
  }
  nodo.append(...hijos.flat(Infinity).filter((hijo) => hijo != null && hijo !== false));
  return nodo;
}

const boton = (texto, alApretar, clase = 'secundario') =>
  h('button', { type: 'button', class: `boton ${clase}`, onclick: alApretar }, texto);
const enlace = (texto, destino, clase = '') => h('a', { href: destino, class: `boton ${clase}` }, texto);
const enviar = (texto) => h('button', { type: 'submit', class: 'boton' }, texto);
const url = (...partes) => `/${partes.map(encodeURIComponent).join('/')}`;
const hash = (...partes) => `#${url(...partes)}`;

let ultimoId = 0;
function crearCampo(etiqueta, control, ayuda) {
  const id = `campo-${++ultimoId}`;
  const error = h('p', { id: `${id}-error`, class: 'error-campo', role: 'alert' });
  control.id = id;
  control.setAttribute('aria-describedby', ayuda ? `${id}-ayuda ${id}-error` : `${id}-error`);
  const nodo = h('div', { class: 'campo' },
    h('label', { for: id }, etiqueta),
    ayuda && h('p', { id: `${id}-ayuda`, class: 'ayuda' }, ayuda),
    control, error);
  let propio = false; // lo vio la pantalla y solo depende de este campo: sigue marcado hasta que se corrija aquí
  const marcar = (mensaje, esPropio = false) => {
    propio = esPropio;
    error.textContent = mensaje;
    if (mensaje) senalar();
    else control.removeAttribute('aria-invalid');
  };
  const senalar = () => control.setAttribute('aria-invalid', 'true');
  control.addEventListener('input', () => marcar(''));
  return { nodo, control, marcar, senalar, esPropio: () => propio };
}

function crearCampoTexto(etiqueta, valor, { ayuda, ...atributos } = {}) {
  const control = h('input', { type: 'text', ...atributos });
  control.value = valor;
  return crearCampo(etiqueta, control, ayuda);
}

function crearLista(etiqueta, opciones, elegida) {
  const control = h('select', {}, opciones.map(([valor, texto]) => h('option', { value: valor }, texto)));
  control.value = elegida;
  return crearCampo(etiqueta, control);
}

// Si algo cambia de lugar entre apretar y soltar, el navegador pierde el clic.
// Lo que llega tarde espera a `soltado` antes de cambiar la vista.
let soltado = Promise.resolve();
let soltar = null;
addEventListener('pointerdown', ({ button }) => {
  if (button === 0 && !soltar) soltado = new Promise((resolver) => { soltar = resolver; });
}, true);
function alSoltar() {
  setTimeout(soltar, 50); // con el dedo, el clic llega un poco después de soltar
  soltar = null;
}
for (const fin of ['pointerup', 'pointercancel', 'contextmenu', 'blur']) addEventListener(fin, () => soltar && alSoltar());

/** Un número escrito a la chilena. Al salir del campo se muestra tal como se entendió. */
function crearCampoNumero(etiqueta, valor, decimales, { ayuda, esMonto = () => false, leer = leerNumero } = {}) {
  const mostrar = (numero) => (esMonto() ? mostrarMonto : mostrarNumero)(numero);
  const campo = crearCampoTexto(etiqueta, valor === null ? '' : mostrar(valor),
    { ayuda, inputmode: 'decimal', autocomplete: 'off' });
  const entender = () => (esMonto() ? leerMonto : leer)(campo.control.value, decimales());
  campo.leer = () => {
    const { valor: leido, error } = entender();
    if (error) throw new ErrorCampo(campo, error);
    return leido;
  };
  campo.ordenar = () => {
    if (campo.control.value.trim() === '') return;
    const { valor: leido, error } = entender();
    if (error) campo.marcar(error);
    else campo.control.value = mostrar(leido);
  };
  campo.control.addEventListener('blur', () => soltado.then(campo.ordenar));
  return campo;
}

/** Un formulario que se bloquea mientras trabaja y muestra lo que falló, junto al campo si se puede. */
function crearPanel(contenido, { alEnviar, buscarCampo = () => null, alRecargar = recargar } = {}) {
  const caja = h('div', { class: 'caja falla', role: 'alert', tabindex: '-1', hidden: true });
  const bloque = h('fieldset', { class: 'bloque' }, contenido);
  const nodo = h('form', {
    novalidate: true,
    onsubmit: (evento) => {
      evento.preventDefault();
      alEnviar?.(evento.submitter);
    },
    // Un «guardado» de antes no puede quedar a la vista junto a algo que todavía no se guarda.
    oninput: () => avisar(''),
    onclick: ({ target }) => target.closest('button') && avisar(''),
  }, bloque, caja);

  function mostrarFallo(fallo) {
    if (fallo instanceof ErrorCampo) {
      fallo.todos.forEach(({ campo, message }) => campo.marcar(message, true));
      fallo.campo.control.focus();
      return;
    }
    const campo = buscarCampo(fallo);
    if (campo) {
      campo.marcar(fallo.message);
      campo.control.focus();
      return;
    }
    caja.replaceChildren(
      h('p', {}, mensajeDe(fallo)),
      hayCambios() ? h('p', {}, 'Lo que escribiste sigue en la pantalla, pero no está guardado.') : '',
      SE_ARREGLA_RECARGANDO.includes(fallo.code) ? boton('Cargar lo último guardado', alRecargar) : '');
    caja.hidden = false;
    caja.focus();
  }

  async function hacer(apretado, mientras, tarea) {
    if (bloque.disabled) return;
    const texto = apretado.textContent;
    let fallo;
    caja.hidden = true;
    bloque.disabled = true;
    apretado.textContent = mientras;
    try {
      await tarea();
    } catch (error) {
      fallo = error;
    }
    bloque.disabled = false;
    apretado.textContent = texto;
    if (!nodo.isConnected) return;
    if (fallo) mostrarFallo(fallo);
    else if (document.activeElement === document.body) apretado.focus();
  }
  return { nodo, hacer };
}

function mensajeDe(fallo) {
  if (fallo instanceof ErrorApi) return fallo.message;
  console.error(fallo);
  return 'Algo falló en la pantalla. Vuelve a cargar la página.';
}

const preguntarRecargar = () =>
  preguntar('¿Cargar lo último guardado?', 'Se perderá lo que escribiste y no guardaste.', 'Sí, cargar');

async function recargar() {
  if (hayCambios() && !(await preguntarRecargar())) return;
  dibujar();
}

function abrirDialogo(titulo, contenido, { alEscapar, clase } = {}) {
  return new Promise((resolver) => {
    const dialogo = h('dialog', {
      class: clase,
      'aria-labelledby': 'titulo-dialogo',
      onclose: () => {
        dialogo.remove();
        resolver(dialogo.returnValue === 'si');
      },
    }, h('h2', { id: 'titulo-dialogo' }, titulo), contenido((respuesta) => dialogo.close(respuesta)));
    dialogo.alEscapar = alEscapar ?? (() => dialogo.close(''));
    document.body.append(dialogo);
    dialogo.showModal();
  });
}

// Escape no se deja al navegador: repetido, puede cerrar de una vez un diálogo y el de abajo.
// Se atiende en la ventana, porque mientras algo se guarda el foco queda fuera del diálogo.
addEventListener('keydown', (evento) => {
  const dialogo = [...document.querySelectorAll('dialog[open]')].at(-1);
  if (evento.key !== 'Escape' || !dialogo) return;
  evento.preventDefault();
  if (!dialogo.querySelector('fieldset:disabled')) dialogo.alEscapar(); // a medio guardar no se cierra
});

const preguntar = (titulo, texto, si) => abrirDialogo(titulo, (cerrar) => [
  h('p', {}, texto),
  h('div', { class: 'acciones' }, boton('Cancelar', () => cerrar('')), boton(si, () => cerrar('si'), '')),
]);

const preguntarSalir = () =>
  preguntar('¿Salir sin guardar?', 'Hay cambios sin guardar. Si sales ahora, se pierden.', 'Salir sin guardar');

/** Una ficha a medio escribir no se cierra sola: antes hay que decidir si se sale. */
const cerrarDialogos = () =>
  document.querySelectorAll(hayCambios() ? 'dialog:not(.ficha)' : 'dialog').forEach((dialogo) => dialogo.close());

/** Sale arriba, bajo la cabecera. Con `cerca`, se ve también en ese nodo: el editor es largo y arriba no se alcanza a ver. */
function avisar(texto, cerca = null) {
  clearTimeout(relojAviso);
  if (avisoCerca) avisoCerca.textContent = '';
  avisoCerca = cerca;
  aviso.textContent = texto;
  if (cerca) cerca.textContent = texto;
  if (texto) relojAviso = setTimeout(() => avisar(''), 6000);
}

/** Lo que terminó cuando la persona ya se fue a otra vista. Si esa todavía carga, el aviso sale con ella. */
function avisarDondeEste(texto) {
  if (dibujada === vuelta) avisar(texto);
  else avisoSiguiente = texto;
}

const porDecir = new Set();
let relojVoz;
function esperarSilencio() {
  clearTimeout(relojVoz);
  relojVoz = setTimeout(() => {
    porDecir.forEach((decir) => decir());
    porDecir.clear();
  }, SILENCIO);
}
addEventListener('input', esperarSilencio, true);

/** Un texto que cambia con cada tecla. Se ve al tiro, pero el lector de pantalla lo dice al dejar de escribir, y solo si cambió. */
function crearEstado(atributos) {
  const visible = h('p', atributos);
  const voz = h('p', { class: 'voz', role: 'status' });
  let dicho = '';
  let porVoz = '';
  const decir = () => {
    if (porVoz === dicho) return;
    dicho = porVoz;
    voz.textContent = dicho;
  };
  function poner(texto, { urgente = false, hablado = texto } = {}) {
    visible.textContent = texto;
    porVoz = hablado;
    voz.textContent = ''; // que no quede ahí un total viejo
    if (!visible.isConnected) dicho = hablado; // con lo que parte la vista no se anuncia
    else if (urgente) decir();
    else {
      porDecir.add(decir);
      esperarSilencio();
    }
  }
  /** Lo próximo se dice aunque sea igual: la persona pidió algo nuevo. */
  const olvidar = () => { dicho = ''; };
  return { visible, voz, poner, olvidar };
}

// ---------- API ----------

/** Pide a la API. Si la sesión venció, deja entrar de nuevo sin salir de la vista y repite lo mismo. */
async function llamar(metodo, ruta, opciones) {
  try {
    return await pedir(metodo, ruta, opciones);
  } catch (fallo) {
    if (fallo.code !== 'sesion_requerida' || !(await volverAEntrar())) throw fallo;
    return pedir(metodo, ruta, opciones);
  }
}

let entrando = null;
function volverAEntrar() {
  entrando ??= abrirDialogo('Tu sesión venció', (cerrar) => {
    const clave = crearCampoTexto('Clave', '', { type: 'password', autocomplete: 'current-password' });
    const panel = crearPanel([
      h('p', {}, 'Escribe tu clave para seguir donde estabas, con la cuenta ', h('strong', {}, usuario.nombre), '.'),
      clave.nodo,
      h('div', { class: 'acciones' }, boton('Cancelar', () => cerrar('')), enviar('Entrar')),
    ], {
      alEnviar: (apretado) => panel.hacer(apretado, 'Entrando…', async () => {
        await pedir('POST', '/sesion', { cuerpo: { usuario: usuario.nombre, clave: clave.control.value } });
        cerrar('si');
      }),
    });
    return panel.nodo;
  }).finally(() => { entrando = null; });
  return entrando;
}

/** ¿Lo guardado es lo que se pidió guardar? La API quita espacios de las orillas y los puntos del RUT. */
function esLoMismo(pedido, leido) {
  if (typeof pedido === 'string') return pedido.trim() === leido;
  if (pedido === null || typeof pedido !== 'object') return pedido === leido;
  return !!leido && pedido.length === leido.length && Object.entries(pedido).every(([nombre, valor]) =>
    esLoMismo(nombre === 'identificador' ? valor.replaceAll('.', '').toUpperCase() : valor, leido[nombre]));
}

/**
 * Guarda un recurso: lo crea la primera vez y después lo edita, siempre con la versión que este formulario conoce.
 * Si una respuesta se corta no se sabe si se guardó. Al crear, se repite igual y con la misma clave, para no duplicar.
 * Al editar, se lee lo guardado: si es lo que se envió, no lo cambió otra persona.
 * `alCrear` recibe lo creado, aunque después no se pueda guardar encima.
 */
function crearGuardador(ruta, guardado = null, alCrear = () => {}) {
  let pendiente = null; // creación sin respuesta
  let sinRespuesta = null; // edición sin respuesta

  /** Dice si lo creado es justo `cuerpo`, sin cambios de nadie. */
  async function crear(cuerpo) {
    pendiente ??= { cuerpo, clave: crypto.randomUUID() };
    const igual = JSON.stringify(pendiente.cuerpo) === JSON.stringify(cuerpo);
    let creado;
    try {
      creado = await llamar('POST', ruta, pendiente);
    } catch (fallo) {
      if (!fallo.incierto) pendiente = null;
      if (fallo.incierto || igual) throw fallo;
      return crear(cuerpo); // no se guardó lo de antes: va lo de ahora
    }
    pendiente = null;
    // Al repetir, vuelve como está hoy. Este formulario solo conoce lo que creó: la versión 1.
    guardado = { ...creado, version: 1 };
    alCrear(creado);
    return igual && creado.version === 1;
  }

  async function editar(cuerpo) {
    const lugar = `${ruta}${url(guardado.id)}`;
    try {
      guardado = await llamar('PUT', lugar, { cuerpo: { ...cuerpo, version: guardado.version } });
      sinRespuesta = null;
    } catch (fallo) {
      if (fallo.incierto) sinRespuesta = cuerpo;
      if (fallo.code !== 'version_desactualizada') throw fallo;
      const leido = await llamar('GET', lugar);
      if (leido.estado !== guardado.estado) throw fallo;
      const listo = esLoMismo(cuerpo, leido);
      const esLoDeAntes = sinRespuesta && leido.version === guardado.version + 1 && esLoMismo(sinRespuesta, leido);
      if (!listo && !esLoDeAntes) throw fallo;
      guardado = leido;
      sinRespuesta = null;
      if (!listo) await editar(cuerpo);
    }
  }

  return async (cuerpo) => {
    if (guardado || !(await crear(cuerpo))) {
      const { pais, ...editable } = cuerpo;
      await editar(editable);
    }
    return guardado;
  };
}

// ---------- navegación ----------

function fijarRuta(destino) {
  history.replaceState(null, '', destino);
  rutaActual = destino;
}

function ir(destino, mensaje = '') {
  hayCambios = () => false;
  avisoSiguiente = mensaje;
  if (location.hash === destino) dibujar();
  else location.hash = destino;
}

async function dibujar() {
  const mia = ++vuelta;
  hayCambios = () => false;
  app.replaceChildren(h('p', { role: 'status' }, 'Cargando…'));
  let vista;
  try {
    vista = await elegirVista();
  } catch (fallo) {
    vista = {
      titulo: fallo.code === 'no_encontrado' ? 'No lo encontramos' : 'No se pudo cargar',
      contenido: h('div', { class: 'caja falla', role: 'alert' }, h('p', {}, mensajeDe(fallo)),
        h('div', { class: 'acciones' }, boton('Reintentar', dibujar, ''), usuario && enlace('Ir a mis empresas', '#/empresas', 'secundario'))),
    };
  }
  await soltado;
  if (mia !== vuelta) return;
  dibujarCabecera(vista);
  const titulo = h('h1', { tabindex: '-1' }, vista.titulo);
  app.replaceChildren(titulo, ...[vista.contenido].flat().filter(Boolean));
  document.title = `${vista.titulo} · getfactura`;
  hayCambios = vista.hayCambios ?? (() => false);
  scrollTo(0, 0);
  titulo.focus();
  avisar(avisoSiguiente);
  avisoSiguiente = '';
  dibujada = mia;
}

function dibujarCabecera({ empresa, seccion }) {
  const pestana = (texto, nombre) =>
    h('a', { href: hash('e', empresa.id, nombre), 'aria-current': nombre === seccion && 'page' }, texto);
  cabecera.replaceChildren(
    h('div', { class: 'linea' },
      h('strong', { class: 'nombre' }, empresa ? empresa.nombre : 'getfactura'),
      usuario && h('span', { class: 'cuenta' }, usuario.nombre),
      usuario && boton('Salir', salir)),
    empresa ? h('nav', { 'aria-label': 'Principal' },
      pestana('Borradores', 'borradores'), pestana('Clientes', 'clientes'), pestana('Mi empresa', 'datos'),
      h('a', { href: '#/empresas' }, 'Cambiar empresa')) : '');
}

async function salir() {
  if (hayCambios() && !(await preguntarSalir())) return;
  try {
    await pedir('DELETE', '/sesion');
  } catch (fallo) {
    if (fallo.code !== 'sesion_requerida') {
      avisar(`No se pudo salir. ${mensajeDe(fallo)}`);
      return;
    }
  }
  usuario = null;
  fijarRuta('#/');
  dibujar();
}

/** En otra pestaña pudo entrar otra cuenta: la sesión es una sola para todo el navegador. */
async function revisarCuenta() {
  if (!usuario || document.hidden) return;
  let real;
  try {
    real = (await pedir('GET', '/sesion')).usuario;
  } catch {
    return; // si la sesión venció, lo dirá lo próximo que se pida
  }
  await soltado;
  if (!usuario || real.id === usuario.id) return;
  usuario = real;
  cerrarDialogos();
  const texto = `Otra pestaña entró con la cuenta ${real.nombre}.`;
  if (hayCambios()) {
    cabecera.querySelector('.cuenta').textContent = real.nombre;
    avisar(texto);
  } else {
    avisoSiguiente = texto;
    dibujar();
  }
}

async function elegirVista() {
  if (!usuario) {
    if (!(await pedir('GET', '/inicio')).configurado) return vistaPrimerUso();
    try {
      usuario = (await pedir('GET', '/sesion')).usuario;
    } catch (fallo) {
      if (fallo.code === 'sesion_requerida') return vistaEntrar();
      throw fallo;
    }
  }
  const [camino, consulta] = location.hash.replace(/^#?\/?/, '').split('?');
  const [raiz, id, seccion, detalle, vista] = camino.split('/');
  if (raiz === '') {
    const { datos } = await llamar('GET', '/empresas');
    if (location.hash.length > 2) return elegirVista(); // cambió de vista mientras esperaba
    fijarRuta(datos.length === 1 ? hash('e', datos[0].id, 'borradores') : '#/empresas');
    return elegirVista();
  }
  if (raiz === 'empresas') return id === 'nueva' ? vistaEmpresaNueva() : vistaEmpresas();
  if (raiz === 'e' && id) {
    if (seccion === 'datos') return vistaDatos(id, consulta);
    if (seccion === 'clientes') return detalle ? vistaCliente(id, detalle, consulta) : vistaClientes(id, consulta);
    if (seccion === 'borradores') {
      if (!detalle) return vistaBorradores(id, consulta);
      if (detalle === 'planilla') return vistaPlanilla(id);
      return vista === 'vista' ? vistaPrevia(id, detalle) : vistaEditor(id, detalle);
    }
  }
  return { titulo: 'Esta página no existe', contenido: enlace('Ir a mis empresas', '#/empresas') };
}

// ---------- cuenta ----------

function vistaPrimerUso() {
  const nombre = crearCampoTexto('Usuario', '', {
    ayuda: 'De 3 a 40 letras sin tilde ni ñ, números, punto, guion o guion bajo.', autocomplete: 'username', autocapitalize: 'none', spellcheck: 'false',
  });
  const clave = crearCampoTexto('Clave', '', {
    ayuda: 'De 10 a 128 caracteres. Guárdala en un lugar seguro.', type: 'password', autocomplete: 'new-password',
  });
  const otraVez = crearCampoTexto('Repite la clave', '', { type: 'password', autocomplete: 'new-password' });
  const panel = crearPanel([nombre.nodo, clave.nodo, otraVez.nodo, h('div', { class: 'acciones' }, enviar('Crear mi cuenta'))], {
    buscarCampo: ({ code }) => ({ usuario_invalido: nombre, clave_invalida: clave })[code],
    alEnviar: (apretado) => panel.hacer(apretado, 'Creando…', async () => {
      leerTodo(
        exigir(nombre, (valor) => /^[\w.-]{3,40}$/.test(valor), 'El usuario debe tener de 3 a 40 letras sin tilde ni ñ, números, puntos o guiones.'),
        exigir(clave, (valor) => [...valor].length >= 10 && [...valor].length <= 128, 'La clave debe tener de 10 a 128 caracteres.'),
        exigir(otraVez, (valor) => valor === clave.control.value, 'Las dos claves no son iguales.'));
      try {
        usuario = (await pedir('POST', '/inicio', { cuerpo: { usuario: nombre.control.value, clave: clave.control.value } })).usuario;
      } catch (fallo) {
        if (fallo.code !== 'ya_configurado') throw fallo;
        ir('#/', 'getfactura ya tiene una cuenta. Entra con ella.');
        return;
      }
      ir('#/', 'Cuenta creada.');
    }),
  });
  return {
    titulo: 'Te damos la bienvenida',
    contenido: [h('p', {}, 'Crea tu cuenta para empezar. getfactura es gratis, sin cobro por documento, y tus datos quedan en este computador.'), panel.nodo],
  };
}

function vistaEntrar() {
  const nombre = crearCampoTexto('Usuario', '', { autocomplete: 'username', autocapitalize: 'none', spellcheck: 'false' });
  const clave = crearCampoTexto('Clave', '', { type: 'password', autocomplete: 'current-password' });
  const panel = crearPanel([nombre.nodo, clave.nodo, h('div', { class: 'acciones' }, enviar('Entrar'))], {
    alEnviar: (apretado) => panel.hacer(apretado, 'Entrando…', async () => {
      usuario = (await pedir('POST', '/sesion', { cuerpo: { usuario: nombre.control.value, clave: clave.control.value } })).usuario;
      dibujar();
    }),
  });
  return { titulo: 'Entrar', contenido: panel.nodo };
}

// ---------- empresas y clientes ----------

async function vistaEmpresas() {
  const { datos } = await llamar('GET', '/empresas');
  if (!datos.length) {
    return {
      titulo: 'Mis empresas',
      contenido: h('div', { class: 'caja' }, h('p', {}, 'Todavía no tienes empresas. Crea la tuya para hacer tu primer borrador.'),
        enlace('Crear mi empresa', '#/empresas/nueva')),
    };
  }
  return {
    titulo: 'Mis empresas',
    contenido: [
      h('ul', { class: 'lista' }, datos.map((empresa) => h('li', {}, h('a', { href: hash('e', empresa.id, 'borradores') },
        h('strong', {}, empresa.nombre), h('span', {}, `RUT ${mostrarRut(empresa.identificador)}`))))),
      enlace('Crear otra empresa', '#/empresas/nueva', 'secundario'),
    ],
  };
}

/**
 * Formulario de empresa o de cliente: tienen los mismos datos.
 * `donde` da la dirección de lo creado, para volver a cargarlo. Con `alCancelar` está en un diálogo, y ahí se toma sin salir de la vista.
 */
function crearFicha(ruta, existente, extra, alGuardar, { donde, alCancelar } = {}) {
  const campos = CAMPOS_FICHA.map(({ nombre, etiqueta, code, ayuda, tipo = 'text' }) => {
    const valor = existente?.[nombre] ?? '';
    return { nombre, code, ...crearCampoTexto(etiqueta, nombre === 'identificador' && valor ? mostrarRut(valor) : valor, { ayuda, type: tipo }) };
  });
  const rut = campos.find(({ nombre }) => nombre === 'identificador');
  const ordenar = () => { rut.control.value = ordenarRut(rut.control.value); };
  rut.control.addEventListener('blur', () => soltado.then(ordenar));
  const leer = () => ({ ...extra, ...Object.fromEntries(campos.map(({ nombre, control }) => [nombre, control.value])) });
  const inicial = JSON.stringify(leer());
  let idCreado;
  const guardar = crearGuardador(ruta, existente, ({ id }) => {
    idCreado = id;
    if (donde && panel.nodo.isConnected) fijarRuta(donde(id));
  });
  async function tomarGuardado({ currentTarget }) {
    if (!(await preguntarRecargar())) return;
    panel.hacer(currentTarget, 'Cargando…', async () => alGuardar(await llamar('GET', `${ruta}${url(idCreado)}`)));
  }
  const panel = crearPanel([
    h('p', {}, 'El RUT y la razón social son obligatorios. El giro, la dirección y la comuna harán falta para completar un borrador.'),
    campos.map(({ nodo }) => nodo),
    h('div', { class: 'acciones' }, alCancelar && boton('Cancelar', alCancelar), enviar('Guardar')),
  ], {
    buscarCampo: ({ code }) => campos.find((campo) => campo.code === (code === 'cliente_repetido' ? 'identificador_invalido' : code)),
    alRecargar: alCancelar ? tomarGuardado : recargar,
    alEnviar: (apretado) => panel.hacer(apretado, 'Guardando…', async () => {
      ordenar();
      leerTodo(
        exigir(rut, (valor) => valor.trim(), 'Falta el RUT.'),
        exigir(rut, (valor) => !/^[\d.\s]+k?\s*$/i.test(valor) || !valor.trim(), 'Escribe el RUT con guion y su último dígito. Ejemplo: 11.111.111-1'),
        exigir(campos.find(({ nombre }) => nombre === 'nombre'), (valor) => valor.trim(), 'Falta la razón social.'));
      const guardado = await guardar(leer());
      if (panel.nodo.isConnected) alGuardar(guardado);
    }),
  });
  return { contenido: panel.nodo, hayCambios: () => JSON.stringify(leer()) !== inicial };
}

const verFicha = (ficha) => h('dl', { class: 'datos' }, CAMPOS_FICHA.filter(({ nombre }) => ficha[nombre]).map(({ nombre, etiqueta }) =>
  h('div', {}, h('dt', {}, etiqueta.replace(' (opcional)', '')),
    h('dd', {}, nombre === 'identificador' ? mostrarRut(ficha[nombre]) : ficha[nombre]))));

const soloLectura = (texto = 'Tu acceso es solo de lectura: puedes mirar, pero no hacer cambios.') => h('p', { class: 'caja' }, texto);

function vistaEmpresaNueva() {
  return {
    titulo: 'Crear empresa',
    ...crearFicha('/empresas', null, { pais: PAIS }, ({ id }) => ir(hash('e', id, 'borradores'), 'Empresa guardada.'),
      { donde: (id) => hash('e', id, 'datos') }),
  };
}

/** Lleva a los datos que faltan y deja anotado a qué borrador volver después de guardarlos. */
const paraVolver = (destino) => `${destino}?${new URLSearchParams({ volver: location.hash })}`;
function volverA(idEmpresa, consulta, siNo) {
  const destino = new URLSearchParams(consulta).get('volver');
  return destino?.startsWith(`${hash('e', idEmpresa, 'borradores')}/`) ? destino : siNo;
}

async function vistaDatos(idEmpresa, consulta) {
  const empresa = await llamar('GET', url('empresas', idEmpresa));
  const base = { titulo: 'Mi empresa', empresa, seccion: 'datos' };
  if (empresa.rol !== 'dueno') return { ...base, contenido: [soloLectura('Solo el dueño puede cambiar estos datos.'), verFicha(empresa)] };
  return { ...base, ...crearFicha('/empresas', empresa, {}, () => ir(volverA(idEmpresa, consulta, location.hash), 'Datos guardados.')) };
}

async function vistaCliente(idEmpresa, idCliente, consulta) {
  const nuevo = idCliente === 'nuevo';
  const ruta = url('empresas', idEmpresa, 'clientes');
  const [empresa, cliente] = await Promise.all([
    llamar('GET', url('empresas', idEmpresa)), nuevo ? null : llamar('GET', `${ruta}${url(idCliente)}`)]);
  const base = { titulo: nuevo ? 'Crear cliente' : 'Cliente', empresa, seccion: 'clientes' };
  if (empresa.rol === 'lector') return { ...base, contenido: [soloLectura(), cliente && verFicha(cliente)] };
  const lista = hash('e', idEmpresa, 'clientes');
  const destino = volverA(idEmpresa, consulta, lista);
  return { ...base, ...crearFicha(ruta, cliente, {}, () => ir(destino, destino === lista ? 'Cliente guardado.' : 'Datos guardados.'),
    { donde: (id) => `${hash('e', idEmpresa, 'clientes', id)}${consulta ? `?${consulta}` : ''}` }) };
}

/** Buscador con páginas. Solo se muestra la respuesta de la última búsqueda. */
function crearBuscador({ ruta, etiqueta, fila, vacio, filtro, inicial, nada = NADA_CALZA, alCambiar = () => {} }) {
  const consulta = new URLSearchParams(inicial);
  const buscar = crearCampoTexto(etiqueta, consulta.get('buscar') ?? '', { type: 'search', autocomplete: 'off' });
  const estado = crearEstado({ tabindex: '-1', class: 'ayuda' });
  const resultados = h('div', { class: 'resultados' });
  let turno = 0;
  let reloj;

  const poner = (nombre, valor) => (valor ? consulta.set(nombre, valor) : consulta.delete(nombre));

  async function cargar() {
    const mio = ++turno;
    clearTimeout(reloj);
    estado.olvidar();
    estado.poner('Buscando…');
    resultados.replaceChildren();
    try {
      const { datos, pagina, hay_mas: hayMas } = await llamar('GET', `${ruta}?${consulta}`);
      await soltado;
      if (mio !== turno) return;
      const pasar = (texto, destino) => boton(texto, async () => {
        poner('pagina', destino > 1 ? String(destino) : '');
        alCambiar(consulta);
        await cargar();
        estado.visible.focus();
      });
      const buscando = consulta.has('buscar') || consulta.has('estado') || pagina > 1;
      if (datos.length) estado.poner(`Resultados: ${datos.length}${hayMas || pagina > 1 ? `, página ${pagina}` : ''}.`);
      else estado.poner('', { hablado: buscando ? nada : '' });
      resultados.replaceChildren(
        datos.length ? h('ul', { class: 'lista' }, datos.map((dato) => h('li', {}, fila(dato))))
          : vacio(buscando),
        h('div', { class: 'acciones' }, pagina > 1 && pasar('Página anterior', pagina - 1), hayMas && pasar('Página siguiente', pagina + 1)));
    } catch (fallo) {
      if (mio !== turno) return;
      estado.poner('');
      resultados.replaceChildren(h('div', { class: 'caja falla', role: 'alert' }, h('p', {}, mensajeDe(fallo)), boton('Reintentar', cargar)));
    }
  }

  function cambiar(nombre, valor, pausa) {
    ++turno;
    clearTimeout(reloj);
    poner(nombre, valor);
    poner('pagina', '');
    const mio = turno;
    reloj = setTimeout(async () => {
      await soltado;
      if (mio !== turno || !nodo.isConnected) return;
      alCambiar(consulta);
      cargar();
    }, pausa);
  }
  buscar.control.addEventListener('input', () => cambiar('buscar', buscar.control.value.trim(), PAUSA));
  buscar.control.addEventListener('keydown', (evento) => {
    if (evento.key !== 'Enter') return;
    evento.preventDefault(); // buscar no debe guardar el formulario que lo contiene
    cambiar('buscar', buscar.control.value.trim(), 0);
  });
  filtro?.control.addEventListener('change', () => cambiar('estado', filtro.control.value, 0));

  const nodo = h('div', {}, h('div', { class: 'filtros' }, buscar.nodo, filtro?.nodo), estado.voz, estado.visible, resultados);
  cargar();
  return { nodo, control: buscar.control };
}

const NADA_CALZA = 'Nada calza con lo que buscas. Prueba con otro nombre o RUT.';
const nadaCalza = (texto = NADA_CALZA) => h('p', { class: 'caja' }, texto);

async function vistaClientes(idEmpresa, inicial) {
  const empresa = await llamar('GET', url('empresas', idEmpresa));
  const puede = empresa.rol !== 'lector';
  const crear = hash('e', idEmpresa, 'clientes', 'nuevo');
  return {
    titulo: 'Clientes', empresa, seccion: 'clientes',
    contenido: [
      puede && enlace('Crear cliente', crear),
      crearBuscador({
        ruta: url('empresas', idEmpresa, 'clientes'), etiqueta: 'Buscar por nombre o RUT', inicial,
        alCambiar: (consulta) => fijarRuta(`${hash('e', idEmpresa, 'clientes')}${consulta.size ? `?${consulta}` : ''}`),
        fila: (cliente) => h('a', { href: hash('e', idEmpresa, 'clientes', cliente.id) },
          h('strong', {}, cliente.nombre), h('span', {}, `RUT ${mostrarRut(cliente.identificador)}`)),
        vacio: (buscando) => (buscando ? nadaCalza()
          : h('p', { class: 'caja' }, puede ? 'Todavía no tienes clientes. Crea el primero con el botón «Crear cliente».' : 'Todavía no hay clientes.')),
      }).nodo,
    ],
  };
}

// ---------- borradores ----------

/** Lo largo se corta con puntos en los estilos; cuántos más hay queda siempre a la vista. */
const verVendido = ({ vendido, items }) => h('span', { class: 'vendido' },
  h('span', {}, vendido ?? 'Sin ítems'), items > 1 && h('span', {}, ` y ${items - 1} más`));

async function vistaBorradores(idEmpresa, inicial) {
  const empresa = await llamar('GET', url('empresas', idEmpresa));
  const puede = empresa.rol !== 'lector';
  const nada = 'Nada calza con lo que buscas. Prueba con otra palabra o RUT.';
  const filtro = crearLista('Mostrar', [['', 'Todos, menos los descartados'], ...Object.entries(ESTADOS)],
    new URLSearchParams(inicial).get('estado') ?? '');
  return {
    titulo: 'Borradores', empresa, seccion: 'borradores',
    contenido: [
      puede && h('div', { class: 'acciones' }, enlace('Crear borrador', hash('e', idEmpresa, 'borradores', 'nuevo')),
        enlace('Cargar planilla…', hash('e', idEmpresa, 'borradores', 'planilla'), 'secundario')),
      crearBuscador({
        ruta: url('empresas', idEmpresa, 'borradores'), etiqueta: 'Buscar por cliente, RUT o lo que vendiste', filtro, inicial, nada,
        alCambiar: (consulta) => fijarRuta(`${hash('e', idEmpresa, 'borradores')}${consulta.size ? `?${consulta}` : ''}`),
        fila: (borrador) => [h('a', { href: hash('e', idEmpresa, 'borradores', borrador.id) },
          h('strong', {}, borrador.cliente?.nombre ?? 'Sin cliente'),
          h('span', { class: 'monto' }, mostrarDinero(borrador.total, borrador.moneda)),
          verVendido(borrador),
          h('span', {}, `${ESTADOS[borrador.estado]} · ${borrador.fecha ? mostrarFecha(borrador.fecha) : 'Sin fecha'}`),
          h('span', { class: 'ayuda' }, `Último cambio: ${mostrarMomento(borrador.actualizado_en)}`)), puede && duplicarFila(idEmpresa, borrador)],
        vacio: (buscando) => {
          if (buscando) return nadaCalza(nada);
          if (!puede) return h('p', { class: 'caja' }, 'Todavía no hay borradores.');
          return h('p', { class: 'caja' }, 'Todavía no tienes borradores. Usa el botón «Crear borrador»: el cliente se puede crear ahí mismo.');
        },
      }).nodo,
    ],
  };
}

const copias = new Map(); // por borrador copiado, el pedido de una copia que todavía no se sabe si quedó hecha
let copiando = false;
let ultimaCopia = -Infinity;

/**
 * Crea la copia. Si antes se perdió la respuesta, repite el mismo pedido con la misma clave: la API devuelve la copia como está hoy.
 * Si nadie la ha tocado, es esa, y se corrige si el original o el día cambiaron. Si no, ya es trabajo de alguien: se hace otra.
 */
async function crearCopia(ruta, id, cuerpo) {
  if (!copias.has(id)) copias.set(id, { cuerpo, clave: crypto.randomUUID() });
  const pedido = copias.get(id);
  let copia;
  try {
    copia = await llamar('POST', ruta, pedido);
  } catch (fallo) {
    if (!fallo.incierto) copias.delete(id);
    throw fallo;
  }
  // Lo que esta pantalla dejó en la copia: lo creado, o una corrección suya cuya respuesta se perdió.
  const propio = copia.version === 1 ? pedido.cuerpo
    : pedido.correcciones?.find((c) => c.version === copia.version && esLoMismo(c.cuerpo, copia))?.cuerpo;
  let intacta = copia.estado === 'borrador' && !!propio;
  if (intacta && JSON.stringify(propio) !== JSON.stringify(cuerpo)) {
    const { version } = copia;
    try {
      copia = await llamar('PUT', `${ruta}${url(copia.id)}`, { cuerpo: { ...cuerpo, version } });
    } catch (fallo) {
      if (fallo.incierto) (pedido.correcciones ??= []).push({ cuerpo, version: version + 1 });
      if (!['version_desactualizada', 'borrador_no_editable'].includes(fallo.code)) throw fallo;
      intacta = false; // la tocaron recién
    }
  }
  copias.delete(id);
  return intacta ? copia : crearCopia(ruta, id, cuerpo);
}

/** Deja abierta una copia de hoy. `leer` entrega el borrador tal como se ve, o nada si no se puede copiar todavía. */
async function duplicar(evento, panel, idEmpresa, leer) {
  // El segundo de dos toques seguidos puede caer en el «Duplicar» de la copia recién abierta: no cuenta, ni borra su aviso.
  if (copiando || performance.now() - ultimaCopia < 1000) {
    evento.stopPropagation();
    if (copiando) avisar('Todavía se está haciendo la otra copia.');
    return;
  }
  copiando = true;
  await panel.hacer(evento.currentTarget, 'Duplicando…', async () => {
    try {
      const original = await leer();
      if (!original) return;
      const { id, cliente_id, items, descuento_global, notas } = original;
      const copia = await crearCopia(url('empresas', idEmpresa, 'borradores'), id, { cliente_id, fecha: hoy(), notas, descuento_global, items });
      ultimaCopia = performance.now();
      if (panel.nodo.isConnected) ir(hash('e', idEmpresa, 'borradores', copia.id), 'Es una copia, con fecha de hoy.');
      else avisarDondeEste('La copia quedó hecha. Está en Borradores.');
    } catch (fallo) {
      if (panel.nodo.isConnected) throw fallo;
      avisarDondeEste(`No se pudo duplicar. ${mensajeDe(fallo)}`);
    }
  });
  copiando = false;
}

/** «Duplicar» en una fila de la lista. Lo que falla se dice en la misma fila. */
function duplicarFila(idEmpresa, fila) {
  const apretado = boton('Duplicar', (evento) => duplicar(evento, panel, idEmpresa, async () => {
    const leido = await llamar('GET', url('empresas', idEmpresa, 'borradores', fila.id));
    if (leido.actualizado_en !== fila.actualizado_en) {
      throw new ErrorApi('version_desactualizada', 'Este borrador cambió después de cargar la lista. Míralo antes de duplicarlo.');
    }
    return leido;
  }));
  apretado.setAttribute('aria-label', `Duplicar, ${fila.cliente?.nombre ?? 'Sin cliente'}`);
  const panel = crearPanel(apretado);
  return panel.nodo;
}

function verFaltantes(empresa, { estado, faltantes, cliente_id: idCliente }) {
  if (!faltantes.length || estado === 'descartado') return null;
  const de = (quien) => faltantes.some(({ campo }) => campo.startsWith(`${quien}.`));
  return h('section', { class: 'caja falta' },
    h('h2', {}, estado === 'completo' ? 'Está marcado como completo, pero ahora le faltan datos' : 'Para completarlo falta'),
    h('ul', {}, faltantes.map(({ mensaje }) => h('li', {}, mensaje))),
    h('div', { class: 'acciones' },
      de('empresa') && empresa.rol === 'dueno' && enlace('Ir a los datos de mi empresa', paraVolver(hash('e', empresa.id, 'datos')), 'secundario'),
      de('cliente') && empresa.rol !== 'lector' && enlace('Ir a los datos del cliente', paraVolver(hash('e', empresa.id, 'clientes', idCliente)), 'secundario')));
}

const esCero = (monto) => !/[1-9]/.test(monto);

/** En el editor las filas son siempre las mismas, con «—» mientras no hay cálculo. En el documento, solo las que se usan. */
function verTotales(totales, impuestos, enDocumento) {
  const fila = (nombre, monto, antes = '', clase = '') => h('div', { class: clase },
    h('dt', {}, nombre), h('dd', {}, monto === undefined ? '—' : antes + mostrarDinero(monto, totales.moneda)));
  const rebaja = totales?.descuento_global;
  const montoDe = (codigo) => totales?.impuestos.find((impuesto) => impuesto.codigo === codigo)?.monto;
  return h('dl', { class: 'totales' },
    !(enDocumento && esCero(rebaja)) && fila('Subtotal', totales?.subtotal),
    !(enDocumento && esCero(rebaja)) && fila('Descuento global', rebaja, rebaja && !esCero(rebaja) ? '−' : ''),
    fila('Neto', totales?.neto),
    !(enDocumento && esCero(totales.exento)) && fila('Exento', totales?.exento),
    impuestos.filter(({ codigo, tasa }) => tasa !== null && !(enDocumento && montoDe(codigo) === undefined))
      .map(({ codigo, nombre }) => fila(nombre, montoDe(codigo))),
    enDocumento && fila('Total', totales.total, '', 'total'));
}

const itemEnBlanco = (impuestos) => ({ descripcion: '', cantidad: '1', precio_unitario: null, descuento: null, impuesto: impuestos[0].codigo });

function crearItem(dato, { impuestos, decimales }, alCambiar, alQuitar) {
  const titulo = h('legend', {});
  const importe = h('p', { class: 'importe' });
  const tipo = crearLista('Descuento', [['', 'Sin descuento'], ['porcentaje', 'En porcentaje (%)'], ['monto', 'En pesos ($)']], dato.descuento?.tipo ?? '');
  const campos = {
    descripcion: crearCampoTexto('Descripción', dato.descripcion, { autocomplete: 'off' }),
    cantidad: crearCampoNumero('Cantidad', dato.cantidad, () => 4, { leer: leerCantidad }),
    precio: crearCampoNumero('Precio sin IVA', dato.precio_unitario, () => 4, { esMonto: () => true }),
    tipo,
    rebaja: crearCampoNumero('Valor del descuento', dato.descuento?.valor ?? null, () => (tipo.control.value === 'monto' ? decimales : 2),
      { esMonto: () => tipo.control.value === 'monto' }),
    impuesto: crearLista('Impuesto', impuestos.map(({ codigo, nombre }) => [codigo, nombre]), dato.impuesto),
  };
  const verRebaja = () => { campos.rebaja.nodo.hidden = tipo.control.value === ''; };
  tipo.control.addEventListener('input', () => {
    verRebaja();
    campos.rebaja.marcar('');
    if (tipo.control.value) campos.rebaja.ordenar();
  });
  verRebaja();
  const quitar = boton('Quitar', alQuitar);
  const nodo = h('fieldset', { class: 'item', oninput: alCambiar }, titulo,
    Object.entries(campos).map(([nombre, campo]) => {
      campo.nodo.classList.add(nombre);
      return campo.nodo;
    }), h('div', { class: 'pie' }, importe, quitar));

  const escrito = () => Object.values(campos).map(({ control }) => control.value);
  return {
    nodo, campos, escrito,
    /** Está como se puso: no se guarda, no se calcula y no es un error. */
    enBlanco: () => String(escrito()) === String(['', '1', '', '', '', impuestos[0].codigo]),
    numerar(n) {
      titulo.textContent = `Ítem ${n}`;
      quitar.setAttribute('aria-label', `Quitar ítem ${n}`);
    },
    mostrarImporte(texto) { importe.textContent = texto; },
    leer() {
      const [, cantidad, precio, descuento] = leerTodo(
        exigir(campos.descripcion, (valor) => valor.trim(), 'Escribe qué vendes, o quita este ítem.'),
        campos.cantidad.leer, campos.precio.leer,
        () => (tipo.control.value ? { tipo: tipo.control.value, valor: campos.rebaja.leer() } : null));
      return {
        descripcion: campos.descripcion.control.value, cantidad, precio_unitario: precio, descuento, impuesto: campos.impuesto.control.value,
      };
    },
  };
}

async function vistaEditor(idEmpresa, idBorrador) {
  const nuevo = idBorrador === 'nuevo';
  const ruta = url('empresas', idEmpresa, 'borradores');
  const [empresa, abierto] = await Promise.all([
    llamar('GET', url('empresas', idEmpresa)), nuevo ? null : llamar('GET', `${ruta}${url(idBorrador)}`)]);
  if (abierto && (empresa.rol === 'lector' || abierto.estado !== 'borrador')) return vistaPrevia(idEmpresa, idBorrador);
  const base = { titulo: 'Borrador', empresa, seccion: 'borradores' };
  if (empresa.rol === 'lector') return { ...base, contenido: soloLectura() };

  const { impuestos, decimales } = empresa.perfil;
  const guardarBorrador = crearGuardador(ruta, abierto, ({ id }) => {
    if (panel.nodo.isConnected) fijarRuta(hash('e', idEmpresa, 'borradores', id));
  });
  let guardado = abierto;
  let cliente = abierto?.cliente ?? null;
  let items = [];
  let turno = 0;
  let reloj;

  // Cliente
  const zonaCliente = h('div', { class: 'elegir' });
  let ficha = null; // el cliente que se está creando sin salir del borrador
  function crearCliente() {
    let cancelar;
    abrirDialogo('Crear cliente', (cerrar) => {
      cancelar = async () => { if (!ficha.hayCambios() || (await preguntarSalir())) cerrar(''); };
      ficha = crearFicha(url('empresas', idEmpresa, 'clientes'), null, {}, (creado) => {
        cliente = creado;
        cerrar('si');
      }, { alCancelar: () => cancelar() });
      return ficha.contenido;
    }, {
      clase: 'ficha',
      alEscapar: () => cancelar(),
    }).then((creado) => {
      ficha = null;
      if (!creado) return;
      pintarCliente(false).focus();
      avisar('Cliente guardado. Falta guardar el borrador.', avisoAqui);
    });
  }
  function pintarCliente(eligiendo) {
    const cambiar = boton('Cambiar cliente', () => pintarCliente(true).focus());
    const buscador = eligiendo && crearBuscador({
      ruta: url('empresas', idEmpresa, 'clientes'), etiqueta: 'Buscar cliente por nombre o RUT',
      fila: (dato) => h('button', {
        type: 'button', class: 'opcion',
        onclick: () => {
          cliente = dato;
          pintarCliente(false).focus();
        },
      }, h('strong', {}, dato.nombre), h('span', {}, `RUT ${mostrarRut(dato.identificador)}`)),
      vacio: (buscando) => (buscando ? nadaCalza() : h('p', { class: 'caja' }, 'Todavía no tienes clientes. Crea el primero aquí mismo.')),
    });
    zonaCliente.replaceChildren(
      cliente ? h('p', {}, h('strong', {}, cliente.nombre), ` · RUT ${mostrarRut(cliente.identificador)}`) : '',
      ...(buscador ? [buscador.nodo, boton('Crear cliente', crearCliente)] : [cambiar]));
    return buscador ? buscador.control : cambiar;
  }
  pintarCliente(!cliente);

  // Totales
  const total = crearEstado({ class: 'total' });
  // En la barra, siempre a la vista. El lector de pantalla ya oye los de más arriba.
  const totalAqui = h('p', { 'aria-hidden': 'true' });
  const avisoAqui = h('p', { 'aria-hidden': 'true' });
  const reintento = h('div', {});
  const detalle = h('div', {});
  function pintarTotales(totales) {
    total.poner(`Total: ${mostrarDinero(totales.total, totales.moneda)}`);
    detalle.replaceChildren(verTotales(totales, impuestos, false));
    reintento.replaceChildren();
    totalAqui.textContent = total.visible.textContent;
    items.forEach((item) => item.mostrarImporte('Importe: —'));
    llenos().forEach((item, i) => item.mostrarImporte(`Importe: ${mostrarDinero(totales.lineas[i].importe, totales.moneda)}`));
  }
  function sinTotales(texto, { falla = false, reintentar = '' } = {}) {
    total.poner(texto, { urgente: falla });
    totalAqui.textContent = 'Total: —';
    detalle.replaceChildren(verTotales(null, impuestos, false));
    reintento.replaceChildren(reintentar);
    items.forEach((item) => item.mostrarImporte('Importe: —'));
  }
  function anularCalculo() {
    clearTimeout(reloj);
    return ++turno;
  }
  function recalcular() {
    const mio = anularCalculo();
    for (const [campo, item] of [[rebajaGlobal], ...items.flatMap((item) => Object.values(item.campos).map((campo) => [campo, item]))]) {
      if (!campo.esPropio() || item?.enBlanco()) campo.marcar(''); // lo marcado pudo depender de lo que se acaba de cambiar
      if (campo.control !== document.activeElement) campo.ordenar?.();
    }
    if (items.length && !llenos().length) {
      sinTotales(SIN_ITEMS);
      return;
    }
    sinTotales('Calculando…');
    reloj = setTimeout(async () => {
      if (!panel.nodo.isConnected) return;
      let cuerpo;
      try {
        cuerpo = leerCalculo();
      } catch {
        sinTotales('Completa los ítems para ver el total.');
        return;
      }
      try {
        const totales = await llamar('POST', url('empresas', idEmpresa, 'calculo'), { cuerpo });
        if (mio !== turno) return;
        pintarTotales(totales);
      } catch (fallo) {
        if (mio !== turno) return;
        const campo = buscarCampo(fallo);
        if (!campo) {
          sinTotales(`No se pudo calcular el total. ${mensajeDe(fallo)}`, { falla: true, reintentar: boton('Calcular de nuevo', () => { total.olvidar(); recalcular(); }) });
          return;
        }
        // Llega solo, mientras la persona hace otra cosa: el texto va abajo, donde no empuja nada. Al guardar sale junto al campo.
        campo.senalar();
        sinTotales(`Sin total. ${fallo.message}`, { falla: true });
        items.find(({ campos }) => Object.values(campos).includes(campo))?.mostrarImporte('Corrige lo marcado');
      }
    }, PAUSA);
  }

  // Ítems
  const zonaItems = h('div', {});
  const llenos = () => items.filter((item) => !item.enBlanco()); // los únicos que van a la API
  const agregar = boton('Agregar ítem', () => {
    ponerItem(itemEnBlanco(impuestos));
    recalcular();
    items.at(-1).campos.descripcion.control.focus();
  });
  const cuenta = h('p', { class: 'ayuda' });
  function ponerItem(dato) {
    const item = crearItem(dato, { impuestos, decimales }, recalcular, () => {
      const lugar = items.indexOf(item);
      items = items.filter((otro) => otro !== item);
      item.nodo.remove();
      ordenarItems();
      recalcular();
      (items[lugar]?.campos.descripcion.control ?? agregar).focus();
    });
    items.push(item);
    zonaItems.append(item.nodo);
    ordenarItems();
  }
  function ordenarItems() {
    items.forEach((item, i) => item.numerar(i + 1));
    agregar.disabled = items.length >= MAXIMO_ITEMS;
    cuenta.textContent = items.length ? `${items.length} de ${MAXIMO_ITEMS} ítems.` : 'Todavía no hay ítems. Agrega lo que vas a cobrar.';
  }

  // Lo demás
  const fecha = crearCampoTexto('Fecha', abierto ? abierto.fecha ?? '' : hoy(), { type: 'date' });
  const rebajaGlobal = crearCampoNumero('Descuento global en % (opcional)', abierto?.descuento_global ?? null, () => 2, { ayuda: 'Se aplica a todos los ítems.' });
  rebajaGlobal.control.addEventListener('input', recalcular);
  const notas = crearCampo('Notas (opcional)', h('textarea', { rows: '4' }));
  notas.control.value = abierto?.notas ?? '';
  const zonaFaltantes = h('div', {});

  function leerCalculo() {
    const [leidos, descuento_global] = leerTodo(
      () => leerTodo(...llenos().map((item) => item.leer)),
      () => (rebajaGlobal.control.value.trim() ? rebajaGlobal.leer() : null));
    return { items: leidos, descuento_global };
  }
  function leer() {
    const [, calculo] = leerTodo(
      exigir(fecha, () => !fecha.control.validity.badInput, 'La fecha está a medias. Complétala o bórrala.'), leerCalculo);
    return { cliente_id: cliente?.id ?? null, fecha: fecha.control.value || null, notas: notas.control.value, ...calculo };
  }
  const escrito = () => JSON.stringify([cliente?.id, fecha.control.value, fecha.control.validity.badInput, notas.control.value,
    rebajaGlobal.control.value, llenos().map((item) => item.escrito())]);
  function buscarCampo(fallo) {
    const { code, message } = fallo;
    const numero = /^Ítem (\d+):/.exec(message)?.[1];
    if (numero) {
      // La API numera los que recibió. En la pantalla puede haber uno en blanco antes.
      const item = llenos()[numero - 1];
      fallo.message = message.replace(numero, items.indexOf(item) + 1);
      return item?.campos[CAMPO_DE_ITEM[code]];
    }
    return { fecha_invalida: fecha, notas_invalidas: notas, descuento_global_invalido: rebajaGlobal }[code];
  }

  let inicial;
  async function guardar() {
    const respuesta = await guardarBorrador(leer());
    if (!panel.nodo.isConnected) return false;
    guardado = respuesta;
    fijarRuta(hash('e', idEmpresa, 'borradores', guardado.id));
    [rebajaGlobal, ...items.flatMap(({ campos }) => [campos.cantidad, campos.precio, campos.rebaja])].forEach((campo) => campo.ordenar());
    inicial = escrito();
    anularCalculo();
    pintarTotales(guardado.totales);
    zonaFaltantes.replaceChildren(verFaltantes(empresa, guardado) ?? '');
    copiar.hidden = false;
    return true;
  }

  const verPrevia = boton('Guardar y ver vista previa', () => panel.hacer(verPrevia, 'Guardando…', async () => {
    if ((guardado && escrito() === inicial) || (await guardar())) ir(hash('e', idEmpresa, 'borradores', guardado.id, 'vista'));
  }));
  // Se copia lo que se ve: lo que falte guardar se guarda antes, y si no se puede, no hay copia.
  const copiar = boton('Duplicar', (evento) => duplicar(evento, panel, idEmpresa, async () =>
    (escrito() === inicial || (await guardar())) && guardado));
  copiar.hidden = nuevo;
  const panel = crearPanel([
    h('section', {}, h('h2', {}, 'Cliente'), zonaCliente),
    h('section', {}, fecha.nodo),
    h('section', {}, h('h2', {}, 'Ítems'), cuenta, zonaItems, agregar),
    h('section', {}, h('h2', {}, 'Descuento y notas'), rebajaGlobal.nodo, notas.nodo),
    zonaFaltantes,
    h('section', { class: 'resumen' }, h('h2', {}, 'Totales'), detalle, total.visible, total.voz, reintento),
    copiar,
    h('div', { class: 'acciones barra' }, avisoAqui, totalAqui, enviar('Guardar borrador'), verPrevia),
  ], {
    buscarCampo,
    alEnviar: (apretado) => panel.hacer(apretado, 'Guardando…', async () => {
      if (await guardar()) avisar('Borrador guardado.', avisoAqui);
    }),
  });

  (abierto?.items ?? [itemEnBlanco(impuestos)]).forEach(ponerItem);
  ordenarItems();
  if (abierto) {
    pintarTotales(abierto.totales);
    zonaFaltantes.replaceChildren(verFaltantes(empresa, abierto) ?? '');
  } else sinTotales(SIN_ITEMS);
  inicial = escrito();

  return { ...base, contenido: panel.nodo, hayCambios: () => escrito() !== inicial || !!ficha?.hayCambios() };
}

// ---------- planilla ----------

const PLANILLA_MAXIMA = 2 * 1024 * 1024;
const contar = (n, uno, varios) => `${mostrarNumero(String(n))} ${n === 1 ? uno : varios}`;
const contarBorradores = (n) => contar(n, 'borrador', 'borradores');

/** Lo que trae el archivo, en base64. Se lee una vez: si después lo guardan encima, vale lo que se revisó. */
function leerArchivo(archivo) {
  if (archivo.size > PLANILLA_MAXIMA) throw new ErrorApi('planilla_grande', 'El archivo pasa de 2 MB. Divídelo en dos.');
  return new Promise((resolver, rechazar) => {
    const lector = new FileReader();
    lector.onload = () => resolver(lector.result.split(',')[1] ?? '');
    lector.onerror = () => rechazar(new ErrorApi('archivo_ilegible', 'No se pudo leer el archivo. Ciérralo en Excel y elígelo otra vez.'));
    lector.readAsDataURL(archivo);
  });
}

function verSituacion({ documento, situacion: { tipo, creada_en: cuando, descartado }, se_crea: seCrea }) {
  if (tipo === 'nuevo') return null;
  const dicho = tipo === 'parecido' ? `El ${documento} de este cliente ya se cargó con otros datos. Se crea.`
    : `${seCrea ? 'Se crea otra vez' : 'No se crea'}: ya se cargó el ${mostrarMomento(cuando)}${descartado ? ' y se descartó.' : ''}`;
  return h('span', { class: 'situacion' }, dicho);
}

/** Un borrador por crear. Sus ítems se arman al abrirlo: pueden ser miles. */
function verPorCrear(documento, { moneda, impuestos }) {
  const { cliente, fecha, items, notas, total } = documento;
  const nodo = h('details', {
    ontoggle: () => {
      if (nodo.children.length > 1) return;
      nodo.append(h('div', { class: 'dentro' },
        h('p', {}, `RUT ${mostrarRut(cliente.identificador)}`),
        h('ul', {}, items.map((item) => h('li', {}, item.descripcion, h('span', { class: 'ayuda' }, [
          `${mostrarNumero(item.cantidad)} × ${mostrarDinero(item.precio_unitario, moneda)}`,
          impuestos.find(({ codigo }) => codigo === item.impuesto)?.nombre ?? item.impuesto,
        ].join(' · '))))),
        notas && h('p', { class: 'notas' }, `Notas: ${notas}`)));
    },
  }, h('summary', {}, h('span', { class: 'fila' },
    h('strong', {}, cliente.nombre), h('span', { class: 'monto' }, mostrarDinero(total, moneda)),
    h('span', {}, `${mostrarFechaLarga(fecha)} · Documento ${documento.documento} · ${contar(items.length, 'ítem', 'ítems')}`),
    verSituacion(documento))));
  return h('li', {}, nodo);
}

async function vistaPlanilla(idEmpresa) {
  const ruta = url('empresas', idEmpresa, 'planilla');
  const empresa = await llamar('GET', url('empresas', idEmpresa));
  const base = { titulo: 'Cargar planilla', empresa, seccion: 'borradores' };
  if (empresa.rol === 'lector') return { ...base, contenido: soloLectura() };

  const avisoRut = h('div', {});
  /** El ejemplo lleva los RUT de sus clientes. Si no tiene ninguno son inventados, y así no se puede cargar. */
  async function traerEjemplo() {
    const { archivo: contenido, encabezados } = await llamar('GET', `${ruta}/ejemplo`, { comoArchivo: true });
    avisoRut.replaceChildren(encabezados.get('rut-inventados') === 'true' ? h('div', { class: 'caja falta' },
      h('p', {}, 'Todavía no tienes clientes, y el ejemplo lleva RUT inventados. Primero crea el cliente.'),
      enlace('Crear cliente', paraVolver(hash('e', idEmpresa, 'clientes', 'nuevo')), 'secundario')) : '');
    return contenido;
  }
  await traerEjemplo();

  let archivo = null; // el último elegido, ya leído
  const resultado = h('div', {});
  const lista = h('div', {}); // fuera del panel: lo que falla se dice antes de los 500 borradores, no después
  const enfocar = () => {
    const titulo = resultado.querySelector('h2');
    titulo.focus();
    resultado.firstElementChild.scrollIntoView(); // arriba: con la letra al doble, la barra ocupa casi media pantalla
  };
  const tituloDe = (texto) => h('h2', { tabindex: '-1' }, texto);
  const limpiar = () => { resultado.replaceChildren(); lista.replaceChildren(); };

  /** `dicho` cuenta por qué se revisó de nuevo. Lo de antes ya no vale, también si esto falla. */
  async function revisar(repetir, dicho = '') {
    let visto;
    try {
      visto = await llamar('POST', `${ruta}/revisar`, { cuerpo: { archivo: archivo.contenido, repetir } });
    } catch (fallo) {
      await soltado;
      limpiar();
      const otraVez = boton('Revisar otra vez', () => panel.hacer(otraVez, 'Revisando…', () => revisar(repetir, dicho)));
      resultado.append(h('p', { class: 'caja falta' }, dicho || 'No se pudo revisar la planilla.'), otraVez);
      throw fallo;
    }
    await soltado;
    limpiar();
    if (dicho) resultado.append(h('p', { class: 'caja falta', role: 'alert' }, dicho));
    if (visto.errores.length) pintarErrores(visto);
    else pintarRevision(visto, repetir);
    enfocar();
  }

  function pintarErrores({ errores, mas_errores: mas }) {
    const otro = boton('Elegir el archivo corregido', () => entrada.click(), '');
    resultado.append(h('div', { class: 'caja falla' },
      tituloDe(`Hay ${contar(errores.length + mas, 'error', 'errores')} en ${archivo.nombre}`),
      h('p', {}, 'No se creó nada. Corrige el archivo, guárdalo y elígelo otra vez.'),
      h('ul', {}, errores.map(({ mensaje }) => h('li', {}, mensaje))),
      mas > 0 && h('p', {}, `Y ${mostrarNumero(String(mas))} más, que se verán al corregir estos.`),
      h('div', { class: 'acciones' }, otro)));
  }

  function pintarRevision(visto, repetir) {
    const { borradores: cuantos, documentos, cargas, avisos, huella } = visto;
    const total = `${contarBorradores(cuantos)}, ${mostrarDinero(visto.total, visto.moneda)} en total. Precios sin IVA; total con IVA.`;
    const yaCargados = documentos.filter(({ situacion }) => situacion.tipo === 'ya_cargado').length;
    // El pedido es uno por revisión: si la respuesta se pierde, se repite igual y con la misma clave.
    const pedido = { cuerpo: { archivo: archivo.contenido, huella, repetir }, clave: crypto.randomUUID() };
    const nuevos = cuantos < documentos.length ? (cuantos === 1 ? ' nuevo' : ' nuevos') : '';
    const crear = boton(`Crear ${contarBorradores(cuantos)}${nuevos}`, () => panel.hacer(crear, 'Creando…', () => crearTodos(pedido, repetir)), '');
    crear.disabled = true; // un segundo para mirar: un toque que venía de antes no crea nada
    setTimeout(() => { crear.disabled = false; }, 1000);
    const nota = h('p', {});
    crear.addEventListener('keydown', (evento) => {
      if (evento.key !== 'Enter') return;
      evento.preventDefault();
      avisar('Para crear, aprieta la barra espaciadora.', nota);
    });
    const casilla = h('input', { type: 'checkbox', onchange: () => panel.hacer(elegir, 'Revisando…', () => revisar(casilla.checked)) });
    casilla.checked = repetir;

    resultado.append(h('section', {},
      tituloDe(cuantos ? `${contarBorradores(cuantos)} por crear` : 'Nada nuevo por crear'),
      h('p', {}, 'En la empresa ', h('strong', {}, empresa.nombre), `, desde ${archivo.nombre}. ${cuantos ? 'Todavía no se crea nada: revisa y confirma abajo.' : ''}`),
      yaCargados > 0 && h('p', {}, yaCargados === documentos.length ? 'Todo lo de esta planilla ya se cargó antes.'
        : `De los ${mostrarNumero(String(documentos.length))} de la planilla, ${mostrarNumero(String(yaCargados))} ya se ${yaCargados === 1 ? 'cargó' : 'cargaron'} antes.`),
      yaCargados > 0 && h('label', { class: 'casilla' }, casilla, 'Crear también los que ya se cargaron'),
      cargas.map(verCarga),
      avisos.length > 0 && h('div', { class: 'caja falta' }, h('h3', {}, 'Mira esto antes de crear'), h('ul', {}, avisos.map(({ mensaje }) => h('li', {}, mensaje))))),
    // Va antes de la lista: con teclado no hay que pasar por 500 borradores para llegar al botón.
    cuantos > 0 ? h('div', { class: 'acciones barra carga' }, h('p', {}, total), nota, crear) : '');
    lista.append(h('h2', {}, 'Lo que trae la planilla'),
      h('ul', { class: 'lista por-crear' }, documentos.map((documento) => verPorCrear(documento, { moneda: visto.moneda, impuestos: empresa.perfil.impuestos }))));

    function verCarga({ planilla_id: id, creada_en: cuando, borradores }) {
      const momento = mostrarMomento(cuando);
      const apretado = botonDescartar(id, borradores, (dicho) => revisar(repetir, dicho));
      apretado.setAttribute('aria-label', `Descartar lo que cargué, ${momento}`);
      return h('div', { class: 'caja' }, h('p', {}, `Carga del ${momento}: ${contarBorradores(borradores)}.`), apretado);
    }
  }

  async function crearTodos(pedido, repetir) {
    let hecho;
    try {
      hecho = await llamar('POST', ruta, pedido);
    } catch (fallo) {
      if (!panel.nodo.isConnected) {
        avisarDondeEste(fallo.incierto ? `No se sabe si se crearon los borradores de la planilla en ${empresa.nombre}. Míralo en sus Borradores.`
          : `No se crearon los borradores de la planilla. ${mensajeDe(fallo)}`);
      } else if (['planilla_cambio', 'planilla_invalida', 'planilla_repetida'].includes(fallo.code)) {
        await revisar(repetir, 'No se creó nada. Desde que revisaste cambió un cliente, el día o lo que ya estaba cargado. Esto es lo que se crearía ahora.');
        return;
      }
      throw fallo;
    }
    const dicho = `Se ${hecho.borradores.length === 1 ? 'creó' : 'crearon'} ${contarBorradores(hecho.borradores.length)}`;
    if (!panel.nodo.isConnected) {
      avisarDondeEste(`${dicho} en ${empresa.nombre}.`);
      return;
    }
    await soltado;
    limpiar();
    const descartar = botonDescartar(hecho.planilla_id, hecho.borradores.length, (texto) => {
      resultado.replaceChildren(h('section', {}, tituloDe(texto), h('div', { class: 'acciones' }, verLista(), otra())));
      enfocar();
    });
    resultado.append(h('section', {}, tituloDe(dicho), h('p', {}, 'En la empresa ', h('strong', {}, empresa.nombre), '. Puedes editarlos uno por uno.'),
      h('div', { class: 'acciones' }, verLista(), otra(), descartar)));
    enfocar();
  }
  const verLista = () => enlace('Ver mis borradores', hash('e', idEmpresa, 'borradores'));
  const otra = () => boton('Cargar otra planilla', () => entrada.click());

  function botonDescartar(id, cuantos, alTerminar) {
    const apretado = boton('Descartar lo que cargué', async () => {
      if (!(await preguntar('¿Descartar lo que cargaste?', `Son ${contarBorradores(cuantos)}. Se descartan los que nadie ha cambiado y no tienen un documento. No se puede deshacer.`, 'Sí, descartar'))) return;
      panel.hacer(apretado, 'Descartando…', async () => {
        const { descartados, dejados } = await llamar('POST', url('empresas', idEmpresa, 'planillas', id, 'descartar'));
        const quedan = dejados ? ` ${dejados === 1 ? 'Queda' : 'Quedan'} ${contarBorradores(dejados)}: alguien ${dejados === 1 ? 'lo cambió o ya tiene' : 'los cambió o ya tienen'} un documento.` : '';
        await alTerminar(`${descartados ? `Se ${descartados === 1 ? 'descartó' : 'descartaron'} ${contarBorradores(descartados)}.` : 'No quedaba nada por descartar.'}${quedan}`);
      });
    }, 'peligro');
    return apretado;
  }

  const ejemplo = boton('Guardar planilla de ejemplo', () => panel.hacer(ejemplo, 'Guardando…', async () => {
    const direccion = URL.createObjectURL(await traerEjemplo());
    h('a', { href: direccion, download: 'planilla-de-ejemplo.csv' }).click();
    setTimeout(() => URL.revokeObjectURL(direccion), 60_000);
    avisar('Planilla de ejemplo guardada. Búscala en tus descargas.');
  }));
  const entrada = h('input', {
    type: 'file', hidden: true, 'aria-label': 'Archivo de la planilla',
    onclick: () => { entrada.value = ''; }, // el mismo archivo, ya corregido, también cuenta
    onchange: () => {
      const [elegido] = entrada.files;
      if (elegido) panel.hacer(elegir, 'Revisando…', async () => {
        limpiar();
        archivo = null;
        archivo = { nombre: elegido.name, contenido: await leerArchivo(elegido) };
        await revisar(false);
      });
    },
  });
  const elegir = boton('Elegir planilla…', () => entrada.click(), '');
  const panel = crearPanel([
    h('section', {}, h('h2', {}, '1. Parte del ejemplo'),
      avisoRut,
      h('p', {}, 'Guárdalo, ábrelo en Excel y cambia las ventas inventadas por las tuyas.'),
      h('p', { class: 'ayuda' }, 'Al guardar, elige «CSV UTF-8». Excel guarda lo que se ve: un precio mostrado sin decimales llega sin ellos.'),
      ejemplo),
    h('section', {}, h('h2', {}, '2. Elige tu planilla'),
      h('p', {}, 'Primero se revisa. Nada se crea hasta que lo confirmes.'), entrada, elegir),
    resultado,
  ]);
  return { ...base, contenido: [h('p', {}, 'Crea muchos borradores de una vez, desde una planilla de Excel.'), panel.nodo, lista] };
}

// ---------- vista previa ----------

function verItem({ descripcion, cantidad, precio_unitario: precio, descuento, impuesto }, linea, { moneda, impuestos }) {
  const partes = [`${mostrarNumero(cantidad)} × ${mostrarDinero(precio, moneda)}`];
  if (descuento) {
    const porcentaje = descuento.tipo === 'porcentaje' ? ` ${mostrarNumero(descuento.valor)} %` : '';
    partes.push(`descuento${porcentaje} −${mostrarDinero(linea.descuento, moneda)}`);
  }
  partes.push(impuestos.find(({ codigo }) => codigo === impuesto)?.nombre ?? impuesto);
  return h('tr', {}, h('td', {}, descripcion, h('span', { class: 'ayuda' }, partes.join(' · '))),
    h('td', { class: 'monto' }, mostrarDinero(linea.importe, moneda)));
}

/** La marca va en el encabezado de una tabla porque el navegador lo repite en cada página impresa. */
function verDocumento(empresa, borrador) {
  const { cliente, items, totales, descuento_global: rebaja, notas } = borrador;
  return h('table', { class: 'hoja', role: 'presentation' },
    h('thead', {}, h('tr', {}, h('td', { class: 'marca' }, MARCA))),
    h('tbody', {}, h('tr', {}, h('td', {},
      h('p', {}, `Estado: ${ESTADOS[borrador.estado]} · Fecha: ${borrador.fecha ? mostrarFecha(borrador.fecha) : 'sin fecha'}`),
      h('div', { class: 'partes' },
        h('section', {}, h('h2', {}, 'De'), verFicha(empresa)),
        h('section', {}, h('h2', {}, 'Para'), cliente ? verFicha(cliente) : h('p', {}, 'Sin cliente'))),
      h('h2', {}, 'Detalle'),
      items.length ? h('table', { class: 'detalle' },
        h('thead', {}, h('tr', {}, h('th', { scope: 'col' }, 'Descripción'), h('th', { scope: 'col', class: 'monto' }, 'Importe sin IVA'))),
        h('tbody', {}, items.map((item, i) => verItem(item, totales.lineas[i], empresa.perfil)))) : h('p', {}, 'Sin ítems'),
      rebaja && h('p', {}, `Descuento global: ${mostrarNumero(rebaja)} %`),
      verTotales(totales, empresa.perfil.impuestos, true),
      notas && h('section', {}, h('h2', {}, 'Notas'), h('p', { class: 'notas' }, notas))))));
}

async function vistaPrevia(idEmpresa, idBorrador) {
  const ruta = url('empresas', idEmpresa, 'borradores', idBorrador);
  const [empresa, borrador] = await Promise.all([llamar('GET', url('empresas', idEmpresa)), llamar('GET', ruta)]);
  const { estado, version, faltantes } = borrador;
  const puede = empresa.rol !== 'lector' && estado !== 'descartado';
  const editar = hash('e', idEmpresa, 'borradores', idBorrador);

  const pasarA = (apretado, nuevo, destino, mensaje) => panel.hacer(apretado, 'Guardando…', async () => {
    try {
      await llamar('POST', `${ruta}/estado`, { cuerpo: { estado: nuevo, version } });
    } catch (fallo) {
      // Quizás ya se había guardado y solo se cortó la respuesta.
      if (fallo.code !== 'version_desactualizada' || (await llamar('GET', ruta)).estado !== nuevo) throw fallo;
    }
    if (panel.nodo.isConnected) ir(destino, mensaje);
  });
  const completar = boton('Marcar como completo', () => pasarA(completar, 'completo', `${editar}/vista`, 'Borrador completo.'), '');
  const reabrir = boton('Volver a editar', () => pasarA(reabrir, 'borrador', editar, 'Ya puedes editarlo.'));
  const descartar = boton('Descartar', async () => {
    if (await preguntar('¿Descartar este borrador?', 'No se puede deshacer. Podrás verlo, pero no editarlo.', 'Sí, descartar')) {
      pasarA(descartar, 'descartado', `${editar}/vista`, 'Borrador descartado.');
    }
  }, 'peligro');
  const copiar = boton('Duplicar', (evento) => duplicar(evento, panel, idEmpresa, () => borrador));
  const panel = crearPanel(h('div', { class: 'acciones' },
    puede && estado === 'borrador' && !faltantes.length && completar,
    puede && estado === 'borrador' && enlace('Seguir editando', editar, 'secundario'),
    puede && estado === 'completo' && reabrir,
    boton('Imprimir', () => print()),
    empresa.rol !== 'lector' && copiar,
    puede && descartar));

  return {
    titulo: 'Vista previa', empresa, seccion: 'borradores',
    contenido: [empresa.rol === 'lector' && soloLectura(), verFaltantes(empresa, borrador), panel.nodo, verDocumento(empresa, borrador)],
  };
}

// ---------- arranque ----------

addEventListener('hashchange', async () => {
  const destino = location.hash;
  if (destino === rutaActual) return;
  cerrarDialogos();
  if (hayCambios()) {
    history.replaceState(null, '', rutaActual || '#/');
    if (await preguntarSalir()) ir(destino);
    return;
  }
  rutaActual = destino;
  dibujar();
});
addEventListener('focus', revisarCuenta);
document.addEventListener('visibilitychange', revisarCuenta);
addEventListener('beforeunload', (evento) => {
  if (hayCambios()) evento.preventDefault();
});
dibujar();
