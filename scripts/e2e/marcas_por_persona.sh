# E2E de las marcas por persona (spec 019, criterio de éxito 2). No se corre solo: `scripts/e2e.sh` lo carga con `source` y
# llama a `probar_marcas_por_persona` después de `probar_agente`, con el servicio ya arrancado. Usa lo que define e2e.sh y
# agente.sh: $LOG (la empresa con Rosa, Administradora, y Juan), $MARCA_A y $MARCA_B (las dos marcas con publicaciones por
# aprobar que dejó el agente), `sesion`, `pedir_como`, `esperar`, `comprobar` y `sql_empresa`.
#
# Qué prueba, contra el servicio real y Keycloak real:
#   - Juan (que el agente dejó en Atención al cliente) pasa a Gerencia y ve las publicaciones de las dos marcas;
#   - pasa a Marketing, Rosa le asigna solo la marca A y Juan deja de ver las de la B (lista, ver una, pedir y cómo va un pedido = 404);
#   - Gerencia y el Administrador siguen viendo todo aunque tengan marcas asignadas, y Juan (sin permiso) no puede asignar (403);
#   - una marca que no es de la empresa es 422, y las asignaciones quedaron en la auditoría;
#   - quitarle las marcas a Juan le devuelve todas. Al final Juan vuelve al rol en que lo encontró.

# marcas_listadas TOKEN → las marcas distintas de las publicaciones que lista ese token, ordenadas y separadas por espacio.
marcas_listadas() {
  pedir_como "$1" GET "/v1/empresas/$LOG/publicaciones?limite=50"
  [[ $ESTADO == 200 ]] || { echo "estado-$ESTADO"; return; }
  jq -r '[.datos[].marca] | unique | join(" ")' <<<"$CUERPO"
}

# publicacion_de_marca MARCA → el id de una publicación de esa marca (la lee Rosa, que ve todas).
publicacion_de_marca() {
  pedir_como "$ROSA3" GET "/v1/empresas/$LOG/publicaciones?limite=50"
  jq -r --arg m "$1" '[.datos[] | select(.marca == $m)][0].id' <<<"$CUERPO"
}

# cambiar_rol_de_juan USUARIO ROL_ID → Rosa le cambia el rol a Juan con la versión que tiene hoy; deja la respuesta en $ESTADO y $CUERPO.
cambiar_rol_de_juan() {
  pedir_como "$ROSA3" GET "/v1/empresas/$LOG/usuarios/$1"
  pedir_como "$ROSA3" PATCH "/v1/empresas/$LOG/usuarios/$1" "{\"version\":$(jq -r .version <<<"$CUERPO"),\"rol_id\":\"$2\"}"
}

probar_marcas_por_persona() {
  echo "Marcas por persona (spec 019)"
  sesion rosa ROSA3; sesion juan JUAN3
  local ambas esperadas juan marketing gerencia original pub_a pub_b
  ambas=$(printf '%s\n%s\n' "$MARCA_A" "$MARCA_B" | sort | paste -sd' ')
  pub_a=$(publicacion_de_marca "$MARCA_A"); pub_b=$(publicacion_de_marca "$MARCA_B")
  pedir_como "$ROSA3" GET "/v1/empresas/$LOG/roles"
  marketing=$(jq -r '.[] | select(.nombre=="Marketing") | .id' <<<"$CUERPO")
  gerencia=$(jq -r '.[] | select(.nombre=="Gerencia") | .id' <<<"$CUERPO")
  pedir_como "$ROSA3" GET "/v1/empresas/$LOG/usuarios?limite=100"
  juan=$(jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .usuario_id' <<<"$CUERPO")
  original=$(jq -r '.datos[] | select(.correo=="juan@renaser.pe") | .rol.id' <<<"$CUERPO")

  cambiar_rol_de_juan "$juan" "$gerencia"; esperar "Juan pasa a Gerencia" 200 .rol.nombre Gerencia
  comprobar "Juan, de Gerencia, ve las publicaciones de las dos marcas" "$ambas" "$(marcas_listadas "$JUAN3")"

  # Juan pasa a Marketing: es de los roles que sí se restringen.
  cambiar_rol_de_juan "$juan" "$marketing"
  esperar "Juan pasa a Marketing" 200 .rol.nombre Marketing
  comprobar "Marketing sin marcas asignadas ve las de las dos marcas" "$ambas" "$(marcas_listadas "$JUAN3")"

  # El Administrador le asigna solo la marca A.
  pedir_como "$ROSA3" PUT "/v1/empresas/$LOG/usuarios/$juan/marcas" "{\"marcas\":[\"$MARCA_A\"]}"
  esperar "Rosa le asigna solo la marca A" 200 '.marcas | join(" ")' "$MARCA_A"
  pedir_como "$ROSA3" GET "/v1/empresas/$LOG/usuarios/$juan/marcas"
  esperar "y la lectura devuelve lo mismo" 200 '.marcas | join(" ")' "$MARCA_A"
  comprobar "Juan ya solo ve las publicaciones de la marca A" "$MARCA_A" "$(marcas_listadas "$JUAN3")"
  pedir_como "$JUAN3" GET "/v1/empresas/$LOG/publicaciones/$pub_a"; esperar "Juan ve una publicación de la marca A" 200
  pedir_como "$JUAN3" GET "/v1/empresas/$LOG/publicaciones/$pub_b"; esperar "una de la marca B no existe para él (404)" 404
  pedir_como "$JUAN3" POST "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_B\",\"formato\":\"imagen\",\"tema\":\"Prueba de marcas\"}"
  esperar "tampoco puede pedir para la marca B (404)" 404
  # Cómo va un pedido sigue la misma regla: el de la marca B no existe para él y el de la A sí.
  local trabajo_a trabajo_b
  trabajo_a=$(sql_empresa "$LOG" <<<"SELECT id FROM ia.ia_trabajos WHERE entrada->>'marca' = '$MARCA_A' LIMIT 1;")
  trabajo_b=$(sql_empresa "$LOG" <<<"SELECT id FROM ia.ia_trabajos WHERE entrada->>'marca' = '$MARCA_B' LIMIT 1;")
  pedir_como "$JUAN3" GET "/v1/empresas/$LOG/publicaciones/pedidos/$trabajo_a"; esperar "Juan ve cómo va un pedido de la marca A" 200
  pedir_como "$JUAN3" GET "/v1/empresas/$LOG/publicaciones/pedidos/$trabajo_b"; esperar "y el de la marca B no existe para él (404)" 404
  comprobar "Rosa, Administradora, sigue viendo las dos marcas" "$ambas" "$(marcas_listadas "$ROSA3")"

  # Seguridad: asignar pide marcas:manejar, y la marca tiene que ser de la empresa.
  pedir_como "$JUAN3" PUT "/v1/empresas/$LOG/usuarios/$juan/marcas" "{\"marcas\":[\"$MARCA_B\"]}"
  esperar "Juan no puede asignarse marcas (403)" 403 .error.codigo sin_permiso
  pedir_como "$ROSA3" PUT "/v1/empresas/$LOG/usuarios/$juan/marcas" "{\"marcas\":[\"00000000-0000-4000-8000-000000000001\"]}"
  esperar "una marca que no es de la empresa es 422" 422 .error.campo marcas
  pedir_como "$ROSA3" GET "/v1/empresas/$AJENA/usuarios/$juan/marcas"; esperar "las marcas de una empresa ajena son 404" 404

  # Gerencia ve todo aunque le asignen marcas; quitarlas devuelve la vista completa.
  cambiar_rol_de_juan "$juan" "$gerencia"
  esperar "Juan vuelve a Gerencia con la marca A asignada" 200 .rol.nombre Gerencia
  comprobar "Gerencia ve todas aunque tenga la marca A asignada" "$ambas" "$(marcas_listadas "$JUAN3")"
  pedir_como "$ROSA3" PUT "/v1/empresas/$LOG/usuarios/$juan/marcas" '{"marcas":[]}'
  esperar "Rosa le quita las marcas" 200 '.marcas | length' 0
  cambiar_rol_de_juan "$juan" "$original"; esperar "Juan vuelve al rol en que lo encontró" 200 .rol.id "$original"

  esperadas=$(sql_empresa "$LOG" <<<"SELECT count(*) FROM usuarios.auditoria WHERE accion = 'asignar_marcas' AND entidad_id = '$juan';")
  # Las dos de esta sección más las que dejó antes scripts/e2e/studios.sh (ASIGNACIONES_DE_STUDIOS: asignar y quitar la marca B).
  comprobar "las asignaciones que cambiaron algo quedaron en la auditoría" "$((2 + ${ASIGNACIONES_DE_STUDIOS:-0}))" "$esperadas"
}
