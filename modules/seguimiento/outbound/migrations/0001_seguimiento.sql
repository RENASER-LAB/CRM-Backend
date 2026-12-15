-- Módulo seguimiento (ARCH-04, spec 018): su esquema y su propio registro de migraciones (seguimiento._sqlx_migrations).
-- Depende de empresas.empresas, de usuarios.membresias y de contactos.contactos: corre después de las migraciones de esos
-- módulos. Una migración fusionada no se edita.
-- Forma de docs/bd/modelo.txt (leads, lead_respuestas, oportunidades, oportunidad_etapas, tareas e interacciones) más lo que
-- pide la arquitectura: `version` y `actualizado_en` para editar sin pisar a otro, y `atendido_en`, que dice cuándo una persona
-- del equipo atendió por primera vez (decisión del dueño, 018-R11).
--
-- Las personas del equipo se nombran por su id de persona (`usuarios.usuarios.id`), que es como la API de usuarios nombra a las
-- membresías (`…/usuarios/{usuario}`). A quien se ASIGNA algo (asesor y responsable) lo obliga una clave foránea compuesta a
-- `usuarios.membresias (empresa_id, usuario_id)`, así que tiene que ser de la empresa. Quien HIZO algo (`cambiado_por`,
-- `autor_id`) va sin clave foránea, como `usuario_id` de la auditoría: admin-plataforma puede actuar en una empresa donde su
-- persona no trabaja y eso no debe tumbar el cambio.
--
-- Sin clave foránea, porque la tabla a la que apuntan todavía no existe en esta base: `marca_id` (`empresas.marcas`, de la rama del
-- agente de publicaciones), `producto_id` (`productos`), `campana_id`, `publicacion_id` y `canal_id` de `leads` y `pregunta_id` de
-- `lead_respuestas` (`formulario_preguntas`). Cuando existan, una migración nueva agrega cada clave foránea.
CREATE SCHEMA IF NOT EXISTS seguimiento;

-- Cada vez que alguien deja sus datos o escribe desde un anuncio. Hoy lo crea «crear oportunidad» si se dice el origen.
CREATE TABLE seguimiento.leads (
    id               uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id       uuid        NOT NULL CONSTRAINT leads_empresa REFERENCES empresas.empresas (id),
    contacto_id      uuid        NOT NULL,
    campana_id       uuid,
    publicacion_id   uuid,
    canal_id         uuid,
    origen           text        NOT NULL CHECK (origen IN ('landing', 'formulario_meta', 'clic_whatsapp', 'whatsapp', 'importacion')),
    id_externo       text        CHECK (char_length(id_externo) BETWEEN 1 AND 200),
    datos_originales jsonb,
    recibido_en      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT leads_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    -- Las demás tablas apuntan a estas claves, que incluyen empresa_id: así no pueden mezclar empresas ni personas.
    CONSTRAINT leads_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT leads_de_empresa_y_contacto UNIQUE (empresa_id, contacto_id, id),
    -- Para no guardar dos veces el mismo lead que manda un proveedor (id_externo vacío no cuenta).
    CONSTRAINT leads_origen_externo_unico UNIQUE (empresa_id, origen, id_externo)
);

-- Lo que respondió en el cuestionario de la landing. Todavía sin ruta: la llenará la landing.
CREATE TABLE seguimiento.lead_respuestas (
    empresa_id  uuid NOT NULL CONSTRAINT lead_respuestas_empresa REFERENCES empresas.empresas (id),
    lead_id     uuid NOT NULL,
    pregunta_id uuid NOT NULL,
    respuesta   text NOT NULL CHECK (char_length(respuesta) <= 2000),
    PRIMARY KEY (empresa_id, lead_id, pregunta_id),
    CONSTRAINT lead_respuestas_lead FOREIGN KEY (empresa_id, lead_id) REFERENCES seguimiento.leads (empresa_id, id)
);

-- El interés de un contacto en una marca: su embudo. `etapa` repite la última fila de oportunidad_etapas para filtrar rápido; las
-- dos se escriben en la misma transacción. `perdido` lleva su motivo y ninguna otra etapa.
CREATE TABLE seguimiento.oportunidades (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT oportunidades_empresa REFERENCES empresas.empresas (id),
    contacto_id    uuid        NOT NULL,
    marca_id       uuid        NOT NULL,
    producto_id    uuid,
    lead_id        uuid,
    asesor_id      uuid,
    etapa          text        NOT NULL DEFAULT 'nuevo' CHECK (etapa IN ('nuevo', 'contactado', 'inscrito', 'asistio', 'cliente', 'perdido')),
    motivo_perdida text        CHECK (char_length(motivo_perdida) BETWEEN 3 AND 300),
    atendido_en    timestamptz,
    version        integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    actualizado_en timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT oportunidades_motivo_solo_si_perdida CHECK ((etapa = 'perdido') = (motivo_perdida IS NOT NULL)),
    CONSTRAINT oportunidades_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    -- El lead tiene que ser del mismo contacto: la clave incluye contacto_id. Con lead_id vacío no se comprueba.
    CONSTRAINT oportunidades_lead FOREIGN KEY (empresa_id, contacto_id, lead_id) REFERENCES seguimiento.leads (empresa_id, contacto_id, id),
    CONSTRAINT oportunidades_asesor FOREIGN KEY (empresa_id, asesor_id) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT oportunidades_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT oportunidades_de_empresa_y_contacto UNIQUE (empresa_id, contacto_id, id)
);

CREATE INDEX oportunidades_por_etapa ON seguimiento.oportunidades (empresa_id, etapa, creado_en DESC, id DESC);
CREATE INDEX oportunidades_por_asesor ON seguimiento.oportunidades (empresa_id, asesor_id) WHERE asesor_id IS NOT NULL;
CREATE INDEX oportunidades_por_contacto ON seguimiento.oportunidades (empresa_id, contacto_id);

-- Cada cambio de etapa, con quién y cuándo. Solo se agregan filas.
CREATE TABLE seguimiento.oportunidad_etapas (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT etapas_empresa REFERENCES empresas.empresas (id),
    oportunidad_id uuid        NOT NULL,
    etapa          text        NOT NULL CHECK (etapa IN ('nuevo', 'contactado', 'inscrito', 'asistio', 'cliente', 'perdido')),
    cambiado_por   uuid,
    cambiado_en    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT etapas_oportunidad FOREIGN KEY (empresa_id, oportunidad_id) REFERENCES seguimiento.oportunidades (empresa_id, id)
);

CREATE INDEX etapas_por_oportunidad ON seguimiento.oportunidad_etapas (empresa_id, oportunidad_id, cambiado_en DESC, id DESC);

-- Lo que toca hacer: los seguimientos de los días 0, 1, 3 y 7 de la cadencia. Un paso no se repite en una oportunidad.
CREATE TABLE seguimiento.tareas (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT tareas_empresa REFERENCES empresas.empresas (id),
    oportunidad_id uuid        NOT NULL,
    responsable_id uuid,
    canal          text        NOT NULL CHECK (canal IN ('whatsapp', 'llamada', 'correo')),
    paso_cadencia  smallint    CHECK (paso_cadencia IN (0, 1, 3, 7)),
    texto          text        NOT NULL CHECK (char_length(texto) BETWEEN 1 AND 300),
    vence_en       timestamptz NOT NULL,
    hecha_en       timestamptz,
    CONSTRAINT tareas_oportunidad FOREIGN KEY (empresa_id, oportunidad_id) REFERENCES seguimiento.oportunidades (empresa_id, id),
    CONSTRAINT tareas_responsable FOREIGN KEY (empresa_id, responsable_id) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT tareas_de_empresa UNIQUE (empresa_id, id)
);

CREATE UNIQUE INDEX tareas_un_paso_por_oportunidad
    ON seguimiento.tareas (empresa_id, oportunidad_id, paso_cadencia) WHERE paso_cadencia IS NOT NULL;
CREATE INDEX tareas_por_oportunidad ON seguimiento.tareas (empresa_id, oportunidad_id, vence_en);
CREATE INDEX tareas_pendientes ON seguimiento.tareas (empresa_id, vence_en) WHERE hecha_en IS NULL;

-- Llamadas, notas y correos del equipo sobre una oportunidad, y lo que el bot le dijo a la persona. El contacto sale de la
-- oportunidad y una clave foránea obliga a que coincida. Solo se agregan filas; el bot no es una persona (sin `autor_id`).
CREATE TABLE seguimiento.interacciones (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT interacciones_empresa REFERENCES empresas.empresas (id),
    contacto_id    uuid        NOT NULL,
    oportunidad_id uuid        NOT NULL,
    autor_tipo     text        NOT NULL DEFAULT 'equipo' CHECK (autor_tipo IN ('equipo', 'bot')),
    autor_id       uuid,
    tipo           text        NOT NULL CHECK (tipo IN ('llamada', 'nota', 'correo')),
    texto          text        NOT NULL CHECK (char_length(texto) BETWEEN 1 AND 2000),
    creado_en      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT interacciones_bot_sin_persona CHECK (autor_tipo = 'equipo' OR autor_id IS NULL),
    CONSTRAINT interacciones_oportunidad FOREIGN KEY (empresa_id, contacto_id, oportunidad_id)
        REFERENCES seguimiento.oportunidades (empresa_id, contacto_id, id)
);

CREATE INDEX interacciones_por_oportunidad ON seguimiento.interacciones (empresa_id, oportunidad_id, creado_en DESC, id DESC);

-- Candado por empresa: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada. FORCE hace que la
-- regla valga también para el dueño de las tablas (no para un superusuario: la app no lo es).
ALTER TABLE seguimiento.leads ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.leads FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.leads
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE seguimiento.lead_respuestas ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.lead_respuestas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.lead_respuestas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE seguimiento.oportunidades ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.oportunidades FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.oportunidades
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE seguimiento.oportunidad_etapas ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.oportunidad_etapas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.oportunidad_etapas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE seguimiento.tareas ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.tareas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.tareas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE seguimiento.interacciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE seguimiento.interacciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON seguimiento.interacciones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app no es dueño de las tablas, así que no puede apagar la seguridad por fila, ni borrar, ni cambiar la
-- estructura. Solo se actualizan las oportunidades (etapa, asesor, atención y versión) y las tareas (hecha y responsable). Los
-- leads, sus respuestas, el historial de etapas y las interacciones solo se agregan y se leen: nada se corrige a escondidas ni se
-- borra. Las migraciones las corre crm_migraciones.
GRANT USAGE ON SCHEMA seguimiento TO crm_app;
GRANT SELECT, INSERT, UPDATE ON seguimiento.oportunidades, seguimiento.tareas TO crm_app;
GRANT SELECT, INSERT ON seguimiento.leads, seguimiento.lead_respuestas, seguimiento.oportunidad_etapas,
    seguimiento.interacciones TO crm_app;
