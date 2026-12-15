-- Biblioteca de fuentes del agente de publicaciones (spec 012, T7): lo que el agente consulta para investigar un tema y
-- citar literal. Es la `documentos` / `documento_fragmentos` de docs/bd/, con estas diferencias (ARCH-04 y decisiones de la
-- spec). Una migración fusionada no se edita.
--   * SIN columna `embedding` ni la extensión `vector`: el modelo de embeddings y su dimensión no están decididos. Se
--     busca con el texto completo de PostgreSQL (configuración 'spanish') y los embeddings se suman con otra migración
--     cuando el dueño elija el modelo; por eso tampoco existe `modelo` ni su UNIQUE (… modelo, orden): hoy un fragmento es
--     (documento, orden).
--   * Sin `creado_por` ni `archivo_id`: apuntan a membresías y archivos, que son de otros módulos (ARCH-04); si hacen falta
--     se guardan como uuid sin FK. Sin `documento_roles`: es del chatbot (qué roles reciben cada documento).
--   * `origen` identifica el item de donde vino el documento (por ejemplo `n8n:<id>`): sirve para importar sin duplicar
--     (UNIQUE por empresa). `tema` y `enlace` son el tema y el enlace al video o audio de la fuente.
--   * `documento_fragmentos.usado_en` es la marca de «fuente ya usada» (como known_published_source de n8n, 033): con valor,
--     la búsqueda no devuelve ese fragmento. Es por fragmento y de toda la empresa, no por marca.
CREATE TABLE ia.documentos (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id uuid        NOT NULL CONSTRAINT documentos_empresa REFERENCES empresas.empresas (id),
    -- Vacía = documento común a toda la empresa.
    marca_id   uuid,
    titulo     text        NOT NULL CHECK (char_length(btrim(titulo)) BETWEEN 1 AND 300),
    origen     text        NOT NULL CHECK (char_length(btrim(origen)) BETWEEN 1 AND 300),
    tema       text        CHECK (char_length(tema) <= 200),
    enlace     text        CHECK (char_length(enlace) <= 2000),
    estado     text        NOT NULL DEFAULT 'procesando' CHECK (estado IN ('procesando', 'listo', 'fallido')),
    creado_en  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT documentos_origen_unico UNIQUE (empresa_id, origen),
    CONSTRAINT documentos_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT documentos_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id)
);
CREATE INDEX documentos_por_marca ON ia.documentos (empresa_id, marca_id);

CREATE TABLE ia.documento_fragmentos (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id   uuid        NOT NULL CONSTRAINT documento_fragmentos_empresa REFERENCES empresas.empresas (id),
    documento_id uuid        NOT NULL,
    orden        integer     NOT NULL CHECK (orden >= 0),
    -- El tope cubre el límite de 1 MB de un tsvector con holgura.
    texto        text        NOT NULL CHECK (char_length(btrim(texto)) BETWEEN 1 AND 20000),
    -- Lo calcula la base: nadie lo escribe. Con 'spanish' la búsqueda une plural y singular y ignora las palabras vacías.
    busqueda     tsvector    GENERATED ALWAYS AS (to_tsvector('spanish', texto)) STORED,
    -- Con valor, ese fragmento ya se publicó y la búsqueda no lo devuelve.
    usado_en     timestamptz,
    CONSTRAINT documento_fragmentos_orden_unico UNIQUE (empresa_id, documento_id, orden),
    CONSTRAINT documento_fragmentos_documento FOREIGN KEY (empresa_id, documento_id)
        REFERENCES ia.documentos (empresa_id, id)
);
CREATE INDEX documento_fragmentos_busqueda ON ia.documento_fragmentos USING gin (busqueda);

-- Seguridad por fila, igual que el resto del esquema: solo se ve y se escribe la empresa fijada en app.empresa_id.
ALTER TABLE ia.documentos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.documentos FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.documento_fragmentos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.documento_fragmentos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia.documentos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
CREATE POLICY por_empresa ON ia.documento_fragmentos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app lee e inserta, no borra. Solo cambia lo que cambia de verdad: el estado de un documento
-- (procesando → listo o fallido) y la marca de fragmento usado.
GRANT SELECT, INSERT ON ia.documentos, ia.documento_fragmentos TO crm_app;
GRANT UPDATE (estado) ON ia.documentos TO crm_app;
GRANT UPDATE (usado_en) ON ia.documento_fragmentos TO crm_app;
