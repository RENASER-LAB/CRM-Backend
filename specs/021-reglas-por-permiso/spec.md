# 021 · Marcas y publicaciones por permiso

**Pedido por:** el dueño (acordado con la sesión «crm backend»: «cuando #19 y #22 estén en main, manejar_marcas y
pedir_publicaciones pasan a `puede(...)` en un PR aparte») · **Fecha:** 2026-12-16 · **Estado:** aclarada (sin reglas nuevas)

## Qué y por qué
La fase 2 (#19) trajo permisos ajustables por el Administrador (`kernel::Permiso`, `Actor::puede`). Las reglas
provisorias de la spec 012 (`Actor::manejar_marcas` y `Actor::pedir_publicaciones`) miraban el nombre del rol. Ahora usan
el permiso, así el Administrador las puede ajustar. El comportamiento inicial no cambia: el reparto ya está en los
permisos iniciales de los roles base (#19).

## Requisitos
1. **[021-R1]** Crear, editar, archivar y activar marcas usan `actor.puede(empresa, Permiso::MarcasManejar, activa)`; listar y ver
   marcas usan `Permiso::MarcasVer` (los 5 roles base lo tienen de inicio).
2. **[021-R2]** Pedir publicaciones usa `Permiso::PublicacionesPedir`, y ver o listar publicaciones y el estado de un pedido usan
   `Permiso::PublicacionesVer`. El trabajador vuelve a comprobar `PublicacionesPedir` de quien pidió.
3. Se quitan `Actor::manejar_marcas` y `Actor::pedir_publicaciones` del kernel, sin dejar duplicados (lo comprueba el compilador: no lleva id de aceptación).
4. **[021-R4]** Las negaciones siguen pasando por `Acceso::registrar`, y lo ajeno sigue siendo 404.

## Cambio de comportamiento (anotado)
Listar y ver marcas pasa a pedir `MarcasVer`. En los permisos iniciales los 5 roles lo tienen, así que hoy nadie pierde
acceso. Pero si un Administrador se lo quita a un rol, ese rol deja de ver las marcas y, con ellas, los filtros por marca.
Es lo esperable de permisos ajustables (fase 2); lo señaló la sesión «crm backend».

## Criterios de éxito
1. `scripts/verificar.sh` en 0: las pruebas existentes de marcas y publicaciones pasan con los permisos iniciales, y una
   prueba nueva demuestra que, si el Administrador le quita el permiso a Marketing, Marketing ya no puede pedir.
2. `scripts/e2e.sh` en 0.
3. Revisión con otro modelo y verificador independiente en «ok».
