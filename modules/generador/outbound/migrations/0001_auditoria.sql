CREATE SCHEMA IF NOT EXISTS generador;
CREATE TABLE generador.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_tipo CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 60),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 60),
    entidad_id  uuid,
    cambios     jsonb       CONSTRAINT auditoria_cambios_forma CHECK (
                                cambios IS NULL
                                OR (jsonb_typeof(cambios) = 'object' AND cambios ? 'antes' AND cambios ? 'despues')),
    herramienta text        CHECK (char_length(herramienta) BETWEEN 1 AND 80),
    resultado   text        NOT NULL CONSTRAINT auditoria_resultado CHECK (resultado IN ('hecho', 'negado')),
    id_pedido   text        CONSTRAINT auditoria_id_pedido_largo CHECK (char_length(id_pedido) BETWEEN 1 AND 100),
    creado_en   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT auditoria_herramienta_solo_ia CHECK ((actor_tipo = 'ia') = (herramienta IS NOT NULL)),
    CONSTRAINT auditoria_ia_con_persona CHECK (actor_tipo <> 'ia' OR usuario_id IS NOT NULL),
    CONSTRAINT auditoria_negado_sin_cambios CHECK (resultado = 'hecho' OR cambios IS NULL)
);
CREATE INDEX auditoria_por_empresa ON generador.auditoria (empresa_id, creado_en DESC, id DESC);
ALTER TABLE generador.auditoria ENABLE ROW LEVEL SECURITY;
ALTER TABLE generador.auditoria FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON generador.auditoria
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
GRANT USAGE ON SCHEMA generador TO crm_app;
GRANT SELECT, INSERT ON generador.auditoria TO crm_app;
