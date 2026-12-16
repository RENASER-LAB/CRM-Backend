-- Spec 012, T1: las marcas de cada empresa (Escuela, Kelin, Paraíso, Consulting). Misma estructura que docs/bd/modelo.txt.
-- Una migración ya fusionada no se edita: esta es nueva. Borrar es archivar (estado), por eso crm_app no puede DELETE.
CREATE TABLE empresas.marcas (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT marcas_empresa REFERENCES empresas.empresas (id),
    nombre         text        NOT NULL CHECK (char_length(nombre) BETWEEN 2 AND 120),
    nombre_corto   text        NOT NULL CHECK (char_length(nombre_corto) BETWEEN 1 AND 30),
    color          text        NOT NULL CHECK (color ~ '^#[0-9a-f]{6}$'),
    estado         text        NOT NULL DEFAULT 'activa' CHECK (estado IN ('activa', 'archivada')),
    version        integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    actualizado_en timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT marcas_nombre_unico UNIQUE (empresa_id, nombre),
    -- Para que las tablas que apuntan a una marca (productos, canales, publicaciones) usen la clave (empresa_id, marca_id) y
    -- la base impida mezclar marcas de otra empresa.
    CONSTRAINT marcas_de_empresa UNIQUE (empresa_id, id)
);

CREATE INDEX marcas_por_estado ON empresas.marcas (empresa_id, estado, id);

-- Candado por empresa: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada.
-- FORCE hace que la regla valga también para el dueño de la tabla (no para un superusuario: la app no lo es).
ALTER TABLE empresas.marcas ENABLE ROW LEVEL SECURITY;
ALTER TABLE empresas.marcas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON empresas.marcas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app lee, crea y actualiza; no borra ni cambia la estructura. USAGE sobre el esquema ya lo da 0001.
GRANT SELECT, INSERT, UPDATE ON empresas.marcas TO crm_app;
