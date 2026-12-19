# Contrato propuesto para el ensayo

Rutas con sesión bajo `/v1/empresas/{empresa_id}`. Las abreviaturas `{c}` y `{t}` representan campaña y trabajo. Se respetan las rutas y permisos del [plan 024](../../024-campanas-landings-leads/plan.md).

| Método y ruta | Permiso | Pedido y respuesta |
| --- | --- | --- |
| GET `campanas/{c}/ajustes` | `campanas:ver` | Devuelve versión de campaña y ajustes guardados. Sin ajustes previos, devuelve el objeto vacío del editor. |
| PUT `campanas/{c}/ajustes` | `campanas:manejar` | Recibe la versión de campaña y el objeto completo de ajustes. Devuelve ambos actualizados. Un objeto sin reglas ni variables retira los cambios. |
| POST `cuestionarios/proponer` | `landings:generar` | Recibe campaña, indicaciones y filtro. Devuelve `titulo`, `intro` con `etiqueta` y `texto`, preguntas editables, opciones, umbral y avisos. La indicación opcional se limita al catálogo de preguntas del simulador. Las que se salen del catálogo se omiten con aviso, sin reproducir el texto recibido. El equipo conserva el control del guardado mediante el PUT de landing existente. |
| POST `campanas/{c}/cuestionario/copiar` | `campanas:manejar` en destino y lectura del origen | Recibe campaña de origen y versión de destino. Devuelve el cuestionario copiado y la nueva versión. |
| POST `campanas/{c}/fotos-ia` | `landings:generar` | Recibe clave, ponente, referencias propias e indicaciones, y cantidad de 1 a 3. Devuelve 202 con el trabajo. |
| GET `campanas/{c}/generaciones/{t}` | `campanas:ver` | Conserva la ficha existente. Para fotos, informa qué propuestas produjo el trabajo. La vista previa privada de una foto se pide en la misma ruta mediante el parámetro `archivo`, con sesión, control de pertenencia al resultado y permiso para generar. |
| POST `campanas/{c}/fotos-ia/{archivo}/aprobar` | `landings:generar` | Recibe el identificador del trabajo y devuelve el recurso aprobado. Repetir devuelve el mismo recurso. |

Para recuperar por clave un pedido de imágenes se usa `GET campanas/{c}/generaciones?clave={clave}&imagen=true`. Sin `imagen` se recupera la página.

El objeto de ajustes tiene versión de formato 1, distinta de la versión de la campaña. Contiene `tema` y hasta 800 `reglas` ordenadas. Cada regla incluye id estable de hasta 40 caracteres, página, dispositivo, selector de hasta 400, etiqueta opcional de hasta 120 y al menos una propiedad. Los valores admiten hasta 80 caracteres. También rige el tope HTTP actual de 64 KiB. Las propiedades y variables siguen el contrato de origen citado en [fuentes](../research.md).

Errores previstos según el caso. 401 sin sesión, 403 sin permiso, 404 para recursos inexistentes o ajenos, 409 por conflicto de versión o estado, 422 por dato inválido y 503 si la generación local está deshabilitada. Aplicar las comprobaciones de empresa activa de B1. Los archivos privados no se almacenan en cachés compartidas.

### Recepción de una campaña anterior

`POST /l/{codigo}/registro` devuelve 202 con `{"estado":"revision"}` solo para un envío completo que el servidor guardó sin poder verificar la regla de la versión publicada. El sitio muestra «Recibimos tus datos. Tu registro está pendiente de revisión» y omite pago, boleto y conversiones. Los demás envíos aceptados, incluidos los parciales y ensayos, conservan `{"estado":"recibido"}`. La respuesta no distingue entre un contacto nuevo y uno existente. Un reintento idéntico conserva el estado original.
