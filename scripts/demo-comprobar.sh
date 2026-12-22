#!/usr/bin/env bash
# Comprueba que cada parte de la demo LOCAL funcione de verdad, no solo que responda: publica una pieza, genera una landing, invita a una
# persona, abre la página de pago y monta dos videos. Corre con la demo levantada (scripts/demo.sh). Sale con 0 solo si todo pasa.
# Deja rastros en la demo; para empezar de cero: scripts/demo.sh limpio.
set -uo pipefail
cd "$(dirname "$0")/.."
API=http://127.0.0.1:3700 REALM=http://127.0.0.1:18450/realms/crm MAILPIT=http://127.0.0.1:18470 FALLAS=0
source scripts/datos-demo-partes.sh
curl -sf "$API/listo" -o /dev/null || { echo "la demo no está levantada: scripts/demo.sh" >&2; exit 1; }
ROSA=$(token rosa)
[[ -n $ROSA ]] || { echo "no se pudo entrar como rosa: espera 30 s (el código ya se usó) y repite" >&2; exit 1; }
EMP=$(curl -s -H "authorization: Bearer $ROSA" "$API/v1/yo" | jq -r '.membresias[0].empresa_id // .empresas[0].id // empty')
MARCA_NOMBRE="Escuela Renaser"

# revisar QUÉ CONDICIÓN → ✔ si la condición es «true»; si no, ✘ con lo último que respondió la API.
revisar() {
  if [[ $2 == true ]]; then echo "  ✔ $1"; else echo "  ✘ $1 (estado $EST: $(cut -c1-220 <<<"$RES"))"; FALLAS=$((FALLAS+1)); fi
}
# es FILTRO → «true» si el filtro de jq se cumple sobre la última respuesta.
es() { jq -r "($1) == true" <<<"$RES" 2>/dev/null || echo false; }
# hasta SEGUNDOS RUTA FILTRO → vuelve a pedir la ruta hasta que el filtro se cumpla o se acabe el tiempo.
hasta() {
  local i
  for ((i = 0; i < $1; i++)); do rosa GET "$2"; [[ $(es "$3") == true ]] && return 0; sleep 1; done
  return 0
}

echo "Demo: cada parte, usada de verdad"
rosa GET /marcas; ESCUELA=$(jq -r --arg n "$MARCA_NOMBRE" '(if type == "array" then . else .datos end)[] | select(.nombre == $n) | .id' <<<"$RES")

hasta 20 '/documentos?limite=50' '[.datos[] | select(.estado == "listo")] | length >= 2'
revisar "documentos: los dos textos tienen sus vectores" "$(es '[.datos[] | select(.estado == "listo")] | length >= 2')"

rosa GET /canales; IG=$(jq -r '[(if type == "array" then . else .datos end)[] | select(.id_externo == "demo-instagram") | .id][0] // empty' <<<"$RES")
hasta 60 '/publicaciones?estado=por_aprobar&limite=50' '[.datos[] | select(.formato == "imagen")] | length >= 1'
PIEZA=$(jq -r '[.datos[] | select(.formato == "imagen") | .id][0] // empty' <<<"$RES")
rosa PUT "/publicaciones/$PIEZA/destinos" "{\"destinos\":[{\"canal_id\":\"$IG\",\"ubicacion\":\"feed\"}]}"
rosa POST "/publicaciones/$PIEZA/aprobar" "{\"programada_para\":\"$(date -u -d '+3 seconds' +%Y-%m-%dT%H:%M:%SZ)\"}"
hasta 40 "/publicaciones/$PIEZA/salida" '.destinos | length == 1 and all(.estado == "publicada")'
revisar "publicaciones: la imagen del agente se aprueba y sale en el Instagram simulado" "$(es '.destinos | length == 1 and all(.estado == "publicada")')"

rosa GET /pagos/por-revisar
revisar "ventas: hay una captura de Yape por revisar" "$(es '.pagos | length >= 1')"
rosa GET "/marcas/$ESCUELA/cobros"
revisar "cobros: la Escuela tiene su Yape y su cuenta" "$(es '(.medios | length) == 2')"
rosa GET /eventos; EVENTO=$(jq -r '[(if type == "array" then . else (.datos // .eventos) end)[] | select(.nombre == "Taller de precios") | .producto_id][0] // empty' <<<"$RES")
rosa GET "/eventos/$EVENTO/inscripciones"; PEDIDO_MARCO=$(jq -r '[.inscripciones[] | select(.contacto.nombre == "Marco Ríos") | .pedido_id][0] // empty' <<<"$RES")
rosa POST "/pedidos/$PEDIDO_MARCO/enlaces" '{"tipo":"total","enviado":true}'; CODIGO=$(campo .url); CODIGO=${CODIGO##*/}
RES=$(curl -s -w '\n%{http_code}' "$API/v1/pagar/$CODIGO"); EST=${RES##*$'\n'}; RES=${RES%$'\n'*}
revisar "página de pago: se abre sin sesión, con el monto y el Yape" "$(es '.estado == "por_pagar" and .por_pagar_centimos == 28000 and .yape.celular == "900000009"')"

rosa GET '/campanas?limite=50'; CAMPANA=$(jq -r '[.datos[] | select(.nombre == "Taller de precios") | .id][0] // empty' <<<"$RES")
rosa GET "/marcas/$ESCUELA/recursos"; PONENTE=$(jq -r '[(if type == "array" then . else .datos end)[] | select(.tipo == "ponente") | .id][0] // empty' <<<"$RES")
rosa POST "/campanas/$CAMPANA/generaciones" "{\"ponentes\":[\"$PONENTE\"],\"clave\":\"$(cat /proc/sys/kernel/random/uuid)\"}"
TRABAJO=$(campo .id); hasta 60 "/campanas/$CAMPANA/generaciones/$TRABAJO" '.estado | IN("terminado", "fallido", "cancelado")'
revisar "campañas: la IA simulada genera la landing" "$(es '.etapa == "listo"')"
rosa GET /plantillas
revisar "campañas: su plantilla de confirmación está aprobada" "$(es '[.[] | select(.nombre == "confirmacion" and .estado_meta == "aprobada")] | length == 1')"
rosa GET /anuncios/cuentas; CUENTA=$(jq -r '[(if type == "array" then . else .datos end)[] | select(.nombre == "Cuenta de la demo") | .id][0] // empty' <<<"$RES")
rosa GET "/anuncios/cuentas/$CUENTA/pixeles"
revisar "campañas: la cuenta de anuncios lee sus píxeles del Meta simulado" "$(es '.datos | length >= 1')"

CORREO="demo-$RANDOM$RANDOM@ejemplo.pe"
rosa GET /roles; ROL=$(jq -r '.[] | select(.nombre == "Marketing") | .id' <<<"$RES")
rosa POST /invitaciones "{\"correo\":\"$CORREO\",\"nombre\":\"Persona invitada\",\"rol_id\":\"$ROL\",\"acceso\":\"contrasena\"}"
INVITADA=$EST; LLEGO=0
for _ in $(seq 1 30); do
  LLEGO=$(curl -s -G --data-urlencode "query=to:$CORREO" "$MAILPIT/api/v1/search" | jq -r '.messages_count // 0'); [[ $LLEGO -ge 1 ]] && break; sleep 1
done
revisar "invitaciones: se invita a una persona y su correo llega a Mailpit" "$([[ $INVITADA == 201 && $LLEGO -ge 1 ]] && echo true || echo false)"

rosa GET '/studios/materiales?limite=50'; MATERIAL=$(jq -r '[(if type == "array" then . else .datos end)[] | select(.ruta == "taller.mp4") | .id][0] // empty' <<<"$RES")
for S in 15 60; do
  rosa POST /studios/producciones "{\"marca_id\":\"$ESCUELA\",\"modo\":\"reels\",\"formato\":\"vertical\",\"orden\":\"Un reel de $S segundos\",\"duracion_ms\":${S}000,\"material_ids\":[\"$MATERIAL\"]}"
  VIDEO=$(campo .id); hasta 120 "/studios/producciones/$VIDEO" '.estado | IN("revision", "fallida")'
  revisar "Studios: un video de $S s llega a revisión" "$(es '.estado == "revision"')"
done
echo; [[ $FALLAS -eq 0 ]] && echo "✔ la demo funciona completa" || echo "✘ $FALLAS partes de la demo fallan"
exit "$((FALLAS > 0))"
