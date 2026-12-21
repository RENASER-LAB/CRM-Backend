// 024-R28 y A31. El servidor inserta la configuración pública. La página aporta el Pixel ya iniciado.
(function medir(w, d, c) {
  'use strict';
  if (!c?.pixel || !c.etapas?.length) return;
  const vista = /[?&]rn_vista=1(&|#|$)/;
  if (vista.test(d.currentScript?.src) || vista.test(w.location.search)) return;
  if (w.self !== w.top && /^about:/.test(w.location.href)) return;

  // trackCustom alcanza a todos los Pixels activos. Si se pueden identificar, solo sirve el de la landing.
  function pixelUnico(fbq) {
    const activos = fbq.getState?.()?.pixels || [];
    const ids = activos.map(p => String(p.id));
    for (const orden of fbq.queue || []) {
      if (orden[0] === 'init') ids.push(String(orden[1]));
    }
    return ids.length > 0 && ids.every(id => id === c.pixel);
  }

  // Distingue una visita de prueba de una normal, incluso al recargar la misma pestaña.
  const clave = (c.prueba ? 'rn-etapas-prueba:' : 'rn-etapas:') + c.codigo + ':' + c.pixel;
  const llave = Symbol.for(clave);
  if (d[llave]) return;
  d[llave] = true;
  const hechas = new Set();
  try {
    const guardadas = JSON.parse(w.sessionStorage.getItem(clave));
    if (Array.isArray(guardadas)) for (const e of guardadas) hechas.add(e);
  } catch { /* Si no hay almacenamiento, basta la memoria de esta página. */ }

  // La página puede iniciar el Pixel después del guion. Solo se guardan nombres de etapas, nunca los datos del formulario.
  const porEnviar = new Set();
  function enviar() {
    try {
      if (typeof w.fbq !== 'function' || !pixelUnico(w.fbq)) return;
      for (const s of porEnviar) {
        w.fbq('trackCustom', s.e, { etapa: s.n, orden: s.o, de: c.etapas.length });
        porEnviar.delete(s);
        hechas.add(s.e);
      }
      w.sessionStorage.setItem(clave, JSON.stringify([...hechas]));
    } catch { /* El bloqueo del Pixel o del almacenamiento no interrumpe el formulario. */ }
  }

  // Si falta la inicialización, se reintenta al terminar la carga y en la siguiente interacción.
  function etapa(disparador) {
    for (const s of c.etapas) {
      if (s.d === disparador && !hechas.has(s.e)) porEnviar.add(s);
    }
    if (porEnviar.size) enviar();
  }

  w.addEventListener('load', enviar, { once: true });
  etapa('entro');
  if (c.prueba) return;

  // El formulario avisa al confirmar el registro. La página se encarga de sus conversiones.
  function registro({ detail }) {
    if (detail?.campana && detail.campana !== c.codigo) return;
    if (detail?.completo !== false) etapa('registro');
  }

  // El montaje de la landing marca los botones según su destino.
  function clic({ target }) {
    const boton = target?.closest?.('[data-rn-clic]');
    if (boton) etapa('clic:' + boton.getAttribute('data-rn-clic'));
  }

  // El primer cambio dentro del formulario basta, aunque emita input y change.
  function empezar({ target }) {
    if (!target?.closest?.('form')) return;
    etapa('formulario');
    d.removeEventListener('input', empezar, true);
    d.removeEventListener('change', empezar, true);
  }

  w.addEventListener('renaser:registro', registro);
  w.addEventListener('click', clic, true);
  d.addEventListener('input', empezar, true);
  d.addEventListener('change', empezar, true);

  // Mide las secciones y el porcentaje de bajada una vez que existe el contenido.
  function recorrido() {
    const marcas = c.etapas.filter(s => s.d.startsWith('bajo:'));
    const secciones = new Set(c.etapas.map(s => s.d));
    const elementos = [...d.querySelectorAll('[data-seccion]')].filter(el => secciones.has(seccion(el)));
    const pendientes = new Map();

    // Relaciona el atributo de la página con el disparador configurado.
    function seccion(el) {
      return 'seccion:' + el.getAttribute('data-seccion');
    }

    // Pide un segundo continuo en la franja central. Al salir se cancela la espera.
    function observar(cambios, observador) {
      for (const { target, isIntersecting } of cambios) {
        if (!isIntersecting) {
          clearTimeout(pendientes.get(target));
          pendientes.delete(target);
        } else if (!pendientes.has(target)) {
          pendientes.set(target, setTimeout(() => {
            etapa(seccion(target));
            observador.unobserve(target);
            pendientes.delete(target);
          }, 1000));
        }
      }
    }
    if (elementos.length && w.IntersectionObserver) {
      const observador = new w.IntersectionObserver(observar, { rootMargin: '-45% 0px -45% 0px' });
      for (const el of elementos) observador.observe(el);
    }

    // Al final también valen las secciones visibles que no alcanzan el centro de la pantalla.
    function medirBajada() {
      const alto = d.documentElement.scrollHeight - w.innerHeight;
      const porcentaje = alto > 0 ? (w.scrollY || w.pageYOffset || 0) * 100 / alto : 100;
      for (const s of marcas) {
        if (porcentaje >= Number(s.d.slice(5)) - 1) etapa(s.d);
      }
      if (porcentaje >= 98) {
        for (const el of elementos) {
          const rect = el.getBoundingClientRect();
          if (rect.top < w.innerHeight && rect.bottom > 0) etapa(seccion(el));
        }
      }
    }

    if (marcas.length || elementos.length) {
      w.addEventListener('scroll', medirBajada, { passive: true });
      if (marcas.length) medirBajada();
    }
  }
  if (d.readyState === 'loading') d.addEventListener('DOMContentLoaded', recorrido, { once: true });
  else recorrido();
})(window, document, /*CONFIG*/null);
