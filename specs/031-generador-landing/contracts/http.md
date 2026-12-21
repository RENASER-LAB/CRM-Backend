# Contrato del generador

Bajo `/v1/empresas/{empresa_id}/campanas/{campana_id}`, con la sesión del CRM.

| Operación | Entrada | Resultado |
|---|---|---|
| POST `/generaciones` | `clave` (UUID), `ponentes` (lista ordenada de UUID), `fotos` (lista opcional de UUID), `indicaciones` opcionales | 202 y ficha del trabajo |
| GET `/generaciones?clave={uuid}` | Solo la persona que inició el pedido en esa campaña | 200 y ficha o 404 |
| GET `/generaciones/{trabajo_id}` | Sin cuerpo | 200 y ficha del trabajo |
| POST `/generaciones/{trabajo_id}/cancelar` | Sin cuerpo | 200 y ficha del trabajo |
| POST `/generaciones/{trabajo_id}/reintentar` | `clave` | 202 y ficha del trabajo |
| POST `/generaciones/{trabajo_id}/cambios` | `clave` e `indicaciones` | 202 y ficha del trabajo |
| GET `/landing/vista-previa` | `pagina=landing` o `pagina=gracias` | 200 y HTML de la página en edición |
| GET `/landing/descargar` | Sin cuerpo | 200 y archivo ZIP vigente |

Un segundo pedido con la misma clave para la misma campaña y cuenta devuelve la ficha del primer trabajo. Si se pierde la respuesta al envío, basta consultar por clave con la sesión original.

La ficha devuelve `id`, `campana_id`, `estado`, `etapa`, `avisos` y `motivo`. Los estados son `en_cola`, `en_curso`, `espera_cupo`, `terminado`, `fallido` y `cancelado`. Se conserva el formato común de error. Un pedido sin sesión recibe 401, un permiso insuficiente 403, una campaña ajena 404, una transición incompatible 409 y un dato inválido 422.

El listado de ponentes se toma de los recursos de marca existentes. El alta exige el permiso para modificar la marca.

## Ensayo local

El servidor arranca con el generador apagado. Para el ensayo se fija `CRM_GENERADOR_LOCAL=true`, una carpeta propia en `CRM_ARCHIVOS_DIR` y una dirección de bucle local en `CRM_DIRECCION`. Solo entonces se activa el trabajador de páginas. Sin este ajuste devuelve 503 después de exigir la sesión. El diseñador de prueba es determinista y no necesita credenciales, red ni una suscripción.

La primera línea de las indicaciones admite `Estilos: sobrio,energia,premium,menos-texto,claros` con las variantes elegidas. Se da preferencia a los tonos claros sobre los premium. La longitud máxima es de 5 000 caracteres. Las instrucciones libres se conservan en el pedido. Este ensayo solo interpreta las variantes conocidas.

La ruta `GET /landing/vista-previa` del mismo grupo devuelve la portada en edición. Con `?pagina=gracias` devuelve el agradecimiento. Ambas respuestas son HTML con aislamiento y sin ejecución de guiones. El cliente debe usar un marco aislado si incrusta la respuesta. Estas vistas requieren el mismo permiso de campaña que la descarga.

Tras aprobar con los pasos del CRM, `POST /prueba` devuelve la marca de 24 horas. Se abre `/l/{codigo}/?prueba={marca_prueba}` para verificar el formulario. El cuestionario tiene una ruta adicional `registro/`. Los datos de prueba deben llevar esa marca al receptor para que no cuenten como inscripciones públicas.

## Fotos autorizadas

La consulta de recursos de la marca devuelve `tiene_permiso` vigente, `padre_id` y `tiene_archivo`. Solo se utilizan las fotos seleccionadas con permiso y archivo de esa marca. Si la foto corresponde a una persona, su id debe estar entre los ponentes elegidos. Se vuelve a comprobar todo antes de entregar el paquete.

El trabajador usa FFmpeg local con una única imagen por proceso. Decodifica PNG, JPEG o WebP y entrega WebP de hasta 2 000 píxeles por lado, calidad 82 y sin metadatos originales. Una foto ilegible, una conversión fuera del plazo o una página demasiado grande impide la entrega del ZIP. El informe distingue controles estructurales y pruebas de navegador pendientes.
