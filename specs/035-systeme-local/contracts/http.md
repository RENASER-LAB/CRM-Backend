# Contrato de la importación local

Prefijo autenticado `/v1/empresas/{empresa_id}/campanas/{campana_id}/landing`. Los permisos se comprueban en el caso de uso por empresa y marca. Los formatos de error y los cuerpos están en [OpenAPI](../../../docs/api/openapi.json). Los comandos responden con la ficha de la campaña.

| Operación | Permiso | Entrada y resultado esperado |
| --- | --- | --- |
| POST `/pagina` | `campanas:manejar` | Admite cuerpo directo `text/html` o `application/zip` y `multipart/form-data` con un único campo de archivo `pagina`. La versión válida queda vigente para revisar. |
| POST `/revision` | `campanas:manejar` | Revisar el archivo vigente. Guardar solo el resultado que sigue vigente. |
| GET `/revision` | `campanas:ver` | Entrega `estado`, `al_dia`, `opciones`, `fechas` con `id` e `inicia_en` y los `hallazgos` de la ronda actual con su gravedad, fragmento, sugerencia y estado. |
| POST `/revision/hallazgos/{h}/descartar` | `campanas:manejar` | Recibe `{"motivo":"Fecha de una edición anterior"}`. Rechaza el formulario, una ronda caducada y un descarte sin autor. |
| POST `/aprobar` | `campanas:manejar` | Cada clave de `mapeo` es el valor de una opción. El valor es el UUID de la fecha del evento. Sin selector se envía `{"mapeo":{}}`. La aprobación exige cobertura completa y revisión vigente. El camino previo de `/pasos/aprobar` pasa por las mismas condiciones. |
| GET `/html-final` | `campanas:ver` | Entrega un adjunto `pagina.html` o `fragmento.html` con `?formato=fragmento`. Este último se coloca dentro del formulario original, al final, sin cambiar el orden de sus controles. |

Aplicar 401 sin sesión, 403 por permiso insuficiente y 404 uniforme por recurso ajeno o ausente. Rechazar el exceso de tamaño con 413 y datos inválidos con 422. La aprobación devuelve 409 con los motivos aplicables, incluidos revisión incompleta o antigua, bloqueantes y mapeo incompleto.

El acceso público `GET /l/{codigo}/` conserva la comprobación de campaña publicada. El formulario envía a `POST /l/{codigo}/registro` el contrato de la [024 §9](../../024-campanas-landings-leads/plan.md). La opción viaja como respuesta de tipo `sesion`. El servidor deriva la fecha del mapeo aprobado, la coteja con la agenda del producto y rechaza las alteraciones antes de entregar el registro. No se acepta una fecha arbitraria del navegador. Sin selector rige B1. El guion de medición sigue en `/l/{codigo}/medicion.js`.

## Integración del formulario

El montaje usa rutas del mismo origen. El HTML aprobado conserva el resto del original. La página servida por el CRM restringe los guiones al propio origen, bloquea los envíos nativos del formulario y permite que el guion `/l/{codigo}/montaje.js` envíe el registro. El ZIP aporta hojas de estilo, imágenes, fuentes web y vídeos MP4. Los guiones, HTML secundarios y recursos privados del ZIP quedan fuera de las rutas públicas.

La versión aprobada fija las correspondencias, los horarios y el consentimiento. Si cambia el horario de una sesión, aunque conserve el identificador, el receptor rechaza la selección. La casilla aparece sin marcar. Tras aceptar, la pestaña conserva el identificador y la huella del teléfono para que una recarga no duplique el intento. El teléfono se vuelve a introducir. Los conflictos `registro_nuevo` permiten un solo reintento por envío.

El estado `recibido` de un registro completo elegible activa la etapa local `renaser:registro` salvo en modo de prueba. Cuando la integración con 034 devuelve HTTP 202 con `{"estado":"revision"}`, el mensaje es «Recibimos tus datos. Tu registro está pendiente de revisión». No abre pago, no entrega boleto ni genera una conversión. Esta rama cubre el consumo de ese estado con el receptor simulado.
