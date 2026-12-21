-- Módulo webhooks (spec 024, T6 parte a; ARCH-04): su esquema y su propio registro de migraciones (webhooks._sqlx_migrations).
-- Corre después de empresas. Dos tablas del diseño (docs/bd/bd.sql), cada una su propio registro (sin auditoría aparte):
--   * webhooks_recibidos: los avisos de proveedores (Meta), guardados una sola vez por (proveedor, id_externo). Global en el
--     diseño: empresa_id nulo hasta saberlo y sin seguridad por fila; ninguna ruta lee su contenido. Suma `intentos` y
--     `proximo_intento_en` (plan §4.3: reintentos de un aviso que falló).
--   * eventos_salida: la cola de salida (Conversions API y la recuperación de un registro completo). Suma `intentos`,
--     `proximo_intento_en` y `error` (reintentos con espera creciente y tope) y `UNIQUE (empresa_id, tipo, entidad_id)` para no
--     duplicar (plan §4.3). `entidad_id` es el id de un lead o, en `registro_completo`, el `registro_id` (sin clave foránea:
--     el diseño lo deja genérico por `tipo`).
CREATE SCHEMA IF NOT EXISTS webhooks;

CREATE TABLE webhooks.webhooks_recibidos (
    id                 uuid        PRIMARY KEY DEFAULT uuidv7(),
    proveedor          text        NOT NULL CHECK (proveedor IN ('meta')),
    id_externo         text        NOT NULL CHECK (char_length(id_externo) BETWEEN 1 AND 200),
    empresa_id         uuid        CONSTRAINT webhooks_recibidos_empresa REFERENCES empresas.empresas (id),
    contenido          jsonb       NOT NULL,
    recibido_en        timestamptz NOT NULL,
    procesado_en       timestamptz,
    -- Un motivo corto, sin datos personales (`sin_empresa`, `empresa_suspendida`, `sin_consentimiento_declarado`…).
    error              text        CHECK (error ~ '^[a-z_]{1,60}$'),
    intentos           smallint    NOT NULL DEFAULT 0 CHECK (intentos >= 0),
    proximo_intento_en timestamptz,
    CONSTRAINT webhooks_recibidos_unico UNIQUE (proveedor, id_externo)
);
CREATE INDEX webhooks_recibidos_por_empresa ON webhooks.webhooks_recibidos (empresa_id);
CREATE INDEX webhooks_recibidos_pendientes ON webhooks.webhooks_recibidos (proximo_intento_en) WHERE procesado_en IS NULL;

CREATE TABLE webhooks.eventos_salida (
    id                 uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id         uuid        NOT NULL CONSTRAINT eventos_salida_empresa REFERENCES empresas.empresas (id),
    tipo               text        NOT NULL CHECK (tipo IN ('meta_lead', 'meta_registro_completo', 'registro_completo')),
    entidad_id         uuid        NOT NULL,
    contenido          jsonb       NOT NULL CHECK (jsonb_typeof(contenido) = 'object'),
    creado_en          timestamptz NOT NULL DEFAULT now(),
    enviado_en         timestamptz,
    intentos           smallint    NOT NULL DEFAULT 0 CHECK (intentos >= 0),
    proximo_intento_en timestamptz,
    error              text        CHECK (error ~ '^[a-z_]{1,60}$'),
    CONSTRAINT eventos_salida_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT eventos_salida_unico UNIQUE (empresa_id, tipo, entidad_id)
);
CREATE INDEX eventos_salida_pendientes ON webhooks.eventos_salida (proximo_intento_en) WHERE enviado_en IS NULL AND error IS NULL;
CREATE INDEX eventos_salida_enviados ON webhooks.eventos_salida (enviado_en) WHERE enviado_en IS NOT NULL;

-- La cola es de cada empresa (seguridad por fila forzada); el trabajador la recorre entera con `app.trabajador = 'webhooks'`,
-- como la cola de IA y la de correo: solo ver, actualizar y purgar lo ya enviado.
ALTER TABLE webhooks.eventos_salida ENABLE ROW LEVEL SECURITY;
ALTER TABLE webhooks.eventos_salida FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON webhooks.eventos_salida
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
CREATE POLICY del_trabajador_ver ON webhooks.eventos_salida FOR SELECT
    USING (current_setting('app.trabajador', true) = 'webhooks');
CREATE POLICY del_trabajador_actualizar ON webhooks.eventos_salida FOR UPDATE
    USING (current_setting('app.trabajador', true) = 'webhooks')
    WITH CHECK (current_setting('app.trabajador', true) = 'webhooks');
CREATE POLICY del_trabajador_purgar ON webhooks.eventos_salida FOR DELETE
    USING (current_setting('app.trabajador', true) = 'webhooks' AND enviado_en IS NOT NULL);

-- Mínimo privilegio: crm_app no es dueño. Lo único que se borra es la purga (avisos procesados y eventos ya enviados).
GRANT USAGE ON SCHEMA webhooks TO crm_app;
GRANT SELECT, INSERT, UPDATE (empresa_id, procesado_en, error, intentos, proximo_intento_en)
    ON webhooks.webhooks_recibidos TO crm_app;
GRANT SELECT, INSERT, UPDATE (contenido, enviado_en, intentos, proximo_intento_en, error)
    ON webhooks.eventos_salida TO crm_app;

-- La única purga de B1 es la de salidas enviadas. Incluso el dueño queda sujeto a la seguridad por fila.
-- El límite del trabajador puede acortar la purga, nunca adelantarla. No se ejecuta dentro de una empresa.
CREATE FUNCTION webhooks.purgar_enviados(antes timestamptz) RETURNS bigint
LANGUAGE sql SECURITY DEFINER STRICT
SET search_path = pg_catalog, pg_temp
AS $$
    WITH borradas AS (
        DELETE FROM webhooks.eventos_salida
        WHERE current_setting('app.trabajador', true) = 'webhooks'
          AND NULLIF(current_setting('app.empresa_id', true), '') IS NULL
          AND enviado_en < LEAST(antes, now() - interval '90 days')
        RETURNING 1
    )
    SELECT count(*) FROM borradas;
$$;
REVOKE ALL ON FUNCTION webhooks.purgar_enviados(timestamptz) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION webhooks.purgar_enviados(timestamptz) TO crm_app;
