-- Módulo empresas (ARCH-04): su esquema, su tabla y su propio registro de migraciones (empresas._sqlx_migrations).
-- Una migración ya fusionada no se edita: se escribe otra.
CREATE SCHEMA IF NOT EXISTS empresas;

CREATE TABLE empresas.empresas (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    nombre         text        NOT NULL CHECK (char_length(nombre) BETWEEN 2 AND 120),
    slug           text        NOT NULL CONSTRAINT empresas_slug_unico UNIQUE
                               CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND char_length(slug) BETWEEN 3 AND 40),
    ruc            text        CONSTRAINT empresas_ruc_unico UNIQUE CHECK (ruc ~ '^[0-9]{11}$'),
    zona_horaria   text        NOT NULL DEFAULT 'America/Lima',
    estado         text        NOT NULL DEFAULT 'activa' CHECK (estado IN ('activa', 'suspendida')),
    version        integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    actualizado_en timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX empresas_por_estado ON empresas.empresas (estado, id);

-- Mínimo privilegio: las migraciones las corre el dueño de las tablas (crm_migraciones); la app usa crm_app, que solo
-- lee, crea y actualiza. No puede borrar (borrar es desactivar) ni cambiar la estructura.
-- El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA empresas TO crm_app;
GRANT SELECT, INSERT, UPDATE ON empresas.empresas TO crm_app;
