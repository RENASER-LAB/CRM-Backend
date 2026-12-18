// Usa la hora local del evento y mantiene el recorrido disponible sin animaciones.
(function portada(d) {
  'use strict';
  const suave = matchMedia('(prefers-reduced-motion: no-preference)');
  for (const opcion of d.querySelectorAll('option[data-inicio]')) {
    opcion.disabled = Date.parse(opcion.dataset.fin) <= Date.now();
  }

  // La descarga local no comparte el horario ni el título con un servicio de calendarios.
  function calendario(enlace) {
    const inicio = Date.parse(enlace.dataset.inicio);
    const fin = Date.parse(enlace.dataset.fin);
    if (!Number.isFinite(inicio) || !Number.isFinite(fin) || fin <= Date.now()) return;
    const iso = n => new Date(n).toISOString().replace(/[-:]/g, '').replace(/\.\d{3}Z$/, 'Z');
    const titulo = d.title.replace(/([\\,;])/g, '\\$1').replace(/[\n\r]/g, ' ');
    const datos = ['BEGIN:VCALENDAR', 'VERSION:2.0', 'PRODID:-//Renaser//Eventos//ES', 'BEGIN:VEVENT',
      'UID:' + d.documentElement.dataset.codigo + '-' + inicio, 'DTSTAMP:' + iso(Date.now()),
      'DTSTART:' + iso(inicio), 'DTEND:' + iso(fin), 'SUMMARY:' + titulo, 'END:VEVENT', 'END:VCALENDAR', ''];
    enlace.href = URL.createObjectURL(new Blob([datos.join('\r\n')], { type: 'text/calendar' }));
    enlace.hidden = false;
  }
  for (const enlace of d.querySelectorAll('[data-kit="calendario"]')) calendario(enlace);

  // El reloj se detiene cuando comienza la sesión.
  function contar(texto) {
    const minutos = Math.ceil((Date.parse(texto.dataset.inicio) - Date.now()) / 60000);
    if (!(minutos > 0)) { texto.hidden = true; return; }
    texto.textContent = 'Faltan ' + Math.floor(minutos / 60) + ' h y ' + minutos % 60 + ' min';
    setTimeout(() => contar(texto), 60000);
  }
  for (const reloj of d.querySelectorAll('[data-kit="cuenta"]')) contar(reloj);

  // Deslizar, pulsar y usar las flechas comparten la misma pista nativa, sin reproducción automática.
  function carrusel(region) {
    const pista = region.querySelector('.rn-tira');
    const controles = region.querySelector('.rn-controles');
    const botones = [...controles.querySelectorAll('button')];
    const marcas = botones.slice(1, -1);
    const actual = () => Math.round(pista.scrollLeft / pista.clientWidth);
    let espera;
    // Anuncia solo al terminar el gesto de desplazamiento.
    function anunciar() {
      const n = actual();
      marcas.forEach((marca, i) => {
        if (i === n) marca.setAttribute('aria-current', 'true');
        else marca.removeAttribute('aria-current');
      });
      controles.querySelector('[role="status"]').textContent = (n + 1) + ' de ' + marcas.length;
    }
    // El índice vuelve al comienzo tras la última lámina sin mover el foco.
    function ir(n) {
      const indice = (n + marcas.length) % marcas.length;
      pista.scrollTo({ left: indice * pista.clientWidth, behavior: suave.matches ? 'smooth' : 'instant' });
    }
    controles.hidden = false;
    botones[0].onclick = () => ir(actual() - 1);
    botones.at(-1).onclick = () => ir(actual() + 1);
    marcas.forEach((marca, i) => { marca.onclick = () => ir(i); });
    pista.addEventListener('keydown', e => {
      if (!['ArrowLeft', 'ArrowRight'].includes(e.key)) return;
      e.preventDefault();
      ir(actual() + (e.key === 'ArrowLeft' ? -1 : 1));
    });
    pista.addEventListener('scroll', () => {
      clearTimeout(espera);
      espera = setTimeout(anunciar, 160);
    }, { passive: true });
    anunciar();
  }
  for (const region of d.querySelectorAll('[data-rn-carrusel]')) carrusel(region);
})(document);
