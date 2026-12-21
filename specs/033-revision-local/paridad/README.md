# Paridad local de B4

Esta carpeta comprueba 033-R11, 024-R15, A65 y A66. La referencia es la página de ejemplo del repositorio histórico en `96d36777`. El manifiesto cubre los archivos de entrada del catálogo y del kit. La carpeta de origen debe tener instaladas las dependencias del sitio y la marca reconstruida de esa misma revisión. No se descarga material durante el ensayo.

## Usar el diseño en Campañas

En las indicaciones se puede enviar un objeto JSON con la clave `portada` y el contenido de [portada.json](../portada.json) como valor. La primera línea de estilos del formulario es independiente. El ejemplo es material de prueba. Redactar los textos de cada campaña con autorización. Se pueden omitir galería, vídeo, título de ponentes y lista de beneficios. La API controla la selección de recursos, el precio, la fecha y el consentimiento. Una nota de corrección conserva la portada, permanece privada y respeta el máximo conjunto de 5 000 caracteres. Otro objeto con portada la sustituye. Las demás campañas conservan su recorrido previo. No se modifican la interfaz del CRM ni la cabecera.

## Reproducir el ensayo

Ejecutar en la raíz del backend, con una copia preparada del sitio histórico en `ORIGEN` y la ruta absoluta a `N8NPublicaciones/render` de la rama de contraste en `RENDER_LOCAL`. La 036 usa su propio Chromium. Maestro requiere su navegador y controlador locales, configurables con `B4_CHROME` y `SE_CACHE_PATH`.

```bash
pesado="$HOME/.config/renaser-e2e/herramientas/pesado.sh"
guia=specs/033-revision-local/paridad
export RENDER_LOCAL
"$pesado" bash "$guia/referencia.sh" "$ORIGEN"
# Exportar como B4_REFERENCIA la ruta absoluta impresa en la última línea.
export B4_REFERENCIA
"$pesado" cargo test --locked -p generador-outbound --lib kit::
"$pesado" cargo build --locked -p generador-outbound --example paridad
"$pesado" node "$guia/medir.cjs"
"$pesado" node "$guia/componentes.cjs"
"$pesado" node "$guia/estados.cjs"
"$pesado" bash "$guia/maestro.sh"
"$pesado" bash "$guia/controles.sh"
"$pesado" specs/033-revision-local/probar.sh
```

El laboratorio usa formatos de 390 × 844 y 1440 × 900 y la misma hora en ambas capturas. Para el evento activo usa el 10 de noviembre de 2026 a las 15 UTC. Para el vencido usa el 19 de diciembre a las 15 UTC. Se conserva la copia intacta. Otra copia aplica únicamente las dos decisiones del 18 de diciembre, una entrada General con precio de la campaña y el consentimiento obligatorio sin marcar en el primer paso. Para probar la variante de pago, las sesiones, la cabecera predeterminada, las cifras, los testimonios y el vídeo local se prepara una muestra aparte. GraciasBase se prueba por separado de la confirmación propia del evento.

El comparador de Rust recibe `0.001`. Rechaza también las diferencias inferiores al límite, las capturas ausentes, las alturas distintas y las mediciones incompletas. No se aplican máscaras. La referencia intacta y la alteración deliberada de color deben fallar. Los informes y las imágenes quedan en `$B4_REFERENCIA/medidas`. Los estados de revisión manual y bloqueo sin consentimiento tienen comprobaciones propias. El vídeo externo muestra su fachada y sale por enlace voluntario, sin incrustar el proveedor en la página. El Pixel y los envíos se simulan.

Maestro Web recorre las once secciones a 1440 × 960, abre la primera pregunta frecuente y llega al formulario. Solo en su paquete de ensayo se mueve la fecha a noviembre de 2037 para que el registro esté abierto con el reloj del equipo. Las comparaciones de píxeles usan las fechas del original. El ensayo de la API con PostgreSQL desechable genera otra campaña, vuelve a pedir cambios y verifica el diseño, el precio y la privacidad de las notas en la vista previa.

Las inversiones de los controles se ejecutan con su propio directorio de compilación. Una compilación fallida no acredita el control. Cada nombre de prueba debe aparecer entre los fallos esperados y volver a pasar en la fuente íntegra. No usar la copia de ensayo para publicar.
