# Contrato propuesto para el ensayo

Prefijo autenticado `/v1/empresas/{empresa_id}/campanas/{campana_id}/landing`. Los permisos se comprueban en el caso de uso por empresa y marca. Reutilizar los formatos de error de campañas. Documentar los cuerpos definitivos en `docs/api/openapi.json` junto con las pruebas del contrato.

| Operación | Permiso | Entrada y resultado esperado |
| --- | --- | --- |
| POST `/pagina` | `campanas:manejar` | Conservar HTML directo de B1 y aceptar multipart con un archivo HTML o ZIP. La versión válida queda vigente para revisar. |
| POST `/revision` | `campanas:manejar` | Revisar el archivo vigente. Guardar solo el resultado que sigue vigente. |
| GET `/revision` | `campanas:ver` | Mantener estado y vigencia. Añadir opciones detectadas, fechas elegibles y hallazgos de la ronda actual, con gravedad, fragmento, sugerencia y estado de descarte. |
| POST `/revision/hallazgos/{h}/descartar` | `campanas:manejar` | Recibir el motivo. Rechazar el formulario, la ronda caducada o el descarte sin autor. |
| POST `/aprobar` | `campanas:manejar` | El cuerpo trae la relación de opción a fecha del evento. La aprobación exige cobertura completa y revisión vigente. El camino previo de `/pasos/aprobar` pasa por las mismas condiciones. |
| GET `/html-final` | `campanas:ver` | Descargar el HTML de la última subida aprobada. `?formato=fragmento` entrega solo las inserciones para integrarlo. Evitar ejecutar la descarga en el origen de la API autenticada. |

Aplicar 401 sin sesión, 403 por permiso insuficiente y 404 uniforme por recurso ajeno o ausente. Rechazar el exceso de tamaño con 413 y datos inválidos con 422. La aprobación devuelve 409 con los motivos aplicables, incluidos revisión incompleta o antigua, bloqueantes y mapeo incompleto.

El acceso público `GET /l/{codigo}/` conserva la comprobación de campaña publicada. El formulario envía a `POST /l/{codigo}/registro` el contrato de la [024 §9](../../024-campanas-landings-leads/plan.md). La opción viaja como respuesta de tipo `sesion`. El servidor deriva la fecha del mapeo aprobado, la coteja con la agenda del producto y rechaza las alteraciones antes de entregar el registro. No se acepta una fecha arbitraria del navegador. Sin selector rige B1. El guion de medición sigue en `/l/{codigo}/medicion.js`.
