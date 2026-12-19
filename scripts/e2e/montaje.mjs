// 035-R5. Ejecuta el guion de la subida con un receptor en memoria y sin conexiones externas.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { randomUUID, webcrypto } from 'node:crypto';

const ruta = new URL('../../modules/campanas/inbound/src/montaje.js', import.meta.url);
const js = readFileSync(process.argv[2] || ruta, 'utf8');
const peticiones = [];
const campos = [
  { id: 'nombre', indice: 0, paso: 1 },
  { id: 'telefono', indice: 1, paso: 1, tipo: 'whatsapp' },
  { id: 'sesion', indice: 3, paso: 2, tipo: 'sesion' },
  { id: 'visita', indice: 4, indices: [4, 5], paso: 2, tipo: 'opcion_unica' },
  { id: 'temas', indice: 6, indices: [6, 8, 9], paso: 2, tipo: 'opcion_multiple' }
];
const telefono = { value: '955444222' };
const formulario = { querySelectorAll: () => [
  { value: 'Ana' }, telefono, { value: 'campo privado' }, { value: 'tarde' },
  { type: 'radio', value: 'No', checked: false, required: true }, { type: 'radio', value: 'Sí', checked: true },
  { type: 'checkbox', value: 'A', checked: true }, { type: 'checkbox', value: 'Ajeno', checked: true },
  { type: 'checkbox', value: 'B', checked: false }, { type: 'checkbox', value: 'C', checked: true }
] };
const acepta = { checked: true };
const salida = {};
const bloque = {
  closest: () => formulario,
  querySelector: tipo => tipo.startsWith('input') ? acepta : tipo === 'output' ? salida :
    { textContent: JSON.stringify({ codigo: 'taller01', campos, version: 'v1', filtro: true, minimo: 1,
      mapeo: { tarde: '2027-01-01T15:00:00-05:00' }, medicion: '/l/taller01/medicion.js', registro: '/l/taller01/registro' }) }
};
let registrar;
const document = {
  currentScript: { closest: () => bloque },
  head: { append: s => assert.match(s.src, /^\/l\/taller01\/medicion\.js(\?prueba=local)?$/) },
  createElement: () => ({}),
  addEventListener: (tipo, f) => { assert.equal(tipo, 'submit'); registrar = f; }
};

// Al completar el primer intento el servidor exige un nuevo identificador una sola vez.
async function fetch(url, opciones) {
  assert.equal(url, '/l/taller01/registro');
  assert.equal(opciones.credentials, 'omit');
  peticiones.push(JSON.parse(opciones.body));
  return peticiones.length === 2 ?
    { status: 409, json: async () => ({ error: { codigo: 'registro_nuevo' } }) } :
    { status: 202, json: async () => ({ estado: 'recibido' }) };
}

runInNewContext(js, { document, fetch, URLSearchParams, crypto: { randomUUID }, location: { search: '?prueba=local&utm_source=local' } });
const evento = { target: formulario, preventDefault() {}, stopImmediatePropagation() {} };
assert.equal(acepta.checked, false);
await registrar(evento);
assert.equal(peticiones.length, 0, 'sin consentimiento no hay solicitudes');
acepta.checked = true;
await Promise.all([registrar(evento), registrar(evento)]);
await registrar(evento);
assert.deepEqual(peticiones.map(p => p.completo), [false, true, true]);
assert.equal(peticiones[0].registro_id, peticiones[1].registro_id);
assert.notEqual(peticiones[1].registro_id, peticiones[2].registro_id);
assert.equal(peticiones[0].respuestas.sesion, undefined);
assert.deepEqual(peticiones[2].respuestas, { nombre: 'Ana', telefono: '955444222', sesion: 'tarde', visita: ['Sí'], temas: ['A', 'C'] });
assert.equal(peticiones[2].marca_prueba, 'local');
assert.equal(peticiones[2].utm.source, 'local');
assert.equal(salida.textContent, 'Registro recibido.');
console.log('035-R5 comprobó consentimiento, selección, atribución y reintento sin tráfico externo.');

// Seguridad: una recarga tras perder la respuesta conserva el id sin almacenar datos de contacto.
const sesion = new Map();
const sessionStorage = {
  getItem: k => sesion.get(k) ?? null,
  setItem: (k, v) => sesion.set(k, v),
  removeItem: k => sesion.delete(k)
};
const reenvios = [];
async function caida(url, opciones) {
  reenvios.push(JSON.parse(opciones.body));
  throw new Error('conexión interrumpida');
}
const navegador = { document, fetch: caida, URLSearchParams, crypto: webcrypto, TextEncoder, sessionStorage,
  location: { search: '?prueba=local' } };
for (let i = 0; i < 2; i++) {
  runInNewContext(js, navegador);
  acepta.checked = true;
  await registrar(evento);
}
assert.equal(reenvios.length, 2);
assert.equal(reenvios[0].registro_id, reenvios[1].registro_id);
assert.doesNotMatch([...sesion.values()].join(''), /955444222|Ana|tarde/);
telefono.value = '933111222';
await registrar(evento);
assert.notEqual(reenvios[1].registro_id, reenvios[2].registro_id);

// El tope de un solo reintento abarca todo el envío, incluso si el conflicto se repite.
const conflictos = [];
runInNewContext(js, { ...navegador, fetch: async (url, opciones) => {
  conflictos.push(JSON.parse(opciones.body));
  return { status: 409, json: async () => ({ error: { codigo: 'registro_nuevo' } }) };
} });
acepta.checked = true;
await registrar(evento);
assert.equal(conflictos.length, 2);
assert.notEqual(conflictos[0].registro_id, conflictos[1].registro_id);

// La etapa de registro corresponde solo al completo recibido del simulador y sin marca de prueba.
for (const [estado, prueba, descalifica, calificado, esperado] of [
  ['recibido', false, false, undefined, 1],
  ['recibido', false, true, undefined, 0],
  ['recibido', false, false, false, 0],
  ['recibido', true, false, true, 0],
  ['revision', false, false, true, 0]
]) {
  campos[3].opciones = [{ texto: 'Sí', puntos: 1, descalifica }];
  const eventos = [];
  const fases = [];
  runInNewContext(js, { ...navegador, location: { search: prueba ? '?prueba=local' : '' },
    window: { dispatchEvent: e => eventos.push(e) },
    CustomEvent: class { constructor(tipo, opciones) { this.tipo = tipo; this.detail = opciones.detail; } },
    fetch: async (url, opciones) => {
      const { completo } = JSON.parse(opciones.body);
      fases.push(completo);
      return { status: 202, json: async () => ({ estado: completo ? estado : 'recibido', calificado }) };
    }
  });
  acepta.checked = true;
  await registrar(evento);
  await registrar(evento);
  assert.deepEqual(fases, [false, true]);
  assert.equal(eventos.length, esperado);
  if (esperado) {
    assert.equal(eventos[0].tipo, 'renaser:registro');
    assert.equal(eventos[0].detail.campana, 'taller01');
    assert.equal(eventos[0].detail.completo, true);
  }
  if (estado === 'revision') assert.equal(salida.textContent, 'Recibimos tus datos. Tu registro está pendiente de revisión');
}
console.log('035-R5 comprobó recarga, cambio de contacto y etapa del registro sin pagos ni servicios externos.');
