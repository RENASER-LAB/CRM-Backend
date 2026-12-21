# 038 · Publicar una campaña en su dominio de ensayo

19 de diciembre de 2026 · Rama `codex/dominio-038` · Alcance de dominio del plan Rust 038 aprobado por Ricardo. La pieza de sitio entrega las páginas y los recursos.

## Escenarios y pruebas

### Visitar la página de la campaña (P1)

1. **[038-D1]** Una visitante abre `taller.localhost/` y otra abre `taller.localhost/lima/`. Cada una ve la portada de la campaña que tiene asignada esa dirección, sin salir del dominio. Un segundo dominio con la misma ruta sirve únicamente su propia campaña.
2. **[038-D2]** La página servida conserva sus bytes mientras el equipo edita, guarda otra alternativa o genera un borrador. Solo cambia al aprobar la nueva página. El enlace por código de la misma campaña sigue funcionando. Una dirección que el equipo reasigna explícitamente deja de servir a la campaña en la ubicación anterior.
3. **[038-D3]** Una campaña sin publicar, terminada, sin página aprobada, de otra marca o de una empresa suspendida devuelve el mismo resultado que una dirección inexistente. Un enlace de prueba por código conserva las reglas de la 024.

### Aislar el dominio público (P1)

4. **[038-D4]** Un dominio del ensayo o desconocido no permite consultar la API privada, el contrato de administración, las comprobaciones del servicio ni los avisos de terceros, incluso con credenciales válidas. Cambiar cabeceras de reenvío no cambia el sitio.
5. **[038-D5]** Una ruta parecida, ambigua, con segmentos de salida, separadores ocultos o archivos internos no entrega contenido. La ruta de una campaña nunca se usa para abrir el registro o los archivos de otra. Si dos asignaciones compiten por la misma dirección se conserva la exclusividad existente.

### Navegar e inscribirse (P1)

6. **[038-D6]** La portada, registro, gracias y privacidad se mantienen en la misma dirección base. Se entregan los recursos de la página aprobada con su tipo correcto. Solo un archivo cuya versión coincida con su contenido admite caché larga.
7. **[038-D7]** La visitante puede enviar un registro parcial, completarlo y reintentar bajo el dominio asignado. Se exige consentimiento y se conserva un solo lead en la campaña correcta. La medición corresponde a esa campaña. Se mantienen los límites y las respuestas de la inscripción por código.

## Casos límite

Se comprueban dos empresas y marcas distintas, dos rutas en un dominio, direcciones ambiguas por la barra final, origen inventado, un activo con huella incorrecta y una solicitud sin permiso para publicar. El host recibido no otorga autorización de edición.

## Requisitos

1. La dirección habilitada en el ensayo y la asignación guardada de la landing deben coincidir. En la visita ordinaria siempre se usa la página aprobada de una campaña publicada y una empresa activa.
2. La publicación, las asignaciones explícitas, los permisos y las pruebas firmadas se rigen por la [024](../024-campanas-landings-leads/spec.md), en particular R6, R8 a R10 y R20 a R24.
3. La dirección por código sigue disponible en el servicio original. El sitio usa el mismo registro y conserva la política de privacidad de su campaña.

## Entidades

Una empresa tiene marcas. El producto de la campaña determina su marca. La landing tiene una dirección propia opcional, una página en edición y una aprobada. El sitio de visita se identifica por su dominio, su ruta y el archivo aprobado. Cada registro pertenece a una sola campaña.

## Criterios de éxito

1. Los siete escenarios se reproducen en local. Las pruebas registran cero datos de otra empresa y cero contactos duplicados por reintento.
2. Se comparan las respuestas de la portada en la dirección propia y por código, antes y después de editar y aprobar. El recorrido conjunto con la pieza de sitio abre ambas pantallas de 390 y 1440 px y comprueba la portada sin JavaScript.
3. El verificador independiente obtiene salida 0 en `scripts/verificar.sh` y `scripts/e2e.sh`, revisa los registros y adjunta la evidencia de navegación local.

## Supuestos y límites

La configuración de ensayo vincula direcciones locales con empresas y marcas de prueba. Se usa la asignación real que ya se guarda en la campaña. Quedan fuera el alta de dominios comerciales, DNS, certificados, servicios externos, frontend del CRM y fusiones.

## Aclaraciones del 19 de diciembre

- La asignación explícita de dominio y ruta sigue al par guardado del editor. Editar el contenido conserva el archivo aprobado.
- Antes de publicar, un enlace de ensayo firmado para la campaña permite probar su página aprobada en la dirección asignada y registrar la apertura del paso 6. La apertura manual sigue bloqueada. Una visita ordinaria a ese borrador mantiene el 404. Se conserva la prueba por código.
- El kit y el lector acuerdan rutas relativas a la portada y activos separados por huella. Las imágenes, videos y archivos públicos del sitio no incluyen las fuentes internas del diseñador.
