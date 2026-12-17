# Spec 027 · Plan técnico

Sin crates nuevos (solo `serde_json`, `time`, `uuid`, `sqlx`, `thiserror`, ya aprobados). Manda `arquitectura.md` (ARCH-01 a ARCH-08, §8).

## kernel (compartido)
- `FinalidadConsentimiento`, `CanalConsentimiento` y `CoberturaConsentimiento`, con los valores de `contactos.consentimientos`: los usan `contactos-api` y
  `seguimiento-api`, que no pueden depender una de la otra. `contactos-domain` los re-exporta como `Finalidad` y `Canal`.

## contactos
- **Migración `0004_aceptacion_de_landing.sql`:** `consentimientos.version_texto`, `texto` e `ip` (`inet`), todos nulos para lo anterior; juntos o
  ninguno. Sin permisos nuevos (solo se agregan filas).
- **`contactos-api`:** `RegistrarAceptacionDeLanding` (firma en la spec): recibe el teléfono, busca o crea el contacto y registra la aceptación en UNA transacción.
  **`contactos-domain`:** `AceptacionValida::validar` (con `cubre`: no vacío, sin repetidas).
  **`contactos-application`:** el servicio implementa el trait con el puerto de salida `GuardarAceptacionDeLanding`.
  **`contactos-outbound`:** una transacción: `buscar_o_crear_en` (la misma lógica de «buscar o crear por teléfono»), `contacto_esperado` (otro contacto: no queda nada),
  candado de la fila del contacto (`bloquear_contacto`, el mismo de la baja o alta manual), una fila por cobertura en una sentencia (la misma prueba ya vigente de una
  cobertura no se repite; una baja anterior no se toca), rellena el nombre si estaba vacío, suma el correo si es libre y anota `aceptar_desde_landing` (sin datos personales).

## seguimiento
- **Migración `0006_lead_de_landing.sql`:** `leads.calificado`, `leads.puntaje`, `leads.marca_id` y `leads.completado_en` (nula = incompleto; `DEFAULT now()`: lo que no dice nada nace
  completo), más `GRANT UPDATE` solo de `completado_en`, `calificado` y `puntaje` en `leads` y de `respuesta` en `lead_respuestas`.
- **`seguimiento-api`:** `RegistrarDesdeLanding`, `ResultadoRegistro` y sus tipos (firma en la spec).
- **`seguimiento-domain`:** `registro.rs` (valida y arma `NuevoLead`: textos, respuestas, un valor por línea, `completo`; el tope de entrada y el de valores se miran antes de recorrer).
- **`seguimiento-application`:** puertos `AceptarEnContactos` (adaptado sobre `contactos-api`), `ConsultaMarca` y `GuardarLeadDeLanding` (buscar por `id_externo`, registrar y
  completar). Orden: validar → empresa activa → marca de la empresa → ¿ya registrado? (completar, `SinCambios` o `IdExternoDeOtroRegistro`) → contacto y aceptación (una transacción de
  contactos) → guardar el lead; si otro pedido a la vez lo guardó primero, vuelve a mirar.
- **`seguimiento-outbound`:** `registrar` en una transacción (lead con `ON CONFLICT DO NOTHING` por `(empresa, origen, id_externo)`, respuestas, oportunidad con `ON CONFLICT` sobre el
  índice parcial de la 0004 o la abierta existente, historial, cadencia, auditoría `sistema`) y `completar` (el `UPDATE ... WHERE completado_en IS NULL` lo gana un solo pedido; las
  respuestas con `ON CONFLICT DO UPDATE`; auditoría `completar_desde_landing`). `EmpresasYMarcasPorApi` responde por las marcas con `empresas-api`.
- **`apps/api`:** el cableado de las marcas en `servicios_de_seguimiento` y el alias del servicio de comandos.

## Pruebas
Unitarias (dominio de los dos módulos), de aplicación con dobles en memoria, de integración en `apps/api/tests/registro_landing.rs` con
PostgreSQL y los servicios reales (aceptación 027-A#, concurrencia, otra empresa, privilegios, auditoría, lead incompleto), de seguridad marcadas y demostradas
fallando, y E2E: el servicio real arranca con el nuevo cableado y `scripts/e2e.sh` pasa; el E2E por HTTP del registro es de la spec 024.
