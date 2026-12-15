-- Spec 012, T6 con la forma común de auditoría de todos los módulos (spec 013, sesión «crm backend»): quién hizo qué sobre qué
-- y con qué resultado. Es un registro: crm_app solo lee y agrega, nunca cambia ni borra una fila.
CREATE TABLE publicaciones.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_valido CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    -- La persona (id de usuario) cuando actúa el equipo; sin llave foránea: usuarios es otro módulo (ARCH-04).
    usuario_id  uuid,
    accion      text        NOT NULL,
    entidad     text        NOT NULL,
    entidad_id  uuid,
    -- {"antes": …, "despues": …}, solo lo que cambió. Nunca secretos ni tokens.
    cambios     jsonb,
    -- La herramienta del agente que hizo el cambio: solo existe cuando actúa la IA.
    herramienta text,
    resultado   text        NOT NULL CONSTRAINT auditoria_resultado_valido CHECK (resultado IN ('hecho', 'negado')),
    id_pedido   text,
    creado_en   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT auditoria_herramienta_solo_ia CHECK (herramienta IS NULL OR actor_tipo = 'ia')
);

CREATE INDEX auditoria_por_entidad ON publicaciones.auditoria (empresa_id, entidad, entidad_id, creado_en DESC);

ALTER TABLE publicaciones.auditoria ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.auditoria FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.auditoria
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

GRANT SELECT, INSERT ON publicaciones.auditoria TO crm_app;
