# E2E de las invitaciones (spec 013, pieza B, 013-R5 a R8). No se corre solo: `scripts/e2e.sh` lo carga con `source` y llama a
# `probar_invitaciones` con el servicio ya arrancado (con la cuenta de servicio `crm-invitaciones` y `CRM_URL_APP`). Usa lo que
# define e2e.sh: $API, $REALM, $OIDC, $BUZON (el Mailpit de Keycloak), $MAILPIT (el del CRM), $FALLAS, `sesion`, `pedir`,
# `pedir_como`, `esperar` y `correos_para`; y de `scripts/e2e/agente.sh`: `comprobar`.
#
# Qué prueba, contra el servicio real, Keycloak 26.8.2 real y Mailpit real (sin red externa):
#   - Rosa, Administradora de una empresa nueva, invita con acceso por GOOGLE a Ana (cuenta real del realm) y con CONTRASEÑA
#     a una cuenta nueva: el correo de la invitación llega a Mailpit con el enlace y el token; a Google no se le crea cuenta en
#     Keycloak y a la de contraseña sí (la cuenta de servicio), con las acciones obligatorias y el correo de Keycloak;
#   - la cuenta de servicio no puede nada fuera de manejar usuarios del realm (scripts/e2e/invitaciones.py);
#   - la persona de contraseña abre el enlace del correo de Keycloak, pone su contraseña y su segundo factor y entra; con esa
#     sesión REAL acepta la invitación y queda con su rol (013-R7); con la sesión de otra persona o con el correo sin verificar,
#     no; el mismo enlace dos veces, tampoco; uno anulado o reenviado (el anterior), tampoco;
#   - lo que no es de Rosa (403, 404, sin sesión 401) y la auditoría que dejó todo.

# token_del_correo_a DIRECCIÓN [N] → espera hasta 30 s a que Mailpit tenga N (1 por defecto) correos de INVITACIÓN para esa dirección
# (el asunto empieza con «Te invitaron»: la persona puede tener antes otros avisos, como el de «te agregaron») y deja en
# $TOKEN_INVITACION el token del más nuevo y en $CORREOS el JSON de la búsqueda.
token_del_correo_a() {
  local n=${2:-1} id
  for _ in $(seq 1 30); do
    CORREOS=$(curl -s -G --data-urlencode "query=to:$1 subject:\"Te invitaron\"" "$MAILPIT/api/v1/search")
    [[ $(jq -r '.messages_count' <<<"$CORREOS") -ge $n ]] && break
    sleep 1
  done
  id=$(jq -r '.messages[0].ID // empty' <<<"$CORREOS")
  TOKEN_INVITACION=$([[ -n $id ]] && curl -s "$MAILPIT/api/v1/message/$id" | jq -r .Text | grep -o 'token=[0-9a-f]*' | head -1 | cut -d= -f2 || true)
}

# Cuántos correos de invitación del CRM esperaba esta sección en Mailpit; los suma e2e.sh al total de correos.
CORREOS_DE_INVITACIONES=0

probar_invitaciones() {
  echo "Invitaciones (spec 013, pieza B)"
  sesion plataforma ADMIN  # un token nuevo: el de antes tiene pocos minutos de vida
  local EMPRESA ADM_ID MKT_ID ESTADO_INV
  pedir POST /v1/empresas "{\"nombre\":\"Invitaciones\",\"slug\":\"e2e-inv-$RANDOM$RANDOM\"}"; esperar "empresa para invitar" 201
  EMPRESA=$(jq -r .id <<<"$CUERPO")
  pedir GET "/v1/empresas/$EMPRESA/roles"
  ADM_ID=$(jq -r '.[] | select(.nombre=="Administrador") | .id' <<<"$CUERPO")
  MKT_ID=$(jq -r '.[] | select(.nombre=="Marketing") | .id' <<<"$CUERPO")
  pedir POST "/v1/empresas/$EMPRESA/usuarios" "{\"correo\":\"rosa@renaser.pe\",\"nombre\":\"Rosa Quispe\",\"rol_id\":\"$ADM_ID\"}"; esperar "Rosa es la Administradora" 201
  pedir POST "/v1/empresas/$EMPRESA/usuarios" "{\"correo\":\"juan@renaser.pe\",\"nombre\":\"Juan Pérez\",\"rol_id\":\"$MKT_ID\"}"; esperar "Juan es de Marketing" 201
  CORREOS_DE_INVITACIONES=2  # los avisos de «te agregaron» a Rosa y a Juan
  sesion rosa ROSA_INV; sesion juan JUAN_INV
  local URL="/v1/empresas/$EMPRESA/invitaciones"

  # Aceptación: 013-R5 — acceso por Google: se invita a Ana (cuenta real del realm) y no se le crea cuenta en Keycloak.
  pedir_como "$ROSA_INV" POST "$URL" "{\"correo\":\"ana@renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$MKT_ID\",\"acceso\":\"google\"}"
  esperar "Rosa invita a Ana (Google)" 201 .estado pendiente
  local ANA_INV; ANA_INV=$(jq -r .id <<<"$CUERPO")
  [[ $(jq -r 'has("token") or has("token_hash")' <<<"$CUERPO") == false ]] && echo "  ✔ la respuesta no lleva el token" || { echo "  ✘ la respuesta lleva el token"; FALLAS=$((FALLAS+1)); }
  token_del_correo_a ana@renaser.pe
  CORREOS_DE_INVITACIONES=$((CORREOS_DE_INVITACIONES+1))
  local ANA_TOKEN=$TOKEN_INVITACION
  [[ $(jq -r '.messages_count' <<<"$CORREOS") -ge 1 ]] && echo "  ✔ la invitación llega a Mailpit" || { echo "  ✘ no llegó el correo de la invitación"; FALLAS=$((FALLAS+1)); }
  [[ ${#ANA_TOKEN} -eq 64 ]] && echo "  ✔ el correo trae el enlace con un token de 64 caracteres" || { echo "  ✘ el correo no trae el token (${#ANA_TOKEN})"; FALLAS=$((FALLAS+1)); }
  curl -s "$MAILPIT/api/v1/message/$(jq -r '.messages[0].ID // empty' <<<"$CORREOS")" | jq -r .Text | grep -q "http://localhost:3000/aceptar-invitacion#token=" \
    && echo "  ✔ el enlace apunta al frontend" || { echo "  ✘ el enlace no apunta al frontend"; FALLAS=$((FALLAS+1)); }
  pedir_como "$ROSA_INV" GET "$URL"; esperar "Rosa ve la pendiente" 200 '.[0].correo' ana@renaser.pe
  # Con Google no se crea cuenta: la de Ana es la del realm, y solo hay una con ese correo.
  local N_ANA; N_ANA=$(python3 -I scripts/e2e/cuentas.py "$REALM" contar ana@renaser.pe)
  [[ $N_ANA -eq 1 ]] && echo "  ✔ con Google no se crea otra cuenta en Keycloak" || { echo "  ✘ había $N_ANA cuentas de Ana"; FALLAS=$((FALLAS+1)); }

  # Seguridad: lo que no es de Rosa. Juan (Marketing) no tiene `invitaciones:manejar`; una empresa ajena es 404; sin sesión, 401.
  pedir_como "$JUAN_INV" POST "$URL" "{\"correo\":\"x@renaser.pe\",\"nombre\":\"Equis\",\"rol_id\":\"$MKT_ID\",\"acceso\":\"google\"}"; esperar "Juan, sin permiso, no invita (403)" 403
  pedir_como "$JUAN_INV" GET "$URL"; esperar "ni lista (403)" 403
  pedir_como "$JUAN_INV" POST "$URL/$ANA_INV/anular"; esperar "ni anula (403)" 403
  pedir_como "$ROSA_INV" GET "/v1/empresas/$AJENA/invitaciones"; esperar "las de otra empresa son 404" 404
  pedir_como "" GET "$URL"; esperar "sin sesión es 401" 401
  pedir_como "$ROSA_INV" POST "$URL" "{\"correo\":\"ana@renaser.pe\",\"nombre\":\"Ana Torres\",\"rol_id\":\"$MKT_ID\",\"acceso\":\"google\"}"
  esperar "una segunda invitación pendiente al mismo correo es 409" 409 .error.codigo invitacion_pendiente

  # Seguridad (013-R7): Ana no es quien se invitó con otra sesión, y los enlaces que no sirven dan todos el MISMO 404.
  pedir_como "$JUAN_INV" POST /v1/invitaciones/aceptar "{\"token\":\"$ANA_TOKEN\"}"
  local MENSAJE_DE_SIEMPRE; MENSAJE_DE_SIEMPRE=$CUERPO
  esperar "otra persona (Juan) no acepta la invitación de Ana (404)" 404
  sesion sinverificar SINV_INV
  pedir_como "$SINV_INV" POST /v1/invitaciones/aceptar "{\"token\":\"$ANA_TOKEN\"}"; esperar "una sesión sin correo verificado no acepta (404)" 404
  pedir_como "$ROSA_INV" POST /v1/invitaciones/aceptar "{\"token\":\"$(printf '0%.0s' {1..64})\"}"; esperar "un token inventado es 404" 404
  [[ $CUERPO == "$MENSAJE_DE_SIEMPRE" ]] && echo "  ✔ el error es el mismo, sin revelar por qué" || { echo "  ✘ el error cambia según el motivo"; FALLAS=$((FALLAS+1)); }

  # Aceptación: 013-R14 — entre dos envíos pasa al menos un minuto. Para no esperarlo, el dueño de la tabla atrasa ese envío en la base
  # de prueba.
  pedir_como "$ROSA_INV" POST "$URL/$ANA_INV/reenviar"; esperar "reenviar enseguida no se puede (429)" 429 .error.codigo envio_muy_reciente
  LOG=$EMPRESA sql_dueno "UPDATE usuarios.invitaciones SET ultimo_envio_en = ultimo_envio_en - interval '2 minutes' WHERE id = '$ANA_INV'"
  # Aceptación: 013-R6 — reenviar cambia el token y el anterior deja de servir.
  pedir_como "$ROSA_INV" POST "$URL/$ANA_INV/reenviar"; esperar "Rosa reenvía la invitación de Ana" 200 .envios 2
  CORREOS_DE_INVITACIONES=$((CORREOS_DE_INVITACIONES+1))
  token_del_correo_a ana@renaser.pe 2
  local ANA_TOKEN_2=$TOKEN_INVITACION
  [[ -n $ANA_TOKEN_2 && $ANA_TOKEN_2 != "$ANA_TOKEN" ]] && echo "  ✔ el reenvío trae un token nuevo" || { echo "  ✘ el reenvío no trae un token nuevo"; FALLAS=$((FALLAS+1)); }
  sesion ana ANA_SESION
  pedir_como "$ANA_SESION" POST /v1/invitaciones/aceptar "{\"token\":\"$ANA_TOKEN\"}"; esperar "el enlace anterior ya no sirve (404)" 404
  # Aceptación: 013-R7 — Ana, con su sesión real de Keycloak y su correo verificado, acepta y queda con su rol.
  pedir_como "$ANA_SESION" POST /v1/invitaciones/aceptar "{\"token\":\"$ANA_TOKEN_2\"}"
  esperar "Ana acepta con su sesión real y queda con el rol de la invitación" 200 .miembro.rol.nombre Marketing
  pedir_como "$ANA_SESION" GET /v1/yo; esperar "yo: Ana ya es de la empresa" 200 '.membresias[] | select(.empresa_id=="'"$EMPRESA"'") | .rol' Marketing
  pedir_como "$ANA_SESION" POST /v1/invitaciones/aceptar "{\"token\":\"$ANA_TOKEN_2\"}"; esperar "el mismo enlace dos veces no sirve (404)" 404
  pedir_como "$ROSA_INV" GET "$URL"; esperar "ya no figura entre las pendientes" 200 'length' 0

  # Aceptación: 013-R6 — anular deja la invitación anulada sin borrarla y su enlace no sirve.
  pedir_como "$ROSA_INV" POST "$URL" "{\"correo\":\"beto@renaser.pe\",\"nombre\":\"Beto Díaz\",\"rol_id\":\"$MKT_ID\",\"acceso\":\"google\"}"; esperar "Rosa invita a Beto" 201
  CORREOS_DE_INVITACIONES=$((CORREOS_DE_INVITACIONES+1))
  local BETO_INV; BETO_INV=$(jq -r .id <<<"$CUERPO")
  token_del_correo_a beto@renaser.pe; local BETO_TOKEN=$TOKEN_INVITACION
  pedir_como "$ROSA_INV" POST "$URL/$BETO_INV/anular"; esperar "Rosa anula la invitación de Beto" 200 .estado anulada
  sesion beto BETO_SESION
  pedir_como "$BETO_SESION" POST /v1/invitaciones/aceptar "{\"token\":\"$BETO_TOKEN\"}"; esperar "el enlace anulado no sirve (404)" 404
  pedir_como "$ROSA_INV" POST "$URL/$BETO_INV/reenviar"; esperar "lo anulado no se reenvía (409)" 409 .error.codigo invitacion_cerrada
  [[ $(sql_empresa "$EMPRESA" <<<"SELECT count(*) FROM usuarios.invitaciones WHERE id = '$BETO_INV' AND estado = 'anulada'") == 1 ]] \
    && echo "  ✔ la anulada sigue en la base (no se borra)" || { echo "  ✘ la anulada no está en la base"; FALLAS=$((FALLAS+1)); }

  # Aceptación: 013-R5, 013-R8 — con CONTRASEÑA: se crea la cuenta en Keycloak con la cuenta de servicio y se completa de verdad.
  local NUEVA="invitada-$RANDOM$RANDOM@renaser.pe"
  pedir_como "$ROSA_INV" POST "$URL" "{\"correo\":\"$NUEVA\",\"nombre\":\"Elena Rojas\",\"rol_id\":\"$MKT_ID\",\"acceso\":\"contrasena\"}"
  esperar "Rosa invita con contraseña a una cuenta nueva" 201 .acceso contrasena
  local NUEVA_INV; NUEVA_INV=$(jq -r .id <<<"$CUERPO")
  CORREOS_DE_INVITACIONES=$((CORREOS_DE_INVITACIONES+1))
  token_del_correo_a "$NUEVA"; local NUEVA_TOKEN=$TOKEN_INVITACION
  [[ ${#NUEVA_TOKEN} -eq 64 ]] && echo "  ✔ también recibe el correo del CRM con su token" || { echo "  ✘ no recibió el correo del CRM"; FALLAS=$((FALLAS+1)); }
  local RESULTADO_INV=0
  python3 -I scripts/e2e/invitaciones.py "$REALM" "$BUZON" "$NUEVA" target/e2e/token-invitada.txt || RESULTADO_INV=$?
  FALLAS=$((FALLAS+RESULTADO_INV))
  local INVITADA; INVITADA=$(cat target/e2e/token-invitada.txt 2>/dev/null || true)
  if [[ -n $INVITADA ]]; then
    pedir_como "$INVITADA" GET /v1/yo; esperar "antes de aceptar, la persona nueva no es de ninguna empresa" 200 '.membresias | length' 0
    pedir_como "$ANA_SESION" POST /v1/invitaciones/aceptar "{\"token\":\"$NUEVA_TOKEN\"}"; esperar "Ana no puede aceptar la invitación de otra persona (404)" 404
    pedir_como "$INVITADA" POST /v1/invitaciones/aceptar "{\"token\":\"$NUEVA_TOKEN\"}"
    esperar "la persona nueva acepta con su sesión real y entra con su rol" 200 .miembro.rol.nombre Marketing
    pedir_como "$INVITADA" GET /v1/yo; esperar "yo: ya es de la empresa" 200 '.membresias[0].rol' Marketing
    pedir_como "$INVITADA" GET "/v1/empresas/$EMPRESA/usuarios"; esperar "y la ve como miembro activa" 200 ".datos[] | select(.correo==\"$NUEVA\") | .estado" activa
  else
    echo "  ✘ no hay sesión de la persona invitada: no se pudo probar aceptar"; FALLAS=$((FALLAS+1))
  fi

  # Aceptación: 013-R9 — todo lo anterior dejó su fila de auditoría en la misma transacción; la ven el Administrador y admin-plataforma.
  pedir_como "$ROSA_INV" GET "/v1/empresas/$EMPRESA/auditoria?limite=100"
  local ACCIONES; ACCIONES=$(jq -r '[.datos[] | select(.entidad=="invitacion") | .accion] | sort | join(",")' <<<"$CUERPO")
  [[ $ACCIONES == "aceptar,aceptar,anular,invitar,invitar,invitar,reenviar" ]] \
    && echo "  ✔ la auditoría tiene invitar x3, reenviar, anular y aceptar x2" || { echo "  ✘ auditoría de invitaciones inesperada: $ACCIONES"; FALLAS=$((FALLAS+1)); }
  [[ $(jq -r '[.datos[] | select(.entidad=="invitacion") | tostring] | join(" ") | test("@|token")' <<<"$CUERPO") == false ]] \
    && echo "  ✔ la auditoría no lleva correos ni tokens" || { echo "  ✘ la auditoría lleva un correo o un token"; FALLAS=$((FALLAS+1)); }
}
