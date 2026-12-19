# Ampliación del historial de 037

En `/v1/empresas/{empresa_id}/campanas/{campana_id}/landing/disenos`, el GET añade a cada elemento de `datos` los campos `origen` (generador o subida) y `formato` (zip o html). Todo diseño generado es ZIP. Las dos entradas de HTML son una subida. El servidor conoce los bytes y su tipo, sin una declaración fiable de cómo fueron elegidos.

Se conservan los cuerpos POST de 037 y el éxito 204. Guardar requiere una revisión vigente sin bloqueos. Usar lleva a edición y cambia la versión de la campaña. La concurrencia o una revisión que ya no vale devuelven 409. Al recuperar una subida se repite el análisis de 035 y al aprobar se confirma el mapeo actual cuando corresponda.

GET `/{diseno_id}/descargar?formato=html` o `zip` devuelve el original de una subida como adjunto. Pedir vista u otro formato para una subida devuelve 404. Se conservan las tres opciones de los generados y los permisos de 037.

## Correspondencia con la ficha

En la ficha de campaña, `landing.edicion_id` es el mismo UUID de archivo que en el historial o null cuando todavía no hay archivo. Para confirmar la edición se cotejan la versión de la campaña y este identificador. Una carga no necesita cambiar la versión. Elegir un diseño la incrementa.

`landing.tiene_montaje_aprobado` indica si existen el archivo aprobado y su montaje de importación, incluso cuando se edita otro diseño. `landing.pagina_aprobada` se refiere únicamente a la aprobación de la ronda de la edición actual. Recuperar un archivo ya publicado mantiene el indicador publicado en el historial y exige otra aprobación en la ficha.
