// Solo interviene en el formulario de la aprobación. La página aporta los controles y el CRM la casilla y el destino.
(function conectar(d) {
  'use strict';
  const bloque = d.currentScript.closest('[data-rn-registro]');
  const formulario = bloque?.closest('form');
  if (!formulario) return;
  const config = JSON.parse(bloque.querySelector('script[type="application/json"]').textContent);
  const acepta = bloque.querySelector('input[type="checkbox"]');
  const salida = bloque.querySelector('output');
  acepta.checked = false;
  const parametros = new URLSearchParams(location.search);
  const prueba = parametros.get('prueba');
  const medir = d.createElement('script');
  medir.src = config.medicion + (prueba ? '?prueba=' + encodeURIComponent(prueba) : '');
  d.head.append(medir);
  const controles = formulario.querySelectorAll('input,select,textarea');
  const clave = 'rn-registro:' + config.codigo + (prueba ? ':prueba' : '');
  let intento;
  let reintentos;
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
  let ocupado = false;
  let recibido = false;
  let revision = false;

  // La calificación local solo orienta la medición de la pestaña. El registro lo decide el receptor.
  function elegible(valores) {
    if (!config.filtro) return true;
    let puntaje = 0;
    for (const campo of config.campos) {
      const respuestas = [valores[campo.id]].flat().filter(Boolean).map(v => v.trim());
      for (const opcion of campo.opciones || []) {
        if (!respuestas.includes(opcion.texto)) continue;
        if (opcion.descalifica) return false;
        puntaje = Math.max(-2147483648, Math.min(2147483647, puntaje + opcion.puntos));
      }
    }
    return config.minimo == null || puntaje >= config.minimo;
  }

  // Las claves son identificadores de preguntas de la aprobación. Nunca se copian contraseñas ni otros controles.
  function respuestas(paso) {
    const datos = {};
    for (const campo of config.campos) {
      if (campo.paso > paso) continue;
      const control = controles[campo.indice];
      if (campo.tipo === 'sesion' && !Object.hasOwn(config.mapeo, control.value.trim())) {
        throw new Error('Elige un horario de esta página.');
      }
      if (control.multiple) datos[campo.id] = Array.from(control.selectedOptions, opcion => opcion.value.trim());
      else if (control.type === 'checkbox' || control.type === 'radio') {
        const marcados = (campo.indices || [campo.indice]).map(i => controles[i]).filter(c => c.checked);
        if (marcados.length) datos[campo.id] = marcados.map(c => c.value);
      } else datos[campo.id] = control.value.trim();
    }
    return datos;
  }

  // Reintenta una vez con otro identificador solo cuando el receptor indica que hay que abrir otro registro.
  async function enviar(paso, completo, valores, telefono, nuevo = false) {
    const registro = await identificar(telefono, nuevo);
    if (!acepta.checked) return false;
    const datos = {
      registro_id: registro, paso, completo, respuestas: valores,
      utm: Object.fromEntries(['source', 'medium', 'campaign', 'content', 'term'].map(k => [k, parametros.get('utm_' + k)])),
      consentimiento_version: config.version, acepta_privacidad: true, marca_prueba: prueba,
      enviado_en: new Date().toISOString(), fbclid: parametros.get('fbclid'), ctwa_clid: parametros.get('ctwa_clid')
    };
    if (completo) datos.event_ids = { lead: registro + '-l', complete_registration: registro + '-r' };
    const r = await fetch(config.registro, {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, credentials: 'omit',
      redirect: 'error', mode: 'same-origin', body: JSON.stringify(datos)
    });
    const cuerpo = await r.json();
    if (reintentos > 0 && r.status === 409 && cuerpo?.error?.codigo === 'registro_nuevo') {
      reintentos--;
      return enviar(paso, completo, valores, telefono, true);
    }
    if (r.status !== 202) return false;
    if (cuerpo?.estado === 'revision') {
      revision = true;
      return true;
    }
    if (cuerpo?.estado !== 'recibido') return false;
    if (completo && !prueba && (cuerpo.calificado ?? elegible(valores))) {
      window.dispatchEvent(new CustomEvent('renaser:registro', {
        detail: { completo: true, campana: config.codigo }
      }));
    }
    return true;
  }

  // Evita el destino original y el doble clic. El contacto del paso uno y el completo comparten identificador.
  d.addEventListener('submit', async function registrar(evento) {
    if (evento.target !== formulario) return;
    evento.preventDefault();
    evento.stopImmediatePropagation();
    if (!acepta.checked || ocupado || recibido) return;
    ocupado = true;
    const ultimo = Math.max(1, ...config.campos.map(c => c.paso));
    try {
      // Congela los valores en este clic para que un cambio de teléfono no mezcle dos respuestas.
      const completo = respuestas(ultimo);
      const telefono = completo[config.campos.find(c => c.tipo === 'whatsapp').id].replace(/\D/g, '').replace(/^51(?=\d{9}$)/, '');
      reintentos = 1;
      if (ultimo === 1 || await enviar(1, false, respuestas(1), telefono)) {
        recibido = revision || await enviar(ultimo, true, completo, telefono);
      }
      if (recibido) {
        try { sessionStorage.removeItem(clave); } catch { /* Almacenamiento bloqueado. */ }
      }
    } catch { /* El intento conserva su identificador ante un fallo de red. */ }
    salida.textContent = revision ? 'Recibimos tus datos. Tu registro está pendiente de revisión' :
      recibido ? 'Registro recibido.' : 'Revisa los datos y vuelve a intentarlo.';
    ocupado = false;
  }, true);
})(document);
