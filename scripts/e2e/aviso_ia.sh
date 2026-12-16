# E2E del aviso a Coordinación cuando la IA se detiene (spec 022). No se corre solo: `scripts/e2e.sh` lo carga con `source`
# después de scripts/e2e/agente.sh y llama a `probar_aviso_ia`; `limpiar_aviso_ia` lo llama el `trap` de e2e.sh. Usa lo que
# define e2e.sh y agente.sh: $API, $PUERTO, $PID (el servicio principal), $LOG (la empresa con Rosa, Administradora),
# $MARCA_A, $MAILPIT, $TOKEN_PUENTE, $FALSO_RENDER, $FALSO_TEXTO, $REGISTRO, $FALLAS, $ENTORNO_API (el entorno con el que se
# arrancó el servicio), `sesion`, `pedir_como`, `pedir_id`, `esperar`, `comprobar` y `sql_empresa`.
#
# Qué prueba, de punta a punta y sin red externa ni cuota:
#   - un segundo servicio con el mismo entorno, pero con el puente de imágenes en modo SIN-CUPO (servicios_falsos con
#     FALSO_PUENTE_MODO=SIN-CUPO: 429 `image_plan_limit`, igual que el puente real). El servicio principal se congela mientras
#     tanto (SIGSTOP): los dos comparten la base y, si no, su trabajador también tomaría el pedido, con el puente que sí pinta;
#   - una publicación pedida por la API: su trabajo queda detenido («espera_cupo»);
#   - a la persona de Coordinación de marketing le llega el correo de aviso a Mailpit, con el motivo y cuándo vuelve, y una
#     sola vez (el trabajo no se vuelve a tomar hasta pasada la espera);
#   - el registro de ese servicio no tiene ERROR ni pánicos, ni la dirección de la persona, ni el token del puente.

# Con qué dirección y nombre se agrega a la persona de Coordinación, y qué frase lleva el asunto del aviso de la IA.
CORREO_COORDINACION="coordinacion.ia@renaser.pe"
ASUNTO_SIN_CUPO="se quedó sin cupo"

# avisos_de_ia_para DIRECCIÓN → cuántos correos «se quedó sin cupo» tiene Mailpit para esa dirección (el de la invitación a la
# empresa, que también le llega, no cuenta).
avisos_de_ia_para() {
  curl -m 10 -s -G --data-urlencode "query=to:$1" "$MAILPIT/api/v1/search" \
    | jq -r --arg frase "$ASUNTO_SIN_CUPO" '[.messages[]? | select(.Subject | contains($frase))] | length'
}

# esperar_trabajo_detenido TRABAJO SEGUNDOS → espera, con tope de tiempo, a que el trabajo de la cola esté en «espera_cupo»;
# sale en 1 si se acaba el tiempo o si el trabajo quedó fallido.
esperar_trabajo_detenido() {
  local i estado
  for ((i = 0; i < $2; i++)); do
    estado=$(sql_empresa "$LOG" <<<"SELECT estado FROM ia.ia_trabajos WHERE id = '$1';")
    [[ $estado == espera_cupo ]] && return 0
    [[ $estado == fallido ]] && return 1
    sleep 1
  done
  return 1
}

# esperar_aviso_de_ia DIRECCIÓN SEGUNDOS → espera, con tope de tiempo, a que llegue el primer aviso de la IA a esa dirección.
esperar_aviso_de_ia() {
  local i
  for ((i = 0; i < $2; i++)); do
    [[ $(avisos_de_ia_para "$1") -ge 1 ]] && return 0
    sleep 1
  done
  return 1
}

# levantar_servicio_sin_cupo → arranca los servicios falsos con el puente sin cupo y un segundo servicio apuntando a él, con
# el servicio principal congelado. Deja $API_SIN_CUPO, $FALSO_PUENTE_SIN_CUPO y los pids para limpiar_aviso_ia.
levantar_servicio_sin_cupo() {
  local salida=target/e2e/falsos-sin-cupo.salida puerto
  : >"$salida"
  FALSO_PUENTE_TOKEN=$TOKEN_PUENTE FALSO_PUENTE_MODO=SIN-CUPO ./target/debug/examples/servicios_falsos \
    >"$salida" 2>target/e2e/falsos-sin-cupo.log &
  PID_FALSOS_SIN_CUPO=$!
  for _ in $(seq 1 60); do [[ $(grep -c '^[a-z]*=http://127.0.0.1:' "$salida") -ge 3 ]] && break; sleep 0.5; done
  FALSO_PUENTE_SIN_CUPO=$(sed -n 's/^puente=//p' "$salida")
  [[ -n $FALSO_PUENTE_SIN_CUPO ]] || { echo "los servicios falsos sin cupo no levantaron" >&2; cat target/e2e/falsos-sin-cupo.log >&2; return 1; }
  # El principal se congela antes de que arranque el segundo: así ningún pedido de esta sección lo atiende ni lo toma.
  kill -STOP "$PID"; PID_CONGELADO=$PID
  puerto=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
  # La última asignación de `env` gana: el puente es el que no tiene cupo; lo demás (base, Keycloak, correo) es lo mismo.
  env "${ENTORNO_API[@]}" CRM_DIRECCION=127.0.0.1:"$puerto" CRM_PUENTE_CHATGPT_URL="$FALSO_PUENTE_SIN_CUPO" \
    ./target/debug/crm-api >target/e2e/servicio-sin-cupo.log 2>&1 &
  PID_API_SIN_CUPO=$!
  API_SIN_CUPO=http://127.0.0.1:$puerto
  for _ in $(seq 1 60); do curl -m 10 -sf "$API_SIN_CUPO/listo" -o /dev/null && break; sleep 0.5; done
  curl -m 10 -sf "$API_SIN_CUPO/listo" -o /dev/null || { echo "el servicio sin cupo no levantó" >&2; cat target/e2e/servicio-sin-cupo.log >&2; return 1; }
}

# apagar_servicio_sin_cupo → apaga el segundo servicio y sus falsos, y descongela el principal. Comprueba que se apagó
# ordenadamente (Aceptación: 001-R17).
apagar_servicio_sin_cupo() {
  kill -TERM "$PID_API_SIN_CUPO"; wait "$PID_API_SIN_CUPO" 2>/dev/null || true; PID_API_SIN_CUPO=""
  kill -CONT "$PID_CONGELADO"; PID_CONGELADO=""
  kill "$PID_FALSOS_SIN_CUPO" 2>/dev/null; wait "$PID_FALSOS_SIN_CUPO" 2>/dev/null || true; PID_FALSOS_SIN_CUPO=""
  grep -q "crm-backend apagado" target/e2e/servicio-sin-cupo.log \
    && echo "  ✔ el servicio sin cupo se apagó ordenadamente" \
    || { echo "  ✘ el servicio sin cupo no registró el apagado"; FALLAS=$((FALLAS+1)); }
}

# limpiar_aviso_ia → lo que el `trap` de e2e.sh necesita si la corrida se corta a medias: descongelar el servicio principal
# (un SIGTERM no llega a un proceso congelado) y apagar lo que esta sección levantó. Es seguro llamarla en cualquier momento.
limpiar_aviso_ia() {
  [[ -n ${PID_CONGELADO:-} ]] && kill -CONT "$PID_CONGELADO" 2>/dev/null || true
  [[ -n ${PID_API_SIN_CUPO:-} ]] && { kill "$PID_API_SIN_CUPO" 2>/dev/null; wait "$PID_API_SIN_CUPO" 2>/dev/null; } || true
  [[ -n ${PID_FALSOS_SIN_CUPO:-} ]] && { kill "$PID_FALSOS_SIN_CUPO" 2>/dev/null; wait "$PID_FALSOS_SIN_CUPO" 2>/dev/null; } || true
  return 0
}

# probar_aviso_ia → agrega a una persona de Coordinación, pide una publicación con el puente sin cupo y comprueba el trabajo
# detenido, el correo (uno solo) y el registro del servicio.
probar_aviso_ia() {
  echo "Aviso a Coordinación: la IA se queda sin cupo"
  local api_principal=$API rol_id trabajo mensaje resumen texto
  PID_CONGELADO=""; PID_API_SIN_CUPO=""; PID_FALSOS_SIN_CUPO=""
  sesion rosa ROSA3
  levantar_servicio_sin_cupo || { FALLAS=$((FALLAS+1)); limpiar_aviso_ia; return 0; }
  # Todo lo de esta sección va al segundo servicio: si no, el principal congelado no respondería.
  API=$API_SIN_CUPO
  pedir_como "$ROSA3" GET "/v1/empresas/$LOG/roles"
  rol_id=$(jq -r '.[] | select(.nombre == "Coordinación de marketing") | .id' <<<"$CUERPO")
  pedir_como "$ROSA3" POST "/v1/empresas/$LOG/usuarios" \
    "{\"correo\":\"$CORREO_COORDINACION\",\"nombre\":\"Carla Coordinación\",\"rol_id\":\"$rol_id\"}"
  esperar "el Administrador agrega a una persona de Coordinación de marketing" 201 .rol.nombre "Coordinación de marketing"
  # Aceptación: 022-R1 — un trabajo que se detiene por cupo agotado avisa a Coordinación.
  pedir_id "$ROSA3" e2e-sin-cupo "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"imagen\",\"tema\":\"Un tema que la IA no podrá pintar\"}"
  esperar "el Administrador pide una publicación mientras no hay cupo (202)" 202 'has("trabajo")' true
  trabajo=$(jq -r .trabajo <<<"$CUERPO")
  API=$api_principal
  if esperar_trabajo_detenido "$trabajo" 90; then
    echo "  ✔ el trabajo queda detenido esperando cupo (espera_cupo)"
  else
    echo "  ✘ el trabajo no quedó en espera_cupo: $(sql_empresa "$LOG" <<<"SELECT estado || ' ' || coalesce(motivo_fallo, '') FROM ia.ia_trabajos WHERE id = '$trabajo';")"
    FALLAS=$((FALLAS+1))
  fi
  resumen=$(curl -m 10 -s "$FALSO_PUENTE_SIN_CUPO/_resumen")
  comprobar "el puente sin cupo negó la imagen y no pintó ninguna" "1 0" \
    "$(jq -r '"\(.["puente.sin_cupo"] // 0) \(.["puente.imagenes"] // 0)"' <<<"$resumen")"
  if esperar_aviso_de_ia "$CORREO_COORDINACION" 30; then
    echo "  ✔ a la persona de Coordinación le llegó el aviso de que la IA se quedó sin cupo"
  else
    echo "  ✘ no llegó el aviso a Coordinación (correos: $(curl -m 10 -s -G --data-urlencode "query=to:$CORREO_COORDINACION" "$MAILPIT/api/v1/search" | jq -c '[.messages[]?.Subject]'))"
    FALLAS=$((FALLAS+1))
  fi
  mensaje=$(curl -m 10 -s -G --data-urlencode "query=to:$CORREO_COORDINACION subject:\"$ASUNTO_SIN_CUPO\"" "$MAILPIT/api/v1/search" | jq -r '.messages[0].ID // empty')
  texto=$(curl -m 10 -s "$MAILPIT/api/v1/message/$mensaje")
  jq -e '.Subject == "La IA de Consultora Renaser SAC se quedó sin cupo" and (.From.Address == "crm@renaser.pe")' <<<"$texto" >/dev/null \
    && echo "  ✔ el asunto nombra a la empresa y viene del remitente del CRM" \
    || { echo "  ✘ asunto o remitente inesperados: $(jq -r '.Subject' <<<"$texto")"; FALLAS=$((FALLAS+1)); }
  jq -e '.Text | contains("Hola Carla Coordinación") and contains("se acabó el cupo") and contains("Vuelve a estar disponible el")' \
    <<<"$texto" >/dev/null \
    && echo "  ✔ el texto saluda por el nombre, dice el motivo y cuándo vuelve" \
    || { echo "  ✘ texto inesperado: $(jq -r '.Text' <<<"$texto")"; FALLAS=$((FALLAS+1)); }
  # Aceptación: 022-R2 — el mismo corte no manda dos correos. Se espera más que dos vueltas del trabajador de correo. La
  # ventana de 6 horas (otra publicación u otro reintento en el mismo corte) la prueban apps/api/tests/aviso_ia.rs y aviso_ia.rs.
  sleep 8
  comprobar "y fue uno solo (el trabajo no se volvió a tomar)" 1 "$(avisos_de_ia_para "$CORREO_COORDINACION")"
  comprobar "…ni le llegó a nadie más: un solo aviso de la IA en todo Mailpit" 1 \
    "$(curl -m 10 -s -G --data-urlencode "query=subject:\"$ASUNTO_SIN_CUPO\"" "$MAILPIT/api/v1/search" | jq -r '.messages_count')"
  # Aceptación: 022-R3 — el registro dice qué pasó con ids, nunca con la dirección ni el token.
  apagar_servicio_sin_cupo
  comprobar "el registro del servicio sin cupo no tiene ERROR ni pánicos" 0 \
    "$(grep -cE "ERROR|panicked" target/e2e/servicio-sin-cupo.log || true)"
  comprobar "ni la dirección de Coordinación ni el token del puente salen en ese registro" 0 \
    "$(grep -cF -e "$CORREO_COORDINACION" -e "$TOKEN_PUENTE" target/e2e/servicio-sin-cupo.log || true)"
}
