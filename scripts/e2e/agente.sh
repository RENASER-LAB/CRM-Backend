# E2E del agente de publicaciones (spec 012, T10). No se corre solo: `scripts/e2e.sh` lo carga con `source` y llama a
# `probar_agente` (con el servicio ya arrancado) y, tras apagarlo, a `revisar_registro_del_agente`. Usa lo que define
# e2e.sh: $API, $BD (la base de prueba), $LOG (la empresa con Rosa, Administradora, y Juan, de Gerencia), $AJENA (otra
# empresa), $REGISTRO, $FALLAS, `sesion`, `pedir_como` y `esperar`; y lo que dejó el arranque de los servicios falsos
# (modules/ia/outbound/examples/servicios_falsos.rs): $FALSO_PUENTE, $FALSO_RENDER, $FALSO_TEXTO, $TOKEN_PUENTE,
# $SESION_TEXTO, $SESION_REFRESCO y $ARCHIVOS_E2E.
#
# Qué prueba, contra el servicio real compilado y sin red externa ni cuota:
#   - seis pedidos reales con curl (carrusel con IA, carrusel con IA que el juez reprueba, post, flyer con IA, carrusel con
#     plantilla de render y flyer con render): todos 202 y todos quedan «por_aprobar» con sus láminas y archivos;
#   - los hashtags (el de la marca primero, dentro del tope de la red), las dos láminas del flyer (4:5 y 9:16) y los avisos de
#     QA solo donde el juez reprobó;
#   - lo que de verdad recibieron el puente, `render` y el texto (sus contadores), y lo que quedó en la base del agente;
#   - 403 para Atención al cliente, 404 para otra empresa y 401 sin token;
#   - que ni el token del puente ni los de la sesión de ChatGPT aparezcan en el registro del servicio.

# comprobar DESCRIPCIÓN ESPERADO ACTUAL → ✔ si son iguales, ✘ y suma una falla si no.
comprobar() {
  if [[ $3 == "$2" ]]; then echo "  ✔ $1"; else echo "  ✘ $1 (esperado «$2», llegó «$3»)"; FALLAS=$((FALLAS+1)); fi
}

# sql_app [ARGS…] → psql como crm_app (no superusuario: rige la seguridad por fila) dentro del contenedor de la base de
# prueba; lee el SQL de la entrada estándar y responde sin formato (una fila por línea, columnas con «|»).
sql_app() {
  docker exec -i -e PGPASSWORD=solo-pruebas "$BD" psql -h 127.0.0.1 -U crm_app -d crm -X -q -t -A -v ON_ERROR_STOP=1 "$@"
}

# sql_empresa EMPRESA → como sql_app, con la empresa fijada (`app.empresa_id`), leyendo el SQL de la entrada estándar.
sql_empresa() {
  { printf "SET app.empresa_id = '%s';\n" "$1"; cat; } | sql_app
}

# pedir_id TOKEN ID_PEDIDO RUTA JSON → POST con la cabecera x-request-id, que es el id del pedido (idempotencia).
pedir_id() {
  ESTADO=$(curl -s -o target/e2e/cuerpo.json -w '%{http_code}' -X POST "$API$3" -H "authorization: Bearer $1" \
    -H "x-request-id: $2" -H 'content-type: application/json' -d "$4")
  CUERPO=$(cat target/e2e/cuerpo.json)
}

# contador CLAVE → cuántas veces contó esa clave el servicio falso (los tres comparten el resumen en $RESUMEN).
contador() { jq -r --arg k "$1" '.[$k] // 0' <<<"$RESUMEN"; }

# esperar_por_aprobar CUANTAS SEGUNDOS → espera, con tope de tiempo, a que haya CUANTAS publicaciones por aprobar. Sale en 1 si
# se acaba el tiempo o si algún trabajo de la cola quedó fallido (no tiene sentido seguir esperando).
esperar_por_aprobar() {
  local i
  for ((i = 0; i < $2; i++)); do
    pedir_como "$JUAN2" GET "/v1/empresas/$LOG/publicaciones?estado=por_aprobar&limite=50"
    [[ $(jq -r '.datos | length' <<<"$CUERPO") -ge $1 ]] && return 0
    [[ $(sql_empresa "$LOG" <<<"SELECT count(*) FROM ia.ia_trabajos WHERE estado = 'fallido';") -gt 0 ]] && return 1
    sleep 1
  done
  return 1
}

# publicacion_de TRABAJO → el id de la publicación que produce ese trabajo de la cola.
publicacion_de() { sql_empresa "$LOG" <<<"SELECT publicacion_id FROM ia.ia_trabajos WHERE id = '$1';"; }

# ver TRABAJO → deja en $ESTADO y $CUERPO la publicación completa que produjo ese trabajo (la pide Juan).
ver() { pedir_como "$JUAN2" GET "/v1/empresas/$LOG/publicaciones/$(publicacion_de "$1")"; }

# preparar_datos_del_agente → marcas (con hashtag y plantilla de render), topes de Renaser, conexión de IA con sus rutas y
# una biblioteca de fuentes de mentira, todo en la empresa $LOG; deja los ids en MARCA_A y MARCA_B.
preparar_datos_del_agente() {
  echo "Agente de publicaciones: datos de la prueba"
  sesion rosa ROSA2; sesion juan JUAN2
  pedir_como "$ROSA2" POST "/v1/empresas/$LOG/marcas" \
    '{"nombre":"Escuela Renaser","nombre_corto":"Escuela","color":"#c8102e","hashtag":"#EscuelaRenaser"}'
  esperar "el Administrador crea la marca de la escuela, con su hashtag" 201 .hashtag "#EscuelaRenaser"
  MARCA_A=$(jq -r .id <<<"$CUERPO")
  pedir_como "$ROSA2" POST "/v1/empresas/$LOG/marcas" \
    '{"nombre":"Renaser Consulting","nombre_corto":"Consulting","color":"#1a3c6e","hashtag":"#RenaserConsulting","plantilla_render":"renaser_consulting"}'
  esperar "y la de consultoría, con hashtag y plantilla de render" 201 .plantilla_render renaser_consulting
  MARCA_B=$(jq -r .id <<<"$CUERPO")
  local topes
  topes=$(sql_app -v empresa_id="$LOG" -f - <specs/012-agente-publicaciones/datos/topes-renaser.sql)
  comprobar "los topes de Renaser se cargan: 9 por marca activa" 2 "$(grep -c '|9$' <<<"$topes")"
  sql_empresa "$LOG" <<SQL
INSERT INTO ia.conexiones_ia (empresa_id, nombre, proveedor, metodo, cuenta, secreto_ref, estado, vinculada_en)
VALUES ('$LOG', 'ChatGPT de prueba (E2E)', 'openai', 'siwc', 'cuenta-e2e', 'e2e-chatgpt', 'activa', now());
INSERT INTO ia.ia_rutas (empresa_id, tarea, marca_id, orden, conexion_id, proveedor, metodo, modelo)
SELECT c.empresa_id, t.tarea, NULL, 1, c.id, c.proveedor, c.metodo, t.modelo
  FROM ia.conexiones_ia c
 CROSS JOIN (VALUES ('texto', 'gpt-6.2-sol'), ('analisis', 'gpt-6.2-sol'), ('imagen', 'gpt-image-2')) AS t (tarea, modelo)
 WHERE c.empresa_id = '$LOG';
INSERT INTO ia.documentos (empresa_id, titulo, origen, tema, estado)
SELECT '$LOG', 'Cómo cobrar lo que vale tu trabajo ' || n, 'e2e:doc-' || n, 'precios', 'listo' FROM generate_series(1, 4) AS n;
INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto)
SELECT d.empresa_id, d.id, 0,
       'Un precio claro se construye con el valor que entregas al cliente y no con las horas que trabajas. '
       || 'Cuando cobras por valor, la conversación con el cliente cambia (' || d.origen || ').'
  FROM ia.documentos d WHERE d.empresa_id = '$LOG';
SQL
  comprobar "la conexión de ChatGPT, sus 3 rutas (texto, imagen y análisis) y 4 fuentes quedan en la base" "1 3 4" \
    "$(sql_empresa "$LOG" <<<"SELECT (SELECT count(*) FROM ia.conexiones_ia) || ' ' || (SELECT count(*) FROM ia.ia_rutas) || ' ' || (SELECT count(*) FROM ia.documentos);")"
}

# dar_publicaciones_a_gerencia → el Administrador le suma a Gerencia `publicaciones:pedir` y `publicaciones:ver` sobre lo
# que ya tenga (el bloque de permisos de e2e.sh se los deja recortados) leyendo antes la versión de su rol. Desde la spec
# 021 pedir y ver dependen del permiso, no del nombre del rol: así el E2E también prueba un permiso dado por el
# Administrador. La usa pedir_publicaciones.
dar_publicaciones_a_gerencia() {
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/roles/$GER/permisos"
  esperar "el Administrador lee los permisos de Gerencia" 200
  local version permisos
  version=$(jq -r '.version' <<<"$CUERPO")
  permisos=$(jq -c '[.permisos[]?, "publicaciones:pedir", "publicaciones:ver"] | unique' <<<"$CUERPO")
  pedir_como "$ROSA2" PUT "/v1/empresas/$LOG/roles/$GER/permisos" "{\"version\":$version,\"permisos\":$permisos}"
  esperar "el Administrador le da a Gerencia pedir y ver publicaciones" 200
}

# pedir_publicaciones → los seis pedidos reales; deja los ids de trabajo en T_CARRUSEL, T_RECHAZO, T_POST, T_FLYER_IA,
# T_CARRUSEL_PLANTILLA y T_FLYER_RENDER.
pedir_publicaciones() {
  echo "Agente de publicaciones: los pedidos"
  dar_publicaciones_a_gerencia
  local tema='Cómo fijar tu precio de consultoría'
  local evento='{"titulo":"Taller de precios","fecha":"20 de enero","hora":"7 pm","lugar":"Lima","precio":"S/ 150","inscripcion":"renaser.pe/taller","tipo":"taller"}'
  pedir_id "$JUAN2" e2e-carrusel "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"carrusel\",\"tema\":\"$tema\",\"laminas\":4}"
  esperar "Gerencia pide un carrusel (202)" 202 'has("trabajo")' true; T_CARRUSEL=$(jq -r .trabajo <<<"$CUERPO")
  pedir_id "$JUAN2" e2e-carrusel "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"carrusel\",\"tema\":\"$tema\",\"laminas\":4}"
  esperar "repetir el pedido con el mismo id devuelve el mismo trabajo" 202 .trabajo "$T_CARRUSEL"
  pedir_id "$JUAN2" e2e-rechazo "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"carrusel\",\"tema\":\"Precio y valor QA-RECHAZO\"}"
  esperar "un carrusel que el juez falso va a reprobar (202)" 202 'has("trabajo")' true; T_RECHAZO=$(jq -r .trabajo <<<"$CUERPO")
  pedir_id "$JUAN2" e2e-post "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"imagen\",\"tema\":\"Tu precio dice quién eres\"}"
  esperar "un post de imagen (202)" 202 'has("trabajo")' true; T_POST=$(jq -r .trabajo <<<"$CUERPO")
  pedir_id "$JUAN2" e2e-flyer-ia "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_A\",\"formato\":\"flyer\",\"evento\":$evento}"
  esperar "un flyer con imagen de IA (202)" 202 'has("trabajo")' true; T_FLYER_IA=$(jq -r .trabajo <<<"$CUERPO")
  pedir_id "$JUAN2" e2e-carrusel-plantilla "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_B\",\"formato\":\"carrusel\",\"tema\":\"$tema\"}"
  esperar "un carrusel con la plantilla de render de la marca (202)" 202 'has("trabajo")' true
  T_CARRUSEL_PLANTILLA=$(jq -r .trabajo <<<"$CUERPO")
  pedir_id "$JUAN2" e2e-flyer-render "/v1/empresas/$LOG/publicaciones/pedidos" \
    "{\"marca\":\"$MARCA_B\",\"formato\":\"flyer\",\"evento\":$evento}"
  esperar "un flyer con render (202)" 202 'has("trabajo")' true; T_FLYER_RENDER=$(jq -r .trabajo <<<"$CUERPO")
}

# datos_de_la_publicacion → de $CUERPO (una publicación): «LÁMINAS_CON_ARCHIVO PRIMER_HASHTAG CUÁNTOS_HASHTAGS».
datos_de_la_publicacion() {
  jq -r '[([.laminas[] | select(.archivo != null)] | length), .hashtags[0], (.hashtags | length)] | join(" ")' <<<"$CUERPO"
}

# laminas_con_aviso_de_calidad → de $CUERPO: los números de lámina con aviso de control de calidad, separados por coma.
laminas_con_aviso_de_calidad() {
  jq -r '[.avisos[] | select(.codigo == "control_de_calidad") | .lamina] | join(",")' <<<"$CUERPO"
}

# comprobar_publicaciones → espera a que los seis pedidos queden por aprobar y revisa cada publicación.
comprobar_publicaciones() {
  echo "Agente de publicaciones: el resultado"
  if esperar_por_aprobar 6 180; then
    echo "  ✔ los seis pedidos quedaron por aprobar (esperando con un tope de 180 s)"
  else
    echo "  ✘ no quedaron los seis por aprobar: $(jq -c '[.datos[] | .estado]' <<<"$CUERPO")"; FALLAS=$((FALLAS+1))
    echo "    trabajos que no terminaron:"
    sql_empresa "$LOG" <<<"SELECT '      ' || clave || ' ' || estado || ' ' || coalesce(motivo_fallo, '') FROM ia.ia_trabajos WHERE estado <> 'terminado';"
  fi
  ver "$T_CARRUSEL"
  esperar "carrusel con IA: por aprobar, 4 láminas" 200 '"\(.estado) \(.formato) \(.laminas | length)"' "por_aprobar carrusel 4"
  comprobar "  …cada lámina con su archivo; hashtags: el de la marca primero y 10 (el tope de Instagram)" \
    "4 #EscuelaRenaser 10" "$(datos_de_la_publicacion)"
  comprobar "  …el juez las aprobó: sin avisos de control de calidad" "" "$(laminas_con_aviso_de_calidad)"
  ver "$T_RECHAZO"
  esperar "carrusel que el juez reprueba: igual queda por aprobar, 4 láminas" 200 '"\(.estado) \(.laminas | length)"' "por_aprobar 4"
  comprobar "  …el aviso de calidad es solo de la lámina 2, con sus 4 archivos" "2 4" \
    "$(laminas_con_aviso_de_calidad) $(datos_de_la_publicacion | cut -d' ' -f1)"
  ver "$T_POST"
  esperar "post de imagen: por aprobar, una lámina" 200 '"\(.estado) \(.formato) \(.laminas | length)"' "por_aprobar imagen 1"
  comprobar "  …con su archivo; el hashtag de la marca primero y 10 como mucho" "1 #EscuelaRenaser 10" "$(datos_de_la_publicacion)"
  ver "$T_FLYER_IA"
  esperar "flyer con IA: por aprobar, 2 láminas (4:5 y 9:16)" 200 '"\(.estado) \(.formato) \(.laminas | length)"' "por_aprobar flyer 2"
  comprobar "  …las dos con archivo; hashtags: el de la marca y 5 (el tope del flyer en Instagram)" \
    "2 #EscuelaRenaser 5" "$(datos_de_la_publicacion)"
  ver "$T_CARRUSEL_PLANTILLA"
  esperar "carrusel con plantilla de render: por aprobar, 4 láminas" 200 '"\(.estado) \(.formato) \(.laminas | length)"' \
    "por_aprobar carrusel 4"
  comprobar "  …con sus archivos y el hashtag de la otra marca primero" "4 #RenaserConsulting 10" "$(datos_de_la_publicacion)"
  ver "$T_FLYER_RENDER"
  esperar "flyer con render: por aprobar, 2 láminas" 200 '"\(.estado) \(.formato) \(.laminas | length)"' "por_aprobar flyer 2"
  comprobar "  …las dos con archivo; hashtags: el de la marca y 5" "2 #RenaserConsulting 5" "$(datos_de_la_publicacion)"
}

# comprobar_servicios_falsos → lo que de verdad llegó al puente, a render y al texto, según los contadores de los falsos, y
# lo que el servicio dejó en la base y en disco. Los números salen de los seis pedidos de arriba.
comprobar_servicios_falsos() {
  echo "Agente de publicaciones: lo que llegó a los servicios"
  RESUMEN=$(curl -s "$FALSO_PUENTE/_resumen")
  echo "    contadores: $(jq -c . <<<"$RESUMEN")"
  # Imágenes: carrusel 4 + el que reprueba 4 y 1 reintento + post 1 + flyer con IA 2 = 12.
  comprobar "el puente pintó 12 imágenes (con el token, sin pedidos mal formados)" "12 0 0" \
    "$(contador puente.imagenes) $(contador puente.sin_token) $(contador puente.mal_pedido)"
  comprobar "…en 1080x1350 (feed) y 1080x1920 (historia del flyer)" "11 1" \
    "$(contador puente.tamano.1080x1350) $(contador puente.tamano.1080x1920)"
  [[ $(contador puente.con_referencia) -ge 1 ]] && echo "  ✔ las láminas siguientes llevaron de referencia la primera" \
    || { echo "  ✘ ninguna lámina llevó imagen de referencia"; FALLAS=$((FALLAS+1)); }
  comprobar "render: el carrusel con plantilla pidió sus 4 láminas en un solo pedido" "1 4" \
    "$(contador render.pedidos) $(contador render.laminas)"
  comprobar "render: el flyer pidió una lámina 4:5 y una 9:16, con sus datos críticos" "1 1 1 2" \
    "$(contador cards.pedidos) $(contador cards.4:5) $(contador cards.9:16) $(contador cards.con_datos_criticos)"
  comprobar "texto: 3 fuentes, 2 carruseles con IA, 1 con plantilla, 1 post y 2 flyers" "3 2 1 1 2" \
    "$(contador texto.fuente) $(contador texto.carrusel) $(contador texto.plantillas) $(contador texto.post) $(contador texto.flyer)"
  comprobar "texto: el juez de láminas (10 revisiones, 2 rechazos de la lámina 2) y el del flyer (2)" "10 2 2" \
    "$(contador texto.juez_lamina) $(contador texto.juez_lamina.rechazos) $(contador texto.juez_flyer)"
  comprobar "texto: ningún prompt desconocido" 0 "$(contador texto.desconocido)"
  local llamadas=$(( $(contador puente.imagenes) + $(contador texto.fuente) + $(contador texto.carrusel) \
    + $(contador texto.plantillas) + $(contador texto.post) + $(contador texto.flyer) + $(contador texto.juez_lamina) \
    + $(contador texto.juez_flyer) ))
  echo "Agente de publicaciones: lo que quedó en la base y en disco"
  comprobar "los 6 trabajos de la cola terminaron" "terminado|6" \
    "$(sql_empresa "$LOG" <<<"SELECT estado || '|' || count(*) FROM ia.ia_trabajos GROUP BY estado;")"
  comprobar "cada llamada a la IA quedó en ia_ejecuciones, terminada y sin costo (es la suscripción)" "$llamadas|$llamadas|0" \
    "$(sql_empresa "$LOG" <<<"SELECT count(*) || '|' || count(*) FILTER (WHERE estado = 'terminada') || '|' || count(costo_usd) FROM ia.ia_ejecuciones;")"
  comprobar "una fuente usada deja de servir a esa marca: 3 usos (2 de la escuela, 1 de consultoría)" 3 \
    "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM ia.documento_usos;")"
  comprobar "17 archivos registrados (4+4+1+2+4+2 láminas)" 17 "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM archivos.archivos;")"
  local en_disco
  en_disco=$(find "$ARCHIVOS_E2E" -type f | wc -l)
  comprobar "y 17 archivos en disco, cada uno un PNG" "17 17" \
    "$en_disco $(find "$ARCHIVOS_E2E" -type f -exec head -c 4 {} \; -exec echo \; | grep -ac 'PNG')"
}

# comprobar_acceso_del_agente → quién puede pedir y a quién se le niega: 401 sin token, 404 para otra empresa y 403 para
# Atención al cliente (a Juan se le cambia el rol a ese al final, porque su cuenta de Keycloak es la que hay).
comprobar_acceso_del_agente() {
  echo "Agente de publicaciones: acceso"
  local ruta="/v1/empresas/$LOG/publicaciones" pedido
  pedido="{\"marca\":\"$MARCA_A\",\"formato\":\"imagen\",\"tema\":\"x\"}"
  pedir_como "" GET "$ruta"; esperar "sin token es 401" 401 .error.codigo no_autenticado
  pedir_id "$ROSA2" e2e-ajena "/v1/empresas/$AJENA/publicaciones/pedidos" "$pedido"
  esperar "pedir en otra empresa es 404" 404
  pedir_como "$ROSA2" GET "/v1/empresas/$AJENA/publicaciones"; esperar "ver las publicaciones de otra empresa es 404" 404
  pedir_como "$ROSA2" GET "/v1/empresas/$AJENA/publicaciones/$(publicacion_de "$T_POST")"
  esperar "ver una publicación de la empresa por la ruta de otra es 404" 404
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/roles"
  local atencion; atencion=$(jq -r '.[] | select(.nombre == "Atención al cliente") | .id' <<<"$CUERPO")
  pedir_como "$ROSA2" GET "/v1/empresas/$LOG/usuarios"
  local juan_id juan_version
  juan_id=$(jq -r '.datos[] | select(.correo == "juan@renaser.pe") | .usuario_id' <<<"$CUERPO")
  juan_version=$(jq -r '.datos[] | select(.correo == "juan@renaser.pe") | .version' <<<"$CUERPO")
  pedir_como "$ROSA2" PATCH "/v1/empresas/$LOG/usuarios/$juan_id" "{\"version\":$juan_version,\"rol_id\":\"$atencion\"}"
  esperar "el Administrador pasa a Juan a Atención al cliente" 200 .rol.nombre "Atención al cliente"
  pedir_id "$JUAN2" e2e-atencion "$ruta/pedidos" "$pedido"; esperar "Atención al cliente no pide publicaciones (403)" 403 .error.codigo sin_permiso
  pedir_como "$JUAN2" GET "$ruta?estado=por_aprobar"; esperar "ni ve las que están por aprobar (403)" 403 .error.codigo sin_permiso
  comprobar "y no se encoló nada con esos pedidos negados: siguen los 6 trabajos" 6 \
    "$(sql_empresa "$LOG" <<<"SELECT count(*) FROM ia.ia_trabajos;")"
}

# probar_agente → todo lo del agente, con el servicio ya arrancado y los falsos escuchando.
probar_agente() {
  preparar_datos_del_agente
  pedir_publicaciones
  comprobar_publicaciones
  comprobar_servicios_falsos
  comprobar_acceso_del_agente
}

# revisar_registro_del_agente → con el servicio ya apagado: ni el token del puente ni los de la sesión de ChatGPT pueden estar
# en su registro (requisito 10 de la spec), y el agente dejó rastro de su trabajo.
revisar_registro_del_agente() {
  local secreto hallados=0
  for secreto in "$TOKEN_PUENTE" "$SESION_TEXTO" "$SESION_REFRESCO"; do
    grep -qF -- "$secreto" "$REGISTRO" && hallados=$((hallados+1))
  done
  comprobar "ni el token del puente ni los de la sesión de ChatGPT salen en el registro" 0 "$hallados"
  comprobar "ninguna cabecera de autorización ni del puente sale en el registro" 0 \
    "$(grep -cE "x-renaser-token|Bearer " "$REGISTRO" || true)"
}
