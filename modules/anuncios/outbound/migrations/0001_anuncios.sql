-- Módulo anuncios (spec 024, T1; ARCH-04): su esquema y su propio registro de migraciones (anuncios._sqlx_migrations). Corre
-- después de empresas (marcas), usuarios y archivos, a los que apuntan sus tablas.
--
-- Tablas del diseño (docs/bd/bd.sql): integraciones, cuentas_anuncios y recursos, con las columnas del plan §4.3 y cada relación
-- como clave foránea real; más pixel_conteos (la segunda tabla fuera del diseño, aprobada por el dueño el 2026-12-17) y la
-- auditoría del módulo. Cambios contra el diseño, cada uno con su porqué en el plan:
--   * quien actúa (`conectada_por`) apunta a usuarios.usuarios (id), la convención del proyecto, no a membresías;
--   * cuentas_anuncios.pixel_recurso_id: el Pixel por defecto de la cuenta (un recurso `pixel_meta`);
--   * recursos: `tipo` suma ponente, testimonio, cifra, video, referencia y pixel_meta; más padre_id, detalle, url y
--     leyendo_hasta (el cerrojo de la lectura de un Pixel), y un índice único parcial para no registrar dos veces un Pixel.
CREATE SCHEMA IF NOT EXISTS anuncios;

CREATE TABLE anuncios.integraciones (
    id            uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id    uuid        NOT NULL CONSTRAINT integraciones_empresa REFERENCES empresas.empresas (id),
    proveedor     text        NOT NULL CHECK (proveedor IN ('meta', 'tiktok')),
    tipo_token    text        NOT NULL CHECK (tipo_token IN ('bisu', 'usuario', 'tiktok_usuario')),
    id_externo    text        NOT NULL CHECK (char_length(id_externo) BETWEEN 1 AND 100),
    -- Dónde está el token (una referencia a un secreto), nunca el token: no sale por la API ni a la auditoría.
    secreto_ref   text        NOT NULL CHECK (char_length(secreto_ref) BETWEEN 1 AND 300),
    conectada_por uuid        NOT NULL CONSTRAINT integraciones_conectada_por REFERENCES usuarios.usuarios (id),
    estado        text        NOT NULL CHECK (estado IN ('activa', 'por_renovar', 'vencida', 'revocada')),
    expira_en     timestamptz,
    verificada_en timestamptz,
    conectada_en  timestamptz NOT NULL,
    CONSTRAINT integraciones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT integraciones_unica UNIQUE (empresa_id, proveedor, id_externo)
);
CREATE INDEX integraciones_por_quien ON anuncios.integraciones (empresa_id, conectada_por);

-- La biblioteca de la marca: Pixels, ponentes, fotos, testimonios, cifras y textos. `texto` es el id de Meta en un pixel_meta y
-- `detalle`, su nombre.
CREATE TABLE anuncios.recursos (
    id               uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id       uuid        NOT NULL CONSTRAINT recursos_empresa REFERENCES empresas.empresas (id),
    marca_id         uuid,
    tipo             text        NOT NULL CHECK (tipo IN ('foto', 'logo', 'texto', 'ponente', 'testimonio', 'cifra', 'video',
                                                          'referencia', 'pixel_meta')),
    nombre           text        NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 200),
    archivo_id       uuid,
    texto            text        CHECK (char_length(texto) <= 5000),
    tiene_permiso    boolean     NOT NULL,
    permiso_vence_el date,
    padre_id         uuid,
    detalle          text        CHECK (char_length(detalle) <= 300),
    url              text        CHECK (char_length(url) <= 2000),
    -- El cerrojo de la lectura de un Pixel entre varios servicios: hasta cuándo es de quien lo tomó (vence solo).
    leyendo_hasta    timestamptz,
    CONSTRAINT recursos_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT recursos_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id),
    CONSTRAINT recursos_archivo FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos.archivos (empresa_id, id),
    CONSTRAINT recursos_padre FOREIGN KEY (empresa_id, padre_id) REFERENCES anuncios.recursos (empresa_id, id),
    -- Un Pixel es un id de Meta: solo dígitos, y solo el pixel_meta usa el cerrojo.
    CONSTRAINT recursos_pixel_con_id CHECK (tipo <> 'pixel_meta' OR texto ~ '^[0-9]{1,30}$'),
    CONSTRAINT recursos_cerrojo_solo_pixel CHECK (tipo = 'pixel_meta' OR leyendo_hasta IS NULL)
);
CREATE INDEX recursos_por_marca ON anuncios.recursos (empresa_id, marca_id);
CREATE INDEX recursos_por_archivo ON anuncios.recursos (empresa_id, archivo_id);
CREATE INDEX recursos_por_padre ON anuncios.recursos (empresa_id, padre_id);
-- Un Pixel no se registra dos veces en la misma empresa.
CREATE UNIQUE INDEX recursos_pixel_unico ON anuncios.recursos (empresa_id, texto) WHERE tipo = 'pixel_meta';

CREATE TABLE anuncios.cuentas_anuncios (
    id               uuid PRIMARY KEY DEFAULT uuidv7(),
    empresa_id       uuid NOT NULL CONSTRAINT cuentas_anuncios_empresa REFERENCES empresas.empresas (id),
    integracion_id   uuid,
    plataforma       text NOT NULL CHECK (plataforma IN ('meta', 'tiktok')),
    nombre           text NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 200),
    id_externo       text NOT NULL CHECK (id_externo ~ '^[A-Za-z0-9_]{1,60}$'),
    estado           text NOT NULL CHECK (estado IN ('conectada', 'desconectada')),
    -- El Pixel por defecto de la cuenta (un recurso pixel_meta de la misma empresa).
    pixel_recurso_id uuid,
    CONSTRAINT cuentas_anuncios_de_empresa UNIQUE (empresa_id, id),
    -- Global en el diseño: solo identificadores (una cuenta de Meta es de una sola empresa).
    CONSTRAINT cuentas_anuncios_unica UNIQUE (plataforma, id_externo),
    CONSTRAINT cuentas_anuncios_integracion FOREIGN KEY (empresa_id, integracion_id)
        REFERENCES anuncios.integraciones (empresa_id, id),
    CONSTRAINT cuentas_anuncios_pixel FOREIGN KEY (empresa_id, pixel_recurso_id)
        REFERENCES anuncios.recursos (empresa_id, id)
);
CREATE INDEX cuentas_anuncios_por_integracion ON anuncios.cuentas_anuncios (empresa_id, integracion_id);
CREATE INDEX cuentas_anuncios_por_pixel ON anuncios.cuentas_anuncios (empresa_id, pixel_recurso_id);

-- El historial por hora de lo que Meta contó en cada Pixel. Ningún dato de personas.
CREATE TABLE anuncios.pixel_conteos (
    empresa_id       uuid        NOT NULL CONSTRAINT pixel_conteos_empresa REFERENCES empresas.empresas (id),
    pixel_recurso_id uuid        NOT NULL,
    evento           text        NOT NULL CHECK (evento IN ('PageView', 'Lead') OR evento ~ '^Etapa_[A-Za-z0-9_]{1,44}$'),
    hora             timestamptz NOT NULL CHECK (date_trunc('hour', hora) = hora),
    conteo           bigint      NOT NULL CHECK (conteo >= 0),
    leido_en         timestamptz NOT NULL,
    PRIMARY KEY (empresa_id, pixel_recurso_id, evento, hora),
    CONSTRAINT pixel_conteos_pixel FOREIGN KEY (empresa_id, pixel_recurso_id) REFERENCES anuncios.recursos (empresa_id, id)
);

-- La auditoría de anuncios, con la forma común de todos los módulos (spec 013, pieza C).
CREATE TABLE anuncios.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_tipo CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 60),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 60),
    entidad_id  uuid,
    cambios     jsonb       CONSTRAINT auditoria_cambios_forma CHECK (
                                cambios IS NULL
                                OR (jsonb_typeof(cambios) = 'object' AND cambios ? 'antes' AND cambios ? 'despues')),
    herramienta text        CHECK (char_length(herramienta) BETWEEN 1 AND 80),
    resultado   text        NOT NULL CONSTRAINT auditoria_resultado CHECK (resultado IN ('hecho', 'negado')),
    id_pedido   text        CONSTRAINT auditoria_id_pedido_largo CHECK (char_length(id_pedido) BETWEEN 1 AND 100),
    creado_en   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT auditoria_herramienta_solo_ia CHECK ((actor_tipo = 'ia') = (herramienta IS NOT NULL)),
    CONSTRAINT auditoria_ia_con_persona CHECK (actor_tipo <> 'ia' OR usuario_id IS NOT NULL),
    CONSTRAINT auditoria_negado_sin_cambios CHECK (resultado = 'hecho' OR cambios IS NULL)
);
CREATE INDEX auditoria_por_empresa ON anuncios.auditoria (empresa_id, creado_en DESC, id DESC);

-- Seguridad por fila forzada en todas: cada empresa ve solo lo suyo.
DO $$
DECLARE tabla text;
BEGIN
    FOREACH tabla IN ARRAY ARRAY['integraciones', 'recursos', 'cuentas_anuncios', 'pixel_conteos', 'auditoria'] LOOP
        EXECUTE format('ALTER TABLE anuncios.%I ENABLE ROW LEVEL SECURITY', tabla);
        EXECUTE format('ALTER TABLE anuncios.%I FORCE ROW LEVEL SECURITY', tabla);
        EXECUTE format(
            'CREATE POLICY por_empresa ON anuncios.%I
                 USING (empresa_id = NULLIF(current_setting(''app.empresa_id'', true), '''')::uuid)
                 WITH CHECK (empresa_id = NULLIF(current_setting(''app.empresa_id'', true), '''')::uuid)',
            tabla);
    END LOOP;
END $$;

-- Mínimo privilegio: crm_app no es dueño, no apaga la seguridad por fila y no borra nada. Solo cambia las columnas que se editan.
GRANT USAGE ON SCHEMA anuncios TO crm_app;
GRANT SELECT, INSERT, UPDATE (estado, expira_en, verificada_en) ON anuncios.integraciones TO crm_app;
GRANT SELECT, INSERT, UPDATE (nombre, texto, detalle, url, tiene_permiso, permiso_vence_el, archivo_id, leyendo_hasta)
    ON anuncios.recursos TO crm_app;
GRANT SELECT, INSERT, UPDATE (nombre, estado, integracion_id, pixel_recurso_id) ON anuncios.cuentas_anuncios TO crm_app;
GRANT SELECT, INSERT, UPDATE (conteo, leido_en) ON anuncios.pixel_conteos TO crm_app;
GRANT SELECT, INSERT ON anuncios.auditoria TO crm_app;
