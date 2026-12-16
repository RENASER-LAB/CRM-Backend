# Spec 027 · Plan técnico

Sin crates nuevos (solo `serde_json`, `time`, `uuid`, `sqlx`, `thiserror`, ya aprobados). Manda `arquitectura.md` (ARCH-01 a ARCH-08, §8).

## contactos
- **Migración `0004_aceptacion_de_landing.sql`:** `consentimientos.version_texto`, `texto` e `ip` (`inet`), todos nulos para lo anterior; juntos o
  ninguno. Sin permisos nuevos (solo se agregan filas).
- **`contactos-api`:** `RegistrarAceptacionDeLanding` (firma en la spec). **`contactos-domain`:** `AceptacionDeLanding::validar`.
  **`contactos-application`:** el servicio implementa el trait con el puerto de salida `GuardarAceptacionDeLanding`.
  **`contactos-outbound`:** una transacción: bloquea la fila del contacto, mira el último consentimiento `promociones/whatsapp` (una baja es
  `Retirado`; el mismo texto, versión e IP ya registrados no se repiten), agrega la fila con versión, texto e IP, rellena el nombre si estaba vacío, suma el correo si es libre y anota
  `aceptar_desde_landing` (sin datos personales).

## seguimiento
- **Migración `0006_lead_de_landing.sql`:** `leads.calificado`, `leads.puntaje` y `leads.marca_id` (con `marca_id` y el `lead_id` de la oportunidad,
  `buscar_registrado` encuentra la oportunidad de un registro repetido, también si ese registro reusó una abierta).
- **`seguimiento-api`:** `RegistrarDesdeLanding` y sus tipos (firma en la spec). Agrega `uuid` y usa `std::net::IpAddr`.
- **`seguimiento-domain`:** `registro.rs` (valida y arma `NuevoRegistro`: textos, respuestas, un valor por línea) e `interes.rs` (reglas puras).
- **`seguimiento-application`:** puerto `ContactosDeLanding` (adaptado sobre `contactos-api`), `GuardarLeadDeLanding` (buscar por `id_externo` y
  registrar), `EncolarInteres`; el servicio de comandos implementa `RegistrarDesdeLanding`. Orden: validar → empresa activa → ya registrado
  (devuelve lo mismo) → contacto → aceptación (`Retirado` = `Suprimido`) → guardar.
- **`seguimiento-outbound`:** `registrar` en una transacción (lead con `ON CONFLICT DO NOTHING` por `(empresa, origen, id_externo)`, respuestas,
  oportunidad con `ON CONFLICT` sobre el índice parcial de la 0004 o la abierta existente, historial, cadencia, auditoría `sistema`). Si pierde la
  carrera del lead, devuelve el ya guardado con `nuevo = false`.
- **`apps/api`:** solo si hace falta para que el servicio compile con el nuevo trait de contactos (el tipo `ContactosDeSeguimiento` ya lo cubre).

## Pruebas
Unitarias (dominio de los dos módulos), de aplicación con dobles en memoria, de integración en `apps/api/tests/registro_landing.rs` con
PostgreSQL y los servicios reales (aceptación 027-A#, concurrencia, otra empresa, privilegios, auditoría), de seguridad marcadas y demostradas
fallando, y E2E: el servicio real arranca con el nuevo cableado y `scripts/e2e.sh` pasa; el E2E por HTTP del registro es de la spec 024.
