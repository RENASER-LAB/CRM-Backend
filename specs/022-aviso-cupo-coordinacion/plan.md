# 022 · Plan

- `apps/api/src/avisos.rs` (o un archivo nuevo junto a él, siguiendo su patrón): un adaptador `AvisoACoordinacion` que
  implementa `publicaciones_application::ports::outbound::AvisarCoordinacion`. Pide el nombre de la empresa
  (`empresas_api::ConsultaEmpresas`) y los miembros con `miembros_con_rol(empresa, "Coordinación de marketing")`, y
  encola un `Aviso::IaSinCupo` por persona con `notificaciones_api::EncolarAviso`. Si algo falla, solo deja una traza con
  ids.
- `apps/api/src/agente.rs`: cambia `AvisoPorTraza` por el adaptador nuevo. `AvisoPorTraza` se queda para las pruebas
  que no lo necesitan, o se quita si queda sin uso.
- Pruebas: el adaptador con dobles (dos de Coordinación → dos avisos; nadie → solo traza; falla de la cola → solo
  traza) e integración con PostgreSQL (la cola de notificaciones recibe el envío y repetir no duplica).
- E2E: si el bloque de correos de `e2e.sh` ya revisa Mailpit, se suma un caso. Si no, queda anotado como sin probar en
  el E2E.
