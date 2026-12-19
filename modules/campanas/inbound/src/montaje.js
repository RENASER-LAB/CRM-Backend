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
  let registro = crypto.randomUUID();
  let ocupado = false;
  let recibido = false;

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
  async function enviar(paso, completo, nuevo = false) {
    if (!acepta.checked) return false;
    const datos = {
      registro_id: registro, paso, completo, respuestas: respuestas(paso),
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
    if (!nuevo && r.status === 409 && cuerpo?.error?.codigo === 'registro_nuevo') {
      registro = crypto.randomUUID();
      return enviar(paso, completo, true);
    }
    return r.status === 202 && cuerpo?.estado === 'recibido';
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
      if (ultimo === 1 || await enviar(1, false)) recibido = await enviar(ultimo, true);
    } catch { /* El intento conserva su identificador ante un fallo de red. */ }
    salida.textContent = recibido ? 'Registro recibido.' : 'Revisa los datos y vuelve a intentarlo.';
    ocupado = false;
  }, true);
})(document);
