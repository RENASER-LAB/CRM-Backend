# 034 · Plan del editor local de landings

Rama `feature/b4-editor` · Base `27789ce` · 19 de diciembre de 2026 · [Especificación](spec.md)

**Ricardo aprobó el 19 de diciembre de 2026 el ensayo local de B4 y B5, incluida la ampliación de IA para imágenes de campaña con solicitante.** Guardar los ajustes en la landing, mantener las propuestas de preguntas separadas de su adopción y tratar cada foto como borrador hasta la aprobación individual. El único cambio de esquema propuesto amplía la restricción de trabajos de IA para admitir imágenes de campaña.

## Contexto técnico

Rust 1.100.1, Axum, SQLx y PostgreSQL 18 del proyecto. Se reutilizan el diseñador local, la cola supervisada de 031 y los simuladores de texto e imagen. No se añade ningún proveedor, dependencia, tabla, rol ni permiso. Los límites, las decisiones y sus fuentes están en [research.md](research.md).

| Escenarios | Implementación propuesta | Prueba |
| --- | --- | --- |
| R1 a R3 | `generador-domain` valida las propiedades y compone el CSS del editor. `campanas-api` ofrece lectura y guardado de ajustes con versión. El kit aplica el tema y las reglas por página después del diseño y antes del control visual. | Persistencia, cambio de tamaño según dispositivo, reemplazo completo, edición simultánea, CSS rechazado, vigencia del paquete y aprobación. |
| R4 y R5 | El simulador de texto devuelve datos para revisar. Campañas valida según su cuestionario y ofrece la copia entre campañas autorizadas usando el guardado actual. El diseñador de 031 mantiene sus límites sobre textos y datos. | Propuesta sin escritura del formulario, filtro, preguntas excluidas, copia segura y conservación de respuestas. |
| R6 y R7 | Ampliar `ia-api` y `ColaPaginas` para distinguir tareas de imagen. El trabajador de generador comprueba las referencias, solicita fotos al simulador y liga los archivos al resultado. Solo anuncios incorpora fotos a la biblioteca. | Actualización de 0006, límites, autorización al pedir y ejecutar, cancelación, aprobación concurrente y uso en la siguiente generación. |
| R8 | Mantener acceso por actor, empresa y marca en cada operación, incluido el acceso al archivo privado. Auditar cambios y registrar negaciones sin datos sensibles. | Pruebas negativas de sesión, permiso, empresa, marca, archivo ajeno y permiso revocado. |

## Constitución y coordinación

Los adaptadores de salida consumen únicamente las API públicas de otros módulos. Cada módulo escribe su esquema con `crm_app` y seguridad por fila. Mantener consultas separadas de comandos, transacciones cortas y esperas fuera de la base. No cambiar arquitectura, dependencias, frontend ni servicios reales. Estas condiciones se revisaron contra el diseño y vuelven a comprobarse en la revisión del cambio.

- **B4 visual.** El contexto del kit lleva los ajustes autorizados. Renderizar primero las reglas generales y luego las de celular hasta 899,98 px o escritorio desde 900 px. La revisión visual observa el resultado final y avisa si un selector ya no encuentra su destino. La IA no escribe estilos del editor. Acordar un único turno para integrar el trabajador, el kit y el informe.
- **B5.** `landings.ajustes` conserva exclusivamente el editor. El cambio de versión no toca el montaje aprobado ni el HTML importado. El responsable de B5 coordina por separado cualquier migración de campañas con el principal.
- **Archivos compartidos.** Antes de implementar, coordinar con el principal las API públicas, la migración de IA, la composición de `apps/api`, el contrato OpenAPI, los topes de consultas y los guiones E2E. El principal integra los archivos compartidos por turno.

## Documentación y cierre

[Datos y concurrencia](data-model.md) · [Contrato HTTP](contracts/http.md) · [Pruebas locales](quickstart.md). El cierre exige revisión por otro modelo, verificación independiente, E2E en 0 y aprobación de las diferencias visibles por Ricardo.

### Enlace con la revisión de 033

034 integra los puntos compartidos de `modules/generador` y entrega a 033 el mapa de archivos públicos de `kit::renderizar` con los ajustes aplicados, antes de añadir `_fuentes/` en `outbound/src/paquete.rs`. Solo se pasa el contexto necesario para la revisión y los selectores que debe comprobar. 033 prepara sus submódulos, los datos de referencia y las pruebas de revisión. Cada nueva ronda vuelve a aplicar los mismos ajustes. El informe recoge el aviso no bloqueante `ajustes` de 033.

La misma integración añade a `Seleccion` y al cuerpo de generación una lista opcional `referencias` de pares `referencia` y `modo`. La primera es una clave del catálogo de ensayo de 033. El modo admite `inspiracion` o `modelo`. La ausencia de la lista conserva el comportamiento de los pedidos previos. 033 valida el catálogo y el único molde. T005 comprobará el recorrido con y sin referencias.

### Tercera revisión acordada con Ricardo

Para 034-R4 el simulador solo ofrece preguntas de una lista permitida. Una indicación que se sale de la lista genera un aviso y no se copia al formulario. Se cubren diabetes, IBAN, tarjetas de crédito o débito y tarjetas de presentación.

En 024-A49 la regla auditada de la versión anterior tiene prioridad. Si se trata de una edición anterior al historial, solo se admite el paquete aprobado que generó el CRM para esta empresa y esta campaña. Se contrastan el formulario y las preguntas. Si la regla no es verificable, Ricardo decidió conservar el envío para revisión manual con calificación y puntaje nulos. Se conserva el 422 para identificadores desconocidos o mezclados entre versiones documentadas.

La lectura del HTML de registro reutiliza [scraper 0.29.0](https://docs.rs/scraper/0.29.0/scraper/) sin características predeterminadas y las versiones de `460356e`. Se usan [Html::parse_document](https://docs.rs/scraper/0.29.0/scraper/html/struct.Html.html#method.parse_document), [Selector::parse](https://docs.rs/scraper/0.29.0/scraper/struct.Selector.html#method.parse) y [ElementRef::attr](https://docs.rs/scraper/0.29.0/scraper/element_ref/struct.ElementRef.html#method.attr), contrastados con las fuentes instaladas de esa versión. Se aplican únicamente las excepciones aprobadas en `5c9c134` necesarias en esta rama.

Ricardo aprobó que el receptor público señale la revisión manual. El servidor comunica solo el estado del envío y conserva el del primer intento tras recuperar o perder el paquete. El sitio nuevo muestra «Recibimos tus datos. Tu registro está pendiente de revisión» sin pago, boleto ni conversiones. El agente principal integra la presentación del sitio en 038.
