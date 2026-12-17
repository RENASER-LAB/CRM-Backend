# E2E del filtro por marca en chats y seguimiento (spec 028, criterio de éxito 2). No se corre solo: `scripts/e2e.sh` lo carga con
# `source` y llama a `probar_filtro_marca` después de `probar_marcas_por_persona`, con el servicio ya arrancado. Usa lo que define
# e2e.sh: $LOG (la empresa con Rosa, Administradora), $CHAT_LINEA y $LINEA2 (los dos números, con sus cuentas de bot `bot-whatsapp-a` y
# `-b`; el primero se busca por su teléfono porque `$CANAL` ya es otro canal en este punto), $MARCA_A y $MARCA_B (las dos marcas que dejó el agente), $SEG, `sesion`, `pedir_como`, `esperar`, `comprobar` y
# `sql_empresa`. Beto (Atención al cliente, que sigue activo) hace de la persona restringida.
#
# Qué prueba, contra el servicio real y Keycloak real:
#   - Rosa pone el número A en la marca A y el B en la marca B, y Beto queda con solo la marca A;
#   - Beto ve solo el número, los chats y las plantillas de la marca A; el chat de la B es 404 al abrirlo, tomarlo, responder,
#     pasar, resolver, anotar y marcar leído, y no cambia nada; el bot sigue atendiendo los dos números;
#   - sus oportunidades de la marca B no cuentan en la bandeja, el kanban, las tareas, el resumen ni el rendimiento, y dan 404 en
#     la ficha, la etapa, el asesor, la tarea hecha y las interacciones; crear en la marca B es 404 y en la A es 201;
#   - Rosa y Gerencia ven todo aunque tengan marcas asignadas, un número sin marca lo ve Beto y quitarle las marcas le devuelve todo.

# ids_de_chats TOKEN → los ids de los chats de la bandeja de ese token, ordenados y separados por espacio.
ids_de_chats() {
  pedir_como "$1" GET "/v1/empresas/$LOG/conversaciones?limite=100"
  [[ $ESTADO == 200 ]] || { echo "estado-$ESTADO"; return; }
  jq -r '[.datos[].id] | sort | join(" ")' <<<"$CUERPO"
}

# ids_de_numeros TOKEN → los ids de los números que ve ese token, ordenados y separados por espacio.
ids_de_numeros() {
  pedir_como "$1" GET "/v1/empresas/$LOG/lineas"
  [[ $ESTADO == 200 ]] || { echo "estado-$ESTADO"; return; }
  jq -r '[.[].id] | sort | join(" ")' <<<"$CUERPO"
}

# ordenados ID... → los ids ordenados y separados por espacio, para comparar con los de arriba.
ordenados() { printf '%s\n' "$@" | sort | paste -sd' '; }

# chat_esperando_en BOT_TOKEN → abre un chat en el número de esa cuenta de bot, pide el pase y deja el id en $CHAT_NUEVO.
chat_esperando_en() {
  local telefono="+519$(printf %08d $((RANDOM*RANDOM % 100000000)))"
  pedir_como "$1" POST "$BOTR/mensajes-entrantes" "{\"telefono_contacto\":\"$telefono\",\"contenido\":\"Hola\",\"id_externo\":\"wamid.marca.$RANDOM$RANDOM\"}"
  esperar "el bot abre un chat" 201 .chat_nuevo true
  CHAT_NUEVO=$(jq -r .conversacion_id <<<"$CUERPO")
  pedir_como "$1" POST "$BOTR/conversaciones/$CHAT_NUEVO/pase" '{"motivo":"Quiere pagar en cuotas"}'
  esperar "y pide el pase: queda esperando" 200 .estado esperando
}

# kanban_de TOKEN → los ids de las oportunidades del kanban de ese token, ordenados y separados por espacio.
kanban_de() {
  pedir_como "$1" GET "$SEG/kanban"
  [[ $ESTADO == 200 ]] || { echo "estado-$ESTADO"; return; }
  jq -r '[.etapas[].oportunidades[].id] | sort | join(" ")' <<<"$CUERPO"
}

# abrir_oportunidad MARCA ASESOR_ID NUMERO → Rosa abre una oportunidad en esa marca para ese asesor; deja su id en $OP_NUEVA.
abrir_oportunidad() {
  pedir_como "$ROSA4" POST "$SEG/oportunidades" "{\"telefono\":\"+5198777$3\",\"marca_id\":\"$1\",\"asesor_id\":\"$2\"}"
  esperar "Rosa abre una oportunidad en la marca $1" 201
  OP_NUEVA=$(jq -r .oportunidad.id <<<"$CUERPO")
}

probar_filtro_marca() {
  echo "Filtro por marca en chats y seguimiento (spec 028)"
  sesion rosa ROSA4; sesion beto BETO4; sesion juan JUAN4
  local linea_a va vb beto chat_a chat_b op_a op_b tarea_b version estado_antes
  local bot_a bot_b ambos solo_a original gerencia juan
  bot_a=$(curl -s -d grant_type=client_credentials -d client_id=bot-whatsapp-a -d client_secret=solo-desarrollo-bot-whatsapp-a "$OIDC/token" | jq -r .access_token)
  bot_b=$(curl -s -d grant_type=client_credentials -d client_id=bot-whatsapp-b -d client_secret=solo-desarrollo-bot-whatsapp-b "$OIDC/token" | jq -r .access_token)
  pedir_como "$ROSA4" GET "/v1/empresas/$LOG/usuarios?limite=100"
  beto=$(jq -r '.datos[] | select(.correo=="beto@renaser.pe") | .usuario_id' <<<"$CUERPO")

  # Cada número, de una marca; Beto, con solo la marca A.
  pedir_como "$ROSA4" GET "/v1/empresas/$LOG/lineas"
  linea_a=$(jq -r --arg t "$CHAT_LINEA" '.[] | select(.telefono == $t) | .id' <<<"$CUERPO")
  va=$(jq -r --arg l "$linea_a" '.[] | select(.id == $l) | .version' <<<"$CUERPO")
  vb=$(jq -r --arg l "$LINEA2" '.[] | select(.id == $l) | .version' <<<"$CUERPO")
  pedir_como "$ROSA4" PATCH "/v1/empresas/$LOG/lineas/$linea_a" "{\"version\":$va,\"marca_id\":\"$MARCA_A\"}"
  esperar "Rosa pone el número A en la marca A" 200 .marca_id "$MARCA_A"
  pedir_como "$ROSA4" PATCH "/v1/empresas/$LOG/lineas/$LINEA2" "{\"version\":$vb,\"marca_id\":\"$MARCA_B\"}"
  esperar "y el número B en la marca B" 200 .marca_id "$MARCA_B"
  chat_esperando_en "$bot_a"; chat_a=$CHAT_NUEVO
  chat_esperando_en "$bot_b"; chat_b=$CHAT_NUEVO
  ambos=$(ordenados "$linea_a" "$LINEA2"); solo_a=$linea_a
  pedir_como "$ROSA4" PUT "/v1/empresas/$LOG/usuarios/$beto/marcas" "{\"marcas\":[\"$MARCA_A\"]}"
  esperar "Rosa le asigna a Beto solo la marca A" 200 '.marcas | join(" ")' "$MARCA_A"

  # Aceptación: 028-A1, 028-A2, 028-A3 (chats, lectura)
  comprobar "Beto ve solo el número de la marca A" "$solo_a" "$(ids_de_numeros "$BETO4")"
  comprobar "Rosa, Administradora, ve los dos números" "$ambos" "$(ids_de_numeros "$ROSA4")"
  pedir_como "$BETO4" GET "/v1/empresas/$LOG/conversaciones?limite=100"
  esperar "Beto no ve el chat de la marca B en la bandeja" 200 '[.datos[].id] | index("'"$chat_b"'") == null' true
  esperar "y sí el de la marca A" 200 '[.datos[].id] | index("'"$chat_a"'") != null' true
  pedir_como "$ROSA4" GET "/v1/empresas/$LOG/conversaciones?limite=100"
  esperar "Rosa ve los dos chats" 200 '[.datos[].id] | (index("'"$chat_a"'") != null) and (index("'"$chat_b"'") != null)' true
  pedir_como "$BETO4" GET "/v1/empresas/$LOG/conversaciones?linea=$LINEA2"
  esperar "pedir la bandeja del número B no trae nada" 200 '.datos | length' 0
  pedir_como "$BETO4" GET "/v1/empresas/$LOG/conversaciones/$chat_a"; esperar "Beto abre el chat de la marca A" 200
  pedir_como "$BETO4" GET "/v1/empresas/$LOG/conversaciones/$chat_b"; esperar "el chat de la marca B no existe para él (404)" 404
  pedir_como "$BETO4" GET "/v1/empresas/$LOG/plantillas"
  esperar "Beto no ve las plantillas del número B" 200 '[.[] | select(.linea_id == "'"$LINEA2"'")] | length' 0

  # Aceptación: 028-A4 (chats, comandos) — nada cambia.
  # Seguridad: quien tiene solo la marca A no toca un chat de la marca B
  estado_antes=$(sql_empresa "$LOG" <<<"SELECT estado || ' ' || version || ' ' || coalesce(leida_hasta::text, '-') FROM conversaciones.conversaciones WHERE id = '$chat_b';")
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/tomar"; esperar "Beto no toma el chat de la marca B (404)" 404
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/mensajes" '{"contenido":"hola"}'; esperar "ni le responde (404)" 404
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/pasar" "{\"a\":\"$ROSA_ID\",\"nota\":\"te lo paso\"}"; esperar "ni lo pasa (404)" 404
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/devolver-al-bot"; esperar "ni lo devuelve al bot (404)" 404
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/resolver" '{"motivo":"inscrito"}'; esperar "ni lo resuelve (404)" 404
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/notas" '{"texto":"una nota"}'; esperar "ni le anota (404)" 404
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/leido"; esperar "ni lo marca leído (404)" 404
  comprobar "el chat de la marca B quedó como estaba" "$estado_antes" "$(sql_empresa "$LOG" <<<"SELECT estado || ' ' || version || ' ' || coalesce(leida_hasta::text, '-') FROM conversaciones.conversaciones WHERE id = '$chat_b';")"
  pedir_como "$BETO4" POST "/v1/empresas/$LOG/conversaciones/$chat_a/tomar"; esperar "Beto sí toma el de la marca A" 200 .estado equipo
  pedir_como "$ROSA4" POST "/v1/empresas/$LOG/conversaciones/$chat_b/tomar"; esperar "y Rosa toma el de la marca B" 200 .estado equipo
  # Aceptación: 028-R6 — la API del bot es por número y no mira las marcas de las personas.
  pedir_como "$bot_b" POST "$BOTR/mensajes-entrantes" "{\"telefono_contacto\":\"+51944455599\",\"contenido\":\"Otra vez\",\"id_externo\":\"wamid.marca.bot.$RANDOM\"}"
  esperar "el bot del número B sigue atendiendo aunque Beto no lo vea" 201

  # Aceptación: 028-A6 — un número sin marca lo ve todo el que ve chats.
  pedir_como "$ROSA4" PATCH "/v1/empresas/$LOG/lineas/$LINEA2" '{"version":'"$(($vb + 1))"',"marca_id":null}'
  esperar "Rosa le quita la marca al número B" 200 .marca_id null
  comprobar "Beto ve el número sin marca y el de su marca" "$ambos" "$(ids_de_numeros "$BETO4")"
  pedir_como "$ROSA4" GET "/v1/empresas/$LOG/lineas"; vb=$(jq -r --arg l "$LINEA2" '.[] | select(.id == $l) | .version' <<<"$CUERPO")
  pedir_como "$ROSA4" PATCH "/v1/empresas/$LOG/lineas/$LINEA2" "{\"version\":$vb,\"marca_id\":\"$MARCA_B\"}"
  esperar "Rosa vuelve a ponerle la marca B" 200 .marca_id "$MARCA_B"

  echo "  (seguimiento)"
  # Aceptación: 028-A7, 028-A8, 028-A9 (seguimiento)
  abrir_oportunidad "$MARCA_A" "$beto" 11; op_a=$OP_NUEVA
  abrir_oportunidad "$MARCA_B" "$beto" 22; op_b=$OP_NUEVA
  tarea_b=$(jq -r '.tareas[0].id' <<<"$CUERPO")
  pedir_como "$ROSA4" GET "$SEG/oportunidades/$op_b"; version=$(jq -r .version <<<"$CUERPO")
  comprobar "Beto ve en el kanban solo la oportunidad de la marca A" "$op_a" "$(kanban_de "$BETO4")"
  pedir_como "$ROSA4" GET "$SEG/kanban"
  esperar "Rosa ve las dos en el kanban (más las de antes)" 200 '[.etapas[].oportunidades[].id] | (index("'"$op_a"'") != null) and (index("'"$op_b"'") != null)' true
  pedir_como "$BETO4" GET "$SEG/leads"
  esperar "la bandeja de Beto trae la de la marca A y no la de la B" 200 '[.datos[].id] | (index("'"$op_a"'") != null) and (index("'"$op_b"'") == null)' true
  esperar "y sus pestañas cuentan solo lo que ve" 200 '.pestanas.todos == (.datos | length)' true
  pedir_como "$BETO4" GET "$SEG/oportunidades/$op_a"; esperar "Beto abre la ficha de la marca A" 200
  pedir_como "$BETO4" GET "$SEG/oportunidades/$op_b"; esperar "la de la marca B no existe para él (404)" 404
  pedir_como "$BETO4" GET "$SEG/rendimiento"
  esperar "su rendimiento cuenta solo la de la marca A" 200 '.[0].asignados' 1
  pedir_como "$BETO4" GET "$SEG/resumen"; esperar "el resumen también (1 sin atender)" 200 .sin_atender 1
  # Seguridad: quien tiene solo la marca A no mueve ni toca una oportunidad de la marca B
  pedir_como "$BETO4" PATCH "$SEG/oportunidades/$op_b/etapa" "{\"version\":$version,\"etapa\":\"contactado\"}"; esperar "Beto no mueve la de la marca B (404)" 404
  pedir_como "$BETO4" PATCH "$SEG/oportunidades/$op_b/asesor" "{\"version\":$version,\"asesor_id\":\"$ROSA_ID\"}"; esperar "ni cambia su asesor (404)" 404
  pedir_como "$BETO4" POST "$SEG/tareas/$tarea_b/hecha" '{}'; esperar "ni marca su tarea (404)" 404
  pedir_como "$BETO4" POST "$SEG/interacciones" "{\"oportunidad_id\":\"$op_b\",\"tipo\":\"nota\",\"texto\":\"no debería entrar\"}"; esperar "ni le anota una interacción (404)" 404
  pedir_como "$ROSA4" GET "$SEG/oportunidades/$op_b"
  esperar "la oportunidad de la marca B quedó como estaba" 200 '"\(.etapa) \(.version) \(.asesor_id == "'"$beto"'") \(.linea_de_tiempo | length)"' "nuevo $version true 1"
  pedir_como "$BETO4" POST "$SEG/oportunidades" "{\"telefono\":\"+51987777999\",\"marca_id\":\"$MARCA_B\"}"; esperar "Beto no abre una oportunidad en la marca B (404)" 404
  pedir_como "$BETO4" POST "$SEG/oportunidades" "{\"telefono\":\"+51987777999\",\"marca_id\":\"$MARCA_A\"}"; esperar "en la marca A sí (201)" 201

  # Aceptación: 028-A5, 028-A10 — Gerencia y el Administrador ven todo aunque tengan marcas; quitarlas devuelve todo.
  pedir_como "$ROSA4" GET "/v1/empresas/$LOG/roles"
  gerencia=$(jq -r '.[] | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
  pedir_como "$ROSA4" GET "/v1/empresas/$LOG/usuarios?limite=100"
  juan=$(jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .usuario_id' <<<"$CUERPO")
  original=$(jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .rol.id' <<<"$CUERPO")
  cambiar_rol_de_juan "$juan" "$gerencia"; esperar "Juan pasa a Gerencia" 200 .rol.nombre Gerencia
  pedir_como "$ROSA4" PUT "/v1/empresas/$LOG/usuarios/$juan/marcas" "{\"marcas\":[\"$MARCA_A\"]}"; esperar "con la marca A asignada" 200
  comprobar "Gerencia ve los dos números aunque tenga una marca" "$ambos" "$(ids_de_numeros "$JUAN4")"
  pedir_como "$JUAN4" GET "$SEG/oportunidades/$op_b"; esperar "y la ficha de la marca B" 200
  pedir_como "$JUAN4" GET "$SEG/leads"; esperar "y la bandeja de seguimiento con las dos" 200 '[.datos[].id] | (index("'"$op_a"'") != null) and (index("'"$op_b"'") != null)' true
  pedir_como "$ROSA4" PUT "/v1/empresas/$LOG/usuarios/$juan/marcas" '{"marcas":[]}'; esperar "Rosa le quita las marcas a Juan" 200
  cambiar_rol_de_juan "$juan" "$original"; esperar "Juan vuelve al rol en que lo encontró" 200 .rol.id "$original"
  comprobar "Rosa, aunque tuviera marcas, sigue viendo los dos números" "$ambos" "$(ids_de_numeros "$ROSA4")"
  pedir_como "$ROSA4" PUT "/v1/empresas/$LOG/usuarios/$beto/marcas" '{"marcas":[]}'; esperar "Rosa le quita las marcas a Beto" 200
  comprobar "Beto, sin marcas asignadas, ve los dos números" "$ambos" "$(ids_de_numeros "$BETO4")"
  pedir_como "$BETO4" GET "/v1/empresas/$LOG/conversaciones/$chat_b"; esperar "y el chat de la marca B" 200
  pedir_como "$BETO4" GET "$SEG/oportunidades/$op_b"; esperar "y la oportunidad de la marca B" 200
}
