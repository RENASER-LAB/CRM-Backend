-- Módulo campanas (spec 024, T2; ARCH-04): su esquema y su propio registro de migraciones (campanas._sqlx_migrations). Corre
-- después de empresas, usuarios, archivos, ventas (productos), eventos (fechas) y anuncios (cuentas y Pixels).
--
-- Tablas del diseño (docs/bd/bd.sql): campanas, landings, landing_pasos y formulario_preguntas, con las columnas del plan §4.3
-- (cada una con su porqué allí); más landing_hallazgos (la primera tabla fuera del diseño, aprobada el 2026-12-16) y la
-- auditoría del módulo. Quien actúa apunta a usuarios.usuarios (id), la convención del proyecto.
CREATE SCHEMA IF NOT EXISTS campanas;

CREATE TABLE campanas.campanas (
    id                     uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id             uuid        NOT NULL CONSTRAINT campanas_empresa REFERENCES empresas.empresas (id),
    producto_id            uuid        NOT NULL,
    fecha_evento_id        uuid,
    cuenta_anuncios_id     uuid,
    nombre                 text        NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 200),
    -- El código público: 8 caracteres de CodigoPublico (0-9a-hjkmnp-tv-z), único en todo el servicio.
    codigo                 text        NOT NULL CONSTRAINT campanas_codigo_forma CHECK (codigo ~ '^[0-9a-hjkmnp-tv-z]{8}$'),
    frase                  text        CONSTRAINT campanas_frase_larga CHECK (char_length(frase) BETWEEN 1 AND 300),
    id_externo             text        CHECK (char_length(id_externo) BETWEEN 1 AND 100),
    estado                 text        NOT NULL CHECK (estado IN ('borrador', 'publicada', 'terminada')),
    inicia_en              date,
    termina_en             date,
    creado_por             uuid        NOT NULL CONSTRAINT campanas_creado_por REFERENCES usuarios.usuarios (id),
    creado_en              timestamptz NOT NULL DEFAULT now(),
    -- Editar sin pisar: se compite por versión (arquitectura §7).
    version                integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    -- La confirmación por WhatsApp (pregunta 13): el nombre de la plantilla aprobada.
    plantilla_confirmacion text        CHECK (char_length(plantilla_confirmacion) BETWEEN 1 AND 300),
    CONSTRAINT campanas_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT campanas_codigo_unico UNIQUE (codigo),
    CONSTRAINT campanas_fechas CHECK (termina_en IS NULL OR inicia_en IS NULL OR termina_en >= inicia_en),
    CONSTRAINT campanas_producto FOREIGN KEY (empresa_id, producto_id) REFERENCES ventas.productos (empresa_id, id),
    CONSTRAINT campanas_fecha_evento FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES eventos.fechas_evento (empresa_id, id),
    CONSTRAINT campanas_cuenta FOREIGN KEY (empresa_id, cuenta_anuncios_id)
        REFERENCES anuncios.cuentas_anuncios (empresa_id, id)
);
CREATE INDEX campanas_por_producto ON campanas.campanas (empresa_id, producto_id);
CREATE INDEX campanas_por_fecha ON campanas.campanas (empresa_id, fecha_evento_id);
CREATE INDEX campanas_por_cuenta ON campanas.campanas (empresa_id, cuenta_anuncios_id);
CREATE INDEX campanas_por_creador ON campanas.campanas (empresa_id, creado_por);
CREATE INDEX campanas_por_creacion ON campanas.campanas (empresa_id, creado_en DESC, id DESC);

-- Una landing por campaña (sin variantes).
CREATE TABLE campanas.landings (
    empresa_id          uuid        NOT NULL,
    campana_id          uuid        NOT NULL,
    titular             text        NOT NULL CHECK (char_length(titular) BETWEEN 1 AND 200),
    descripcion         text        NOT NULL CHECK (char_length(descripcion) BETWEEN 1 AND 2000),
    registro            text        NOT NULL CHECK (registro IN ('formulario', 'cuestionario')),
    publicada_en        timestamptz,
    origen              text        CHECK (origen IN ('generador', 'subida')),
    archivo_id          uuid,
    archivo_aprobado_id uuid,
    dominio_url         text        CHECK (dominio_url ~ '^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)+$'),
    ruta_url            text        CHECK (ruta_url ~ '^/[A-Za-z0-9/_-]{0,200}$'),
    direccion           text        CHECK (char_length(direccion) BETWEEN 1 AND 2000),
    prefijo_eventos     text        CHECK (prefijo_eventos ~ '^[A-Za-z0-9_]{1,20}$'),
    etapas              jsonb       NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(etapas) = 'array' AND jsonb_array_length(etapas) <= 7),
    filtro              boolean     NOT NULL DEFAULT false,
    puntaje_minimo      smallint,
    consentimiento      jsonb       CHECK (jsonb_typeof(consentimiento) = 'object'),
    revision_estado     text        CHECK (revision_estado IN ('en_curso', 'sin_hallazgos', 'con_hallazgos', 'no_disponible')),
    revision_huella     text        CHECK (revision_huella ~ '^[0-9a-f]{64}$'),
    revisada_en         timestamptz,
    abrio_en            timestamptz,
    meta_visto_en       timestamptz,
    -- Nulo con meta_visto_en: lo marcó el CRM al leer a Meta.
    meta_visto_por      uuid        CONSTRAINT landings_meta_visto_por REFERENCES usuarios.usuarios (id),
    prueba_en           timestamptz,
    -- Nulo = el Pixel de la cuenta que anuncia.
    pixel_recurso_id    uuid,
    ajustes             jsonb       CHECK (jsonb_typeof(ajustes) = 'object'),
    link_pago           text        CHECK (link_pago ~ '^https://[^\s]{1,2000}$'),
    PRIMARY KEY (empresa_id, campana_id),
    CONSTRAINT landings_campana FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas.campanas (empresa_id, id),
    CONSTRAINT landings_archivo FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos.archivos (empresa_id, id),
    CONSTRAINT landings_archivo_aprobado FOREIGN KEY (empresa_id, archivo_aprobado_id) REFERENCES archivos.archivos (empresa_id, id),
    CONSTRAINT landings_pixel FOREIGN KEY (empresa_id, pixel_recurso_id) REFERENCES anuncios.recursos (empresa_id, id),
    CONSTRAINT landings_dominio_con_ruta CHECK ((dominio_url IS NULL) = (ruta_url IS NULL)),
    CONSTRAINT landings_revision_coherente CHECK ((revision_estado IS NULL) = (revisada_en IS NULL)),
    CONSTRAINT landings_aprobada_con_pagina CHECK (archivo_aprobado_id IS NULL OR archivo_id IS NOT NULL)
);
-- El par dominio y ruta es único (global en el diseño: solo identificadores de la dirección).
CREATE UNIQUE INDEX landings_direccion_unica ON campanas.landings (dominio_url, ruta_url) WHERE dominio_url IS NOT NULL;
CREATE INDEX landings_por_archivo ON campanas.landings (empresa_id, archivo_id);
CREATE INDEX landings_por_aprobado ON campanas.landings (empresa_id, archivo_aprobado_id);
CREATE INDEX landings_por_pixel ON campanas.landings (empresa_id, pixel_recurso_id);
CREATE INDEX landings_por_meta_visto ON campanas.landings (meta_visto_por);

-- Los pasos que completa una persona (4 y 5); los demás se calculan.
CREATE TABLE campanas.landing_pasos (
    empresa_id     uuid        NOT NULL,
    campana_id     uuid        NOT NULL,
    paso           text        NOT NULL CHECK (paso IN ('pagina', 'revision', 'medicion', 'enlace', 'aprobar', 'comprobar')),
    completado_por uuid        NOT NULL CONSTRAINT landing_pasos_completado_por REFERENCES usuarios.usuarios (id),
    completado_en  timestamptz NOT NULL,
    PRIMARY KEY (empresa_id, campana_id, paso),
    CONSTRAINT landing_pasos_landing FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas.landings (empresa_id, campana_id)
);
CREATE INDEX landing_pasos_por_quien ON campanas.landing_pasos (completado_por);

-- Las preguntas del cuestionario. Desde que la campaña se publica, editar una la retira (retirada_en) y crea otra (plan §4.8).
CREATE TABLE campanas.formulario_preguntas (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL,
    campana_id  uuid        NOT NULL,
    orden       smallint    NOT NULL CHECK (orden >= 1),
    pregunta    text        NOT NULL CHECK (char_length(pregunta) BETWEEN 1 AND 500),
    tipo        text        NOT NULL CHECK (tipo IN ('nombre', 'email', 'whatsapp', 'texto_corto', 'texto_largo', 'opcion_unica',
                                                     'opcion_multiple', 'sesion', 'consentimiento', 'palabra_clave')),
    obligatoria boolean     NOT NULL,
    paso        smallint    NOT NULL CHECK (paso >= 1),
    ayuda       text        CHECK (char_length(ayuda) <= 500),
    palabra     text        CHECK (char_length(palabra) BETWEEN 1 AND 500),
    opciones    jsonb       CHECK (jsonb_typeof(opciones) = 'array'),
    retirada_en timestamptz,
    CONSTRAINT formulario_preguntas_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT formulario_preguntas_landing FOREIGN KEY (empresa_id, campana_id)
        REFERENCES campanas.landings (empresa_id, campana_id),
    CONSTRAINT formulario_preguntas_palabra CHECK ((tipo = 'palabra_clave') = (palabra IS NOT NULL)),
    CONSTRAINT formulario_preguntas_opciones CHECK (
        (tipo IN ('opcion_unica', 'opcion_multiple')) = (opciones IS NOT NULL)
        AND (opciones IS NULL OR jsonb_array_length(opciones) >= 2))
);
-- El orden es único solo entre las activas: la retirada deja libre el suyo.
CREATE UNIQUE INDEX formulario_preguntas_orden_activo ON campanas.formulario_preguntas (empresa_id, campana_id, orden)
    WHERE retirada_en IS NULL;
CREATE INDEX formulario_preguntas_por_campana ON campanas.formulario_preguntas (empresa_id, campana_id);

-- Los problemas que encuentra la revisión de una página (fuera del diseño, aprobada el 2026-12-16).
CREATE TABLE campanas.landing_hallazgos (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL,
    campana_id      uuid        NOT NULL,
    archivo_id      uuid        NOT NULL,
    tipo            text        NOT NULL CHECK (char_length(tipo) BETWEEN 1 AND 60),
    severidad       text        NOT NULL CHECK (severidad IN ('bloqueante', 'aviso')),
    origen          text        NOT NULL CHECK (origen IN ('determinista', 'ia')),
    fragmento       text        CHECK (char_length(fragmento) <= 2000),
    esperado        text        CHECK (char_length(esperado) <= 2000),
    sugerencia      text        CHECK (char_length(sugerencia) <= 2000),
    estado          text        NOT NULL CHECK (estado IN ('abierto', 'descartado', 'resuelto')),
    motivo_descarte text        CHECK (char_length(motivo_descarte) BETWEEN 1 AND 500),
    descartado_por  uuid        CONSTRAINT landing_hallazgos_descartado_por REFERENCES usuarios.usuarios (id),
    descartado_en   timestamptz,
    creado_en       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT landing_hallazgos_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT landing_hallazgos_landing FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas.landings (empresa_id, campana_id),
    CONSTRAINT landing_hallazgos_archivo FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos.archivos (empresa_id, id),
    -- Descartar lleva quién, cuándo y por qué; el hallazgo del formulario (sin nombre ni teléfono) no se descarta.
    CONSTRAINT landing_hallazgos_descarte_completo CHECK (
        estado <> 'descartado' OR (motivo_descarte IS NOT NULL AND descartado_por IS NOT NULL AND descartado_en IS NOT NULL)),
    CONSTRAINT landing_hallazgos_formulario_no_se_descarta CHECK (tipo <> 'formulario' OR estado <> 'descartado')
);
CREATE INDEX landing_hallazgos_por_pagina ON campanas.landing_hallazgos (empresa_id, campana_id, archivo_id);
CREATE INDEX landing_hallazgos_por_archivo ON campanas.landing_hallazgos (empresa_id, archivo_id);
CREATE INDEX landing_hallazgos_por_quien ON campanas.landing_hallazgos (descartado_por);

-- La auditoría de campañas, con la forma común de todos los módulos (spec 013, pieza C).
CREATE TABLE campanas.auditoria (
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
CREATE INDEX auditoria_por_empresa ON campanas.auditoria (empresa_id, creado_en DESC, id DESC);

DO $$
DECLARE tabla text;
BEGIN
    FOREACH tabla IN ARRAY ARRAY['campanas', 'landings', 'landing_pasos', 'formulario_preguntas', 'landing_hallazgos',
                                 'auditoria'] LOOP
        EXECUTE format('ALTER TABLE campanas.%I ENABLE ROW LEVEL SECURITY', tabla);
        EXECUTE format('ALTER TABLE campanas.%I FORCE ROW LEVEL SECURITY', tabla);
        EXECUTE format(
            'CREATE POLICY por_empresa ON campanas.%I
                 USING (empresa_id = NULLIF(current_setting(''app.empresa_id'', true), '''')::uuid)
                 WITH CHECK (empresa_id = NULLIF(current_setting(''app.empresa_id'', true), '''')::uuid)',
            tabla);
    END LOOP;
END $$;

-- Lectura pública por código (plan §4.8, X5; mismo patrón que conversaciones.linea_del_cliente): sin sesión todavía no se sabe
-- la empresa, así que una política de SOLO LECTURA deja ver la única campaña PUBLICADA cuyo código es el que fijó
-- `ubicar_publica`. Sin app.codigo_publico, nada. Es igualdad exacta (un `%` o `_` no coincide con otros) y el código es único.
CREATE POLICY por_codigo_publico ON campanas.campanas FOR SELECT
    USING (estado = 'publicada' AND codigo = NULLIF(current_setting('app.codigo_publico', true), ''));

-- De qué empresa es un código, en una sola sentencia: fija app.codigo_publico (vale hasta el final de la transacción) y lee solo
-- los ids. SECURITY INVOKER (el valor por defecto): corre con los derechos de crm_app, así que la política sigue decidiendo.
CREATE FUNCTION campanas.ubicar_publica(p_codigo text)
RETURNS TABLE (empresa_id uuid, campana_id uuid)
LANGUAGE sql VOLATILE
AS $$
    SELECT set_config('app.codigo_publico', p_codigo, true);
    SELECT c.empresa_id, c.id FROM campanas.campanas c WHERE c.codigo = p_codigo;
$$;
REVOKE EXECUTE ON FUNCTION campanas.ubicar_publica(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION campanas.ubicar_publica(text) TO crm_app;

-- Mínimo privilegio: crm_app no es dueño, no apaga la seguridad por fila y no borra nada. Solo cambia las columnas que se editan;
-- de un hallazgo, solo su descarte.
GRANT USAGE ON SCHEMA campanas TO crm_app;
GRANT SELECT, INSERT, UPDATE (producto_id, fecha_evento_id, cuenta_anuncios_id, nombre, frase, id_externo, estado, inicia_en,
    termina_en, version, plantilla_confirmacion) ON campanas.campanas TO crm_app;
GRANT SELECT, INSERT, UPDATE (titular, descripcion, registro, publicada_en, origen, archivo_id, archivo_aprobado_id, dominio_url,
    ruta_url, direccion, prefijo_eventos, etapas, filtro, puntaje_minimo, consentimiento, revision_estado, revision_huella,
    revisada_en, abrio_en, meta_visto_en, meta_visto_por, prueba_en, pixel_recurso_id, ajustes, link_pago)
    ON campanas.landings TO crm_app;
GRANT SELECT, INSERT, UPDATE (completado_por, completado_en) ON campanas.landing_pasos TO crm_app;
GRANT SELECT, INSERT, UPDATE (orden, pregunta, tipo, obligatoria, paso, ayuda, palabra, opciones, retirada_en)
    ON campanas.formulario_preguntas TO crm_app;
GRANT SELECT, INSERT, UPDATE (estado, motivo_descarte, descartado_por, descartado_en) ON campanas.landing_hallazgos TO crm_app;
GRANT SELECT, INSERT ON campanas.auditoria TO crm_app;
