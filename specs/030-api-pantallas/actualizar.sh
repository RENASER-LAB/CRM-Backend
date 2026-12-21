#!/usr/bin/env bash
# Aceptación 030-R2. Recibe los binarios de 024 B1, 023 y el integrado, compilados con cargo build --locked -p crm-api.
# Arranca en una base nueva por origen y comprueba la actualización y el segundo arranque sin servicios externos.
set -euo pipefail
umask 077
[[ $# == 3 && -x $1 && -x $2 && -x $3 ]] || { echo "Uso: $0 <api-024> <api-023> <api-conjunta>" >&2; exit 2; }
d=$(mktemp -d "$PWD/target/actualizar-030-XXXXXX")
puerto=13760
test -z "$(ss -lntH "sport = :$puerto")"
# Detiene solo el hijo de arrancar. El trap de probar también lo usa cuando falla una comprobación.
detener() {
  if [[ -n ${pid:-} ]]; then
    kill -TERM "$pid" 2>/dev/null || true
    wait "$pid" || return 1
    pid=
  fi
}
# Inicia el binario con las dos cuentas de bd-prueba y el transporte de pruebas local, sin heredar claves.
arrancar() {
  local realm=http://127.0.0.1:18450/realms/crm
  env -i PATH="$PATH" DATABASE_URL="$app" DATABASE_URL_MIGRACIONES="$migraciones" CRM_DIRECCION="127.0.0.1:$puerto" \
    KEYCLOAK_EMISOR="$realm" KEYCLOAK_INTROSPECCION="$realm/protocol/openid-connect/token/introspect" \
    KEYCLOAK_CLIENTE=crm-backend KEYCLOAK_SECRETO=solo-pruebas CRM_SMTP_MODO=local CRM_SMTP_HOST=127.0.0.1 \
    CRM_SMTP_PUERTO=11025 CRM_SMTP_REMITENTE="CRM <crm@renaser.pe>" "$1" >"$d/$origen-$2.log" 2>&1 &
  pid=$!
  for _ in {1..100}; do
    kill -0 "$pid" || { echo "Falló el arranque. Revisar $d/$origen-$2.log"; return 1; }
    curl -sf "http://127.0.0.1:$puerto/listo" -o /dev/null && return 0
    sleep 0.2
  done
  return 1
}
# Solo opera con la cuenta de aplicación de la base desechable iniciada en probar.
consulta() {
  docker exec -i -e PGPASSWORD=solo-pruebas "$bd" psql -h 127.0.0.1 -U crm_app -d crm -X -qAt -v ON_ERROR_STOP=1
}
# Prueba que el catálogo anterior y el rol personalizado no se sustituyen al incorporar los permisos de la otra rama.
probar() (
  local origen=$1 bd="crm-030-$1-$$" app migraciones pid= empresa numero permiso registro
  { read -r app; read -r migraciones; } < <(scripts/bd-prueba.sh levantar "$bd")
  trap 'detener || true; scripts/bd-prueba.sh borrar "$bd"' EXIT
  arrancar "$2" anterior
  detener
  numero=$(consulta <<<"SELECT count(*) FROM usuarios.permisos;")
  [[ "$origen:$numero" == 024:32 || "$origen:$numero" == 023:21 ]]
  empresa=$(consulta <<<"INSERT INTO empresas.empresas (nombre,slug) VALUES ('Ensayo','ensayo-030') RETURNING id;")
  [[ $empresa =~ ^[0-9a-f-]{36}$ ]]
  permiso=campanas:ver
  if [[ $origen == 023 ]]; then permiso=publicaciones:aprobar; fi
  consulta <<SQL
SET app.empresa_id = '$empresa';
INSERT INTO usuarios.roles (empresa_id,nombre,es_sistema) VALUES ('$empresa','Personalizado',false);
INSERT INTO usuarios.rol_permisos (empresa_id,rol_id,permiso_codigo)
SELECT empresa_id,id,'$permiso' FROM usuarios.roles WHERE empresa_id='$empresa' AND nombre='Personalizado';
SQL
  for etapa in integrado reinicio; do
    arrancar "$3" "$etapa"
    for ruta in eventos campanas publicaciones; do
      test "$(curl -sS -o /dev/null -w '%{http_code}' "http://127.0.0.1:$puerto/v1/empresas/$empresa/$ruta")" = 401
    done
    registro=$(consulta <<SQL
SET app.empresa_id = '$empresa';
SELECT (SELECT count(*) FROM usuarios.permisos), string_agg(p.permiso_codigo, ','),
       to_regclass('campanas.campanas') IS NOT NULL, to_regclass('publicaciones.publicacion_destinos') IS NOT NULL
FROM usuarios.roles r JOIN usuarios.rol_permisos p ON r.empresa_id=p.empresa_id AND r.id=p.rol_id
WHERE r.empresa_id='$empresa' AND r.nombre='Personalizado';
SQL
)
    test "$registro" = "35|$permiso|t|t"
    detener
    echo "$origen $etapa · $numero a 35 permisos · rol personalizado intacto · tres respuestas 401"
  done
)
probar 024 "$1" "$3"
probar 023 "$2" "$3"
