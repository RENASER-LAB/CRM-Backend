# 035 · Revisar y montar una landing de Systeme.io en local

Rama `feature/b5-systeme` · 19 de diciembre de 2026 · Aprobada por Ricardo para el ensayo local.

El equipo de campañas necesita usar una página hecha fuera del CRM, detectar errores antes de abrir el registro y conservar el diseño que recibió. Se desarrolla el bloque B5 de la [024](../024-campanas-landings-leads/spec.md), requisito R22 y tarea T12, en el ensayo local que incluye [031](../031-generador-landing/spec.md).

## Historias y escenarios de aceptación

### H1 · Revisar la página recibida (P1)

Quien maneja la campaña debe detectar una fecha equivocada o un formulario que perdería contactos. Se puede probar con dos páginas de ensayo sin abrir el registro.

1. **[035-R1]** El equipo sube un HTML válido de hasta 5 MB o un ZIP de la página. Conserva el original y la última versión aprobada. Un archivo vacío, ilegible, inseguro o fuera de los topes deja ambas versiones intactas.
2. **[035-R2]** Una fecha incompatible con el evento bloquea la aprobación. La revisión compara además el día de campaña, los campos y el formulario. Si falta nombre o teléfono, el bloqueo no se puede descartar. Una observación de la IA de ensayo solo aparece si cita un fragmento que existe en la página.

### H2 · Resolver observaciones y aprobar (P1)

Una persona autorizada necesita distinguir avisos de impedimentos y explicar cada descarte. Se puede probar con una página ya revisada y dos opciones para escoger sesión.

3. **[035-R3]** El equipo consulta los hallazgos de la revisión vigente. Solo quien maneja la campaña descarta uno permitido con motivo. Quedan registrados el motivo, la persona y la fecha. La siguiente revisión conserva el historial y no mezcla sus resultados con los anteriores.
4. **[035-R4]** Si queda un bloqueo abierto, falta una revisión vigente o alguna opción del selector carece de una fecha válida del evento, la aprobación informa los motivos y conserva la versión anterior. Esto rige por todas las vías de aprobación. Una revisión tardía no valida una página sustituida.

### H3 · Obtener la página y comprobar el registro (P1)

El equipo necesita entregar la página aprobada o su fragmento de integración. El ensayo usa cuentas y contactos de prueba.

5. **[035-R5]** Dos descargas del mismo formato y aprobación coinciden byte por byte. La página preserva el contenido fuera de las inserciones, incorpora la medición de ensayo y relaciona cada opción con la fecha aprobada. El registro usa el receptor del CRM. Sin la casilla inicial marcada no envía ni guarda datos. Un reenvío del registro completo no duplica el lead ni sus efectos.
6. **[035-R6]** Una persona sin acceso a la empresa o la marca no ve ni modifica la página, las fechas o los hallazgos. Consultar una página no permite aprobarla. Una edición posterior o una generación pendiente no cambia lo que se descarga de la última aprobación.

### Casos límite

- La misma página puede volver a revisarse tras cambiar la agenda o el cuestionario. Una revisión vieja deja de servir para aprobar.
- Una página sin selector conserva el registro vigente de la campaña. Se prueba además un selector incompleto y una fecha de otro evento.
- Una página generada sigue su propio recorrido. Las comprobaciones de una página subida no sustituyen la revisión del generador.

## Requisitos

Se mantienen los permisos y los seis pasos de la 024. R1 y R2 cubren A20, R3 cubre A51, R4 cubre A21 y A50. R5 y R6 comprueban R22, R38, R39 y la continuidad de la versión aprobada de la decisión X1.

**Datos principales.** La campaña identifica el producto y, cuando corresponda, la fecha. La landing distingue la página en edición de la aprobada. Cada revisión pertenece a una página y a los datos comprobados. Cada hallazgo señala su origen, gravedad y estado. La aprobación fija la correspondencia entre opciones y fechas.

## Criterios de éxito

1. Los seis escenarios pasan con una empresa de prueba y los rechazos se comprueban también desde una segunda empresa.
2. Ninguna aprobación inválida sustituye la anterior. Cero descartes de formulario y cero observaciones con citas inexistentes.
3. Dos descargas por formato coinciden. Un registro repetido produce un solo lead. La prueba sin consentimiento produce cero envíos.
4. La revisión independiente, la verificación completa y el recorrido local del [plan](plan.md) dejan evidencia, incluidos los rechazos y las trazas. Todo cambio visible se presenta a Ricardo según 024-R40.

## Supuestos y límites

La [entrega 031](../031-generador-landing/pedido-de-cambios.md) aprobó la entrada única y la casilla desmarcada solo en su alcance. Ricardo autorizó B5 para el ensayo local. Se trabaja con archivos de ensayo, sin acceder a Systeme.io, conectar proveedores reales, publicar fuera del entorno local ni integrar la fase 5. B4 conserva la edición del generador. B5 por sí solo no cierra F24.

## Aclaraciones del 19 de diciembre

La [024, plan §9](../024-campanas-landings-leads/plan.md) contempla la respuesta de tipo sesión. La referencia de esa spec en `renaser-crm`, revisión `96d36777`, aclara cómo interpretarla.

- Si la campaña tiene un día fijo, la página debe mencionarlo. Ofrecer otros días del mismo evento genera un aviso. Quien elige otro día válido se inscribe en el elegido y conserva la atribución de campaña (`campanas/revision/DetectorDiaDeCampana.java`, líneas 14 a 20).
- La aprobación cubre la totalidad de las opciones visibles del selector. Cada opción tiene una fecha confirmada en la agenda del producto. La referencia no exige ofrecer todas las fechas del evento (`campanas/aplicacion/Situaciones.java`, líneas 81 a 96). El registro rechaza una opción ajena, manipulada o retirada de la agenda.
- Sin selector rige el flujo de B1, con la fecha de la campaña si la tiene. La 024-R5 hace opcional esa fecha. La referencia anterior exige un día cuando no hay selector. Se señala esta diferencia en el plan para que Ricardo compruebe el alcance del ensayo.
