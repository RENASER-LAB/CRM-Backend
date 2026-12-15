# Constitución de crm-backend

## Principios

### I. Arquitectura hexagonal por módulo
El backend es un monolito modular en un workspace de Cargo, con arquitectura hexagonal por módulo de negocio (cinco
crates por módulo: api, domain, application, inbound, outbound). Las dependencias apuntan al núcleo: el dominio no
conoce HTTP, base de datos, runtime ni proveedores de IA. Los módulos solo se comunican por contratos públicos. Rigen
las reglas ARCH-01 a ARCH-08 y SOLID de `.claude/rules/arquitectura.md`, que escribe el dueño.

### II. Stack cerrado
Rust + Axum + Tokio + Tower; Rig + RAG + RMCP; PostgreSQL 18 + SQLx + pgvector; OIDC con Keycloak + RBAC + ABAC.
Solo se usan los crates aprobados en `.claude/rules/stack-tecnologico.md`. Nada se cambia, se sustituye ni se suma sin
aprobación del dueño.

### III. No inventar
Antes de escribir código se busca primero en la documentación oficial del stack, en la versión fijada en
`Cargo.lock`. Ninguna API se escribe de memoria. No se agregan crates nuevos ni se crean librerías propias sin
aprobación (`.claude/rules/no-inventar.md`).

### IV. Multiempresa y seguridad
Identidad verificada, RBAC y autorización por empresa; se niega por defecto; consultas parametrizadas; secretos fuera
del código; auditoría y mínimo privilegio en PostgreSQL (`arquitectura.md`, sección 5). La app se conecta con un
usuario que no es superusuario (`AGENTS.md`). Nunca se prueba en producción (`AGENTS.md`).

### V. Calidad verificable (NO NEGOCIABLE)
«Terminado» es `scripts/verificar.sh` en 0 (formato, `cargo check --locked`, clippy sin avisos, pruebas unitarias,
de casos de uso, de integración contra PostgreSQL 18 y de arquitectura, `cargo audit` y `cargo deny`) y
`scripts/e2e.sh` en 0 (`AGENTS.md` y sección 6 de `arquitectura.md`). Antes de verificar, otro modelo distinto del
que implementó revisa el cambio (roles de `AGENTS.md`).

### VI. Trabajo trazable
Cada funcionalidad nueva es una feature con su rama y su PR. Cada bug es primero un issue, y el PR que lo arregla
explica qué pasó y cómo se arregló, y lo cierra. Cada función terminada va en su propio commit a nombre del dueño. Cada
función lleva un comentario breve que dice cómo funciona y con cuáles se relaciona (`.claude/rules/comentarios.md`).
Solo el dueño aprueba y fusiona.

## Restricciones

Todo lo del backend vive en esta carpeta (`AGENTS.md`) y sigue la estructura de `arquitectura.md`.

## Flujo de trabajo

Cada tarea se lleva por el grafo del arnés (`arnes iniciar`, `arnes paso`, `arnes correr`): especificar, aclarar,
planear, dividir, implementar, revisar, verificar, E2E, registros, PR, aprobación del dueño, fusión y cierre. Las
dudas de negocio se preguntan al dueño con la opción recomendada primero; no se inventan.

## Gobernanza

Esta constitución solo resume reglas que ya están en `AGENTS.md` y `.claude/rules/`; si chocan, mandan ellas. Los
cambios los decide el dueño. Cada plan (`speckit-plan`) y cada revisión comprueban que el cambio cumple estos
principios.

**Versión**: 1.0.0 | **Ratificada**: 2026-12-15 | **Última enmienda**: 2026-12-15
