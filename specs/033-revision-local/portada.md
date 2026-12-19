# 033 T004 · Portada del ejemplo original

Responsable de esta pieza y sus pruebas en la rama local `codex/b4-portada` · editor_b4.
Ricardo aprobó el plan B4 y un umbral de 0.001. Esta pieza implementa la portada del ejemplo para la comparación de 024 R15, R40, A65 y A66 y 033 R11. Las páginas secundarias, el montaje del documento y la comprobación conjunta van en la integración.

## Requisitos y aceptación

1. **P1** · A partir del ejemplo de `renaser-crm` en `96d36777`, conservar el orden y aspecto de sus once secciones, barra, mosaico, personas, controles y cierre. El documento tendrá un solo título principal. Comparar la portada completa en 390 × 844 y 1440 × 900 con la misma hora, estado y recursos autorizados.
2. **P2** · Los datos de la campaña proporcionan identidad, título, ponentes, recursos, fecha, precio único y destino de registro. El texto complementario del ejemplo es dato escapado. Ningún texto introducido puede añadir etiquetas, código o destinos. Probar el cambio de datos y una entrada adversa.
3. **P3** · Conservar anclas, preguntas desplegables, acceso al registro, calendario, cuenta hasta la próxima fecha y fachada del video sin cargar terceros en el ensayo. Comprobar el cambio de estado de evento y el movimiento reducido en navegador. La integración conserva el diseño nativo cuando no se pide el ejemplo.
4. **P4** · Registrar diferencias por tramo y comprobar que se rechaza una modificación visible sin aprobación. Mantener las capturas completas. El 18 de diciembre de 2026 Ricardo aprobó una sola entrada con precio del CRM y la casilla de consentimiento inicial desmarcada en el primer paso. La portada del ejemplo conserva la entrada General y prescinde de la comparación con VIP al quedar una sola opción. La casilla corresponde al formulario.

## Plan aprobado y contrato local

- P1 y P2. En `modules/generador/outbound/kit/original/portada.html`, usar la macro `PortadaOriginal()` con el contexto validado de la campaña. El documento común, pie, seguimiento, estilos de marca y registro los incorpora el integrador. Reutilizar Dato y el formulario de Registro. La pieza incluye barra, contenido principal y cierre. Los estilos de Landing, Ponente, VideoExterno y CuentaRegresiva quedan en `portada.css`.
- P2. `c.original` contiene el objeto de textos de `specs/033-revision-local/portada.json`. `c.ponentes` lleva nombre, texto como cargo, detalle como biografía y fotos. La primera foto del primer ponente ocupa el cartel y la segunda, si existe, su ficha. `c.fotos` aporta cuatro imágenes del mosaico en orden y el póster. Las variantes locales contienen ruta y ancho, validados por el integrador. Los textos salen con escape HTML. Los recursos se sirven desde el mismo paquete.
- P3. `portada.js` presenta días, horas, minutos y segundos hasta la próxima sesión. La página conserva el motor común para estado, atribución y calendario. El enlace al video solo se abre por acción de la persona. El ensayo local no contacta al proveedor. Fecha de referencia del reloj acordada para el ensayo activo, 10 de noviembre de 2026 a las 15 h UTC, más una medición independiente del estado vencido.
- P1–P3. Las pruebas en `src/kit/original_portada.rs` usan el ejemplo del integrador, alteran datos y examinan el documento generado. P4 se mide en integración con 036. No cambia la API, persistencia, 039 ni dependencias.

Fuentes de la versión fijada, consultadas en la copia local oficial de Cargo y el kit de origen. [MiniJinja 3.1.0](https://docs.rs/minijinja/3.1.0/minijinja/syntax/index.html) para macros, bucles y escape. [scraper 0.29.0](https://docs.rs/scraper/0.29.0/scraper/) para interpretar el marcado de las pruebas. [serde_json 1.0.157](https://docs.rs/serde_json/1.0.157/serde_json/) para modificar los datos de prueba.

## Orden de implementación y comprobación

1. Preparar el conjunto de textos escapables del ejemplo. Revisar su correspondencia con `sitio/src/eventos/ejemplo/landing/Landing.astro` y las ventajas de la entrada general en `evento.json`.
2. Componer portada y estilos con el contrato anterior. Comprobar número, contenido y orden de secciones, vías de registro y ausencia de HTML inyectable en las pruebas del documento generado.
3. Añadir reloj de cuenta regresiva y comprobar sintaxis y estados del contador. Para el conjunto integrado, ejecutar `~/.config/renaser-e2e/herramientas/pesado.sh cargo test --locked -p generador-outbound original_portada`.
4. El agente principal recoge la pieza y coordina la revisión independiente y la comparación de 033 T004 con umbral 0.001. Antes del cierre, el verificador ejecuta `scripts/verificar.sh` y `scripts/e2e.sh` bajo `pesado.sh`.

## Seguimiento de T004 · Correcciones de la misma campaña

Responsable de código y pruebas · editor_b4 en la misma rama. Hallazgo de revisión local de `80df0717`.

- **P5** · Un cambio libre sobre el trabajo terminado de la campaña conserva la portada explícita, la selección y la línea de estilos salvo indicación nueva. Una portada nueva sustituye la anterior. Solo la portada y la última corrección privada se conservan en el objeto de indicaciones. El caso de uso sigue consultando por destino y comprobando permisos antes de recuperar la selección.
- **P6** · Se valida tanto el comentario recibido como las indicaciones juntas con el límite existente de 5 000 caracteres. Se prueban el caso simple, dos correcciones sucesivas, una sustitución explícita y los rechazos de caracteres nulos o exceso de longitud. Se mantiene el contrato de selección y su representación en la cola. El adaptador sigue validando el contenido de portada y conserva fuera del paquete las correcciones.
- Comprobar con `~/.config/renaser-e2e/herramientas/pesado.sh cargo test --locked -p generador-domain -p generador-application`. La composición del documento se comprueba en la integración de la pieza.
