#!/usr/bin/env bash
# Importa la biblioteca de fuentes de n8n (tablas `source_item` y `source_chunk`) a `ia.documentos` y
# `ia.documento_fragmentos` de UNA empresa del CRM (spec 012, T7). Mira el README de esta carpeta antes de correrlo.
#
#   URL_N8N=<base de n8n> URL_CRM_APP=<base del CRM como crm_app> \
#     importar-biblioteca.sh <uuid de la empresa> [--simular] [--publicadas]
#
#   URL_N8N            base de n8n (solo se LEE: la sesión va en solo lectura)
#   URL_CRM_APP        base del CRM con el usuario crm_app (no superusuario: así rige la seguridad por fila)
#   MARCAS_POR_CUENTA  opcional, «cuenta=uuid,cuenta=uuid»: a qué marca va cada `account_hint` de n8n; sin mapa, común
#   PSQL               opcional, el comando del cliente (por defecto `psql`); sin psql instalado:
#                      PSQL="docker run --rm -i --network host postgres:18 psql"
#   --simular          hace todo y deshace al final: solo muestra cuántos entrarían
#   --publicadas       además anota qué fuentes ya usó cada marca, según known_published_source de n8n (cuenta + fuente);
#                      la cuenta se pasa a marca con MARCAS_POR_CUENTA, y una cuenta sin marca se cuenta como omitida
#
# Se puede repetir: lo que ya está (por empresa + origen `n8n:<id>`, y por documento + orden) no se duplica ni se pisa.
# Los archivos intermedios (formato de texto de COPY, que escapa saltos de línea y barras: un texto con una línea «\.» no
# corta la carga) viven en una carpeta temporal privada que se borra al terminar, y las URL nunca se imprimen.
set -euo pipefail

uso() { echo "uso: URL_N8N=… URL_CRM_APP=… $0 <uuid de la empresa> [--simular] [--publicadas]" >&2; exit 2; }

empresa=${1:-}
[[ $empresa =~ ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$ ]] || uso
shift
simular=0
publicadas=0
for arg in "$@"; do
  case $arg in
    --simular) simular=1 ;;
    --publicadas) publicadas=1 ;;
    *) uso ;;
  esac
done
[[ -n ${URL_N8N:-} && -n ${URL_CRM_APP:-} ]] || { echo "faltan URL_N8N y URL_CRM_APP" >&2; exit 2; }
marcas=${MARCAS_POR_CUENTA:-}
# El mapa solo puede tener «cuenta=uuid» separados por comas: se pasa a SQL como texto y se valida aquí.
if [[ -n $marcas ]] && ! [[ $marcas =~ ^[A-Za-z0-9_.-]+=[0-9a-fA-F-]{36}(,[A-Za-z0-9_.-]+=[0-9a-fA-F-]{36})*$ ]]; then
  echo "MARCAS_POR_CUENTA debe ser cuenta=uuid,cuenta=uuid" >&2
  exit 2
fi
read -r -a psql <<<"${PSQL:-psql}"

carpeta=$(mktemp -d "${TMPDIR:-/tmp}/biblioteca-n8n.XXXXXX")
chmod 700 "$carpeta"
trap 'rm -rf "$carpeta"' EXIT

# 1. Exportar de n8n, en solo lectura. Solo las fuentes con fragmentos; el embedding no se lleva (el CRM aún no tiene modelo).
exportar() { # <archivo> <consulta COPY>
  "${psql[@]}" "$URL_N8N" -X -q -v ON_ERROR_STOP=1 \
    -c "SET default_transaction_read_only = on" -c "COPY ($2) TO STDOUT" >"$carpeta/$1"
}
exportar documentos.tsv "SELECT s.id::text, s.title, s.theme, coalesce(nullif(s.media_url, ''), s.transcript_url), s.status, s.account_hint
  FROM source_item s WHERE EXISTS (SELECT 1 FROM source_chunk c WHERE c.source_id = s.id) ORDER BY s.created_at, s.id"
exportar fragmentos.tsv "SELECT source_id::text, idx, content FROM source_chunk ORDER BY source_id, idx"
: >"$carpeta/publicadas.tsv"
if [[ $publicadas -eq 1 ]]; then
  exportar publicadas.tsv "SELECT DISTINCT brand, source_id::text FROM known_published_source"
fi

# 2. Cargar en el CRM como crm_app, en UNA transacción con la empresa fijada. Los datos viajan por la entrada estándar
# (COPY … FROM STDIN), así el cliente puede ser local o un contenedor.
if [[ $simular -eq 1 ]]; then final="ROLLBACK;"; else final="COMMIT;"; fi
{
  cat <<'SQL'
BEGIN;
SELECT set_config('app.empresa_id', :'empresa_id', true) \gset
CREATE TEMP TABLE n8n_documentos (id text, titulo text, tema text, enlace text, estado text, cuenta text) ON COMMIT DROP;
COPY n8n_documentos FROM STDIN;
SQL
  cat "$carpeta/documentos.tsv"
  printf '%s\n' '\.' 'CREATE TEMP TABLE n8n_fragmentos (documento text, orden integer, texto text) ON COMMIT DROP;' \
    'COPY n8n_fragmentos FROM STDIN;'
  cat "$carpeta/fragmentos.tsv"
  printf '%s\n' '\.' 'CREATE TEMP TABLE n8n_publicadas (cuenta text, documento text) ON COMMIT DROP;' \
    'COPY n8n_publicadas FROM STDIN;'
  cat "$carpeta/publicadas.tsv"
  printf '%s\n' '\.'
  cat <<'SQL'
CREATE TEMP TABLE n8n_marcas ON COMMIT DROP AS
  SELECT split_part(x, '=', 1) AS cuenta, split_part(x, '=', 2)::uuid AS marca_id
  FROM string_to_table(:'marcas', ',') AS x WHERE x <> '';

\echo Documentos nuevos:
WITH nuevos AS (
  INSERT INTO ia.documentos (empresa_id, marca_id, titulo, origen, tema, enlace, estado)
  SELECT :'empresa_id'::uuid, m.marca_id, coalesce(nullif(left(btrim(d.titulo), 300), ''), '(sin título)'),
         'n8n:' || d.id, left(nullif(btrim(d.tema), ''), 200), left(nullif(btrim(d.enlace), ''), 2000),
         CASE d.estado WHEN 'INDEXED' THEN 'listo' WHEN 'PENDING' THEN 'procesando' ELSE 'fallido' END
  FROM n8n_documentos d LEFT JOIN n8n_marcas m ON m.cuenta = d.cuenta
  ON CONFLICT (empresa_id, origen) DO NOTHING
  RETURNING 1)
SELECT count(*) FROM nuevos;

\echo Fragmentos nuevos:
WITH nuevos AS (
  INSERT INTO ia.documento_fragmentos (empresa_id, documento_id, orden, texto)
  SELECT :'empresa_id'::uuid, d.id, f.orden, f.texto
  FROM n8n_fragmentos f
  JOIN ia.documentos d ON d.empresa_id = :'empresa_id'::uuid AND d.origen = 'n8n:' || f.documento
  WHERE f.orden >= 0 AND char_length(btrim(f.texto)) BETWEEN 1 AND 20000
  ON CONFLICT (empresa_id, documento_id, orden) DO NOTHING
  RETURNING 1)
SELECT count(*) FROM nuevos;

\echo Fragmentos omitidos por vacíos o de más de 20000 caracteres:
SELECT count(*) FROM n8n_fragmentos WHERE orden < 0 OR char_length(btrim(texto)) NOT BETWEEN 1 AND 20000;

\echo Fuentes marcadas como usadas por su marca:
WITH marcadas AS (
  INSERT INTO ia.documento_usos (empresa_id, marca_id, documento_id)
  SELECT :'empresa_id'::uuid, m.marca_id, d.id
  FROM n8n_publicadas p
  JOIN n8n_marcas m ON m.cuenta = p.cuenta
  JOIN ia.documentos d ON d.empresa_id = :'empresa_id'::uuid AND d.origen = 'n8n:' || p.documento
  ON CONFLICT (empresa_id, marca_id, documento_id) DO NOTHING
  RETURNING 1)
SELECT count(*) FROM marcadas;

\echo Usos omitidos por una cuenta sin marca o una fuente que no se importó:
SELECT count(*) FROM n8n_publicadas p
WHERE NOT EXISTS (SELECT 1 FROM n8n_marcas m WHERE m.cuenta = p.cuenta)
   OR NOT EXISTS (SELECT 1 FROM ia.documentos d WHERE d.empresa_id = :'empresa_id'::uuid AND d.origen = 'n8n:' || p.documento);
SQL
  printf '%s\n' "$final"
} | "${psql[@]}" "$URL_CRM_APP" -X -q -v ON_ERROR_STOP=1 -v "empresa_id=$empresa" -v "marcas=$marcas" -t -A
[[ $simular -eq 1 ]] && echo "(simulación: no se guardó nada)"
exit 0
