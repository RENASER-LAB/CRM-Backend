// El cierre usa las mismas fechas del cartel y se retira cuando no quedan sesiones por comenzar.
(function cuentaOriginal(d) {
  'use strict';
  const reloj = d.querySelector('.portada-original [data-kit="cuenta-regresiva"]');
  if (!reloj) return;
  const inicios = reloj.dataset.inicios.split(',').map(fecha => Date.parse(fecha)).filter(Number.isFinite);
  const cifras = reloj.querySelectorAll('[data-u]');

  // Recalcula desde el reloj del navegador para que las pausas de la pestaña no acumulen retraso.
  function actualizar() {
    const ahora = Date.now();
    const siguiente = Math.min(...inicios.filter(inicio => inicio > ahora));
    if (!Number.isFinite(siguiente)) {
      reloj.hidden = true;
      return;
    }
    const segundos = Math.floor((siguiente - ahora) / 1000);
    const valores = {
      d: Math.floor(segundos / 86400),
      h: Math.floor(segundos / 3600) % 24,
      m: Math.floor(segundos / 60) % 60,
      s: segundos % 60
    };
    for (const cifra of cifras) cifra.textContent = String(valores[cifra.dataset.u]).padStart(2, '0');
    setTimeout(actualizar, 1000);
  }
  actualizar();
})(document);

// Solo el video local próximo a la vista recibe su fuente. Los controles permiten reproducirlo sin movimiento automático.
(function videosOriginales(d) {
  const videos = d.querySelectorAll('video.rn-video-ligero[data-src]');
  if (!videos.length) return;
  // La plantilla ya comprobó que cada ruta pertenece al sitio.
  function cargar(video) {
    video.src = video.dataset.src;
  }
  if (!('IntersectionObserver' in window)) return videos.forEach(cargar);
  const observador = new IntersectionObserver(entradas => {
    for (const entrada of entradas) {
      if (!entrada.isIntersecting) continue;
      cargar(entrada.target);
      observador.unobserve(entrada.target);
    }
  }, { rootMargin: '200px' });
  videos.forEach(video => observador.observe(video));
})(document);
