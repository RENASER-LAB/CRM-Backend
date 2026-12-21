// Usa la hora local del evento y mantiene el recorrido disponible sin animaciones.
(function portada(d) {
  'use strict';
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
})(document);
