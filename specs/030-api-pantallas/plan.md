# Un solo servidor para las 23 pantallas

Plan aprobado por Ricardo el 18 de diciembre de 2026. Aplicar en la rama aislada feature/api-pantallas-23 los cambios de publicación de la spec 023 (7d78ad7) sobre la base de eventos y campañas (87f3487 con código 5899d55). Los cambios de CORS y Chats son comunes. No fusionar las ramas de origen.

## Contrato y datos

Conservar las rutas, datos y permisos descritos en las specs 020, 023 y 024 B1 y en docs/api/openapi.json. El mismo proceso reúne las rutas de ventas, eventos, campañas, revisión, programación y métricas de publicaciones. Integrar las migraciones originales de integraciones, usuarios y publicaciones sin cambiar sus versiones ni sus sumas. Aplicar por etapas las claves a campañas una vez creadas sus tablas. Mantener las transacciones de empresa y el rol crm_app sin privilegios de dueño.

## Referencias y constitución

Se reutilizan los módulos de las ramas originales, sin bibliotecas externas nuevas ni cambios en la arquitectura. Ver [SQLx 0.9.1 y su Migrator](https://docs.rs/sqlx/0.9.1/sqlx/migrate/struct.Migrator.html), [Router de Axum 0.8.9](https://docs.rs/axum/0.8.9/axum/struct.Router.html) y [Tokio 1.54.2](https://docs.rs/tokio/1.54.2/tokio/). Siguen vigentes separación de puertos, trazas, autorización por empresa y marca, límites de memoria, revisión independiente y pruebas locales de la constitución.

## Orden y comprobación

Comparar los contratos de las dos ramas y conciliar Cargo, permisos, rutas, arranque y pruebas. Revisar por separado con otro modelo. Ejecutar scripts/verificar.sh --rapido, scripts/verificar.sh y scripts/e2e.sh. Probar PostgreSQL limpio y las dos actualizaciones, con un segundo arranque. Verificar el navegador con npm run verificar, npm run e2e y Maestro autenticado contra una única API local. Guardar registros sin credenciales. El dueño revisa el borrador de PR y decide la fusión.
