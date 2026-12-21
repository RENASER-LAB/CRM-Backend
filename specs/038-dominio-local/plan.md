# 038 · Dominio propio del sitio en local

19 de diciembre de 2026 · Rama `codex/dominio-038` · Base `27789ce` · [Escenarios D1 a D7](spec.md). Ricardo aprobó el artifact `Plan-Rust-038.html`. El principal confirmó el acople con sitio-038 y la prueba firmada de apertura.

## Diseño

El servicio distingue la autoridad local de la API y las autoridades habilitadas de los sitios antes de llegar al router privado. Con el modo de ensayo apagado se conserva el arranque anterior. No se consultan DNS ni servicios de fuera.

| Requisito | Dónde se aplica | Cómo se comprueba |
| --- | --- | --- |
| D1, D4, D5 | Configuración en `platform/src/config.rs`, composición en `apps/api/src` y adaptador de entrada de campañas | Autoridad exacta, dos empresas y dos rutas por dominio, rechazo de rutas ambiguas, cabeceras contradictorias, sesiones y API administrativa. |
| D2 y D3 | Caso de uso de sitio en `modules/campanas/application`, lectura y comprobación en `modules/campanas/outbound` | Comparación de archivos aprobados y en edición. Apertura firmada de la misma campaña con la versión todavía vigente. |
| D6 | Lista cerrada del ZIP en `modules/campanas/outbound/src/paquete.rs`, dominio y respuestas públicas | Activos completos y firma de contenido, rutas por código, 404 uniformes y caché inmutable solo en las rutas versionadas publicadas. |
| D7 | Despacho de la ruta de registro hacia el receptor de `captacion` y medición pública ya existente | Consentimiento, prueba sin lead, parcial, completo, repetición y comprobación de la campaña de destino. |

## Constitución, impacto y turnos

La dirección se habilita únicamente en la configuración de bucle local. La asignación proviene del par guardado por campañas y la marca del producto se comprueba a través del puerto existente de ventas. Se mantiene el aislamiento por fila y la consulta pública por código. El servidor web solo resuelve métodos, direcciones y respuestas. Las decisiones de acceso quedan en el caso de uso. El control de integridad usa las dependencias del dominio de campañas. Se reutilizan la verificación de la marca de ensayo del paso 6, la auditoría y los límites del receptor.

No hay tablas, migraciones, paquetes ni permisos nuevos. Se preservan los contratos de la API y el modo de subida/importación. La pieza de sitio genera el ZIP y controla el navegador. La pieza de dominio sirve el contenido, prueba la separación entre empresas y acredita la apertura. Se coordina la integración de los archivos compartidos con las piezas 033 a 037. La comprobación final incluye revisión por otro modelo y verificación independiente.

[Decisiones y fuentes](research.md) · [Datos](data-model.md) · [Contrato HTTP con el kit](contracts/http.md) · [Pruebas](quickstart.md)
