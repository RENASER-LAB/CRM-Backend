# E2E de aprobar y publicar (spec 023). No se corre solo: `scripts/e2e.sh` lo carga con `source` y llama a `probar_aprobar_publicar`
# con el servicio ya arrancado en modo `CRM_PUBLICAR_MODO=simulado` y con las fallas provocadas de `FALLAS_DE_PUBLICAR` (abajo). Usa
# lo que define e2e.sh y lo que dejó scripts/e2e/agente.sh: $API, $LOG (la empresa de Rosa, Administradora), $AJENA, Rosa y Beto de filtro_marca.sh
# (Atención al cliente), $MARCA_A, las publicaciones por aprobar que produjo el agente, `pedir_como`, `esperar`, `comprobar`,
# `pedir_id` y `sql_empresa`.
#
# Qué prueba, contra el servicio real y SIN red real (el simulador vive dentro del proceso; nunca se llama a Meta ni a TikTok):
#   - Rosa fija destinos (Instagram, Facebook y TikTok), devuelve una pieza con nota y aprueba otra con hora;
#   - el trabajador la publica a su hora en el simulador: los tres destinos quedan `publicada` con su `id_externo`, TikTok con el
#     aviso de la bandeja, y las métricas del día existen;
#   - una cuenta con falla provocada termina `fallida` con su razón y aparece en «lo que no salió»;
#   - otra con resultado incierto pasa por `sin_confirmar` y la verificación la deja `publicada`;
#   - repetir la aprobación con el mismo `x-request-id` no repite nada y cada destino se entregó una sola vez;
#   - 401 sin sesión, 403 para Atención al cliente y 404 para otra empresa.

# Las cuentas con fallas provocadas en el simulador (su `id_externo`): e2e.sh las pasa al servicio en CRM_PUBLICAR_FALLAS_SIMULADAS.
CUENTA_FALLA="e2e-ig-falla"
CUENTA_INCIERTA="e2e-fb-incierta"
FALLAS_DE_PUBLICAR="{\"$CUENTA_FALLA\": {\"tipo\": \"rechazar\", \"veces\": 100}, \"$CUENTA_INCIERTA\": {\"tipo\": \"incierta\", \"salio\": true}}"

# canal_e2e PLATAFORMA ID_EXTERNO → crea un canal de la marca A como Rosa y deja su id en $CANAL.
canal_e2e() {
  pedir_como "$ROSA" POST "/v1/empresas/$LOG/canales" \
    "{\"plataforma\":\"$1\",\"nombre\":\"E2E $1 $2\",\"id_externo\":\"$2\",\"marca_id\":\"$MARCA_A\"}"
  esperar "canal $1 ($2)" 201
  CANAL=$(jq -r .id <<<"$CUERPO")
}

# hora_en SEGUNDOS → la hora en UTC dentro de SEGUNDOS, en RFC 3339.
hora_en() { date -u -d "@$(( $(date +%s) + $1 ))" +%Y-%m-%dT%H:%M:%SZ; }

# salida_de PUBLICACIÓN → deja en $CUERPO la salida de la publicación (como Rosa).
salida_de() { pedir_como "$ROSA" GET "/v1/empresas/$LOG/publicaciones/$1/salida"; }

# esperar_destinos PUBLICACIÓN FILTRO_JQ SEGUNDOS → espera, con tope, a que el filtro sobre la salida dé «true». Sale en 1 si no.
esperar_destinos() {
  local hasta=$(( $(date +%s) + $3 ))
  while (( $(date +%s) < hasta )); do
    salida_de "$1"
    [[ $(jq -r "$2" <<<"$CUERPO") == true ]] && return 0
    sleep 1
  done
  return 1
}

# Recibe las sesiones de Rosa y Beto de la prueba de marcas. Ana ya está suspendida en este punto.
probar_aprobar_publicar() {
  local ROSA=$1 BETO=$2 CANAL
  echo "Aprobar y publicar (spec 023, simulador local)"
  pedir_como "$ROSA" GET "/v1/empresas/$LOG/publicaciones?estado=por_aprobar&limite=50"
  local piezas; mapfile -t piezas < <(jq -r --arg m "$MARCA_A" '.datos[] | select(.marca == $m) | .id' <<<"$CUERPO")
  comprobar "el agente dejó al menos cuatro piezas por aprobar de la marca A" true "$([[ ${#piezas[@]} -ge 4 ]] && echo true || echo false)"
  (( ${#piezas[@]} >= 4 )) || return 1
  local P1=${piezas[0]:-} P2=${piezas[1]:-} P3=${piezas[2]:-} P4=${piezas[3]:-}
  canal_e2e instagram "e2e-ig-ok"; local IG=$CANAL
  canal_e2e facebook "e2e-fb-ok"; local FB=$CANAL
  canal_e2e tiktok "e2e-tt-ok"; local TT=$CANAL
  canal_e2e instagram "$CUENTA_FALLA"; local IG_FALLA=$CANAL
  canal_e2e facebook "$CUENTA_INCIERTA"; local FB_INCIERTA=$CANAL
  local ruta="/v1/empresas/$LOG/publicaciones"

  # Seguridad: 023-R8 — sin sesión 401, Atención al cliente 403, otra empresa 404.
  pedir_como "" PUT "$ruta/$P1/destinos" '{"destinos":[]}'; esperar "fijar destinos sin sesión (401)" 401
  pedir_como "$BETO" PUT "$ruta/$P1/destinos" "{\"destinos\":[{\"canal_id\":\"$IG\",\"ubicacion\":\"feed\"}]}"
  esperar "Atención al cliente no programa (403)" 403 .error.codigo sin_permiso
  pedir_como "$ROSA" POST "/v1/empresas/$AJENA/publicaciones/$P1/aprobar" '{}'; esperar "la pieza por otra empresa (404)" 404

  # Aceptación: 023-R10, 023-R2 — Rosa fija las tres redes y aprueba con hora.
  pedir_como "$ROSA" PUT "$ruta/$P1/destinos" "{\"destinos\":[{\"canal_id\":\"$IG\",\"ubicacion\":\"feed\"},{\"canal_id\":\"$FB\",\"ubicacion\":\"feed\"},{\"canal_id\":\"$TT\",\"ubicacion\":\"feed\"}],\"programada_para\":\"$(hora_en 3)\"}"
  esperar "Rosa fija Instagram, Facebook y TikTok" 200 '.destinos | length' 3
  # Aceptación: 023-R3 — devolver otra pieza: sin nota es 422; con nota queda con cambios.
  pedir_como "$ROSA" POST "$ruta/$P2/devolver" '{"nota":"  "}'; esperar "devolver sin nota (422)" 422 .error.campo nota
  pedir_como "$ROSA" POST "$ruta/$P2/devolver" '{"nota":"Cambia la foto de portada"}'
  esperar "devolver con nota la deja con cambios" 200 .estado con_cambios
  local ID_APROBAR="e2e-aprobar-$RANDOM$RANDOM" hora_salida
  hora_salida=$(hora_en 5)
  pedir_id "$ROSA" "$ID_APROBAR" "$ruta/$P1/aprobar" "{\"programada_para\":\"$hora_salida\"}"
  esperar "Rosa aprueba con hora" 200 .estado aprobada
  # Aceptación: 023-R15 — el mismo pedido otra vez no aprueba de nuevo.
  pedir_id "$ROSA" "$ID_APROBAR" "$ruta/$P1/aprobar" "{\"programada_para\":\"$hora_salida\"}"
  esperar "repetir la aprobación con el mismo x-request-id responde igual" 200 .estado aprobada
  comprobar "una sola revisión de la pieza aprobada" 1 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM publicaciones.publicacion_revisiones WHERE publicacion_id = '$P1';")"

  # Aceptación: 023-R11, 023-R13 — a su hora sale en el simulador; TikTok va a la bandeja.
  if esperar_destinos "$P1" '.destinos | length == 3 and all(.estado == "publicada")' 60; then
    echo "  ✔ los tres destinos quedan publicados en el simulador"
  else
    echo "  ✘ los destinos no se publicaron: $CUERPO"; FALLAS=$((FALLAS+1))
  fi
  comprobar "cada uno con su id del simulador" true "$(jq '[.destinos[] | .id_externo | startswith("sim-")] | all' <<<"$CUERPO")"
  comprobar "TikTok queda en la bandeja del creador" true "$(jq '[.destinos[] | select(.detalle != null) | .detalle | contains("bandeja de TikTok")] | any' <<<"$CUERPO")"
  local DESTINO_IG; DESTINO_IG=$(jq -r --arg c "$IG" '.destinos[] | select(.canal_id == $c) | .id' <<<"$CUERPO")
  # Aceptación: 023-R15 — cada destino se entregó una sola vez a la red.
  comprobar "una sola entrega por destino" 3 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM publicaciones.destino_intentos i JOIN publicaciones.publicacion_destinos d ON d.empresa_id = i.empresa_id AND d.id = i.destino_id WHERE d.publicacion_id = '$P1';")"

  # Aceptación: 023-R19 — las métricas del día.
  local medidas=0
  for _ in $(seq 1 30); do
    pedir_como "$ROSA" GET "$ruta/destinos/$DESTINO_IG/metricas"
    medidas=$(jq '.datos | length' <<<"$CUERPO"); [[ $medidas -ge 1 ]] && break; sleep 1
  done
  comprobar "las métricas del día existen" 1 "$medidas"

  # Aceptación: 023-R16 — una cuenta con falla provocada termina fallida con su razón.
  pedir_como "$ROSA" PUT "$ruta/$P3/destinos" "{\"destinos\":[{\"canal_id\":\"$IG_FALLA\",\"ubicacion\":\"feed\"}]}"
  esperar "destino en la cuenta que falla" 200
  pedir_como "$ROSA" POST "$ruta/$P3/aprobar" '{}'; esperar "se aprueba" 200 .estado aprobada
  if esperar_destinos "$P3" '.destinos[0].estado == "fallida"' 60; then echo "  ✔ la salida falla"; else echo "  ✘ no falló: $CUERPO"; FALLAS=$((FALLAS+1)); fi
  comprobar "con su razón legible" "La red rechazó la publicación (falla simulada)." "$(jq -r '.destinos[0].error' <<<"$CUERPO")"
  pedir_como "$ROSA" GET "$ruta/no-salieron"
  esperar "aparece en lo que no salió" 200 "[.datos[] | .publicacion_id == \"$P3\"] | any" true

  # Aceptación: 023-R16 — un resultado incierto se verifica y queda publicado.
  pedir_como "$ROSA" PUT "$ruta/$P4/destinos" "{\"destinos\":[{\"canal_id\":\"$FB_INCIERTA\",\"ubicacion\":\"feed\"}]}"
  esperar "destino en la cuenta incierta" 200
  pedir_como "$ROSA" POST "$ruta/$P4/aprobar" '{}'; esperar "se aprueba" 200 .estado aprobada
  if esperar_destinos "$P4" '.destinos[0].estado == "publicada"' 90; then
    echo "  ✔ lo incierto se verificó y quedó publicado"
  else
    echo "  ✘ lo incierto no se confirmó: $CUERPO"; FALLAS=$((FALLAS+1))
  fi
  comprobar "pasó por sin_confirmar (queda en la auditoría)" true "$( [[ $(sql_empresa "$LOG" <<<"SELECT count(*) FROM publicaciones.auditoria WHERE accion = 'publicar' AND cambios->'despues'->>'estado' = 'sin_confirmar';") -ge 1 ]] && echo true || echo false)"

  # Aceptación: 023-R20 — el calendario de la semana trae lo publicado.
  pedir_como "$ROSA" GET "$ruta/calendario?desde=$(hora_en -86400)&hasta=$(hora_en 86400)"
  esperar "el calendario trae las salidas del día" 200 "[.datos[] | .publicacion_id == \"$P1\"] | any" true
  # Seguridad: 023-R21 — ningún intento guarda un token ni el texto completo.
  comprobar "los intentos no guardan textos ni tokens" 0 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM publicaciones.destino_intentos WHERE solicitud ? 'texto' OR solicitud::text ~* '(token|secret)';")"
}
