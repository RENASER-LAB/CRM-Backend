# 002 · CI y calidad del suministro

**Pedido por:** el dueño · **Fecha:** 2026-12-15 · **Estado:** aclarada

## Qué y por qué
La sección 6 de `arquitectura.md` exige que el CI corra las verificaciones y bloquee el merge si falla una regla, y
pide `cargo audit` y `cargo deny`. Hasta hoy todo se corría solo en local y esas dos herramientas faltaban.

## Requisitos
1. `cargo audit` revisa `Cargo.lock` contra la base de vulnerabilidades de RustSec; una vulnerabilidad hace fallar.
2. `cargo deny` revisa licencias permitidas, crates prohibidos (los de «Lo que no entra» del stack) y fuentes (solo
   crates.io). Los crates repetidos solo avisan: que fallen lo decide el dueño.
3. `scripts/verificar.sh` corre los dos; si no están instalados, falla (antes solo avisaba).
4. Un flujo de GitHub Actions corre `scripts/verificar.sh` completo (con PostgreSQL 18 en Docker) en cada PR y en cada
   push a `main`. Sus acciones van fijadas por versión y con permisos mínimos (solo lectura).
5. La regla de que nadie fusione con el CI en rojo la activa el dueño en GitHub (protección de la rama `main`).
6. Herramientas del arnés completas en este proyecto: spec-kit inicializado (`.specify/`, skills `speckit-*`) con una
   constitución hecha solo de las reglas ya aprobadas, y los pasos especificar, aclarar, planear y dividir del perfil
   apuntando a esas skills. El grafo de graphify se construye con `scripts/grafo-al-dia.sh`.

## Criterios de éxito
1. `scripts/verificar.sh` en 0 en local, con audit y deny.
2. El CI corre en el PR y sale en verde.
