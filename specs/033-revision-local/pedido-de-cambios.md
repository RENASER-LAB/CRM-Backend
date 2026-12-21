# B4 · Pedido de revisión de la landing en local

19 de diciembre de 2026. Rama `codex/b4-paridad` sobre `14f4585`, con el medidor de la rama local `codex/b4-contraste` de N8NPublicaciones. Código del backend `320b621c`. Esta entrega conserva las pantallas y la cabecera del CRM. No cambia DNS ni publica la página.

## Alcance

Al generar una campaña se puede indicar el diseño de once secciones con la redacción explícita de [esta guía](paridad/README.md). Los recursos y datos comerciales provienen de la campaña. La primera generación y el pedido de cambios se comprobaron por HTTP con PostgreSQL 18 desechable. Una corrección privada mantiene la composición, no aparece en la vista previa y puede sustituirse por otra redacción. Las secciones sin medios no se rellenan con fotos del evento de ejemplo. La interfaz actual usa Indicaciones para elegir esta composición. No se añadió un selector visual.

La revisión abarca la composición, la navegación y los estados de registro del ejemplo de 024. El contenido de prueba incluye imágenes provisionales y un aviso de privacidad en borrador. El entorno usa el diseñador, juez y receptores de prueba. El vídeo externo se presenta como fachada con enlace voluntario en la landing generada. No se probó la reproducción contra terceros. No se procesaron pagos ni se enviaron datos de personas a servicios reales.

## Diseño y ensayo

- Las fuentes del ejemplo proceden de `96d36777`. Se verifican [148 huellas](paridad/origen.sha256) antes de generar el catálogo. Se conserva una copia intacta.
- El 18 de diciembre Ricardo aprobó solo la entrada General con el precio de la campaña y la casilla obligatoria desmarcada al inicio. El cotejo de la copia intacta detectó las diferencias de esas dos decisiones. La referencia de aceptación incorpora ambas. El 19 de diciembre Ricardo autorizó el límite del 0,1 % y dejó el color para una revisión posterior. La paleta se conservó.
- [Comparación con 036](paridad/medir.cjs) a 390 × 844 y 1440 × 900. El evento activo aportó 29 tramos, el vencido 23, los componentes opcionales 5 y GraciasBase 4. [Catorce estados](paridad/estados.cjs) aportaron 53 más. Se compararon 58 tramos móviles y 56 de escritorio. Los 114 tuvieron cero píxeles distintos. Un cambio deliberado de color afectó dos tramos y el comparador lo rechazó con salida 1. Máximo observado del 2,2475 %.
- [Componentes](paridad/componentes.cjs) comprobados en los dos anchos. Las 21 piezas de 024-R15 y Privacidad están localizadas. Se revisaron además los nueve pasos del formulario, la protección sin consentimiento, los dos destinos de calificación, la confirmación pendiente de revisión, el calendario, el temporizador y las animaciones con movimiento reducido. El contacto de prueba sin consentimiento y el evento pasado no tuvieron ningún envío. Los casos calificado y no calificado tuvieron un envío parcial y otro final vinculados.
- [Maestro Web](paridad/portada.yaml) en Chromium local a 1440 × 960. Se abrió la pregunta frecuente y se navegó desde el cierre al registro. Salida 0 con 12 capturas. Se usó la fecha futura solo para este flujo. La comparación visual mantuvo las fechas de 2026.
- La comparación de la variante de vídeo encontró una animación transitoria de los controles nativos. La 036 espera al póster manteniendo el vídeo pausado. No hay máscaras, recortes de diferencias ni alteración de capturas. La espera se conserva por par de fuente y póster en cada recorrido. Si otro reproductor vuelve a cargar el mismo par en la misma página, puede reaparecer el indicador antes de la captura. El ejemplo usa un solo reproductor de prueba.

## Verificación

| Prueba local | Resultado |
| --- | --- |
| `scripts/verificar.sh --rapido` | 0. Formato, comprobación, Clippy, auditoría, licencias y procedencia. 447 escenarios con cobertura y 343 pruebas de seguridad identificadas. |
| `specs/033-revision-local/probar.sh` | 0. Dominio, aplicación, adaptadores y recorrido del generador con PostgreSQL. |
| `specs/033-revision-local/paridad/controles.sh` | 0. Las protecciones invertidas en copia aislada hicieron fallar las pruebas esperadas. Las 19 comprobaciones restauradas pasaron. |
| `scripts/verificar.sh` | 0. 2 129 pruebas y 40 repeticiones, sin fallos ni pruebas ignoradas. El verificador confirmó 19 pruebas más que en 14f4585 y ningún aviso nuevo. |
| Regresión 036 en `03a5676` | 0. Siete pruebas de entrada, catorce HTTP, ocho carruseles, seis rechazos, veinte vistas y tres tramos del registro plegado. Se conservaron los 42 PNG históricos. |
| `scripts/e2e.sh` | 0 en 404 segundos de ejecución. 694 comprobaciones correctas. El recorrido de Campañas usó el doble local de 036. Los ensayos visuales de esta entrega usaron Chromium real por separado. |
| Revisión de registros | Sin pánicos ni errores nuevos frente a 14f4585. Se confirmaron los 11 rechazos de correo provocados en el entorno de ensayo. ZAP informó una observación baja y dos informativas ya conocidas, sin alertas altas o medias. |
| Informe de capturas | 38 opciones probadas en móvil y escritorio. Se verificaron el cambio de ancho, el zoom y la navegación. |

Los informes de `target/verificador-320b621c/` identifican el código verificado. Ver `verificar.log` en las líneas 1149 y 11731 y `e2e.log` en las líneas 718, 738, 753 y 785 a 803. Los controles por tramo, las capturas y el flujo Maestro se conservan en el archivo local `.arnes/evidencia/033/recorrido.zip`. Los registros de servicios permanecen en el laboratorio.

## Estabilidad de las capturas

La primera comparación completa en 036 `b4a61e8` pasó con 61 tramos de páginas y los 53 adicionales de estados. Al volver a medir con `03a5676`, el tramo 9 de la portada móvil cambió en el degradado del recuadro de la entrada. Diferencia del 26,0563 % de píxeles con variaciones de hasta dos niveles por canal. Ese intento se rechazó. En el ensayo de control se mantuvieron el mismo paquete y el umbral estricto. El chequeo de estabilidad compara por separado las referencias y los paquetes de dos corridas consecutivas. Conserva cada intento completo.

Con `03a5676` las dos repeticiones consecutivas de los 61 tramos de páginas pasaron. El control local `.arnes/evidencia/033/estabilidad.cjs` rechazó el par que incluía la variación, devolvió 0 en el par final y confirmó que los 61 tramos de referencia y los 61 de Rust se mantuvieron entre ambas rondas. Ver `target/b4doble.log` y `target/b4estabilidad.log`. Esa variación del navegador puede volver a ocurrir. No se relajó la tolerancia.

## Revisión del dueño

La revisión técnica es local. El dueño conserva la decisión sobre la aceptación visual, el color, la integración con la fase 5 y la fusión. No se abrió un PR remoto ni se enviaron cambios a GitHub.
