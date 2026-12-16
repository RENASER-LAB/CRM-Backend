-- Módulo publicaciones (ARCH-04): su esquema y su propio registro de migraciones (publicaciones._sqlx_migrations).
-- Spec 012, T6. Misma estructura que docs/bd/modelo.txt (publicaciones, publicacion_laminas, publicacion_hashtags,
-- publicacion_revisiones). Depende de empresas.empresas, empresas.marcas y archivos.archivos: corre después de las migraciones
-- de empresas y de archivos. Una migración ya fusionada no se edita.
--
-- Diferencias con el diseño (docs/bd/bd.sql), todas por la regla de que un módulo no apunta a tablas privadas de otro (ARCH-04)
-- o por una regla que el dominio ya exige:
--   1. autor_id y revisor_id son uuid sin llave foránea: membresias es de usuarios, que migra aparte.
--   2. campana_id es uuid sin llave foránea: la tabla campanas todavía no existe. Cuando exista, una migración nueva le agrega
--      la llave (publicaciones_campana) sobre (empresa_id, campana_id).
--   3. publicacion_hashtags lleva una columna `orden` que el diseño no tiene: el hashtag de la marca va primero y el dominio
--      conserva el orden, que sin esta columna se perdería al leer. La llave primaria sigue siendo la del diseño.
--   4. Las tablas hijas no repiten la llave a empresas.empresas: su llave compuesta (empresa_id, publicacion_id) ya obliga a
--      que la empresa exista, y es la misma empresa que la publicación.
--   5. Se agregan CHECK que el diseño no escribe: título y texto no vacíos, orden desde 1 y hashtags con `#` y largo mínimo,
--      las mismas reglas que ya aplican Publicacion, Lamina y Hashtag del dominio.
CREATE SCHEMA IF NOT EXISTS publicaciones;

-- Cada carrusel, flyer, reel o imagen, con su autor. El agente solo crea formatos carrusel, imagen y flyer, con origen ia.
CREATE TABLE publicaciones.publicaciones (
    id         uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id uuid        NOT NULL CONSTRAINT publicaciones_empresa REFERENCES empresas.empresas (id),
    marca_id   uuid        NOT NULL,
    autor_id   uuid        NOT NULL,
    campana_id uuid,
    formato    text        NOT NULL CONSTRAINT publicaciones_formato_valido
                           CHECK (formato IN ('carrusel', 'imagen', 'flyer', 'leads', 'reel')),
    origen     text        NOT NULL CONSTRAINT publicaciones_origen_valido CHECK (origen IN ('ia', 'subida')),
    -- Un flyer es retrato: la lámina 1 en 4:5 (feed) y la 2 en 9:16 (historia), decisión del dueño.
    proporcion text        NOT NULL CONSTRAINT publicaciones_proporcion_valida CHECK (proporcion IN ('retrato', 'cuadrada')),
    titulo     text        NOT NULL CONSTRAINT publicaciones_titulo_con_texto CHECK (btrim(titulo) <> ''),
    texto      text        NOT NULL CONSTRAINT publicaciones_texto_con_texto CHECK (btrim(texto) <> ''),
    destino    text        NOT NULL CONSTRAINT publicaciones_destino_valido CHECK (destino IN ('ninguno', 'whatsapp', 'landing')),
    -- Para saber quién llegó por ella. Único en toda la base, como en el diseño; el agente no lo llena.
    codigo     text,
    estado     text        NOT NULL CONSTRAINT publicaciones_estado_valido
                           CHECK (estado IN ('borrador', 'por_aprobar', 'con_cambios', 'aprobada', 'descartada')),
    creado_en  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT publicaciones_pk PRIMARY KEY (id),
    -- Para que las tablas hijas apunten con una clave que incluya la empresa y no puedan mezclar publicaciones de otra.
    CONSTRAINT publicaciones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT publicaciones_codigo_unico UNIQUE (codigo),
    CONSTRAINT publicaciones_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id)
);

-- La lista de cada empresa, de la más nueva a la más vieja y por estado.
CREATE INDEX publicaciones_por_estado ON publicaciones.publicaciones (empresa_id, estado, creado_en DESC, id DESC);
CREATE INDEX publicaciones_por_marca ON publicaciones.publicaciones (empresa_id, marca_id);

-- Las imágenes o videos de una publicación, en orden. archivo_id queda vacío mientras la IA genera la lámina.
CREATE TABLE publicaciones.publicacion_laminas (
    empresa_id     uuid     NOT NULL,
    publicacion_id uuid     NOT NULL,
    orden          smallint NOT NULL CONSTRAINT publicacion_laminas_orden_desde_1 CHECK (orden >= 1),
    archivo_id     uuid,
    titulo         text,
    CONSTRAINT publicacion_laminas_pk PRIMARY KEY (empresa_id, publicacion_id, orden),
    CONSTRAINT publicacion_laminas_publicacion FOREIGN KEY (empresa_id, publicacion_id)
        REFERENCES publicaciones.publicaciones (empresa_id, id),
    -- Con archivo_id vacío la llave no se comprueba (MATCH SIMPLE): solo se exige cuando ya hay imagen.
    CONSTRAINT publicacion_laminas_archivo FOREIGN KEY (empresa_id, archivo_id)
        REFERENCES archivos.archivos (empresa_id, id)
);

-- Sus hashtags, uno por fila y en su orden (diferencia 3).
CREATE TABLE publicaciones.publicacion_hashtags (
    empresa_id     uuid     NOT NULL,
    publicacion_id uuid     NOT NULL,
    hashtag        text     NOT NULL CONSTRAINT publicacion_hashtags_formato
                            CHECK (hashtag LIKE '#%' AND char_length(hashtag) >= 3),
    orden          smallint NOT NULL CONSTRAINT publicacion_hashtags_orden_desde_1 CHECK (orden >= 1),
    CONSTRAINT publicacion_hashtags_pk PRIMARY KEY (empresa_id, publicacion_id, hashtag),
    CONSTRAINT publicacion_hashtags_orden_unico UNIQUE (empresa_id, publicacion_id, orden),
    CONSTRAINT publicacion_hashtags_publicacion FOREIGN KEY (empresa_id, publicacion_id)
        REFERENCES publicaciones.publicaciones (empresa_id, id)
);
-- El dominio no repite un hashtag aunque cambien las mayúsculas (#Precios y #precios son el mismo): la base también.
CREATE UNIQUE INDEX publicacion_hashtags_sin_repetir
    ON publicaciones.publicacion_hashtags (empresa_id, publicacion_id, lower(hashtag));

-- Cada vez que Coordinación aprueba o devuelve. Es un registro: se agrega y no se cambia. Lo escribe la spec de aprobación;
-- el agente no lo toca.
CREATE TABLE publicaciones.publicacion_revisiones (
    id             uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL,
    publicacion_id uuid        NOT NULL,
    revisor_id     uuid        NOT NULL,
    decision       text        NOT NULL CONSTRAINT publicacion_revisiones_decision_valida
                               CHECK (decision IN ('aprobada', 'devuelta')),
    nota           text,
    enviada_en     timestamptz NOT NULL,
    decidida_en    timestamptz NOT NULL,
    CONSTRAINT publicacion_revisiones_pk PRIMARY KEY (id),
    CONSTRAINT publicacion_revisiones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT publicacion_revisiones_publicacion FOREIGN KEY (empresa_id, publicacion_id)
        REFERENCES publicaciones.publicaciones (empresa_id, id)
);
CREATE INDEX publicacion_revisiones_por_publicacion ON publicaciones.publicacion_revisiones (empresa_id, publicacion_id);

-- Seguridad por fila: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada. FORCE hace que
-- la regla valga también para el dueño de la tabla (no para un superusuario: la app no lo es).
ALTER TABLE publicaciones.publicaciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicaciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.publicaciones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE publicaciones.publicacion_laminas ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_laminas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.publicacion_laminas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE publicaciones.publicacion_hashtags ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_hashtags FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.publicacion_hashtags
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE publicaciones.publicacion_revisiones ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones.publicacion_revisiones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones.publicacion_revisiones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio, sin DELETE en ninguna (borrar es descartar, y queda la auditoría). Al agente solo le toca cambiar el
-- estado de la publicación y la imagen de una lámina; el resto se guarda una vez. Si una spec nueva necesita editar más, lo
-- pide una migración nueva. El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y
-- scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA publicaciones TO crm_app;
GRANT SELECT, INSERT ON publicaciones.publicaciones TO crm_app;
GRANT UPDATE (estado) ON publicaciones.publicaciones TO crm_app;
GRANT SELECT, INSERT ON publicaciones.publicacion_laminas TO crm_app;
GRANT UPDATE (archivo_id) ON publicaciones.publicacion_laminas TO crm_app;
GRANT SELECT, INSERT ON publicaciones.publicacion_hashtags TO crm_app;
GRANT SELECT, INSERT ON publicaciones.publicacion_revisiones TO crm_app;
