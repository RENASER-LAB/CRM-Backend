-- Módulo archivos (ARCH-04): su esquema y su propio registro de migraciones (archivos._sqlx_migrations).
-- Depende de empresas.empresas: corre después de las migraciones de empresas. Una migración fusionada no se edita.
CREATE SCHEMA IF NOT EXISTS archivos;

-- Todo archivo guardado, una sola vez por contenido y empresa. Los bytes viven en el almacén (disco local hoy); aquí
-- queda su registro. No hay FK a membresías: es otro módulo, así que `subido_por` guarda solo su id (spec 012, T2).
CREATE TABLE archivos.archivos (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id uuid        NOT NULL CONSTRAINT archivos_empresa REFERENCES empresas.empresas (id),
    -- La clave del almacén (<empresa>/<huella>), no una ruta que escriba una persona.
    ruta       text        NOT NULL CONSTRAINT archivos_ruta_valida CHECK (char_length(ruta) BETWEEN 1 AND 300),
    -- La misma lista que `TipoMime` del dominio: sumar un tipo es una decisión del dueño y una migración nueva.
    tipo_mime  text        NOT NULL CONSTRAINT archivos_tipo_permitido
                           CHECK (tipo_mime IN ('image/png', 'image/jpeg', 'image/webp', 'video/mp4')),
    bytes      bigint      NOT NULL CONSTRAINT archivos_bytes_positivos CHECK (bytes > 0),
    -- SHA-256 del contenido, en hexadecimal: detecta repetidos.
    huella     text        NOT NULL CONSTRAINT archivos_huella_sha256 CHECK (huella ~ '^[0-9a-f]{64}$'),
    subido_por uuid,
    creado_en  timestamptz NOT NULL DEFAULT now(),
    -- El mismo contenido en la misma empresa no se guarda dos veces: guardar es idempotente.
    CONSTRAINT archivos_huella_unica UNIQUE (empresa_id, huella),
    -- Para que otros módulos apunten con una clave que incluya la empresa y no puedan mezclar archivos de otra.
    CONSTRAINT archivos_de_empresa UNIQUE (empresa_id, id)
);

-- Seguridad por fila: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada. FORCE hace
-- que la regla valga también para el dueño de la tabla (no para un superusuario: la app no lo es).
ALTER TABLE archivos.archivos ENABLE ROW LEVEL SECURITY;
ALTER TABLE archivos.archivos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON archivos.archivos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app solo lee y crea. Un archivo no se edita ni se borra (borrar es desactivar, y aquí ni eso).
-- El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA archivos TO crm_app;
GRANT SELECT, INSERT ON archivos.archivos TO crm_app;
