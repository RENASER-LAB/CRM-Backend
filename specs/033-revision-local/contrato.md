# Contrato interno de 033 y 036 · Borrador para ensayo

El adaptador de salida de `generador` llama por POST al servicio local de render de 036. El navegador mide. Rust clasifica los controles. Las dos operaciones usan JSON y devuelven 200 al obtener evidencia, incluso si la página tiene defectos. La dirección raíz procede de la configuración del laboratorio. Ninguna URL del pedido se usa como destino HTTP y ninguna credencial del CRM cruza este límite.

## Entrada

Todos los campos son obligatorios salvo indicación explícita. Un objeto se valida por sus campos y se rechazan duplicados. `texto` significa cadena UTF-8. `entero` es un número sin fracción no negativo salvo puntaje. Los píxeles de un rectángulo pueden ser fraccionarios. Fechas en RFC 3339 con zona. Hexadecimal de longitud par, dos dígitos por byte. Los identificadores de página son `landing`, `registro`, `gracias` y `privacidad`. La ronda es un identificador de correlación de texto opaco, nuevo por llamada. El servidor la devuelve sin cambios. Las dos vistas se identifican por ancho y alto, ambos enteros a escala 1. El orden de respuesta no importa.

### POST /pagina/capturar

Ejemplo mínimo de pedido para la prueba compartida de contrato. `ejemplo` identifica la copia compilada de la página original en el catálogo de ensayo. Se rechazan claves desconocidas, rutas, URL y nombres de host. Solo el servicio conoce dónde está la copia.

```json
{"ronda":"r1","referencia":"ejemplo","vistas":[{"ancho":390,"alto":844},{"ancho":1440,"alto":900}]}
```

### POST /pagina/sondear

Ejemplo mínimo de transporte. Este HTML incompleto sirve para comprobar que una respuesta válida puede revelar defectos. No satisface los controles del kit.

```json
{
  "ronda":"r2",
  "base":"/l/ensayo/",
  "archivos":[{"ruta":"index.html","texto":"<html lang=\"es\"><h1>Ensayo</h1></html>"}],
  "casos":[{"id":"sin_consentimiento","pagina":"landing","respuestas":{},"ahora":"2026-12-19T14:00:00Z","simular_409":false}],
  "ahora":"2026-12-19T14:00:00Z",
  "vistas":[{"ancho":390,"alto":844},{"ancho":1440,"alto":900}]
}
```

- `base` es la ruta local de la versión de la campaña, con barras inicial y final. El servicio sirve en memoria cada entrada de `archivos` bajo esa base. Solo rutas relativas canónicas del conjunto público, sin duplicados, segmentos vacíos, escapes, nombres privados, enlaces externos ni `_fuentes`. Cada archivo tiene `ruta` de texto y exactamente uno de `texto` o `hex` para los bytes. Se aplican antes de codificar los topes de 024-R20 y los límites de transporte de 036 al JSON completo.
- `casos` contiene un objeto por recorrido aplicable. `id` toma uno de `sin_consentimiento`, `corto`, `calificado`, `no_calificado`, `pasado`, `pago`, `registro_nuevo` o `telefono_corregido`. `pagina` es el punto de entrada. `respuestas` es un objeto por id de pregunta con texto, booleano o lista de textos ficticios. El reloj de cada caso sustituye al general en su contexto nuevo. `simular_409` es verdadero solo para `registro_nuevo`. El receptor interno devuelve una vez 409 con `error.codigo` igual a `registro_nuevo` en ese recorrido. Para un envío aceptado devuelve 202 y `estado` igual a `recibido`. No llama al receptor público.
- Solo si hay más de un paso se añade el recorrido `telefono_corregido` con `simular_409` falso, `pagina` de inicio del formulario y el campo adicional de texto `telefono_corregido` igual a `988888888`. Tras avanzar desde el contacto con el WhatsApp inicial de `respuestas`, se vuelve con Atrás, se corrige el teléfono y se repite el paso inicial antes de completar. Se esperan tres envíos 202. Los dos parciales deben tener identificadores diferentes. El envío completo comparte el segundo identificador y el teléfono corregido. Solo el final emite conversiones.
- Se mide en cada vista y se ejecuta cada recorrido una vez en móvil. El simulador local de medición conserva los eventos en memoria. Cada caso parte de una sesión limpia. No se permiten guiones, selectores ejecutables ni destinos adicionales como parámetros del protocolo.

## Salida común

`{ronda, vistas, casos}` contiene la misma ronda, exactamente una entrada por vista pedida y una por caso pedido. Para captura, `casos` es una lista vacía. Cada vista contiene `ancho`, `alto`, `png_hex` de la primera pantalla de portada, `ficha` de portada y `medidas` por página. El cliente valida dimensiones y formato PNG antes de usar una captura.

| Campo de ficha | Tipo |
| --- | --- |
| familias | Lista ordenada de nombres de fuentes, principal primero |
| escala, radios | Listas de números no negativos en px |
| colores_fondo | Lista ordenada de colores RGB, cada uno una lista de tres enteros de 0 a 255 |
| movimiento | Lista de nombres de propiedades animadas, sin reglas CSS |
| secciones | Lista ordenada de objetos con `arriba` y `alto` numéricos en px |

En captura se exige una medida de portada con `pagina`, `tramos_png_hex` y `avisos`. En sondeo se exige además lo siguiente para cada página pública HTML.

| Campo de la medida | Tipo y significado |
| --- | --- |
| pagina, ancho_documento | Id de página y ancho entero en px |
| cta | Rectángulo visible `{x,y,ancho,alto}` en px respecto de la primera pantalla, o nulo si no se ve |
| errores, dominios | Listas de códigos de error y nombres de host de recursos solicitados, incluso si el navegador bloqueó la carga |
| bytes, bytes_js | Enteros de carga inicial total y scripts incluidos los integrados, sin contar dos veces en el total |
| eventos, eventos_seccion | Listas de `{nombre,id}` al abrir y al recorrer secciones. Nombre de texto e id de texto o nulo |
| ocultos_sin_js, contraste | Conteos enteros de elementos invisibles sin JS y con contraste insuficiente. Nulo con aviso si no se pudo medir |
| secciones, ajustes_sin_destino | Listas de ids de sección visibles y de ajustes sin elemento coincidente |
| visuales | Objeto con listas `imagenes`, `casillas`, `texto_cortado`, `secciones_vacias`, `superposiciones` y `animaciones_rotas`. Las cuatro últimas contienen identificadores opacos de elemento |
| tramos_png_hex | Lista ordenada de PNG hexadecimales del resto de la portada tras la primera pantalla. Para otras páginas incluye la primera. Se recorre de arriba abajo, sin repetir filas, con la altura restante en el último tramo |
| avisos | Lista de códigos de mediciones omitidas o truncadas, vacía si se midió todo |

Cada imagen aporta `clave` de texto opaco estable para repeticiones, `fondo` y `copia` booleanos, números `w,h,nw,nh` de tamaño visible y natural, `ajuste` de texto, `pos_y` con `valor` numérico y `px` booleano y `corte_px` numérico. Cada casilla contiene `id` de texto, `dy` numérico con signo respecto de la primera línea y `alto` numérico. Los elementos se identifican sin transmitir su texto, direcciones de datos o imágenes adicionales.

| Campo de cada caso devuelto | Tipo y significado |
| --- | --- |
| id, destino | Id solicitado y ruta local final con la indicación de descalificación si corresponde. Destino nulo si no se pudo iniciar |
| envios, eventos | Listas ordenadas de intentos observados y de eventos con la misma forma que en las medidas |
| casilla | Objeto `{paso,marcada,obligatoria,avanzo_sin_aceptar,guardo_sin_aceptar}` con paso entero y cuatro booleanos observados. Nulo si no se encontró |
| activos, aviso, pagos | Cantidad entera de botones de registro activos, booleano de aviso de cierre visible y cantidad entera de destinos de pago visibles |
| avisos | Lista de códigos de mediciones omitidas, vacía si se midió todo |

Cada envío contiene `registro_id` de texto UUID, `paso` entero positivo, `completo` y `acepta_privacidad` booleanos, `consentimiento_version` de texto y `respuestas` de prueba con la forma de entrada. Incluye `calificado` booleano, `puntaje` entero con signo y `event_ids` con `lead` y `complete_registration` de texto, los tres nulos para el parcial. `estado_http` es el entero devuelto por el receptor de ensayo. Las respuestas son transitorias y nunca forman parte de las trazas ni del informe.

## Prueba cruzada y errores

036 ejecuta los dos pedidos de ejemplo. 033 consume sus respuestas y comprueba la correspondencia de ronda, vistas, caso y captura. El primer ejemplo debe producir dos imágenes reales y dos fichas. El segundo debe mostrar `cta` y `casilla` nulos, `envios` vacío y el bloqueo del kit en Rust. Se repite con una landing válida para acreditar los recorridos.

Una respuesta distinta de 200, fuera de plazo, demasiado grande, ilegible, incompleta, duplicada o ajena a la ronda no sirve para acreditar controles obligatorios. Las mediciones opcionales ausentes se indican como no medidas. Los detalles de errores del servicio quedan fuera del informe. Una referencia sin captura no puede figurar como comparada. Las pruebas negativas incluyen un PNG inválido y una respuesta atrasada después de cancelar.
