-- La auditoría de seguimiento, con la forma común de todos los módulos (spec 013, pieza C). Se escribe en la MISMA transacción que
-- el cambio, nunca se corrige y solo la ve su empresa.
CREATE TABLE seguimiento.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    -- Quién originó el cambio: una persona del equipo, la IA (pide con una herramienta) o el sistema.
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_tipo CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    -- La persona que actuó o en cuyo nombre pidió la IA. Sin clave foránea: las personas son de otro módulo (ARCH-04).
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 60),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 60),
    entidad_id  uuid,
    -- {"antes": …, "despues": …} solo con los campos que cambiaron; nunca secretos, tokens ni datos personales.
    cambios     jsonb       CONSTRAINT auditoria_cambios_forma CHECK (
                                cambios IS NULL
                                OR (jsonb_typeof(cambios) = 'object' AND cambios ? 'antes' AND cambios ? 'despues')),
    herramienta text        CHECK (char_length(herramienta) BETWEEN 1 AND 80),
    resultado   text        NOT NULL CONSTRAINT auditoria_resultado CHECK (resultado IN ('hecho', 'negado')),
    -- El x-request-id, para cruzar con las trazas. Lo manda el cliente: por eso el tope.
    id_pedido   text        CONSTRAINT auditoria_id_pedido_largo CHECK (char_length(id_pedido) BETWEEN 1 AND 100),
    creado_en   timestamptz NOT NULL DEFAULT now(),
    -- La herramienta es solo de la IA y la IA siempre pide en nombre de una persona.
    CONSTRAINT auditoria_herramienta_solo_ia CHECK ((actor_tipo = 'ia') = (herramienta IS NOT NULL)),
    CONSTRAINT auditoria_ia_con_persona CHECK (actor_tipo <> 'ia' OR usuario_id IS NOT NULL),
    -- Lo negado no cambió nada.
    CONSTRAINT auditoria_negado_sin_cambios CHECK (resultado = 'hecho' OR cambios IS NULL)
);

-- La lista de una empresa, de la más nueva a la más vieja, que es como se lee y se pagina.
CREATE INDEX auditoria_por_empresa ON seguimiento.auditoria (empresa_id, creado_en DESC, id DESC);

ALTER TABLE seguimiento.auditoria ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.auditoria FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.auditoria
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: la auditoría nunca se corrige ni se borra. crm_app solo anota y lee: sin UPDATE, DELETE ni TRUNCATE.
GRANT SELECT, INSERT ON seguimiento.auditoria TO crm_app;
