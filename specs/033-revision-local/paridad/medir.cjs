// Comparación de 033 con la captura de 036 en un navegador sin red.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const { spawnSync } = require('node:child_process');
const dir = process.env.B4_REFERENCIA;
const render = process.env.RENDER_LOCAL;
const { chromium } = require(path.join(render, 'node_modules/playwright'));
const { preparar } = require(path.join(render, 'paginas/entrada.cjs'));
const { procesar } = require(path.join(render, 'paginas/index.cjs'));
const vistas = [{ancho:390, alto:844}, {ancho:1440, alto:900}];
const ahora = '2026-11-10T15:00:00Z';
const tarde = '2026-12-19T15:00:00Z';
const salida = path.join(dir,'medidas');
fs.mkdirSync(salida,{recursive:true});

// Conserva las respuestas completas junto a los informes, sin modificar PNG ni avisos.
function guardar(nombre, datos) {
  const archivo = path.join(salida, nombre + '.json');
  fs.writeFileSync(archivo, JSON.stringify(datos));
  return archivo;
}

// Cada página se mide con su URL real. Solo se cambia su posición en el informe para el ejemplo Rust.
function comoPortada(resultado, pagina) {
  return {vistas: resultado.vistas.map(v => {
    const m = v.medidas.find(m => m.pagina === pagina);
    assert.ok(m && !m.errores?.length && !m.dominios?.length, 'Fallo de recursos en ' + pagina);
    const imagenes = pagina === 'landing' ? [v.png_hex, ...m.tramos_png_hex] : m.tramos_png_hex;
    return {ancho:v.ancho, alto:v.alto, png_hex:imagenes[0],
      medidas:[{...m, pagina:'landing', tramos_png_hex:imagenes.slice(1)}]};
  })};
}

// El control negativo tiene que medir una diferencia de píxeles, no una medición ausente.
function comparar(nombre, a, b, negativo=false) {
  const r = spawnSync('target/debug/examples/paridad',[a,b,'0.001'],{encoding:'utf8'});
  const filas = JSON.parse(r.stdout);
  guardar('informe-'+nombre,filas);
  const diferencias = filas.filter(x => !x.coincide);
  console.log(nombre, 'salida', r.status, 'tramos', filas.length, 'diferentes', diferencias.length,
    'máxima',Math.max(...filas.map(v=>v.diferencia||0)), diferencias.find(x=>x.motivo)?.motivo||'');
  if (negativo ? !(r.status === 1 && diferencias.some(x=>x.diferencia>0)) : r.status !== 0) process.exitCode=1;
}

// El original usa rutas absolutas de recursos. Cada captura lee solo la copia verificada del catálogo.
async function referencia(browser, version, pagina, fecha, nombre) {
  const sitio=await preparar({ronda:nombre,referencia:'ejemplo',vistas},true,path.join(dir,version));
  if(pagina !== 'landing') sitio.archivos.set('index.html', sitio.archivos.get(pagina+'/index.html'));
  sitio.ahora=fecha;
  return medir(browser,sitio);
}

// El formulario conserva las nueve páginas y evalúa los dos caminos de la campaña con datos ficticios.
function casosRegistro() {
  const {preguntas} = require('../secundarias.json');
  const comunes={nombre:'Persona de prueba',telefono:'999999999',confirmacion:'CONTESTARÉ'};
  return ['sin_consentimiento','calificado','no_calificado','pasado'].map(id=>{
    const respuestas={...comunes};
    for(const q of preguntas){
      if(q.opciones)respuestas[q.id]=(id==='no_calificado' && q.opciones.find(o=>o.descalifica) || q.opciones[0]).texto;
      if(q.tipo==='texto_largo')respuestas[q.id]='Respuesta del ensayo local';
    }
    return {id,pagina:id==='pasado'?'landing':'registro',ahora:id==='pasado'?tarde:ahora,simular_409:false,respuestas};
  });
}

// Verifica bloqueos y destinos sin registrar los datos de contacto.
function comprobarCasos(casos) {
  for(const caso of casos) {
    assert.deepEqual(caso.avisos,[],caso.id);
    if(caso.id==='pasado'){
      assert.ok(caso.aviso && caso.activos===0 && !caso.envios.length);
      continue;
    }
    assert.ok(caso.casilla.obligatoria && caso.casilla.paso===1 && !caso.casilla.marcada);
    if(caso.id==='sin_consentimiento'){
      assert.ok(!caso.casilla.avanzo_sin_aceptar && !caso.casilla.guardo_sin_aceptar && !caso.envios.length);
    } else {
      assert.equal(caso.destino,'/l/ejemplo/gracias/'+(caso.id==='no_calificado'?'?r=nc':''));
      assert.equal(caso.envios.length,2);
      const [parcial,final]=caso.envios;
      assert.ok(!parcial.completo && final.completo && parcial.registro_id===final.registro_id);
      assert.ok(final.acepta_privacidad && final.paso===9);
    }
  }
}

// El sondeo usa el paquete generado. La mutación del control negativo se aplica al código, antes de capturar.
async function candidata(browser, carpeta, fecha, cambio=false) {
  const raiz=path.join(dir,carpeta);
  const archivos=fs.readdirSync(raiz,{recursive:true}).filter(r=>fs.statSync(path.join(raiz,r)).isFile()).map(ruta=>{
    const bytes=fs.readFileSync(path.join(raiz,ruta));
    if(cambio && ruta.endsWith('/estilos.css'))return {ruta,texto:bytes.toString()+'\n.titulo__a {color: red !important}'};
    return {ruta,hex:bytes.toString('hex')};
  });
  const sitio=await preparar({ronda:carpeta,vistas,base:'/l/ejemplo/',archivos,ahora:fecha,casos:carpeta==='rust' && fecha===ahora && !cambio ? casosRegistro():[]},false);
  const resultado=await medir(browser,sitio);
  for(const v of resultado.vistas)console.log(carpeta,v.ancho,v.medidas.map(m=>[m.pagina,m.contraste,m.avisos,m.errores,m.dominios]));
  return resultado;
}

// 036 impone el mismo límite de bytes y el mismo aislamiento a las dos vistas.
async function medir(browser,sitio) {
  return procesar({sitio,browser,signal:AbortSignal.timeout(90000),bytes:0});
}

// La primera vuelta conserva referencias y negativos. Se pueden reutilizar para depurar el mismo código de captura.
async function ejecutar() {
  // La rasterización por software mantiene la misma composición del borde y controles de vídeo en las dos páginas.
  const browser=await chromium.launch({args:['--disable-gpu','--disable-threaded-animation','--disable-threaded-scrolling','--disable-partial-raster','--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream','--disable-background-networking','--host-resolver-rules=MAP * ~NOTFOUND']});
  try {
    for(const [carpeta, paginas, fecha, version] of [
      ['rust',['landing','registro','gracias','privacidad'],ahora,'aprobado'],
      ['pasado',['landing','registro'],tarde,'aprobado'],
      ['base-rust',['gracias-base'],ahora,'opcionales'],
      ['opcionales-rust',['complementos'],ahora,'opcionales']
    ]) {
      if(process.argv.length>2 && !process.argv.slice(2).includes(carpeta))continue;
      const resultado=await candidata(browser,carpeta==='pasado'?'rust':carpeta,fecha);
      guardar(carpeta,resultado);
      comprobarCasos(resultado.casos);
      for(const pagina of paginas) {
        const nombre=carpeta+'-'+pagina;
        const ref=guardar('original-'+nombre,await referencia(browser,version,pagina,fecha,nombre));
        const generado=guardar('generada-'+nombre,comoPortada(resultado,pagina==='complementos'?'landing':pagina==='gracias-base'?'gracias':pagina));
        comparar(nombre,ref,generado);
        if(carpeta==='rust' && ['landing','registro'].includes(pagina)) {
          const sinAprobacion=guardar('intacto-'+pagina,await referencia(browser,'intacto',pagina,fecha,nombre));
          comparar('sin-excepcion-'+pagina,sinAprobacion,generado,true);
        }
      }
    }
    if(process.argv.length===2 || process.argv.includes('color')){
      const otra=await candidata(browser,'rust',ahora,true);
      comparar('color',path.join(salida,'original-rust-landing.json'),guardar('color',otra),true);
    }
  } finally { await browser.close(); }
}
ejecutar().catch(e=>{console.error(e);process.exitCode=1;});
