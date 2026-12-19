# Extiende la campaña de ensayo de probar_campanas con un borrador independiente para la copia.

# El editor conserva la campaña que publica B1 y modifica solo sus estilos.
probar_editor_local() {
  local VERSION DESTINO ORIGEN FOTO TRABAJO RECURSO
  ORIGEN=${C##*/}
  pedir_como "$COORDINACION" GET "$C/ajustes"
  esperar "Coordinación recupera los ajustes del editor" 200 .ajustes.version 1
  VERSION=$(jq -r .version <<<"$CUERPO")
  pedir_como "$COORDINACION" PUT "$C/ajustes" "$(jq -nc --argjson v "$VERSION" '{version:$v,ajustes:{tema:{"--rn-acento":"#264653"}}}')"
  esperar "el tema se conserva para la generación de la página" 200 '.ajustes.tema["--rn-acento"]' '#264653'

  pedir_como "$COORDINACION" POST "$E/cuestionarios/proponer" "$(jq -nc --arg c "$ORIGEN" '{campana_id:$c,filtro:false}')"
  esperar "el asistente propone un formulario sin descalificar a nadie" 200 '[.preguntas[].opciones[] | select(.descalifica)] | length' 0
  pedir_como "$ROSA" POST "$E/campanas" "$(jq -nc --arg p "$PRODUCTO" '{producto_id:$p,nombre:"Otro taller E2E",frase:"Quiero participar"}')"
  esperar "Rosa crea el borrador de destino para copiar el formulario" 201
  DESTINO="$E/campanas/$(jq -r .id <<<"$CUERPO")"
  pedir_como "$ROSA" PUT "$DESTINO/landing" "$LANDING"
  esperar "el destino cuenta con su propia landing" 200
  VERSION=$(jq -r .version <<<"$CUERPO")
  pedir_como "$ROSA" POST "$DESTINO/cuestionario/copiar" "$(jq -nc --arg c "$ORIGEN" --argjson v "$VERSION" '{origen_id:$c,version:$v}')"
  esperar "la copia conserva las tres preguntas activas" 200 '[.landing.preguntas[] | select(.retirada != true)] | length' 3

  if command -v ffmpeg >/dev/null; then
    pedir_como "$COORDINACION" POST "$C/fotos-ia" "$(jq -nc --arg p "$PONENTE" --arg k "$(cat /proc/sys/kernel/random/uuid)" '{ponente_id:$p,clave:$k,cantidad:1}')"
    esperar "se encola una imagen de ensayo de la ponente" 202
    TRABAJO=$(jq -r .id <<<"$CUERPO")
    for _ in $(seq 1 60); do
      pedir_como "$COORDINACION" GET "$C/generaciones/$TRABAJO"
      case $(jq -r .estado <<<"$CUERPO") in terminado|fallido|cancelado) break;; esac
      sleep 0.2
    done
    esperar "la imagen privada espera la aprobación del equipo" 200 '.archivos | length' 1
    FOTO=$(jq -r '.archivos[0]' <<<"$CUERPO")
    pedir_como "$COORDINACION" POST "$C/fotos-ia/$FOTO/aprobar" "$(jq -nc --arg t "$TRABAJO" '{trabajo_id:$t}')"
    esperar "Coordinación aprueba la foto de ensayo" 200 '.recurso_id | length' 36
    RECURSO=$(jq -r .recurso_id <<<"$CUERPO")
    pedir_como "$COORDINACION" POST "$C/fotos-ia/$FOTO/aprobar" "$(jq -nc --arg t "$TRABAJO" '{trabajo_id:$t}')"
    esperar "la segunda aprobación devuelve el mismo recurso" 200 .recurso_id "$RECURSO"
  fi
}
