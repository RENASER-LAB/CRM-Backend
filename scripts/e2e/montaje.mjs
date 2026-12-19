// 035-R5. Ejecuta el guion de la subida con un receptor en memoria y sin conexiones externas.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { randomUUID } from 'node:crypto';

const ruta = new URL('../../modules/campanas/inbound/src/montaje.js', import.meta.url);
const js = readFileSync(process.argv[2] || ruta, 'utf8');
const peticiones = [];
const campos = [
  { id: 'nombre', indice: 0, paso: 1 },
  { id: 'telefono', indice: 1, paso: 1 },
  { id: 'sesion', indice: 3, paso: 2, tipo: 'sesion' },
  { id: 'visita', indice: 4, indices: [4, 5], paso: 2, tipo: 'opcion_unica' },
  { id: 'temas', indice: 6, indices: [6, 8, 9], paso: 2, tipo: 'opcion_multiple' }
];
const formulario = { querySelectorAll: () => [
  { value: 'Ana' }, { value: '955444222' }, { value: 'campo privado' }, { value: 'tarde' },
  { type: 'radio', value: 'No', checked: false, required: true }, { type: 'radio', value: 'Sí', checked: true },
  { type: 'checkbox', value: 'A', checked: true }, { type: 'checkbox', value: 'Ajeno', checked: true },
  { type: 'checkbox', value: 'B', checked: false }, { type: 'checkbox', value: 'C', checked: true }
] };
const acepta = { checked: true };
const salida = {};
const bloque = {
  closest: () => formulario,
  querySelector: tipo => tipo.startsWith('input') ? acepta : tipo === 'output' ? salida :
    { textContent: JSON.stringify({ codigo: 'taller01', campos, version: 'v1',
      mapeo: { tarde: '2027-01-01T15:00:00-05:00' }, medicion: '/l/taller01/medicion.js', registro: '/l/taller01/registro' }) }
};
let registrar;
const document = {
  currentScript: { closest: () => bloque },
  head: { append: s => assert.equal(s.src, '/l/taller01/medicion.js?prueba=local') },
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
