// 024 B2 local. El Pixel de prueba guarda los eventos en memoria y no contacta proveedores.
(function seguimiento(w, d) {
  'use strict';
  const raiz = d.documentElement.dataset;
  const consulta = new URLSearchParams(location.search);
  const prueba = consulta.has('prueba');
  const vista = w.origin === 'null' || consulta.get('rn_vista') === '1' || w.top !== w.self;
  const fin = Math.max(...Array.from(d.querySelectorAll('meta[itemprop="endDate"]'), m => Date.parse(m.content)));
  const utm = {};
  for (const clave of ['source', 'medium', 'campaign', 'content', 'term']) {
    const valor = consulta.get('utm_' + clave);
    if (valor) utm[clave] = valor;
  }

  // Solo las rutas de la campaña reciben la marca. La atribución viaja entre las páginas internas.
  function ruta(rutaLocal, pagina = false) {
    const url = new URL(rutaLocal, location.href);
    if (prueba) url.searchParams.set('prueba', consulta.get('prueba'));
    if (pagina) {
      for (const clave of ['ctwa_clid', 'fbclid', 'rn_vista', ...Object.keys(utm).map(k => 'utm_' + k)]) {
        if (consulta.has(clave)) url.searchParams.set(clave, consulta.get(clave));
      }
    }
    return url.href;
  }

  // Se vuelve a comprobar al enviar, incluso si el encuentro terminó con la pestaña abierta.
  function pasado() {
    const vencido = Number.isFinite(fin) && Date.now() >= fin;
    raiz.rnEstado = vencido ? 'pasado' : 'activo';
    return vencido;
  }

  // Respeta el contrato del simulador del sitio original que inspecciona la revisión.
  w.__eventosPixel = [];
  w.fbq = function pixel(tipo, nombre, datos, opciones) {
    if (vista || !['track', 'trackCustom'].includes(tipo)) return;
    if (prueba && ['Lead', 'CompleteRegistration', 'Contact', 'InitiateCheckout'].includes(nombre)) return;
    w.__eventosPixel.push({ tipo, nombre, datos: datos || null, opciones: opciones || null });
  };
  w.fbq.getState = () => ({ pixels: raiz.pixel ? [{ id: raiz.pixel }] : [] });

  // La confirmación de registro adjunta los mismos IDs que recibió captación.
  function evento(nombre, datos, id) {
    w.fbq('track', nombre, datos, id ? { eventID: id } : null);
  }

  // Las cookies bloqueadas por el navegador no deben impedir el registro.
  function cookie(nombre) {
    try {
      return d.cookie.split('; ').find(s => s.startsWith(nombre + '='))?.slice(nombre.length + 1);
    } catch { return undefined; }
  }

  w.rn = {
    config: { modo: 'stub', pixel: raiz.pixel, campana: raiz.codigo, pagina: raiz.rnPagina },
    evento, pasado, ruta, vista: () => vista, utm: () => ({ ...utm }), prueba,
    fbp: () => cookie('_fbp'), fbc: () => cookie('_fbc'), fbclid: () => consulta.get('fbclid')
  };
  pasado();
  if (Number.isFinite(fin) && fin > Date.now()) w.setInterval(pasado, 60000);
  // Un registro pendiente no recibe boleto, pago ni eventos de conversión.
  if (raiz.rnPagina === 'gracias' && (consulta.get('r') === 'revision' || location.hash === '#revision')) {
    const pagina = d.querySelector('[data-kit="gracias"]');
    pagina?.querySelectorAll('[data-rn-gracias], #revision > :last-child').forEach(n => n.remove());
    const titulo = pagina?.querySelector('#revision');
    titulo?.removeAttribute('id');
    return;
  }
  if (consulta.get('r') === 'nc') raiz.rnGracias = 'nc';
  if (w.origin === 'null' || w.top !== w.self) return;
  for (const enlace of d.links) {
    if (enlace.getAttribute('href')?.startsWith(raiz.base)) enlace.href = ruta(enlace.href, true);
  }
  if (vista) return;
  evento('PageView');
  if (raiz.rnPagina === 'landing') evento('ViewContent', { content_name: d.title, content_category: 'evento' });
  if (raiz.pixel) {
    const medicion = d.createElement('script');
    medicion.src = ruta(raiz.base + 'medicion.js');
    d.head.append(medicion);
  }
  // Los enlaces salientes conservan su destino y nunca reciben la firma de prueba.
  d.addEventListener('click', function medirClic(e) {
    const clic = e.target.closest('[data-rn-clic]')?.dataset.rnClic;
    if (clic === 'whatsapp') evento('Contact');
    if (clic === 'pago') evento('InitiateCheckout');
  });
})(window, document);
