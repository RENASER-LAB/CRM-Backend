# Ensayo de Meta en la API única

Plan B3 aprobado por Ricardo en el artefacto del 18 de diciembre. Complementa el [plan 024](../024-campanas-landings-leads/plan.md) §§8, 10 y 16. Se respetan la constitución y las fronteras de módulos. No se modifica la arquitectura, el frontend ni el conjunto de bibliotecas aprobadas.

- R1. GET y POST públicos en `/webhooks/meta`. El adaptador de entrada valida el reto y autentica los bytes originales. La cola de avisos de webhooks conserva la unicidad por proveedor e identificador. El procesador de captación consulta las API de campañas y seguimiento. GET autenticado en `anuncios/avisos` para los errores de la empresa. Probar el rechazo antes de persistir, concurrencia, recuperación, retención y aislamiento.
- R2. Lecturas de anuncios y comprobación de campañas por contratos públicos. Reserva breve por Pixel, E/S sin transacción abierta, histórico por hora con seguridad por fila. Consultar y actualizar desde las rutas autenticadas de la empresa. Probar concurrencia y ventanas temporales.
- R3. El procesador de captación usa la cola existente y un destino obtenido por contrato. Los identificadores sobreviven a los reintentos. El simulador comprueba los cuerpos sin guardar secretos. Probar errores transitorios, datos reducidos al terminar y eventos excluidos.
- R4. En plataforma se reutiliza el cliente acotado de salida para GET y POST. Solo se permite configurar un puerto de simulación sobre la dirección de bucle local. En apps/api se componen las rutas y los trabajadores con apagado supervisado. Se amplía OpenAPI y el E2E aislado con un proveedor de prueba. Los comandos de aceptación son `scripts/verificar.sh --rapido`, `scripts/verificar.sh`, `scripts/e2e.sh` y Maestro Web con el CRM local. El arnés registra cada salida y se revisan las trazas.

## Fuentes técnicas

[Reqwest 0.12.28](https://docs.rs/reqwest/0.12.28/reqwest/struct.ClientBuilder.html), archivos instalados de esa versión en async_impl/client.rs, request.rs y response.rs. [Tokio](https://docs.rs/tokio/1.54.2/tokio/sync/watch/index.html), [SQLx](https://docs.rs/sqlx/0.9.1/sqlx/), [PostgreSQL 18](https://www.postgresql.org/docs/18/sql-select.html), [Axum](https://docs.rs/axum/0.8.9/axum/). Contratos de ensayo basados en [avisos](https://developers.facebook.com/docs/graph-api/webhooks/getting-started/), [formularios](https://developers.facebook.com/docs/marketing-api/guides/lead-ads/retrieving/), [SDK de conversiones](https://github.com/facebook/facebook-python-business-sdk/tree/main/facebook_business/adobjects/serverside) y [estadísticas del Pixel](https://developers.facebook.com/docs/marketing-api/reference/ads-pixel/stats/). El cliente real y su configuración de producción están fuera del alcance.

## Precisiones del ensayo tras la revisión del 19 de diciembre

Para A63, el adaptador de conversaciones resuelve la pareja de empresa y canal después de autenticar la firma. La función del dueño de las tablas usa un permiso de lectura limitado al canal conectado, identificado por red e id externo. El rol de la aplicación no recibe una política nueva sobre los canales. La resolución no comparte la marca ni los datos de contacto.

Para A79 solo cuenta la declaración del formulario de Meta sin archivo. El cuestionario o el formulario de una página web no autorizan el ingreso de un lead de anuncios. Para R4 la actualización manual del Pixel con el simulador apagado devuelve 503 antes de poder reservar o escribir.

## Control de dependencias de las pruebas de B3

Incidente I-001. Al cambiar un manifiesto de B3 o mover una prueba entre módulos, ejecutar en la comprobación selectiva `~/.config/renaser-e2e/herramientas/pesado.sh cargo test --locked -p architecture-tests`. El paquete completo contrasta las dependencias de desarrollo además de las de producción. Si se necesita construir conjuntamente las aplicaciones de captación y webhooks, mantener la prueba en `apps/api/tests`, donde se compone el servicio. Luego ejecutar la verificación completa del arnés.

## Presupuesto de consultas de B3

Incidente I-002. Cuando se modifique la atribución, la lectura del Pixel o la declaración de una campaña, la comprobación selectiva incluirá `cargo test --locked -p crm-api --test sentencias` con `EXIGIR_BD=1`, PostgreSQL 18 efímero y el turno de `pesado.sh`. Conservar los topes del registro de prueba, parcial y completo y del guardado de landing. Si una ruta se excede, revisar las consultas duplicadas antes de repetir la suite.
