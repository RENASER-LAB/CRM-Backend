// Identifica los componentes en las páginas ya cotejadas y comprueba interacciones con la red cerrada.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const {RENDER_LOCAL:render, B4_REFERENCIA:dir}=process.env;
const {chromium}=require(path.join(render,'node_modules/playwright'));
const {preparar}=require(path.join(render,'paginas/entrada.cjs'));
const {sesion}=require(path.join(render,'paginas/aislamiento.cjs'));
const vistas=[{ancho:390,alto:844},{ancho:1440,alto:900}];
const paginas=[
  ['rust','',{
    Base:'html[data-kit=base]',Seguimiento:'script[data-kit=seguimiento]',Pie:'footer[data-kit=pie]',
    Dato:'[data-kit-dato=fecha]',Precio:'[data-kit-dato=precio]',BotonPlan:'a[data-kit=plan]',
    BotonRegistro:'a[data-kit=cta]',Ponente:'[data-kit=ponente]',Imagen:'img[srcset][sizes]',
    VideoExterno:'[data-kit=video-externo]',CuentaRegresiva:'[data-kit=cuenta-regresiva]',
    AgregarCalendario:'[data-kit=calendario][download]'
  }],
  ['rust','registro/',{Registro:'[data-kit=registro] form'}],
  ['rust','gracias/',{BotonWhatsApp:'a[data-kit=whatsapp]'}],
  ['rust','privacidad/',{Privacidad:'main[data-kit=privacidad]'}],
  ['opcionales-rust','',{
    Sesiones:'[data-kit=sesiones]',Pago:'[data-kit=pago]',Cifras:'[data-kit=cifras]',
    Testimonios:'[data-kit=testimonios]',VideoLigero:'video[data-kit=video-ligero]',
    CabeceraBase:'header.rn-cab'
  }],
  ['base-rust','gracias/',{GraciasBase:'main.rn-gracias'}]
];

// Usa el mismo paquete que el sondeo sin resolver servicios ni inyectar estilos.
async function paquete(nombre) {
  const raiz=path.join(dir,nombre);
  const archivos=fs.readdirSync(raiz,{recursive:true}).filter(r=>fs.statSync(path.join(raiz,r)).isFile())
    .map(ruta=>({ruta,hex:fs.readFileSync(path.join(raiz,ruta)).toString('hex')}));
  return preparar({ronda:nombre,vistas,base:'/l/ejemplo/',archivos,ahora:'2026-11-10T15:00:00Z',casos:[]},false);
}

// El reloj y el archivo se comprueban con la fecha de la sesión, incluso con movimiento reducido.
async function portada(page) {
  await page.emulateMedia({reducedMotion:'reduce'});
  const datos=await page.evaluate(async ()=>{
    const css = selector=>getComputedStyle(document.querySelector(selector)).animationName;
    const enlace=document.querySelector('[data-kit=calendario]');
    return {movimiento:[css('.portada .foco'),css('.titulo__c')],
      secciones:[...document.querySelectorAll('main>section[data-seccion]')].map(s=>s.dataset.seccion),
      cuenta:[...document.querySelectorAll('[role=timer] [data-u]')].map(s=>Number(s.textContent)),
      calendario:await (await fetch(enlace.href)).text()};
  });
  assert.deepEqual(datos.movimiento,['none','none']);
  assert.equal(datos.secciones.length,11);
  assert.deepEqual(datos.cuenta,[4,8,0,0]);
  assert.match(datos.calendario,/DTSTART:20261114T230000Z/);
  assert.match(datos.calendario,/DTEND:20261115T020000Z/);
  assert.equal(await page.locator('iframe').count(),0);
  console.log(datos.secciones.join(', '));
}

// Cada selector debe existir a ambos anchos y la variante de vídeo debe cargar sin reproducción automática.
async function comprobar() {
  const browser=await chromium.launch({args:['--disable-background-networking','--host-resolver-rules=MAP * ~NOTFOUND']});
  try {
    const informe={};
    for(const [nombre,ruta,selectores] of paginas) {
      const sitio=await paquete(nombre);
      for(const vista of vistas) {
        await sesion({browser,sitio,signal:AbortSignal.timeout(30000)},vista,ruta,null,false,async (page,m)=>{
          for(const [pieza,selector] of Object.entries(selectores)) {
            const n=await page.locator(selector).count();
            assert.ok(n,pieza);
            (informe[pieza]??=[]).push({nombre,ruta,ancho:vista.ancho,selector,n});
          }
          if(selectores.Base) await portada(page);
          if(selectores.VideoLigero) {
            const video=page.locator(selectores.VideoLigero);
            await video.scrollIntoViewIfNeeded();
            await page.waitForFunction(()=>document.querySelector('video').hasAttribute('src'));
            assert.ok(await video.evaluate(v=>v.paused && v.controls && v.poster && v.getAttribute('src')===v.dataset.src));
          }
          assert.deepEqual([...m.errores,...m.dominios],[]);
        });
      }
    }
    assert.equal(Object.keys(informe).length,22);
    fs.writeFileSync(path.join(dir,'medidas/componentes.json'),JSON.stringify(informe,null,2));
    console.log('21 componentes más Privacidad a dos anchos, sin contactos externos');
  } finally {await browser.close();}
}
comprobar().catch(e=>{console.error(e);process.exitCode=1;});
