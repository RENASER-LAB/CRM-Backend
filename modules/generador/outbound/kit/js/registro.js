// El receptor valida de nuevo la campaña, el consentimiento, las preguntas y la calificación.
(function registro(d, rn) {
  'use strict';
  const form = d.querySelector('[data-rn-form]');
  if (!form || rn.vista()) return;
  const pasos = [...form.querySelectorAll('[data-rn-paso]')];
  const atras = form.querySelector('[data-rn-atras]');
  const siguiente = form.querySelector('[data-rn-siguiente]');
  const aviso = form.querySelector('[data-rn-error-general]');
  const acepta = form.elements.namedItem('acepta_privacidad');
  const parametros = new URLSearchParams(location.search);
  const clave = 'rn-registro:' + rn.config.campana + (rn.prueba ? ':prueba' : '');
  let intento, parcial, enviando = false, paso = 0;

  // Aplica a la palabra de confirmación la comparación de cuestionario.rs.
  function normalizar(texto) {
    return texto.trim().replace(/\s+/g, ' ').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toUpperCase();
  }

  // El UUID del kit conserva la alternativa segura para dispositivos sin crypto.randomUUID.
  function uuid() {
    if (crypto.randomUUID) return crypto.randomUUID();
    const bytes = crypto.getRandomValues(new Uint8Array(16));
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    const h = [...bytes].map(x => x.toString(16).padStart(2, '0')).join('');
    return [h.slice(0, 8), h.slice(8, 12), h.slice(12, 16), h.slice(16, 20), h.slice(20)].join('-');
  }

  // Solo en esta pestaña y después de aceptar. No se conservan el teléfono, el nombre ni las respuestas.
  async function identificar(telefono, nuevo) {
    if (!nuevo && intento?.telefono === telefono) return intento.id;
    let id = uuid();
    if (crypto.subtle) {
      try {
        const anterior = JSON.parse(sessionStorage.getItem(clave));
        const calcular = async sal => {
          const bytes = new TextEncoder().encode(sal + ':' + telefono);
          return Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes))).join('.');
        };
        if (!nuevo && anterior?.id && anterior.huella === await calcular(anterior.id)) id = anterior.id;
        sessionStorage.setItem(clave, JSON.stringify({ id, huella: await calcular(id) }));
      } catch { /* Con almacenamiento bloqueado basta el intento en memoria. */ }
    }
    intento = { id, telefono };
    return id;
  }

  // Cada pregunta produce texto, una lista o una casilla, tal como espera RegistroDto.
  function leer(campo) {
    const control = campo.querySelector('input,select,textarea');
    const elegidas = [...campo.querySelectorAll('input:checked')].map(o => o.value);
    switch (campo.dataset.tipo) {
      case 'consentimiento': return control.checked;
      case 'opcion_multiple': return elegidas;
      case 'opcion_unica': return elegidas[0] || '';
      case 'whatsapp': {
        const digitos = control.value.replace(/\D/g, '');
        return digitos ? '+51' + digitos.replace(/^51(?=\d{9}$)/, '') : '';
      }
      default: return control.value.trim().replace(/[\r\n\t]+/g, ' ');
    }
  }

  // Reproduce las validaciones de contacto y elección antes de llamar al receptor.
  function errorCampo(campo, valor) {
    const { tipo, palabra } = campo.dataset;
    if (!valor || valor.length === 0) return campo.hasAttribute('data-obligatoria') ? campo.dataset.obligatorio || 'Completa este dato.' : '';
    if (tipo === 'whatsapp' && !/^\+51\d{9}$/.test(valor)) return 'El WhatsApp debe tener 9 dígitos.';
    if (tipo === 'email' && !/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(valor)) return 'Revisa la dirección de correo.';
    if (tipo === 'palabra_clave' && normalizar(valor) !== normalizar(palabra)) return 'Escribe exactamente ' + palabra + '.';
    if (tipo === 'sesion' && Date.parse(campo.querySelector('option:checked').dataset.fin) <= Date.now()) {
      return 'Elige una fecha vigente.';
    }
    return '';
  }

  // Señala el primer error del paso y mantiene la casilla en el mismo recorrido de foco.
  function validar() {
    let primero;
    for (const campo of pasos[paso].querySelectorAll('[data-tipo]')) {
      const error = errorCampo(campo, leer(campo));
      const control = campo.querySelector('input,textarea,select');
      campo.querySelector('.rn-err').textContent = error;
      control.setAttribute('aria-invalid', String(Boolean(error)));
      if (error && !primero) primero = control;
    }
    d.getElementById('rn-aviso').textContent = acepta.checked ? '' : acepta.dataset.aviso || 'Marca la casilla de consentimiento para continuar.';
    acepta.setAttribute('aria-invalid', String(!acepta.checked));
    if (!acepta.checked && paso !== 0) mostrar(0);
    if (!acepta.checked && !primero) primero = acepta;
    primero?.focus();
    return !primero;
  }

  // Solo al completar se calcula la pantalla de gracias. El resultado del servidor tiene precedencia.
  function calificar() {
    const elegidas = [...form.querySelectorAll('[data-puntos]:checked')];
    const puntaje = elegidas.reduce((suma, opcion) => suma + Number(opcion.dataset.puntos), 0);
    const alcanza = !form.dataset.minimo || puntaje >= Number(form.dataset.minimo);
    const descalifica = elegidas.some(o => o.hasAttribute('data-descalifica'));
    return { puntaje, calificado: !form.hasAttribute('data-filtro') || (alcanza && !descalifica) };
  }

  // Limita el parcial al primer paso. Ningún nombre de campo ajeno al cuestionario entra en respuestas.
  function pedido(completo) {
    const respuestas = {};
    for (const campo of (completo ? form : pasos[0]).querySelectorAll('[data-tipo]')) {
      respuestas[campo.dataset.id] = leer(campo);
    }
    return {
      pagina: rn.config.pagina, paso: paso + 1, completo, respuestas, enviado_en: new Date().toISOString(),
      utm: rn.utm(), fbclid: rn.fbclid(), fbc: rn.fbc(), fbp: rn.fbp(), ctwa_clid: parametros.get('ctwa_clid'),
      consentimiento_version: form.dataset.version, acepta_privacidad: acepta.checked,
      marca_prueba: parametros.get('prueba'), ...(completo ? calificar() : { calificado: null, puntaje: null })
    };
  }

  // Un único reenvío con otro ID ante registro_nuevo. El resto de errores mantiene el intento.
  async function enviar(datos, nuevo = false) {
    const id = await identificar(datos.respuestas[form.querySelector('[data-tipo="whatsapp"]').dataset.id], nuevo);
    if (!acepta.checked || rn.pasado()) return false;
    datos.registro_id = id;
    if (!datos.completo && parcial === id) return true;
    if (datos.completo) datos.event_ids = { lead: id + '-l', complete_registration: id + '-r' };
    const respuesta = await fetch(form.action, {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, credentials: 'omit',
      redirect: 'error', mode: 'same-origin', body: JSON.stringify(datos)
    });
    const cuerpo = await respuesta.json().catch(() => null);
    if (!nuevo && respuesta.status === 409 && cuerpo?.error?.codigo === 'registro_nuevo') return enviar(datos, true);
    if (datos.completo && respuesta.status === 202 && cuerpo?.estado === 'revision') {
      datos.revision = true;
      return true;
    }
    if (respuesta.status === 202 && cuerpo?.estado === 'recibido') {
      if (!datos.completo) parcial = id;
      return true;
    }
    const errores = {
      413: 'Tu respuesta es demasiado larga. Acorta el texto y vuelve a intentarlo.',
      422: cuerpo?.error?.mensaje || 'Revisa los datos para continuar.',
      429: 'Hay muchos registros. Vuelve a intentarlo en un momento.'
    };
    advertir(errores[respuesta.status] || 'No pudimos confirmar el registro. Intenta de nuevo.');
    return false;
  }

  // Solo un envío final recibido y calificado emite conversiones del simulador.
  function confirmar(datos) {
    if (!datos.revision && !rn.prueba && datos.calificado) {
      rn.evento('Lead', {}, datos.event_ids.lead);
      rn.evento('CompleteRegistration', {}, datos.event_ids.complete_registration);
      window.dispatchEvent(new CustomEvent('renaser:registro', {
        detail: { completo: true, campana: rn.config.campana }
      }));
    }
    try { sessionStorage.removeItem(clave); } catch { /* No se persistió el intento. */ }
    const resultado = datos.revision ? '?r=revision#revision' : datos.calificado ? '' : '?r=nc';
    const ruta = d.documentElement.dataset.base + 'gracias/' + resultado;
    location.assign(rn.ruta(ruta, true));
  }

  // La barra, los botones y el foco siguen al paso activo, también con Atrás.
  function mostrar(n) {
    const anterior = paso;
    paso = n;
    pasos.forEach((grupo, i) => { grupo.hidden = grupo.disabled = i !== paso; });
    atras.hidden = paso === 0;
    siguiente.textContent = paso < pasos.length - 1 ? 'Siguiente' :
      form.hasAttribute('data-filtro') ? 'Enviar mi solicitud' : pasos.length > 1 ? 'Enviar' : 'Reservar mi lugar';
    const barra = d.querySelector('[data-rn-barra]');
    if (barra) {
      barra.style.width = (paso + 1) / pasos.length * 100 + '%';
      d.querySelector('[data-rn-paso-texto]').textContent = 'Paso ' + (paso + 1) + ' de ' + pasos.length;
    }
    if (anterior === paso) return;
    const actual = pasos[paso];
    actual.querySelector('legend').focus();
    if (matchMedia('(prefers-reduced-motion: no-preference)').matches && actual.animate) {
      actual.animate([{ transform: 'translateX(' + (paso > anterior ? 12 : -12) + 'px)', opacity: .78 },
        { transform: 'none', opacity: 1 }], { duration: 200, easing: 'cubic-bezier(.16,1,.3,1)' });
    }
  }

  // Muestra errores recuperables sin borrar los campos ni interpretar texto de la API como HTML.
  function advertir(texto) {
    aviso.hidden = !texto;
    aviso.textContent = texto;
  }

  // Durante el envío los controles quedan bloqueados para que un doble toque no cambie las respuestas.
  function bloquear(valor) {
    enviando = valor;
    form.setAttribute('aria-busy', String(valor));
    siguiente.disabled = atras.disabled = pasos[paso].disabled = valor;
  }

  // Los pasos intermedios solo validan. No se envía ni persiste nada sin el consentimiento del primero.
  async function continuar(e) {
    e.preventDefault();
    if (enviando || rn.pasado() || form.elements.namedItem('sitio_web').value) return;
    advertir('');
    if (!validar()) return;
    const completo = paso === pasos.length - 1;
    if (paso > 0 && !completo) return mostrar(paso + 1);
    const datos = pedido(completo);
    bloquear(true);
    const texto = siguiente.textContent;
    siguiente.textContent = 'Enviando…';
    try {
      if (await enviar(datos)) {
        if (completo) return confirmar(datos);
        bloquear(false);
        mostrar(paso + 1);
        return;
      }
    } catch {
      advertir('No pudimos conectar. Revisa tu conexión y vuelve a intentarlo.');
    }
    bloquear(false);
    siguiente.textContent = texto;
  }
  form.addEventListener('submit', continuar);
  atras.addEventListener('click', () => { advertir(''); mostrar(paso - 1); });
  mostrar(0);
  bloquear(false);
})(document, window.rn);
