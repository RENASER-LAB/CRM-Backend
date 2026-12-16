# 004 · Los cinco tipos de prueba

**Pedido por:** el dueño · **Fecha:** 2026-12-15 · **Estado:** aclarada (el dueño decidió los cinco tipos)

## Qué y por qué
El proyecto exige **cinco tipos de prueba**: unitarias, de integración, de aceptación, E2E y de seguridad. Hoy hay
unitarias, de integración y E2E; la aceptación y la seguridad no se distinguen de las demás ni se miden. Esta
funcionalidad le da a cada tipo su definición, su lugar, su comando y su criterio de «terminado», y hace que
`scripts/verificar.sh` falle si a la aceptación o a la seguridad les falta una prueba.

## Los cinco tipos

| Tipo | Qué prueba | Dónde vive | Comando |
|---|---|---|---|
| **Unitaria** | una regla del dominio o un caso de uso, sin base ni red (los puertos son dobles en memoria) | `#[cfg(test)]` en `modules/*/domain/src/` y `shared/`; `modules/*/application/tests/` | `cargo test --workspace --locked` |
| **De integración** | varias piezas juntas: HTTP real contra PostgreSQL 18 de prueba y un Keycloak de mentira; adaptadores contra su servicio | `apps/api/tests/http.rs`, `modules/*/outbound/tests/`, `platform/tests/` | `scripts/verificar.sh` (levanta la base) |
| **De aceptación** | cada escenario de las specs, tal como lo dice la spec | los de las specs 001 y 003, con su id; los hacen las pruebas de integración, de casos de uso y el E2E | `scripts/aceptacion.sh` |
| **E2E** | el servicio de verdad, con PostgreSQL y Keycloak reales, pedidos con `curl` y el registro del servicio | `scripts/e2e.sh` | `scripts/e2e.sh` |
| **De seguridad** | que lo prohibido siga prohibido: sin sesión, token falso, rol sin permiso, empresa ajena, seguridad por fila, inyección SQL, secretos fuera del registro; y las dependencias | las que llevan el comentario `Seguridad:`; `cargo audit` y `cargo deny` para las dependencias | `scripts/verificar.sh` (cuenta las marcadas) |

El escáner OWASP ZAP contra el servicio en marcha lo hace otra funcionalidad, `scripts/seguridad.sh` (rama
`feature/openapi-swagger-zap`); no entra aquí.

## Requisitos
1. Cada escenario de aceptación de las specs 001 y 003 tiene un **id** con la forma `NNN-Rn` (spec 001: sus
   requisitos numerados) o `NNN-Hn-En` (spec 003: historia y escenario). El id va en negritas y entre corchetes al
   inicio del escenario, en la propia spec.
2. Cada prueba que cubre un escenario lo nombra en un comentario `// Aceptación: <id>` (Rust) o `# Aceptación: <id>`
   (bash, en `scripts/e2e.sh`). Una prueba puede nombrar varios ids separados por comas.
3. `scripts/aceptacion.sh` lee los ids de las specs y **falla, listando los que faltan**, si alguno no aparece en
   una prueba. También falla si una prueba nombra un id que ninguna spec define (id viejo o mal escrito). Usa solo
   `bash` y herramientas estándar.
4. Cada prueba de seguridad lleva un comentario `// Seguridad: <qué protege>` (o `# Seguridad:` en el E2E).
5. `scripts/verificar.sh` corre `scripts/aceptacion.sh` y cuenta las pruebas de seguridad marcadas; imprime ambos
   resultados y **falla si faltan ids de aceptación o si las pruebas de seguridad son 0**. Va también en `--rapido`
   porque es barato (solo lee archivos).
6. Hay una prueba de **inyección SQL** en la integración HTTP: un texto como `' OR 1=1 --` en un slug, un nombre y un
   filtro se rechaza (422) o se trata como texto, sin efectos en la base.
7. `AGENTS.md` trae la tabla de los cinco tipos y `arnes.perfil.yaml` hace que el nodo «implementar» exija las
   pruebas de los cinco tipos que correspondan al cambio.
8. `cargo audit` y `cargo deny` cuentan como la seguridad de las dependencias.

## Qué cuenta como «terminado» (para esta funcionalidad)
- `pesado.sh scripts/verificar.sh` en 0, imprimiendo «aceptación: N de N» y «pruebas de seguridad: M» con M mayor que 0.
- `pesado.sh scripts/e2e.sh` en 0.
- `scripts/aceptacion.sh` falla de verdad cuando falta un id: se comprobó quitando una marca y viendo la falla.
- `arnes validar` en 0.

## Qué cuenta como «terminado» (para cada cambio futuro)
- Un escenario nuevo en una spec lleva su id y su prueba en el mismo cambio; si no, `verificar.sh` falla.
- Una regla de seguridad nueva (permiso, aislamiento, entrada no confiable) lleva su prueba marcada `Seguridad:`.
- Las unitarias, de integración y E2E se piden según lo que toque el cambio: dominio y casos de uso → unitarias; ruta,
  base o adaptador → integración; flujo completo de usuario → E2E.

## Decisiones del agente (por confirmar con el dueño)
- La spec 001 no tiene escenarios «Dado/Cuando/Entonces»; sus 18 requisitos hacen de escenarios, con ids `001-R1` a
  `001-R18`.
- Los casos límite de la spec 003 no llevan id (no son escenarios de aceptación); los cubren pruebas de todos modos.
- «Pruebas de seguridad marcadas» se cuentan por comentario (`Seguridad:`), no por nombre de función ni por lugar.
