# Cambios al pedido de generación

La ruta vigente de [031](../../031-generador-landing/contracts/http.md) mantiene la clave idempotente y el control de acceso. Se añaden dos listas opcionales, vacías por defecto. `videos` contiene ids de recursos en el orden elegido. `referencias` contiene pares de `referencia` (clave del catálogo autorizado) y `modo` (`inspiracion` o `modelo`). Un duplicado, un segundo molde o una clave que no pertenece a la marca da 422. Se vuelve a verificar al generar y entregar. No se aceptan URL arbitrarias.

El trabajo conserva su ficha y sus avisos. La descarga autenticada del ZIP incorpora `_fuentes/informe.json`. Solo medios generados de tipo MP4 y póster JPEG pueden servirse bajo `medios/` desde la página autorizada. Las fuentes de diseño y las evidencias privadas quedan fuera del conjunto público. El servicio interno se describe en [contrato.md](../contrato.md).

El video ligero conserva la decisión del original en `landing-service/agente/src/medios.ts`, líneas 37–40. Se recodifica con FFmpeg y `-an`, que excluye el sonido. Al menos un video convertido produce un aviso de esta limitación en el trabajo y en el informe. Si falla su conversión se omiten juntos el video y su póster. El archivo original de la marca se conserva intacto.
