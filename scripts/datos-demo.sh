#!/usr/bin/env bash
# Datos para probar el CRM en LOCAL (nunca en producción): con el backend y Keycloak corriendo, crea la empresa
# «Renaser» con una persona por rol (rosa, juan, ana, luis y mia), dos marcas, dos contactos, dos oportunidades en el
# kanban de Ana y datos de cada parte del CRM (scripts/datos-demo-partes.sh), por la API real.
# Se puede repetir: si la empresa o las personas ya existen, las deja como están.
#
#   scripts/datos-demo.sh [URL_API] [URL_REALM]
#     por defecto http://127.0.0.1:3700 y http://127.0.0.1:18450/realms/crm
set -euo pipefail
cd "$(dirname "$0")/.."
command -v jq >/dev/null || { echo "falta jq" >&2; exit 1; }
API=${1:-http://127.0.0.1:3700}
REALM=${2:-http://127.0.0.1:18450/realms/crm}
[[ $API =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?$ ]] || { echo "solo contra la API local" >&2; exit 1; }

# Token de admin-plataforma con el cliente de pruebas (contraseña + segundo factor de prueba).
TOKEN=$(curl -s -d grant_type=password -d client_id=crm-pruebas -d username=plataforma -d password=solo-pruebas \
  -d "totp=$(scripts/codigo-otp.sh)" "$REALM/protocol/openid-connect/token" | jq -r '.access_token // empty')
[[ -n $TOKEN ]] || { echo "no se pudo entrar como plataforma (¿Keycloak corriendo? ¿se usó ya este código? reintenta en 30 s)" >&2; exit 1; }
api() { curl -s -H "authorization: Bearer $TOKEN" -H 'content-type: application/json' "$@"; }

# La empresa: se crea, o se busca por su slug si ya existía.
EMP=$(api -X POST "$API/v1/empresas" -d '{"nombre":"Renaser","slug":"renaser"}' | jq -r '.id // empty')
[[ -n $EMP ]] || EMP=$(api "$API/v1/empresas?limite=100" | jq -r '.datos[] | select(.slug=="renaser") | .id')
[[ -n $EMP ]] || { echo "no se pudo crear ni encontrar la empresa «renaser»" >&2; exit 1; }
ROLES=$(api "$API/v1/empresas/$EMP/roles")
rol() { jq -r --arg n "$1" '.[] | select(.nombre==$n) | .id' <<<"$ROLES"; }

# agregar CORREO NOMBRE ROL: 201 si es nueva; 409 si ya estaba (se deja igual).
agregar() {
  local estado
  estado=$(api -o /dev/null -w '%{http_code}' -X POST "$API/v1/empresas/$EMP/usuarios" \
    -d "$(jq -n --arg c "$1" --arg n "$2" --arg r "$(rol "$3")" '{correo:$c, nombre:$n, rol_id:$r}')")
  case $estado in 201) echo "  ✔ $1 agregada como $3";; 409) echo "  · $1 ya estaba";; *) echo "  ✘ $1: estado $estado" >&2; exit 1;; esac
}
echo "Empresa Renaser: $EMP"
agregar rosa@renaser.pe "Rosa Quispe" Administrador
agregar juan@renaser.pe "Juan Pérez" Gerencia
agregar ana@renaser.pe "Ana Salas" "Atención al cliente"
agregar luis@renaser.pe "Luis Paredes" "Coordinación de marketing"
agregar mia@renaser.pe "Mia Torres" Marketing

# crear RUTA CUERPO CAMPO → crea con un POST como admin-plataforma; si ya existía (409) no hace nada. Imprime el campo
# pedido de la respuesta (vacío si ya existía).
crear() { api -X POST "$API$1" -d "$2" | jq -r --arg c "$3" '.[$c] // empty'; }

# Marcas: si ya existían, se buscan por su nombre.
marca() {
  local id
  id=$(crear "/v1/empresas/$EMP/marcas" "$2" id)
  [[ -n $id ]] || id=$(api "$API/v1/empresas/$EMP/marcas" | jq -r --arg n "$1" '(if type=="array" then . else .datos end)[] | select(.nombre==$n) | .id')
  echo "$id"
}
ESCUELA=$(marca "Escuela Renaser" '{"nombre":"Escuela Renaser","nombre_corto":"Escuela","color":"#c8102e","hashtag":"#EscuelaRenaser"}')
CONSULTING=$(marca "Renaser Consulting" '{"nombre":"Renaser Consulting","nombre_corto":"Consulting","color":"#1a3c6e","hashtag":"#RenaserConsulting"}')
echo "  ✔ marcas: Escuela Renaser ($ESCUELA) y Renaser Consulting ($CONSULTING)"

# Contactos de ejemplo (teléfonos de prueba, no reales).
crear "/v1/empresas/$EMP/contactos" '{"nombre":"Lucía Paredes","telefono":"+51 900 000 101","correo":"lucia@ejemplo.pe"}' id >/dev/null
crear "/v1/empresas/$EMP/contactos" '{"nombre":"Marco Ríos","telefono":"+51 900 000 102"}' id >/dev/null
echo "  ✔ contactos: Lucía Paredes y Marco Ríos"

# Oportunidades en el kanban de Ana (las crea ella, así queda de asesora): una en Escuela y otra en Consulting.
ANA=$(curl -s -d grant_type=password -d client_id=crm-pruebas -d username=ana -d password=solo-pruebas \
  -d "totp=$(scripts/codigo-otp.sh)" "$REALM/protocol/openid-connect/token" | jq -r '.access_token // empty')
if [[ -n $ANA ]]; then
  como_ana() { curl -s -o /dev/null -w '%{http_code}' -H "authorization: Bearer $ANA" -H 'content-type: application/json' "$@"; }
  for cuerpo in "{\"telefono\":\"+51 900 000 101\",\"marca_id\":\"$ESCUELA\",\"origen\":\"landing\"}" \
                "{\"telefono\":\"+51 900 000 102\",\"marca_id\":\"$CONSULTING\",\"origen\":\"landing\"}"; do
    como_ana -X POST "$API/v1/empresas/$EMP/seguimiento/oportunidades" -d "$cuerpo" >/dev/null
  done
  echo "  ✔ oportunidades de Ana en el kanban (si ya estaban abiertas, quedan igual)"
else
  echo "  · no se pudo entrar como ana (¿el realm se importó antes de que existiera? ver scripts/demo.sh): sin oportunidades" >&2
fi
# Chats: un número de WhatsApp de la Escuela con Ana de responsable, una plantilla aprobada (D12) y un chat de un contacto que
# espera a una persona. No hay ruta HTTP para que un contacto escriba (lo hará la conexión con WhatsApp): el chat se abre con el
# ejecutable de ejemplo `recibir_mensaje`, que corre el mismo caso de uso contra la base local (solo 127.0.0.1).
BD_DEMO=${DATABASE_URL:-postgres://crm_app:solo-desarrollo@127.0.0.1:15450/crm}
[[ $BD_DEMO =~ @(127\.0\.0\.1|localhost)[:/] ]] || { echo "solo contra la base local" >&2; exit 1; }
ANA_ID=$(api "$API/v1/empresas/$EMP/usuarios?limite=100" | jq -r '(if type=="array" then . else .datos end)[] | select(.correo=="ana@renaser.pe") | .usuario_id')
LINEA=$(crear "/v1/empresas/$EMP/lineas" "{\"nombre\":\"Escuela\",\"telefono\":\"+51900000900\",\"marca_id\":\"$ESCUELA\",\"responsable_id\":\"$ANA_ID\",\"usos\":[\"ventas\"]}" id)
[[ -n $LINEA ]] || LINEA=$(api "$API/v1/empresas/$EMP/lineas" | jq -r '(if type=="array" then . else .datos end)[] | select(.telefono=="+51900000900") | .id')
if [[ -n $LINEA ]]; then
  PLANT=$(crear "/v1/empresas/$EMP/plantillas" "{\"linea_id\":\"$LINEA\",\"nombre\":\"seguimiento\",\"idioma\":\"es\",\"categoria\":\"utilidad\",\"cuerpo\":\"Hola, ¿sigues interesada en el curso?\"}" id)
  [[ -n $PLANT ]] && api -o /dev/null -X PATCH "$API/v1/empresas/$EMP/plantillas/$PLANT" -d '{"version":1,"estado_meta":"aprobada"}'
  crear "/v1/empresas/$EMP/respuestas-rapidas" '{"titulo":"Gracias","texto":"¡Gracias por escribirnos! En un momento te atiendo."}' id >/dev/null
  # demo.sh ya dejó compilado el ejecutable: compilar aquí se saltaría la cola de la máquina (issue #129).
  RECIBIR=(target/debug/examples/recibir_mensaje)
  [[ -x ${RECIBIR[0]} ]] || RECIBIR=(cargo run -q --locked -p crm-api --example recibir_mensaje --)
  if env DATABASE_URL="$BD_DEMO" "${RECIBIR[@]}" \
      "$EMP" "$LINEA" +51900000103 wamid.demo.1 "Hola, quiero informes del curso de marzo" >/dev/null; then
    echo "  ✔ chats: número Escuela (Ana responsable), plantilla aprobada y un chat esperando persona"
  else
    echo "  · no se pudo abrir el chat de ejemplo (¿la base local está en $BD_DEMO?)" >&2
  fi
else
  echo "  · no se pudo crear el número de WhatsApp de ejemplo" >&2
fi
# Lo demás: IA, documentos, publicaciones, ventas, campañas y Studios.
source scripts/datos-demo-partes.sh
INCOMPLETO=0; cargar_partes || INCOMPLETO=1
echo "Listo. Personas: rosa, juan, ana, luis y mia (clave «solo-pruebas»; segundo factor: scripts/codigo-otp.sh)."
exit "$INCOMPLETO"
