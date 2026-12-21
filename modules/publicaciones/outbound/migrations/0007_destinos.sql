-- Spec 023 (aprobar y publicar, decisiones del dueño del 2026-12-17): dónde sale cada publicación, cada intento de salir y lo que
-- mide la red. Apunta a conversaciones.canales (los canales son del módulo de chats, P13; claves foráneas entre módulos aprobadas
-- el 2026-12-15): corre después de conversaciones (apps/api/src/lib.rs, `migrar`). Diferencias con el diseño (docs/bd/):
--   1. publicacion_destinos: estados ampliados a la máquina de n8n (P8-A: programada, publicando, reintento, sin_confirmar,
--      publicada, fallida, cancelada) con `intentos`, `siguiente_intento_en`, `arrendado_hasta` (el reclamo, 023-R12), `enlace` (el
--      permalink de n8n), `detalle` (avisos como «enviado a la bandeja de TikTok»), `aprobada_en` (desde cuándo puede salir: los
--      destinos que Marketing fija antes de aprobar no salen hasta que se aprueba, P2-A), `medido_el` (el último día medido) y
--      `actualizado_en`. CHECK de coherencia por estado.
--   2. destino_intentos (tabla nueva, la `publish_attempt` de n8n): un intento por fila, solo INSERT. La solicitud lleva ids, red y
--      largos; nunca tokens ni el texto completo (023-R21).
--   3. destino_metricas: cifras no negativas; medir dos veces el mismo día reemplaza la fila (UPDATE solo de las cifras, 023-R19).
-- Sin DELETE en ninguna: quitar un destino es cancelarlo y volver a agregarlo reutiliza su fila (única por canal y ubicación).

CREATE TABLE publicaciones.publicacion_destinos (
    id                   uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id           uuid        NOT NULL,
    publicacion_id       uuid        NOT NULL,
    canal_id             uuid        NOT NULL,
    ubicacion            text        NOT NULL CONSTRAINT publicacion_destinos_ubicacion_valida
                                     CHECK (ubicacion IN ('feed', 'historia', 'reel')),
    estado               text        NOT NULL CONSTRAINT publicacion_destinos_estado_valido
                                     CHECK (estado IN ('programada', 'publicando', 'reintento', 'sin_confirmar', 'publicada',
                                                       'fallida', 'cancelada')),
    programada_para      timestamptz,
    aprobada_en          timestamptz,
    publicada_en         timestamptz,
    id_externo           text        CONSTRAINT publicacion_destinos_id_externo_largo CHECK (char_length(id_externo) <= 300),
    enlace               text        CONSTRAINT publicacion_destinos_enlace_largo CHECK (char_length(enlace) <= 300),
    detalle              text        CONSTRAINT publicacion_destinos_detalle_largo CHECK (char_length(detalle) <= 300),
    error                text        CONSTRAINT publicacion_destinos_error_largo CHECK (char_length(error) <= 300),
    intentos             smallint    NOT NULL DEFAULT 0 CONSTRAINT publicacion_destinos_intentos_no_negativos
                                     CHECK (intentos >= 0),
    siguiente_intento_en timestamptz,
    arrendado_hasta      timestamptz,
    medido_el            date,
    actualizado_en       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT publicacion_destinos_pk PRIMARY KEY (id),
    CONSTRAINT publicacion_destinos_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT publicacion_destinos_unico UNIQUE (empresa_id, publicacion_id, canal_id, ubicacion),
    CONSTRAINT publicacion_destinos_publicacion FOREIGN KEY (empresa_id, publicacion_id)
        REFERENCES publicaciones.publicaciones (empresa_id, id),
    CONSTRAINT publicacion_destinos_canal FOREIGN KEY (empresa_id, canal_id)
        REFERENCES conversaciones.canales (empresa_id, id),
    CONSTRAINT publicacion_destinos_programada_con_hora CHECK (estado <> 'programada' OR programada_para IS NOT NULL),
    CONSTRAINT publicacion_destinos_publicada_completa
        CHECK (estado <> 'publicada' OR (id_externo IS NOT NULL AND publicada_en IS NOT NULL)),
    CONSTRAINT publicacion_destinos_fallida_con_error CHECK (estado <> 'fallida' OR error IS NOT NULL),
    CONSTRAINT publicacion_destinos_publicando_con_arriendo CHECK (estado <> 'publicando' OR arrendado_hasta IS NOT NULL),
    CONSTRAINT publicacion_destinos_reintento_con_hora CHECK (estado <> 'reintento' OR siguiente_intento_en IS NOT NULL)
);

-- El reclamo del trabajador: lo listo para salir, por hora.
CREATE INDEX publicacion_destinos_para_reclamar ON publicaciones.publicacion_destinos (estado, programada_para)
    WHERE estado IN ('programada', 'reintento', 'publicando', 'sin_confirmar');
-- Los destinos de una publicación y el calendario de una empresa.
CREATE INDEX publicacion_destinos_por_publicacion ON publicaciones.publicacion_destinos (empresa_id, publicacion_id);
CREATE INDEX publicacion_destinos_por_hora ON publicaciones.publicacion_destinos (empresa_id, programada_para);
CREATE INDEX publicacion_destinos_por_canal ON publicaciones.publicacion_destinos (empresa_id, canal_id);

CREATE TABLE publicaciones.destino_intentos (
    id         uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id uuid        NOT NULL,
    destino_id uuid        NOT NULL,
    n          smallint    NOT NULL CONSTRAINT destino_intentos_n_no_negativo CHECK (n >= 0),
    modo       text        NOT NULL CONSTRAINT destino_intentos_modo_valido CHECK (modo IN ('simulado')),
    solicitud  jsonb       NOT NULL,
    respuesta  jsonb       NOT NULL,
    estado     text        NOT NULL,
    creado_en  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT destino_intentos_pk PRIMARY KEY (id),
    CONSTRAINT destino_intentos_destino FOREIGN KEY (empresa_id, destino_id)
        REFERENCES publicaciones.publicacion_destinos (empresa_id, id)
);
CREATE INDEX destino_intentos_por_destino ON publicaciones.destino_intentos (empresa_id, destino_id, creado_en);

CREATE TABLE publicaciones.destino_metricas (
    empresa_id      uuid    NOT NULL,
    destino_id      uuid    NOT NULL,
    medido_el       date    NOT NULL,
    alcance         integer NOT NULL CONSTRAINT destino_metricas_alcance_no_negativo CHECK (alcance >= 0),
    visualizaciones integer NOT NULL CONSTRAINT destino_metricas_visualizaciones_no_negativas CHECK (visualizaciones >= 0),
    interacciones   integer NOT NULL CONSTRAINT destino_metricas_interacciones_no_negativas CHECK (interacciones >= 0),
    clics           integer NOT NULL CONSTRAINT destino_metricas_clics_no_negativos CHECK (clics >= 0),
    CONSTRAINT destino_metricas_pk PRIMARY KEY (empresa_id, destino_id, medido_el),
    CONSTRAINT destino_metricas_destino FOREIGN KEY (empresa_id, destino_id)
        REFERENCES publicaciones.publicacion_destinos (empresa_id, id)
);

-- Seguridad por fila por empresa en las tres, con FORCE.
ALTER TABLE publicaciones.publicacion_destinos ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_destinos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.publicacion_destinos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE publicaciones.destino_intentos ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.destino_intentos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.destino_intentos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE publicaciones.destino_metricas ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.destino_metricas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.destino_metricas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- El trabajador de salidas recorre los destinos de todas las empresas, solo para verlos y reclamarlos (nunca insertar) y solo en
-- una transacción que fije app.trabajador = 'publicaciones' (el mismo mecanismo de ia y notificaciones). Lo demás (la pieza, el
-- intento, la auditoría, las métricas) lo lee y escribe con la empresa fijada.
CREATE POLICY del_trabajador_ver ON publicaciones.publicacion_destinos FOR SELECT
    USING (current_setting('app.trabajador', true) = 'publicaciones');
CREATE POLICY del_trabajador_actualizar ON publicaciones.publicacion_destinos FOR UPDATE
    USING (current_setting('app.trabajador', true) = 'publicaciones')
    WITH CHECK (current_setting('app.trabajador', true) = 'publicaciones');

-- Mínimo privilegio: sin DELETE; los destinos cambian solo las columnas de su máquina de estados.
GRANT SELECT, INSERT ON publicaciones.publicacion_destinos, publicaciones.destino_intentos, publicaciones.destino_metricas
    TO crm_app;
GRANT UPDATE (estado, programada_para, aprobada_en, publicada_en, id_externo, enlace, detalle, error, intentos,
              siguiente_intento_en, arrendado_hasta, medido_el, actualizado_en)
    ON publicaciones.publicacion_destinos TO crm_app;
GRANT UPDATE (alcance, visualizaciones, interacciones, clics) ON publicaciones.destino_metricas TO crm_app;
