-- Módulo usuarios (ARCH-04): su esquema y su propio registro de migraciones (usuarios._sqlx_migrations).
-- Depende de empresas.empresas: corre después de las migraciones de empresas. Una migración fusionada no se edita.
CREATE SCHEMA IF NOT EXISTS usuarios;

-- La persona, una sola vez aunque trabaje en varias empresas. Es global: no tiene empresa_id.
CREATE TABLE usuarios.usuarios (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    email          text        NOT NULL CONSTRAINT usuarios_email_unico UNIQUE
                               CHECK (email = lower(email) AND char_length(email) <= 254),
    nombre         text        NOT NULL CHECK (char_length(nombre) BETWEEN 2 AND 120),
    estado         text        NOT NULL DEFAULT 'activo' CHECK (estado IN ('activo', 'bloqueado')),
    version        integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    actualizado_en timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE usuarios.roles (
    id         uuid    PRIMARY KEY DEFAULT uuidv7(),
    empresa_id uuid    NOT NULL CONSTRAINT roles_empresa REFERENCES empresas.empresas (id),
    nombre     text    NOT NULL CHECK (char_length(nombre) BETWEEN 2 AND 60),
    es_sistema boolean NOT NULL DEFAULT false,
    CONSTRAINT roles_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT roles_nombre_unico UNIQUE (empresa_id, nombre)
);

CREATE TABLE usuarios.membresias (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT membresias_empresa REFERENCES empresas.empresas (id),
    usuario_id     uuid        NOT NULL CONSTRAINT membresias_usuario REFERENCES usuarios.usuarios (id),
    rol_id         uuid        NOT NULL,
    estado         text        NOT NULL DEFAULT 'activa' CHECK (estado IN ('activa', 'suspendida')),
    version        integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    actualizado_en timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT membresias_unica UNIQUE (empresa_id, usuario_id),
    -- El rol tiene que ser de la misma empresa: la clave incluye empresa_id.
    CONSTRAINT membresias_rol FOREIGN KEY (empresa_id, rol_id) REFERENCES usuarios.roles (empresa_id, id)
);

CREATE INDEX membresias_por_rol ON usuarios.membresias (empresa_id, rol_id);
CREATE INDEX membresias_por_usuario ON usuarios.membresias (usuario_id);

-- Candado por empresa: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada.
-- FORCE hace que la regla valga también para el dueño de las tablas (no para un superusuario: la app no lo es).
ALTER TABLE usuarios.roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE usuarios.roles FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON usuarios.roles
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE usuarios.membresias ENABLE ROW LEVEL SECURITY;
ALTER TABLE usuarios.membresias FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON usuarios.membresias
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app no es dueño de las tablas, así que no puede apagar la seguridad por fila, ni borrar, ni
-- cambiar la estructura. Las migraciones las corre crm_migraciones.
-- El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA usuarios TO crm_app;
GRANT SELECT, INSERT, UPDATE ON usuarios.usuarios, usuarios.roles, usuarios.membresias TO crm_app;
