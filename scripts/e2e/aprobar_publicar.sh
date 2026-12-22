# E2E de aprobar y publicar (spec 023). No se corre solo: `scripts/e2e.sh` lo carga con `source` y llama a `probar_aprobar_publicar`
# con el servicio ya arrancado en modo `CRM_PUBLICAR_MODO=simulado` y con las fallas provocadas de `FALLAS_DE_PUBLICAR` (abajo). Usa
# lo que define e2e.sh y lo que dejó scripts/e2e/agente.sh: $API, $LOG (la empresa de Rosa, Administradora), $AJENA, Rosa y Beto de filtro_marca.sh
# (Atención al cliente), $MARCA_A, las publicaciones por aprobar que produjo el agente, `pedir_como`, `esperar`, `comprobar`,
# `pedir_id` y `sql_empresa`.
#
# Qué prueba, contra el servicio real y SIN red real (el simulador vive dentro del proceso; nunca se llama a Meta ni a TikTok):
#   - Rosa fija destinos (Instagram, Facebook y TikTok), devuelve una pieza con nota y Coordinación aprueba otra con hora;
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

# Pide una imagen con el tope de TikTok (5 hashtags, también válidos en Instagram y Facebook).
# Guarda el id de la publicación terminada para que probar_aprobar_publicar use esa pieza aunque cambie el orden de la bandeja.
preparar_imagen_para_tres_redes() {
  local token=$1 ruta="/v1/empresas/$LOG/publicaciones" trabajo
  pedir_id "$token" e2e-tres-redes "$ruta/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"imagen\",\"plataforma\":\"tiktok\",\"tema\":\"Cómo explicar el precio de una asesoría\"}"
  esperar "Rosa pide al agente una imagen para las tres redes" 202 'has("trabajo")' true
  trabajo=$(jq -er .trabajo <<<"$CUERPO")
  for _ in $(seq 1 30); do
    pedir_como "$token" GET "$ruta/pedidos/$trabajo"
    jq -e '.estado == "en_cola" or .estado == "en_curso"' <<<"$CUERPO" >/dev/null || break
    sleep 1
  done
  esperar "el agente completó el pedido para las tres redes" 200 .estado terminado
  IMAGEN_TRES_REDES=$(jq -er .publicacion <<<"$CUERPO")
  pedir_como "$token" GET "$ruta/$IMAGEN_TRES_REDES"
  esperar "la imagen está por aprobar" 200 '.estado + " " + .formato' "por_aprobar imagen"
  comprobar "la imagen tiene archivo y los cinco hashtags de TikTok" "1 #EscuelaRenaser 5" "$(datos_de_la_publicacion)"
}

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

# Recibe las sesiones de Administración, Atención y Coordinación. Ana ya está suspendida en este punto.
probar_aprobar_publicar() {
  local ROSA=$1 BETO=$2 COORDINACION=$3 CANAL
  echo "Aprobar y publicar (spec 023, simulador local)"
  local ruta="/v1/empresas/$LOG/publicaciones" P1=$IMAGEN_TRES_REDES P2 P3 P4
  P2=$(publicacion_de "$T_FLYER_IA")
  P3=$(publicacion_de "$T_POST")
  P4=$(publicacion_de "$T_CARRUSEL")
  pedir_como "$ROSA" GET "$ruta?estado=por_aprobar&limite=50"
  esperar "las cuatro piezas del agente están por aprobar en la marca A" 200 \
    "[.datos[] | select(.marca == \"$MARCA_A\") | .id | select(. == \"$P1\" or . == \"$P2\" or . == \"$P3\" or . == \"$P4\")] | unique | length" 4
  canal_e2e instagram "e2e-ig-ok"; local IG=$CANAL
  canal_e2e facebook "e2e-fb-ok"; local FB=$CANAL
  canal_e2e tiktok "e2e-tt-ok"; local TT=$CANAL
  canal_e2e instagram "$CUENTA_FALLA"; local IG_FALLA=$CANAL
  canal_e2e facebook "$CUENTA_INCIERTA"; local FB_INCIERTA=$CANAL

  # Seguridad: 023-R8 — sin sesión 401, Atención al cliente 403, otra empresa 404.
  pedir_como "" PUT "$ruta/$P1/destinos" '{"destinos":[]}'; esperar "fijar destinos sin sesión (401)" 401
  pedir_como "$BETO" PUT "$ruta/$P1/destinos" "{\"destinos\":[{\"canal_id\":\"$IG\",\"ubicacion\":\"feed\"}]}"
  esperar "Atención al cliente no programa (403)" 403 .error.codigo sin_permiso
  pedir_como "$ROSA" POST "/v1/empresas/$AJENA/publicaciones/$P1/aprobar" '{}'; esperar "la pieza por otra empresa (404)" 404

  # Lo que usa la pantalla para aprobar: en qué cuentas puede salir y cómo se ve la imagen.
  pedir_como "$COORDINACION" GET "$ruta/cuentas"
  esperar "Coordinación ve la cuenta de TikTok y que solo admite feed" 200 \
    ".cuentas[] | select(.id == \"$TT\") | [.conectada, .ubicaciones] | tostring" '[true,["feed"]]'
  pedir_como "$BETO" GET "$ruta/cuentas"; esperar "Atención al cliente no ve las cuentas (403)" 403 .error.codigo sin_permiso
  comprobar "la imagen de la lámina llega como imagen" "200 image/png nosniff" \
    "$(curl -s -o target/e2e/lamina -w '%{http_code} %{content_type} %header{x-content-type-options}' -H "authorization: Bearer $COORDINACION" "$API$ruta/$P1/laminas/1/imagen")"
  comprobar "la imagen no llega vacía" si "$([[ -s target/e2e/lamina ]] && echo si || echo no)"
  pedir_como "" GET "$ruta/$P1/laminas/1/imagen"; esperar "la imagen sin sesión (401)" 401

  # Aceptación: 023-R5 — el flyer de Instagram trae cinco hashtags y en Facebook admite tres.
  pedir_como "$ROSA" PUT "$ruta/$P2/destinos" "{\"destinos\":[{\"canal_id\":\"$FB\",\"ubicacion\":\"feed\"}]}"
  esperar "Rosa elige Facebook para el flyer" 200 '.destinos | length' 1
  pedir_como "$ROSA" POST "$ruta/$P2/aprobar" '{}'
  esperar "el flyer excede el tope de Facebook (422)" 422 '[.error.codigo, .error.mensaje] | join(" ")' \
    "no_puede_salir Pasa de 3 hashtags en facebook."
  salida_de "$P2"
  esperar "el rechazo conserva el flyer sin revisiones ni intentos" 200 \
    '.estado == "por_aprobar" and .revisiones == [] and .destinos[0].intentos == 0' true

  # Aceptación: 023-R10, 023-R2 — Rosa fija las tres redes y Coordinación aprueba con hora.
  pedir_como "$ROSA" PUT "$ruta/$P1/destinos" "{\"destinos\":[{\"canal_id\":\"$IG\",\"ubicacion\":\"feed\"},{\"canal_id\":\"$FB\",\"ubicacion\":\"feed\"},{\"canal_id\":\"$TT\",\"ubicacion\":\"feed\"}],\"programada_para\":\"$(hora_en 3)\"}"
  esperar "Rosa fija Instagram, Facebook y TikTok" 200 '.destinos | length' 3
  # Aceptación: 023-R1 — Coordinación abrió la pieza antes de que sumaran TikTok: no aprueba lo que no vio.
  local VISTOS; VISTOS=$(jq -c '[.destinos[] | select(.estado == "programada") | {id, programada_para}]' <<<"$CUERPO")
  pedir_como "$COORDINACION" POST "$ruta/$P1/aprobar" "{\"vistos\":$(jq -c '.[:2]' <<<"$VISTOS")}"
  esperar "aprobar sin haber visto una cuenta (409)" 409 .error.codigo destinos_cambiados
  # Aceptación: 023-R3 — devolver otra pieza: sin nota es 422; con nota queda con cambios.
  pedir_como "$ROSA" POST "$ruta/$P2/devolver" '{"nota":"  "}'; esperar "devolver sin nota (422)" 422 .error.campo nota
  pedir_como "$ROSA" POST "$ruta/$P2/devolver" '{"nota":"Cambia la foto de portada"}'
  esperar "devolver con nota la deja con cambios" 200 .estado con_cambios
  salida_de "$P2"
  esperar "la devolución cancela el destino de Facebook" 200 '.destinos[0].estado' cancelada
  local ID_APROBAR="e2e-aprobar-$RANDOM$RANDOM" hora_salida
  hora_salida=$(hora_en 5)
  pedir_id "$COORDINACION" "$ID_APROBAR" "$ruta/$P1/aprobar" "{\"programada_para\":\"$hora_salida\",\"vistos\":$VISTOS}"
  esperar "Coordinación aprueba con hora lo que vio" 200 .estado aprobada
  # Aceptación: 023-R15 — el mismo pedido otra vez no aprueba de nuevo.
  pedir_id "$COORDINACION" "$ID_APROBAR" "$ruta/$P1/aprobar" "{\"programada_para\":\"$hora_salida\",\"vistos\":$VISTOS}"
  esperar "repetir la aprobación con el mismo x-request-id responde igual" 200 .estado aprobada
  comprobar "una sola revisión de la pieza aprobada" 1 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM publicaciones.publicacion_revisiones WHERE publicacion_id = '$P1';")"

  # Aceptación: 023-R11, 023-R13 — a su hora sale en el simulador; TikTok va a la bandeja.
  if esperar_destinos "$P1" '.destinos | length == 3 and all(.estado == "publicada")' 60; then
    echo "  ✔ los tres destinos quedan publicados en el simulador"
  else
    echo "  ✘ los destinos no se publicaron: $CUERPO"; FALLAS=$((FALLAS+1))
  fi
  comprobar "cada uno con su id del simulador" true "$(jq '[.destinos[] | (.id_externo // "") | startswith("sim-")] | all' <<<"$CUERPO")"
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
  esperar "el calendario trae las tres salidas publicadas" 200 \
    "[.datos[] | select(.publicacion_id == \"$P1\" and .estado == \"publicada\") | .canal_id] | sort" \
    "$(jq -nr --arg ig "$IG" --arg fb "$FB" --arg tt "$TT" '[$ig, $fb, $tt] | sort')"
  # Seguridad: 023-R21 — ningún intento guarda un token ni el texto completo.
  comprobar "los intentos no guardan textos ni tokens" 0 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM publicaciones.destino_intentos WHERE solicitud ? 'texto' OR solicitud::text ~* '(token|secret)';")"
}
