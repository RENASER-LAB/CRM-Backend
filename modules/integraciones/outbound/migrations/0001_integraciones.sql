-- Módulo integraciones (ARCH-04): su esquema y su propio registro de migraciones (integraciones._sqlx_migrations). Spec 023, P13
-- (decisión del dueño, 2026-12-17): la tabla `integraciones` del diseño (docs/bd/modelo.txt, grupo «canales»; docs/bd/bd.sql), la
-- autorización de una empresa en Meta o TikTok. Depende de empresas.empresas y usuarios.membresias: corre después de empresas y
-- usuarios. Una migración ya fusionada no se edita.
--
-- El token NUNCA va en la base: `secreto_ref` dice dónde está guardado. Publicar es simulado y no lo lee; la lectura de
-- Pixels y de Lead Ads (spec 024) lo lee por integraciones-api. La llenará la spec de las cuentas reales. Por eso crm_app solo puede leer e insertar, y cambiar el estado
-- y las fechas de verificación; sin DELETE (borrar es revocar, y queda el rastro).
--
-- Diferencias con el diseño: se agregan CHECK que el diseño no escribe (textos no vacíos y `expira_en` posterior a `conectada_en`).
-- La clave foránea de `conversaciones.canales.integracion_id` hacia esta tabla es de conversaciones (spec 026, migración 0003) y
-- no se agrega aquí: una migración de un módulo no cambia el esquema de otro.
CREATE SCHEMA IF NOT EXISTS integraciones;

CREATE TABLE integraciones.integraciones (
    id            uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id    uuid        NOT NULL CONSTRAINT integraciones_empresa REFERENCES empresas.empresas (id),
    proveedor     text        NOT NULL CONSTRAINT integraciones_proveedor_valido CHECK (proveedor IN ('meta', 'tiktok')),
    -- bisu: el token de Meta para socios tecnológicos, no caduca.
    tipo_token    text        NOT NULL CONSTRAINT integraciones_tipo_token_valido
                              CHECK (tipo_token IN ('bisu', 'usuario', 'tiktok_usuario')),
    -- Cartera de negocio en Meta o cuenta en TikTok.
    id_externo    text        NOT NULL CONSTRAINT integraciones_id_externo_con_texto CHECK (btrim(id_externo) <> ''),
    -- Dónde está guardado el token. El token nunca va en la base.
    secreto_ref   text        NOT NULL CONSTRAINT integraciones_secreto_ref_con_texto CHECK (btrim(secreto_ref) <> ''),
    conectada_por uuid        NOT NULL,
    estado        text        NOT NULL CONSTRAINT integraciones_estado_valido
                              CHECK (estado IN ('activa', 'por_renovar', 'vencida', 'revocada')),
    -- Vacío si no caduca.
    expira_en     timestamptz,
    -- Meta pide revisar el token al menos una vez al día.
    verificada_en timestamptz,
    conectada_en  timestamptz NOT NULL,
    CONSTRAINT integraciones_pk PRIMARY KEY (id),
    CONSTRAINT integraciones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT integraciones_externa_unica UNIQUE (empresa_id, proveedor, id_externo),
    CONSTRAINT integraciones_conectada_por FOREIGN KEY (empresa_id, conectada_por)
        REFERENCES usuarios.membresias (empresa_id, id),
    CONSTRAINT integraciones_expira_despues CHECK (expira_en IS NULL OR expira_en > conectada_en)
);

CREATE INDEX integraciones_por_conectada_por ON integraciones.integraciones (empresa_id, conectada_por);

-- Seguridad por fila: solo se ve y se escribe la empresa fijada en app.empresa_id. FORCE hace que valga también para el dueño.
ALTER TABLE integraciones.integraciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE integraciones.integraciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON integraciones.integraciones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio y sin DELETE: el rol crm_app lo crean deploy/local/bd-inicio.sql y scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA integraciones TO crm_app;
GRANT SELECT, INSERT ON integraciones.integraciones TO crm_app;
GRANT UPDATE (estado, expira_en, verificada_en) ON integraciones.integraciones TO crm_app;
