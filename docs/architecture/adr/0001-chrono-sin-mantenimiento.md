# ADR 0001 · Aceptar `chrono` sin mantenimiento mientras lo use `oauth2`

**Estado:** aceptado por el dueño el 2026-12-15 · **Aviso:** [RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543)

## Contexto
El login con Keycloak (spec 003) valida cada token por introspección con `oauth2` 5.0. `oauth2` usa `chrono` para
las fechas de la respuesta (`exp`, `iat`, `nbf`), y RustSec marcó `chrono` como «sin mantenimiento» (aviso
informativo, sin versión corregida). No es una vulnerabilidad. `cargo audit --deny warnings` lo frena igual.

Antes se probó `openidconnect` 4.1: trae además `rsa` 0.9, con la vulnerabilidad RUSTSEC-2023-0071. El dueño eligió
cambiarlo por `oauth2` 5.0, del mismo autor, que es lo que hace la introspección. `chrono` sigue con cualquiera de los
dos.

## Decisión
Ignorar solo RUSTSEC-2026-0543 en `.cargo/audit.toml` y, cuando la rama tenga el `deny.toml` del PR #2, también ahí,
con este ADR como motivo. Ninguna otra
advertencia de `chrono` se ignora: si sale una vulnerabilidad real, `cargo audit` y `cargo deny` vuelven a frenar.

## Consecuencias
- `chrono` solo entra por `oauth2` (`cargo tree -i chrono`); el código del CRM usa `time`.
- Revisar en cada versión nueva de `oauth2`: si deja `chrono`, se borra esta excepción.
