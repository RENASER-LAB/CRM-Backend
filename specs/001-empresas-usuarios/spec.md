# 001 · Fase 1: empresas y usuarios

**Pedido por:** el dueño · **Fecha:** 2026-12-15 · **Estado:** aclarada

## Qué y por qué
Es el primer código del backend del CRM. El dueño pidió empezar por los dos módulos más simples, que además sostienen a
todos los demás: **empresas** (el CRM es multiempresa) y **usuarios** (quién trabaja en cada empresa y con qué rol).
Pidió que sea **resiliente y mantenible**, siguiendo `arquitectura.md` (hexagonal por módulo, SOLID y buenas prácticas)
y la base aprobada en `docs/bd/`.

## Alcance
Tablas de la base aprobada que entran: `empresas`, `usuarios`, `roles`, `membresias`. Todo lo demás queda fuera.

## Requisitos
Cada requisito es un escenario de aceptación y lleva su id (`001-R<n>`); `scripts/aceptacion.sh` exige una prueba para cada uno.

### Empresas
1. **[001-R1]** Crear una empresa con nombre, slug, RUC opcional y zona horaria (por defecto `America/Lima`). Nace activa.
2. **[001-R2]** Al crearla nacen sus 5 roles base, marcados como del sistema: Gerencia, Marketing, Coordinación de marketing,
   Atención al cliente y Administrador (los del frontend).
3. **[001-R3]** Listar empresas por páginas, con filtro por estado; ver una por su id.
4. **[001-R4]** Editar nombre, RUC y zona horaria. El slug no cambia: es parte de la dirección.
5. **[001-R5]** Suspender y reactivar. **No se borra**: una empresa suspendida conserva todos sus datos.
6. **[001-R6]** El slug y el RUC no se repiten entre empresas.

### Usuarios
7. **[001-R7]** Agregar una persona a una empresa con correo, nombre y rol. Si la persona ya existe (por correo), se reutiliza: una
   persona es una sola aunque trabaje en dos empresas.
8. **[001-R8]** Una persona tiene **una sola membresía por empresa**.
9. **[001-R9]** Listar las personas de una empresa por páginas, con filtro por rol y estado; ver una.
10. **[001-R10]** Cambiar el nombre y el rol de una persona en esa empresa.
11. **[001-R11]** Suspender y reactivar su membresía. No se borra.
12. **[001-R12]** Una empresa no ve ni toca las personas de otra.

### Resiliencia y mantenimiento
13. **[001-R13]** Errores claros y estables: datos inválidos, no existe, ya existe y conflicto de edición, cada uno con su código y
    un mensaje en español. Nunca se exponen detalles internos.
14. **[001-R14]** Dos ediciones simultáneas del mismo registro no se pisan: la segunda recibe «conflicto» y vuelve a leer.
15. **[001-R15]** Reintentar una creación no duplica datos.
16. **[001-R16]** Cada pedido tiene un tiempo máximo y un id que aparece en sus trazas. El pool de la base tiene tope.
17. **[001-R17]** El servicio expone `salud` (está vivo) y `listo` (puede atender, base incluida) y se apaga ordenadamente.
18. **[001-R18]** La estructura respeta `arquitectura.md`: los crates de cada módulo y sus dependencias permitidas.

## Criterios de éxito
1. `scripts/verificar.sh` en 0: formato, clippy sin avisos y todas las pruebas.
2. Pruebas del dominio sin base ni red, de casos de uso con dobles y de integración contra un PostgreSQL de prueba.
   Cada regla con su caso que debe fallar.
3. E2E: pedidos reales a la API local con una base de prueba, recorriendo los 18 requisitos.
4. Revisión del `revisor` y del `verificador` en «ok».

## Aclarado (respuestas del dueño, 2026-12-15)
1. Crates de apoyo aprobados: `serde`, `serde_json`, `uuid`, `time`, `thiserror`, `tracing`, `tracing-subscriber` y
   `tower-http`.
2. Seguridad: el proveedor de login es **Keycloak en Docker** (se suma al stack). Mientras no se apruebe el crate que
   valida sus tokens, el servicio escucha solo en `127.0.0.1` y no se despliega.
3. PostgreSQL 18 en Docker, en un puerto aparte de los otros proyectos.
4. Claves foráneas entre módulos: sí, como se recomendó. Los módulos igual se leen solo por su API.

## Decisiones de diseño (del agente, cambiables)
- Para no crear un ciclo entre módulos, los 5 roles base los crea el módulo de usuarios: nacen solos, sin repetirse,
  la primera vez que se usa la empresa en ese módulo (requisito 2).
- El nombre es de la persona y es uno solo en todas sus empresas: una empresa no lo cambia (ajusta el requisito 10:
  se cambia el rol).
  **Reemplazada por el issue #3 (2026-12-15, decisión del dueño):** cada empresa guarda su propio nombre para la
  persona, en su membresía; una empresa no ve el que puso otra.
- Para el requisito 14 se suma una columna `version` a `empresas`, `usuarios` y `membresias`.
