# 021 · Plan

Cambio chico, sin tablas ni rutas nuevas. Aprobado dentro de lo acordado con el dueño al fusionar #19 y #22.
- `modules/empresas/application/src/use_cases/marcas/{comandos,consultas}.rs`: `puede(MarcasManejar | MarcasVer)`.
- `modules/publicaciones/application/src/use_cases/{pedido,procesar,consultas}.rs`: `puede(PublicacionesPedir |
  PublicacionesVer)`. En `procesar.rs`, el actor reconstruido ya trae los permisos de su membresía (`membresias()` de
  usuarios-api).
- `shared/kernel/src/actor.rs`: se quitan `manejar_marcas` y `pedir_publicaciones` y sus pruebas (aviso previo hecho).
- Pruebas: las dobles de membresía llevan los permisos iniciales de su rol (`usuarios_domain` ya los define); una
  prueba nueva por cada regla con el permiso quitado (403 y negación registrada).
