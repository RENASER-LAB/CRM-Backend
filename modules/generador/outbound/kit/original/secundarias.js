// El motor común valida y envía. Esta cabecera sigue su foco para anunciar cada paso del cuestionario.
(function cabeceraOriginal(d) {
  'use strict';
  const form = d.querySelector('form[data-rn-original]');
  if (!form) return;

  // Al cambiar de paso, registro.js enfoca la leyenda del grupo que acaba de habilitar.
  function anunciar(e) {
    if (!e.target.matches('[data-rn-paso] > legend')) return;
    const paso = e.target.parentElement;
    const titulo = d.querySelector('[data-rn-paso-titulo]');
    if (titulo) {
      titulo.textContent = e.target.textContent;
      form.querySelector('[data-rn-anuncio]').textContent =
        d.querySelector('[data-rn-paso-texto]').textContent + ': ' + titulo.textContent;
    }
    paso.querySelector('input, textarea, select')?.focus();
    form.closest('[data-kit="registro"]').scrollIntoView({ block: 'start' });
  }

  // Corrige la marca de error de toda la pregunta en cuanto se edita una de sus opciones.
  function limpiar(e) {
    const campo = e.target.closest('.rn-campo');
    if (!campo) return;
    campo.querySelector('.rn-err').textContent = '';
    campo.querySelectorAll('[aria-invalid]').forEach(control => control.removeAttribute('aria-invalid'));
  }
  form.addEventListener('focus', anunciar, true);
  form.addEventListener('input', limpiar);
  form.addEventListener('change', limpiar);
})(document);
