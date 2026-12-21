// T004 · Cada estado usa la misma versión de 036 y un contexto de navegador nuevo, sin red.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {spawnSync} = require('node:child_process');
const {RENDER_LOCAL:render, B4_REFERENCIA:dir, PARIDAD='target/debug/examples/paridad'} = process.env;
const {chromium} = require(path.join(render,'node_modules/playwright'));
const {preparar} = require(path.join(render,'paginas/entrada.cjs'));
const {sesion,eventos} = require(path.join(render,'paginas/aislamiento.cjs'));
const {contraste} = require(path.join(render,'paginas/contraste.cjs'));
const vistas = [{ancho:390,alto:844},{ancho:1440,alto:900}];
const ahora = '2026-11-10T15:00:00Z';
const salida = process.env.B4_ESTADOS || fs.mkdtempSync('target/b4-estados-');
fs.mkdirSync(salida,{recursive:true});
const estados = ['plegado','foco','marcada','errores','nc','revision','sin-consentimiento',
  'paso-2','paso-3','paso-4','paso-5','paso-6','paso-7','paso-8','paso-9','atras'];

// La referencia viene del catálogo. El paquete usa sus archivos reales y la ruta de la campaña local.
async function sitios() {
  const original = await preparar({ronda:'estados',referencia:'ejemplo',vistas},true,path.join(dir,'aprobado'));
  original.ahora = ahora;
  const raiz = path.join(dir,'rust');
  const archivos = fs.readdirSync(raiz,{recursive:true}).filter(r=>fs.statSync(path.join(raiz,r)).isFile())
    .map(ruta=>({ruta,hex:fs.readFileSync(path.join(raiz,ruta)).toString('hex')}));
  const rust = await preparar({ronda:'estados',archivos,base:'/l/ejemplo/',vistas,ahora,casos:[]},false);
  return {original,rust};
}

// Solo datos artificiales dentro del simulador local. El motor conserva sus eventos de entrada.
async function completarContacto(page) {
  await page.locator('[name=nombre]').fill('Ensayo local');
  await page.locator('[name=telefono]').fill('999999999');
}

// Avanza por el formulario y comprueba el foco y el progreso sin modificar los campos ocultos.
async function avanzar(page,estado) {
  const volver = estado==='atras';
  const destino = volver ? 3 : Number(estado.split('-')[1]);
  const pasos = page.locator('[data-rn-paso]');
  assert.equal(await pasos.count(),9);
  await completarContacto(page);
  await page.locator('[name=acepta_privacidad]').check();
  for (let n=1;n<destino;n++) {
    if (n>1) {
      const campo=pasos.nth(n-1).locator('input,textarea').first();
      if (await campo.evaluate(e=>e.type==='radio')) await campo.check();
      else await campo.fill('Prueba de registro');
    }
    await page.locator('[data-rn-siguiente]').click();
    await pasos.nth(n).waitFor();
  }
  if (volver) {
    await page.locator('[data-rn-atras]').click();
    await pasos.nth(1).waitFor();
  }
  const actual=volver?2:destino;
  assert.equal(await page.locator('[data-rn-progreso] [data-rn-paso-texto]').textContent(),'Paso '+actual+' de 9');
  assert.equal(await pasos.nth(actual-1).locator('input,textarea').first().evaluate(e=>document.activeElement===e),true);
}

// El estado de revisión de la 038 solo existe en Rust y no participa en un par visual.
async function gracias(page,estado) {
  const titulo = await page.locator('h1').innerText();
  if (estado==='revision') {
    assert.equal(titulo.trim(),'Recibimos tus datos. Tu registro está pendiente de revisión');
    assert.equal(await page.locator('[data-kit=gracias] a,.alq-boleto,[data-kit=pago],[data-rn-gracias]').count(),0);
    assert.deepEqual(await page.evaluate(eventos),[]);
  } else {
    assert.equal(titulo.trim(),'Gracias por tu sinceridad.');
    assert.equal(await page.locator('[data-rn-gracias=ok]:visible').count(),0);
  }
}

// Los errores del contacto se aíslan de la decisión de aceptar al inicio del formulario.
async function activar(page,estado,m) {
  if (estado==='revision'||estado==='nc') return gracias(page,estado);
  if (estado.startsWith('paso-')||estado==='atras') return avanzar(page,estado);
  const casilla=page.locator('[name=acepta_privacidad]');
  assert.equal(await casilla.isChecked(),false);
  if (estado==='plegado') {
    await page.locator('details summary').click();
    assert.equal(await page.locator('details[open]').count(),0);
  } else if (estado==='foco') {
    await page.locator('[name=nombre]').focus();
    assert.equal(await page.locator('[name=nombre]:focus').count(),1);
  } else if (estado==='sin-consentimiento') {
    await completarContacto(page);
    await page.locator('[data-rn-siguiente]').click();
    assert.equal(await casilla.evaluate(e=>e===document.activeElement),true);
    assert.equal(await page.locator('#rn-aviso').innerText(),'Para registrarte, acepta la política de privacidad.');
    assert.equal(await page.evaluate(()=>Object.keys(sessionStorage).some(k=>k.startsWith('rn-registro:'))),false);
  } else {
    await casilla.check();
    assert.equal(await casilla.isChecked(),true);
    if (estado==='errores') {
      await page.locator('[data-rn-siguiente]').click();
      assert.equal(await page.locator('[aria-invalid=true]').count(),2);
      assert.equal(await page.locator('[name=nombre]:focus').count(),1);
    }
  }
  assert.equal(m.envios.length,0);
}

// Cada captura cubre la página entera por tramos sin solape. El contraste se mide al final de la sesión.
async function capturar(page,vista,m) {
  const {ancho,alto}=vista;
  const total = await page.evaluate(async ()=>{
    scrollTo({top:0,behavior:'instant'});
    await new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)));
    return document.documentElement.scrollHeight;
  });
  assert.ok(total<=alto*30);
  const imagenes=[];
  for(let y=0;y<total;y+=alto) {
    const png=await page.screenshot({type:'png',fullPage:true,animations:'disabled',
      clip:{x:0,y,width:ancho,height:Math.min(alto,total-y)}});
    imagenes.push(png.toString('hex'));
  }
  const avisos=[];
  const fallos=await contraste(page,avisos);
  if (fallos>0) avisos.push('contraste_insuficiente');
  avisos.push(...m.errores,...m.dominios);
  const medida={pagina:'landing',avisos,contraste:fallos,tramos_png_hex:imagenes.slice(1)};
  return {...vista,png_hex:imagenes[0],medidas:[medida]};
}

// Las URL son las originales de cada sitio. La 036 intercepta todas las peticiones del formulario.
async function medir(browser,sitio,estado,nombre) {
  const turnos={browser,sitio,signal:AbortSignal.timeout(60000)};
  const ruta=estado==='nc'?'gracias/?r=nc':estado==='revision'?'gracias/?r=revision#revision':'registro/';
  const resultado={vistas:[]};
  for (const vista of vistas) {
    const datos=await sesion(turnos,vista,ruta,{},false,async (page,m)=>{
      await activar(page,estado,m);
      return capturar(page,vista,m);
    });
    const avisos=datos.medidas[0].avisos;
    if (avisos.length) {
      console.error(estado,nombre,vista.ancho,avisos);
      process.exitCode=1;
    }
    resultado.vistas.push(datos);
  }
  const archivo=path.join(salida,nombre+'-'+estado+'.json');
  fs.writeFileSync(archivo,JSON.stringify(resultado));
  return archivo;
}

// El comparador Rust aplica el umbral a cada tramo y rechaza cambios visibles sin aprobación.
async function ejecutar() {
  const pedidos = process.argv.slice(2);
  assert.ok(pedidos.every(e=>estados.includes(e)), 'Estado fuera del ensayo');
  const {original,rust}=await sitios();
  const browser=await chromium.launch({args:['--disable-background-networking','--host-resolver-rules=MAP * ~NOTFOUND']});
  try {
    console.log('Evidencia en',salida);
    for(const estado of estados) {
      if (pedidos.length&&!pedidos.includes(estado)) continue;
      const candidato=await medir(browser,rust,estado,'rust');
      if (estado==='revision'||estado==='sin-consentimiento') {
        console.log(estado,'control propio de Rust a dos anchos');
        continue;
      }
      const fuente=await medir(browser,original,estado,'original');
      const prueba=spawnSync(PARIDAD,[fuente,candidato,'0.001'],{encoding:'utf8'});
      if(prueba.error) throw prueba.error;
      const filas=JSON.parse(prueba.stdout);
      fs.writeFileSync(path.join(salida,'informe-'+estado+'.json'),prueba.stdout);
      console.log(estado,'salida',prueba.status,'tramos',filas.length,'diferencias',filas.filter(t=>!t.coincide).length);
      if (prueba.status!==0 || !filas.length || filas.some(t=>!t.coincide)) process.exitCode=1;
    }
  } finally {await browser.close();}
}
ejecutar().catch(e=>{console.error(e);process.exitCode=1;});
