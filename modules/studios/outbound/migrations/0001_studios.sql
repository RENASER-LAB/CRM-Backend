-- Módulo studios (ARCH-04): su esquema y su propio registro de migraciones (studios._sqlx_migrations). Spec 041.
-- Depende de empresas.empresas y empresas.marcas: corre después de las migraciones de empresas. Una migración fusionada no se edita.
--
-- Diferencias con docs/bd (spec 041, decisión 5: las tablas de studios son nuevas y no están en el diseño):
--   1. solicitante_id, registrado_por, revisor_id y actualizado_por son uuid sin llave foránea: usuarios es de otro módulo (ARCH-04).
--   2. Las tablas hijas no repiten la llave a empresas.empresas: su llave compuesta (empresa_id, id) ya obliga a la empresa.
--   3. La cola es la propia tabla `producciones` (arriendo, intento, etapa, versión), no `ia.ia_trabajos`.
--   4. Los JSON (palabras, cortes, problemas) viajan como texto y la base los convierte: el crate sqlx del proyecto no trae `json`.
CREATE SCHEMA IF NOT EXISTS studios;

-- Un video de la carpeta de entrada, con su huella y su permiso de uso (041-R4, 041-R5). La misma huella no entra dos veces
-- en una empresa. No cambia después de registrarse.
CREATE TABLE studios.materiales (
    id               uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id       uuid        NOT NULL CONSTRAINT materiales_empresa REFERENCES empresas.empresas (id),
    marca_id         uuid        NOT NULL,
    ruta             text        NOT NULL CONSTRAINT materiales_ruta_valida
                                 CHECK (char_length(ruta) BETWEEN 1 AND 400 AND ruta NOT LIKE '/%' AND ruta !~ '(^|/)\.\.(/|$)'),
    huella           text        NOT NULL CONSTRAINT materiales_huella_valida CHECK (huella ~ '^[0-9a-f]{64}$'),
    duracion_ms      integer     NOT NULL CONSTRAINT materiales_duracion_positiva CHECK (duracion_ms > 0),
    con_permiso_uso  boolean     NOT NULL,
    permiso_vence_en timestamptz,
    registrado_por   uuid        NOT NULL,
    creado_en        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT materiales_pk PRIMARY KEY (id),
    CONSTRAINT materiales_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT materiales_de_marca UNIQUE (empresa_id, marca_id, id),
    CONSTRAINT materiales_huella_unica UNIQUE (empresa_id, huella),
    CONSTRAINT materiales_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id)
);
CREATE INDEX materiales_por_marca ON studios.materiales (empresa_id, marca_id, creado_en DESC, id DESC);

-- Las palabras de un material con sus tiempos: una sola vez por material (041-R6).
CREATE TABLE studios.transcripciones (
    empresa_id  uuid        NOT NULL,
    material_id uuid        NOT NULL,
    palabras    jsonb       NOT NULL,
    creado_en   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT transcripciones_pk PRIMARY KEY (empresa_id, material_id),
    CONSTRAINT transcripciones_material FOREIGN KEY (empresa_id, material_id) REFERENCES studios.materiales (empresa_id, id)
);

-- El perfil creativo de cada marca (041-R12), con versión para que dos personas no se pisen.
CREATE TABLE studios.perfiles_marca (
    empresa_id     uuid        NOT NULL,
    marca_id       uuid        NOT NULL,
    publico        text        NOT NULL DEFAULT '',
    voz            text        NOT NULL DEFAULT '',
    paleta         text        NOT NULL DEFAULT '',
    tipografia     text        NOT NULL DEFAULT '',
    ofertas        text        NOT NULL DEFAULT '',
    referencias    text        NOT NULL DEFAULT '',
    version        integer     NOT NULL DEFAULT 1,
    actualizado_por uuid,
    actualizado_en timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT perfiles_marca_pk PRIMARY KEY (empresa_id, marca_id),
    CONSTRAINT perfiles_marca_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id),
    CONSTRAINT perfiles_marca_largos CHECK (
        char_length(publico) <= 2000 AND char_length(voz) <= 2000 AND char_length(paleta) <= 2000
        AND char_length(tipografia) <= 2000 AND char_length(ofertas) <= 2000 AND char_length(referencias) <= 2000)
);

-- La producción de un video y, a la vez, su cola: estado, etapa, intento, arriendo y versión (041-R3, R9, R11).
CREATE TABLE studios.producciones (
    id                 uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id         uuid        NOT NULL CONSTRAINT producciones_empresa REFERENCES empresas.empresas (id),
    marca_id           uuid        NOT NULL,
    solicitante_id     uuid        NOT NULL,
    modo               text        NOT NULL CONSTRAINT producciones_modo_valido
                                   CHECK (modo IN ('automatico', 'reels', 'meta_ads', 'tiktok', 'trailer', 'testimonio')),
    formato            text        NOT NULL CONSTRAINT producciones_formato_valido
                                   CHECK (formato IN ('vertical', 'retrato', 'cuadrado', 'horizontal')),
    orden              text        NOT NULL CONSTRAINT producciones_orden_valida CHECK (char_length(btrim(orden)) BETWEEN 1 AND 4000),
    duracion_ms        integer     NOT NULL CONSTRAINT producciones_duracion_valida CHECK (duracion_ms BETWEEN 5000 AND 600000),
    presupuesto_tokens bigint      CONSTRAINT producciones_presupuesto_positivo CHECK (presupuesto_tokens > 0),
    -- La clave idempotente del pedido (041-R1): la misma clave de la misma persona en la misma empresa es la misma producción; la clave
    -- de otra persona es otra cosa (así nadie recibe el id de lo que otra persona pidió).
    clave              text        NOT NULL CONSTRAINT producciones_clave_valida CHECK (char_length(clave) BETWEEN 1 AND 100),
    estado             text        NOT NULL DEFAULT 'pendiente' CONSTRAINT producciones_estado_valido
                                   CHECK (estado IN ('pendiente', 'procesando', 'revision', 'lista', 'fallida', 'cancelada')),
    etapa              text        NOT NULL DEFAULT 'transcribir' CONSTRAINT producciones_etapa_valida
                                   CHECK (etapa IN ('transcribir', 'planear', 'montar', 'controlar', 'revision')),
    intento            smallint    NOT NULL DEFAULT 0,
    correcciones       smallint    NOT NULL DEFAULT 0 CONSTRAINT producciones_correcciones_tope CHECK (correcciones BETWEEN 0 AND 2),
    pasos              smallint    NOT NULL DEFAULT 0,
    -- Cuántas veces se reintentó un paso que falló por un servicio o por tiempo (máximo 2); devolver lo pone en cero.
    reintentos         smallint    NOT NULL DEFAULT 0 CONSTRAINT producciones_reintentos_validos CHECK (reintentos BETWEEN 0 AND 2),
    tokens             bigint      NOT NULL DEFAULT 0,
    nota               text,
    motivo_fallo       text,
    skill_clave        text,
    skill_version      text,
    -- Relativa a la carpeta de salida; solo existe en revisión o lista.
    ruta_video         text        CONSTRAINT producciones_ruta_video_valida CHECK (ruta_video NOT LIKE '/%' AND ruta_video !~ '(^|/)\.\.(/|$)'),
    version            integer     NOT NULL DEFAULT 1,
    arriendo_hasta     timestamptz,
    espera_hasta       timestamptz,
    iniciado_en        timestamptz,
    creado_en          timestamptz NOT NULL DEFAULT now(),
    actualizado_en     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT producciones_pk PRIMARY KEY (id),
    CONSTRAINT producciones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT producciones_de_marca UNIQUE (empresa_id, marca_id, id),
    CONSTRAINT producciones_clave_unica UNIQUE (empresa_id, solicitante_id, clave),
    CONSTRAINT producciones_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id)
);
CREATE INDEX producciones_por_estado ON studios.producciones (empresa_id, estado, creado_en DESC, id DESC);
CREATE INDEX producciones_por_marca ON studios.producciones (empresa_id, marca_id);
-- Lo que mira el trabajador entre todas las empresas: lo pendiente y lo que tiene el arriendo vencido.
CREATE INDEX producciones_cola ON studios.producciones (creado_en, id) WHERE estado IN ('pendiente', 'procesando');

-- Los materiales de cada producción, en el orden del pedido.
CREATE TABLE studios.produccion_materiales (
    empresa_id    uuid     NOT NULL,
    marca_id      uuid     NOT NULL,
    produccion_id uuid     NOT NULL,
    material_id   uuid     NOT NULL,
    orden         smallint NOT NULL CONSTRAINT produccion_materiales_orden_desde_1 CHECK (orden >= 1),
    CONSTRAINT produccion_materiales_pk PRIMARY KEY (empresa_id, produccion_id, material_id),
    -- Las dos llaves llevan la marca: la base impide que una producción use material de otra marca.
    CONSTRAINT produccion_materiales_produccion FOREIGN KEY (empresa_id, marca_id, produccion_id)
        REFERENCES studios.producciones (empresa_id, marca_id, id),
    CONSTRAINT produccion_materiales_material FOREIGN KEY (empresa_id, marca_id, material_id)
        REFERENCES studios.materiales (empresa_id, marca_id, id)
);

-- Cada plan del agente y cada control de calidad, con su número creciente por producción: sirve para retomar y para auditar.
CREATE TABLE studios.produccion_planes (
    empresa_id     uuid        NOT NULL,
    produccion_id  uuid        NOT NULL,
    numero         smallint    NOT NULL CONSTRAINT produccion_planes_numero_desde_1 CHECK (numero >= 1),
    titulo         text        NOT NULL,
    cortes         jsonb       NOT NULL,
    con_subtitulos boolean     NOT NULL,
    resultado      text        NOT NULL CONSTRAINT produccion_planes_resultado_valido
                               CHECK (resultado IN ('plan_invalido', 'plan_aprobado', 'control_fallido', 'control_ok')),
    problemas      jsonb       NOT NULL DEFAULT '[]'::jsonb,
    creado_en      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT produccion_planes_pk PRIMARY KEY (empresa_id, produccion_id, numero),
    CONSTRAINT produccion_planes_produccion FOREIGN KEY (empresa_id, produccion_id)
        REFERENCES studios.producciones (empresa_id, id)
);

-- Cada vez que se aprueba o se devuelve (041-R10). Es un registro: se agrega y no se cambia.
CREATE TABLE studios.produccion_revisiones (
    id            uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id    uuid        NOT NULL,
    produccion_id uuid        NOT NULL,
    revisor_id    uuid        NOT NULL,
    decision      text        NOT NULL CONSTRAINT produccion_revisiones_decision_valida CHECK (decision IN ('aprobada', 'devuelta')),
    nota          text,
    decidida_en   timestamptz NOT NULL,
    CONSTRAINT produccion_revisiones_pk PRIMARY KEY (id),
    CONSTRAINT produccion_revisiones_produccion FOREIGN KEY (empresa_id, produccion_id)
        REFERENCES studios.producciones (empresa_id, id)
);
CREATE INDEX produccion_revisiones_por_produccion ON studios.produccion_revisiones (empresa_id, produccion_id);

-- Auditoría con la forma común de todos los módulos (041-R14). Solo se lee y se agrega.
CREATE TABLE studios.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_valido CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 100),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 100),
    entidad_id  uuid,
    cambios     jsonb,
    herramienta text,
    resultado   text        NOT NULL CONSTRAINT auditoria_resultado_valido CHECK (resultado IN ('hecho', 'negado')),
    id_pedido   text,
    creado_en   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT auditoria_herramienta_solo_ia CHECK ((actor_tipo = 'ia') = (herramienta IS NOT NULL)),
    CONSTRAINT auditoria_cambios_solo_hecho CHECK (cambios IS NULL OR resultado = 'hecho')
);
CREATE INDEX auditoria_por_entidad ON studios.auditoria (empresa_id, entidad, entidad_id, creado_en DESC);

-- Seguridad por fila: solo se ve y se escribe la empresa fijada en app.empresa_id; sin empresa fijada, nada. FORCE vale
-- también para el dueño de la tabla (no para un superusuario: la app no lo es).
DO $$
DECLARE t text;
BEGIN
    FOREACH t IN ARRAY ARRAY['materiales', 'transcripciones', 'perfiles_marca', 'producciones', 'produccion_materiales',
                             'produccion_planes', 'produccion_revisiones', 'auditoria']
    LOOP
        EXECUTE format('ALTER TABLE studios.%I ENABLE ROW LEVEL SECURITY', t);
        EXECUTE format('ALTER TABLE studios.%I FORCE ROW LEVEL SECURITY', t);
        EXECUTE format($p$CREATE POLICY por_empresa ON studios.%I
            USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
            WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)$p$, t);
    END LOOP;
END $$;

-- El trabajador de la cola recorre las producciones de todas las empresas solo para ver y actualizar (nunca insertar) y solo
-- en una transacción que fije app.trabajador = 'studios': el mismo mecanismo de ia.ia_trabajos. Lo fija únicamente el
-- código de tomar_siguiente; lo demás del trabajador va por la empresa de la producción.
CREATE POLICY del_trabajador_ver ON studios.producciones FOR SELECT
    USING (current_setting('app.trabajador', true) = 'studios');
CREATE POLICY del_trabajador_actualizar ON studios.producciones FOR UPDATE
    USING (current_setting('app.trabajador', true) = 'studios')
    WITH CHECK (current_setting('app.trabajador', true) = 'studios');

-- Mínimo privilegio, sin DELETE en ninguna (borrar es cancelar o descartar, y queda la auditoría). UPDATE solo por las columnas
-- que alguna operación cambia. El rol crm_app existe antes de migrar (deploy/local/bd-inicio.sql y scripts/bd-prueba.sh).
GRANT USAGE ON SCHEMA studios TO crm_app;
GRANT SELECT, INSERT ON studios.materiales TO crm_app;
GRANT SELECT, INSERT ON studios.transcripciones TO crm_app;
GRANT SELECT, INSERT ON studios.perfiles_marca TO crm_app;
GRANT UPDATE (publico, voz, paleta, tipografia, ofertas, referencias, version, actualizado_por, actualizado_en)
    ON studios.perfiles_marca TO crm_app;
GRANT SELECT, INSERT ON studios.producciones TO crm_app;
GRANT UPDATE (estado, etapa, intento, correcciones, pasos, reintentos, tokens, nota, motivo_fallo, skill_clave, skill_version,
              ruta_video, version, arriendo_hasta, espera_hasta, iniciado_en, actualizado_en)
    ON studios.producciones TO crm_app;
GRANT SELECT, INSERT ON studios.produccion_materiales TO crm_app;
GRANT SELECT, INSERT ON studios.produccion_planes TO crm_app;
GRANT SELECT, INSERT ON studios.produccion_revisiones TO crm_app;
GRANT SELECT, INSERT ON studios.auditoria TO crm_app;
