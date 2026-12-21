# Usar una misma empresa en las 23 pantallas

La rama local `feature/api-pantallas-23` incorpora la publicación de la 023 (`7d78ad7`) sobre eventos y campañas de la 020 y la 024 B1 (`87f3487`). Se concilian migraciones, permisos, rutas y trabajadores para usar un solo proceso. Los proveedores se mantienen simulados en las pruebas. El cambio no incorpora dependencias nuevas ni modifica las reglas de negocio.

## Entrega al dueño

Ricardo aprobó el [plan](plan.md) para la rama de prueba. La base de campañas sigue local hasta que el dueño integre [fase 5](https://github.com/RENASER-LAB/CRM-Backend/pull/73). Al preparar la propuesta remota, contrastar la base con los PR [102](https://github.com/RENASER-LAB/CRM-Backend/pull/102), [107](https://github.com/RENASER-LAB/CRM-Backend/pull/107) y [108](https://github.com/RENASER-LAB/CRM-Backend/pull/108) para evitar aplicar dos veces las mismas correcciones. Volver a verificar si cambia la base.

## Pruebas del 18 de diciembre de 2026

Se verificó el código `6e1cab1` con el arnés, PostgreSQL 18 y las cuentas de prueba. Los cambios posteriores guardan los guiones ya ejecutados y la evidencia documental.

| Comprobación | Resultado | Comprobante en este árbol |
|---|---|---|
| `scripts/verificar.sh --rapido` | 0 | `target/control/rapido.rc` |
| `scripts/verificar.sh` | 0. Pasaron 2.019 pruebas y 40 repeticiones de concurrencia. | `target/control/verificar.log:10596` y `target/control/verificar.json` |
| [030-R1] `scripts/e2e.sh` | 0. Pasaron 627 comprobaciones con eventos, pagos, cambios de rol, aprobación y campañas. | `target/control/e2e.log:595-735` y `target/control/e2e.json` |
| [030-R2] `specs/030-api-pantallas/actualizar.sh <api-024> <api-023> <api-conjunta>` | 0. Dos esquemas pasaron de 32 y 21 permisos a 35. El rol personalizado se conservó al reiniciar ambos. Se rechazaron 12 pedidos sin sesión. | `target/control/actualizar.log:1-4` |
| `npm run verificar` | 0 en las 11 ramas y en el conjunto web `0bf29cc` con Keycloak. Pasaron las 207 pruebas del conjunto. | Comprobantes de los arneses en `frontend/` del ZIP local. |
| `npm run e2e` | 0. Los 147 controles de demo pasaron en Brave en otra compilación del mismo código. | `frontend/demo.rc` del ZIP. |
| [Siete guiones de Maestro Web](maestro/README.md) | 0 en cada uno. Se recorrieron las 8 pantallas parciales y las 15 de demo usando la misma URL de API y cinco usuarios. | Guiones, capturas y salidas en `maestro/` del ZIP. |
| Chromium con Playwright | 23 pantallas en cuatro anchos, 92 mediciones sin desborde. Las seis lecturas restringidas de canales se explican en pantalla. | `anchos/` y `acciones/` del ZIP. |

El informe y el archivo de prueba se guardan en `.arnes/evidencia/pantallas-23/index.html` y `.arnes/evidencia/pantallas-23/CRM-pruebas.zip`. Los enlaces de cada pantalla apuntan a los borradores privados del frontend. La respuesta de chat se guardó una sola vez y quedó en cola. También se comprobó la persistencia de una interacción, la edición de un borrador y el registro de una cuenta de Instagram de ensayo en Chromium. Maestro leyó la cuenta en una sesión nueva después de navegar por Usuarios.

## Revisión y límites

- No hubo pánicos ni errores nuevos en 37.590 líneas del servicio. Las once líneas de correo rechazado corresponden al escaneo de prueba previsto por `scripts/e2e.sh:712-713`. En `target/seguridad/informe.json` constan una alerta baja por el tipo de contenido de `medicion.js` y otra informativa por respuestas 4xx. No hubo alertas medias ni altas.
- Se probó la generación desde Rust sin ejecutar n8n, con proveedores locales. La entrega en cuentas reales, los cobros, los envíos de WhatsApp y las llamadas a proveedores externos no forman parte de esta comprobación.
- F30 acredita el uso de la misma API. La atribución por pieza, la descarga autorizada de láminas, el generador de landings, el resto de la 024 y una consola web de plataforma requieren alcance aparte. Las decisiones y pendientes de las demás specs se mantienen.
