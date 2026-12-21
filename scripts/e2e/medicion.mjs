// 024-A31. Ejecuta la plantilla y, si se pasa su ruta, el JS servido en el E2E de campanas.sh.
// El único Pixel es un espía local. No se carga un navegador ni un SDK de terceros.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';

const ruta = new URL('../../modules/campanas/inbound/src/medicion.js', import.meta.url);
const plantilla = readFileSync(ruta, 'utf8');
const hueco = '/*CONFIG*/null';
assert.equal(plantilla.split(hueco).length, 2, 'el servidor debe sustituir una sola configuración');

const codigo = 'taller01';
const pixel = '123456789012345';
const etapas = [
  ['Entro', 'entro'], ['Precios', 'seccion:precios'], ['Mitad', 'bajo:50'],
  ['Pago', 'clic:pago'], ['Empezo', 'formulario'], ['Registro', 'registro'], ['Final', 'bajo:100'],
].map(([n, d], i) => ({ e: 'Etapa_Taller_' + n, n, o: i + 1, d }));

// Reproduce la sustitución del servidor, sin poner la marca de prueba en el guion.
function guion(cambios = {}) {
  return plantilla.replace(hueco, JSON.stringify({
    codigo, pixel, prefijo: 'Taller', etapas, prueba: false, ...cambios,
  }));
}

// Crea una pestaña aislada con el mínimo de DOM necesario para las etapas de la landing.
function pestaña(js, { sesion = new Map(), buscar = '', src = '', sinPixel, activos = [pixel], cola, doble } = {}) {
  // Seguridad: ni el JS servido ni el de las pruebas pueden iniciar peticiones o añadir scripts.
  assert.doesNotMatch(js, /https?:\/\/|\/etapas|sendBeacon|\bfetch\b|XMLHttpRequest|createElement|\bImage\b/);
  const eventos = [];
  const escuchas = new Map();
  const precios = {
    getAttribute: () => 'precios',
    getBoundingClientRect: () => ({ top: 100, bottom: 200 }),
  };
  const destino = {
    addEventListener: (tipo, accion) => escuchas.set(tipo, accion),
    removeEventListener: tipo => escuchas.delete(tipo),
  };
  const document = {
    ...destino,
    currentScript: { src },
    documentElement: { scrollHeight: 1800 },
    querySelectorAll: selector => selector === '[data-seccion]' ? [precios] : [],
  };
  let observar, pendiente;
  // El espía guarda solo las llamadas de la página. La copia permite comparar objetos de contextos distintos.
  function fbq(...datos) {
    eventos.push(structuredClone(datos));
  }
  if (activos) fbq.getState = () => ({ pixels: activos.map(id => ({ id })) });
  if (cola) fbq.queue = cola;
  const window = {
    ...destino, document, fbq: sinPixel ? undefined : fbq,
    location: { search: buscar, href: '/l/' + codigo + '/' + buscar },
    innerHeight: 800, scrollY: 0,
    sessionStorage: sesion && {
      getItem: k => sesion.get(k) ?? null,
      setItem: (k, v) => sesion.set(k, v),
    },
    // El ensayo decide si la sección permanece visible durante un segundo.
    IntersectionObserver: class {
      constructor(accion) { observar = visible => accion([{ target: precios, isIntersecting: visible }], this); }
      observe(el) { assert.equal(el, precios); }
      unobserve(el) { assert.equal(el, precios); }
    },
  };
  const contexto = {
    window, document,
    setTimeout: (accion, ms) => { pendiente = { accion, ms }; return 1; },
    clearTimeout: () => { pendiente = undefined; },
  };
  runInNewContext(js, contexto, { timeout: 1000 });
  if (doble) runInNewContext(js, contexto, { timeout: 1000 });
  return {
    window, eventos, observar,
    emitir: (tipo, datos = {}) => escuchas.get(tipo)?.(datos),
    pendiente: () => pendiente,
  };
}

// Repite cada interacción con datos de la persona que el Pixel nunca debe recibir.
function completar(p) {
  const target = { closest: () => ({ getAttribute: () => 'pago' }), value: 'dato privado' };
  for (const tipo of ['click', 'click', 'input', 'change']) p.emitir(tipo, { target });
  p.emitir('renaser:registro', { detail: { campana: codigo, nombre: 'dato privado' } });
  p.emitir('renaser:registro', { detail: { campana: codigo } });
}

// Aceptación: 024-A31. Un mismo evento no se repite en la pestaña, ni al recargar el guion.
const sesion = new Map();
const p = pestaña(guion(), { sesion, activos: [pixel], doble: true });
p.observar(true);
p.observar(false);
assert.equal(p.pendiente(), undefined);
p.observar(true);
assert.equal(p.pendiente().ms, 1000);
p.pendiente().accion();
p.window.scrollY = 500;
p.emitir('scroll');
p.emitir('renaser:registro', { detail: { campana: 'ajena' } });
p.emitir('renaser:registro', { detail: { campana: codigo, completo: false } });
assert.equal(p.eventos.length, 3);
completar(p);
p.window.scrollY = 1000;
p.emitir('scroll');
p.emitir('scroll');
assert.deepEqual(p.eventos, etapas.map(s =>
  ['trackCustom', s.e, { etapa: s.n, orden: s.o, de: etapas.length }]));
const otra = pestaña(guion(), { sesion });
completar(otra);
assert.deepEqual(otra.eventos, []);

// Seguridad: una prueba tiene su propio «Entró» y nunca informa un registro o una conversión.
const prueba = pestaña(guion({ prueba: true }), { sesion });
completar(prueba);
assert.deepEqual(prueba.eventos, [p.eventos[0]], 'la prueba solo puede informar Entró');

// Seguridad: sin configuración, en vista previa o ante Pixels ajenos, no hay llamadas a fbq.
for (const inerte of [
  pestaña(plantilla), pestaña(guion({ etapas: [] })), pestaña(guion({ pixel: null })),
  pestaña(guion(), { buscar: '?rn_vista=1' }), pestaña(guion(), { src: 'medicion.js?v=1&rn_vista=1' }),
  pestaña(guion(), { sinPixel: true }), pestaña(guion(), { activos: [pixel, '987654'] }),
  pestaña(guion(), { cola: [['init', '987654']] }),
]) {
  completar(inerte);
  assert.deepEqual(inerte.eventos, []);
}
// Con el SDK presente y sin inicializar, se conserva la etapa en memoria hasta identificar su destino.
const iniciados = [];
const tardio = pestaña(guion(), { activos: iniciados });
assert.deepEqual(tardio.eventos, []);
iniciados.push(pixel);
tardio.emitir('load');
tardio.emitir('load');
assert.deepEqual(tardio.eventos, [p.eventos[0]]);
const tardioEnCola = pestaña(guion({ prueba: true }), { activos: [], cola: [] });
assert.deepEqual(tardioEnCola.eventos, []);
tardioEnCola.window.fbq.queue.push(['init', pixel]);
tardioEnCola.emitir('load');
assert.deepEqual(tardioEnCola.eventos, [p.eventos[0]]);
const ajeno = pestaña(guion(), { activos: [] });
ajeno.window.fbq.queue = [['init', '987654']];
ajeno.emitir('load');
assert.deepEqual(ajeno.eventos, []);
const sinAlmacen = pestaña(guion(), { sesion: null, cola: [['init', pixel]], doble: true });
completar(sinAlmacen);
assert.deepEqual(sinAlmacen.eventos, [p.eventos[0], ...p.eventos.slice(3, 6)]);

// El E2E pasa el archivo de la respuesta HTTP de la campaña Taller con una única etapa.
if (process.argv[2]) {
  const servido = readFileSync(process.argv[2], 'utf8');
  assert.ok(!servido.includes(hueco));
  const destino = /"pixel":"([0-9]+)"/.exec(servido);
  assert.ok(destino, 'faltó el identificador público del Pixel');
  const visita = pestaña(servido, { activos: [destino[1]] });
  completar(visita);
  assert.deepEqual(visita.eventos, [
    ['trackCustom', 'Etapa_Taller_Entro', { etapa: 'Entro', orden: 1, de: 1 }],
  ]);
}
console.log('Medición 024-A31 verificada con el Pixel local.');
