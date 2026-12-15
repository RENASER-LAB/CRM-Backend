# Tareas: Menos viajes a la base de datos

Responsable: agente implementador (una sola persona; las migraciones las escribe solo ella en esta ronda). Cada
tarea termina con su commit.

- [x] T1 Prueba `sentencias.rs` con el «antes» como tope, y `spec.md` con la medida.
- [x] T2 Roles base solo al pedir roles y en una transacción (puerto `RolesEmpresa::roles_de`).
- [x] T3 `membresias_de` en un solo viaje (función SQL, migración 0004 de usuarios).
- [x] T4 Usuarios: `suspender`, `activar`, `cambiar_rol` y `agregar` con una sentencia menos por escritura.
- [x] T5 Empresas: `crear`, `editar`, `suspender` y `activar` con menos viajes.
- [x] T6 Tabla «después» y decisiones por confirmar en `spec.md`; `scripts/verificar.sh` y `scripts/e2e.sh` en 0.
