# 034 · Editar una landing y revisar las propuestas de la IA en local

Rama `feature/b4-editor` · 19 de diciembre de 2026 · Propuesta para Ricardo

Coordinación necesita conservar los cambios hechos a mano al regenerar una página, revisar las preguntas propuestas y elegir qué fotos del ponente puede usar. Corresponde al [bloque B4](../024-campanas-landings-leads/plan.md#16-orden-y-bloques-pregunta-9) sobre el [generador local](../031-generador-landing/spec.md).

## Escenarios de uso y pruebas

### 1. Conservar los ajustes del equipo (P1)

La persona que edita necesita comprobar el resultado antes de cambiar lo que ven los visitantes.

1. **[034-R1]** Coordinación cambia un color general y el tamaño del titular solo en celular. Al volver a abrir el borrador recupera ambos ajustes. Al regenerar y pedir cambios, el color se conserva en ambas pantallas y el tamaño solo cambia en celular. Al quitar un ajuste y regenerar, deja de aplicarse.
2. **[034-R2]** Si otro editor guardó primero, el segundo recibe un conflicto y puede releer los cambios. Se rechaza la edición completa si incluye un estilo no admitido o intenta cargar recursos externos. Ni el diseñador ni una generación iniciada antes del cambio pueden sobrescribirlo.
3. **[034-R3]** Con una página ya aprobada, guardar ajustes y regenerar cambia solo el borrador. La página pública conserva sus archivos hasta aprobar la nueva versión. Un ajuste que perdió su destino deja un aviso en la revisión.

### 2. Revisar preguntas y textos (P2)

El equipo puede partir de una propuesta o de una campaña previa sin perder las respuestas recibidas.

4. **[034-R4]** Al pedir una propuesta de cuestionario, Coordinación recibe preguntas y textos editables. El primer paso pide nombre y WhatsApp. Sin filtro, ninguna opción descalifica. Se excluyen preguntas sobre salud, religión y datos de pago con aviso. Una propuesta inválida no sustituye el formulario.
5. **[034-R5]** Al copiar un cuestionario de una campaña accesible, se conservan el orden, las opciones y la puntuación sin copiar personas, respuestas ni consentimiento. Guardar los cambios exige permiso de edición y conserva el historial de preguntas respondidas. Se vuelve a revisar la página si cambian las preguntas.

### 3. Aprobar fotos de forma individual (P1)

La autorización del ponente se verifica antes de crear cada borrador y antes de usarlo.

6. **[034-R6]** Un pedido admite de una a tres fotos de un ponente autorizado de la marca. Con cuatro, con permiso vencido o con otro ponente como referencia, el pedido falla antes de crear imágenes. Al revocarse el permiso durante la espera se bloquea la entrega.
7. **[034-R7]** De tres propuestas privadas, aprobar una permite elegir únicamente esa foto para la página. Repetir la aprobación, incluso en paralelo, crea un solo recurso y deja constancia de quién aprobó. Se impide aprobar un archivo distinto o reutilizar una foto cuando el permiso ya venció.
8. **[034-R8]** Sin sesión o permiso vigente, con empresa suspendida o al intentar abrir otra empresa o una marca fuera de alcance, las acciones protegidas fallan sin revelar propuestas ni modificar datos. Los permisos de lectura, edición, generación y publicación siguen separados.

### Casos límite

Los reintentos con la misma clave conservan el pedido original. Una reserva vencida, una cancelación o una respuesta inválida del simulador no publican contenido. Si se agota el cupo, no se usa una cuenta de pago.

## Requisitos

1. El equipo controla los ajustes por página y dispositivo. Solo puede usar propiedades y valores permitidos por el editor de origen. R1 a R3 desarrollan 024-R12, R15, R18 y R21.
2. La IA simulada sugiere textos en el cuestionario y el diseño. Los datos del evento, el consentimiento y las preguntas guardadas permanecen bajo el control del CRM. R4 y R5 aplican las reglas de la 024, A50 y del panel de origen.
3. El equipo distingue la autorización del ponente, la aprobación humana de cada foto y la aprobación de la página. R6 a R8 desarrollan 024-R2, R14, R16, A17 y A69.

### Entidades

La campaña tiene una landing en edición y una aprobada. El ajuste identifica la página, el dispositivo y el elemento. La propuesta de cuestionario reúne pasos, preguntas y opciones. Cada foto propuesta pertenece a un pedido de una campaña y un ponente. Solo la aprobada pasa a la biblioteca de la marca.

## Criterios de éxito

1. Se reproducen los ocho escenarios en local. Se compara la versión aprobada antes y después de regenerar. Se comprueban en 390 y 1440 píxeles los cambios que corresponden a cada pantalla.
2. En el ensayo de tres fotos, la biblioteca recibe un solo recurso tras dos aprobaciones simultáneas de la misma foto. Ninguna propuesta sin aprobar aparece en el paquete de la página.
3. El ensayo conserva todas las respuestas históricas y registra cero llamadas a proveedores reales. Las diferencias visibles requieren aprobación de Ricardo según 024-R40.

## Supuestos y alcance

Se conservan los permisos, el registro y la página pública de B1 y el generador de B2. La revisión visual, las referencias y el molde se coordinan con la otra pieza de B4. B5 cubre el montaje de páginas importadas. Esta pieza se limita al backend y a datos de prueba. No incluye pantallas, una ruta independiente de redacción, modelos reales ni publicación externa.
