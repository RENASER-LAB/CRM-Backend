-- Módulo eventos (ARCH-04, spec 020, T4): su esquema y su propio registro de migraciones (eventos._sqlx_migrations). Depende de
-- empresas.empresas, contactos.contactos, seguimiento.leads, ventas.productos y ventas.pedido_items, y de conversaciones.plantillas
-- y conversaciones.mensajes: corre después de las migraciones de esos módulos. Una migración fusionada no se edita.
-- Forma de docs/bd/modelo.txt (eventos, fechas_evento, inscripciones, lista_espera, recordatorios y recordatorio_envios): mismas
-- columnas, tipos y relaciones, y nada más (regla de tablas del dueño). Nada calculado se guarda: cupos libres, asistencia, deuda,
-- la posición en la cola y el embudo se calculan.
--
-- Diferencias con el diseño (todas del plan 020 §2 y de los aclarados del dueño):
--   * CHECK nuevos del plan: `termina_en > inicia_en` en fechas_evento, `porcentaje_separacion BETWEEN 0 AND 100` en eventos y
--     `ofrecido_hasta > ofrecido_en` en lista_espera. Además `ofrecido_en` y `ofrecido_hasta` van juntos (los dos o ninguno): sin
--     eso una oferta a medias no se puede leer.
--   * `recordatorios.plantilla_id` es opcional (aclarado 18): el evento se crea aunque la empresa no tenga plantilla.
--   * El código de entrada es único dentro de cada empresa, `UNIQUE (empresa_id, codigo)` (aclarado 20); el diseño lo pedía global.
--   * Claves únicas extra, sin columnas nuevas: `UNIQUE (empresa_id, id)` en cada tabla con id (las claves foráneas compuestas las
--     necesitan).
-- Cada relación es una clave foránea compuesta real con empresa_id: una fila nunca apunta a otra empresa. Los ids salen de uuidv7().
CREATE SCHEMA IF NOT EXISTS eventos;

-- Lo propio de un producto que es evento. El producto (nombre, precio, marca, estado) es de ventas.
CREATE TABLE eventos.eventos (
    empresa_id            uuid     NOT NULL CONSTRAINT eventos_empresa REFERENCES empresas.empresas (id),
    producto_id           uuid     NOT NULL,
    dirige                text,
    -- 50 = se separa con la mitad.
    porcentaje_separacion smallint NOT NULL CONSTRAINT eventos_separacion CHECK (porcentaje_separacion BETWEEN 0 AND 100),
    enlace_grupo          text,
    PRIMARY KEY (empresa_id, producto_id),
    CONSTRAINT eventos_producto FOREIGN KEY (empresa_id, producto_id) REFERENCES ventas.productos (empresa_id, id)
);

-- Cada fecha de un evento, con su lugar y sus cupos (vacío = sin límite).
CREATE TABLE eventos.fechas_evento (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT fechas_evento_empresa REFERENCES empresas.empresas (id),
    producto_id uuid        NOT NULL,
    inicia_en   timestamptz NOT NULL,
    termina_en  timestamptz,
    modalidad   text        NOT NULL CHECK (modalidad IN ('presencial', 'virtual', 'mixta')),
    lugar       text,
    enlace      text,
    cupos       integer     CONSTRAINT fechas_evento_cupos CHECK (cupos >= 0),
    CONSTRAINT fechas_evento_termina_despues CHECK (termina_en IS NULL OR termina_en > inicia_en),
    CONSTRAINT fechas_evento_evento FOREIGN KEY (empresa_id, producto_id) REFERENCES eventos.eventos (empresa_id, producto_id),
    CONSTRAINT fechas_evento_de_empresa UNIQUE (empresa_id, id)
);
CREATE INDEX fechas_evento_por_evento ON eventos.fechas_evento (empresa_id, producto_id);

-- Quién se inscribió a qué fecha, con su entrada (el código va en el QR) y su llegada. `llegada_en` con valor = asistió.
CREATE TABLE eventos.inscripciones (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT inscripciones_empresa REFERENCES empresas.empresas (id),
    fecha_evento_id uuid        NOT NULL,
    contacto_id     uuid        NOT NULL,
    lead_id         uuid,
    -- Vacío si es gratis (no hay pedido).
    pedido_item_id  uuid,
    codigo          text        NOT NULL,
    estado          text        NOT NULL CHECK (estado IN ('registrada', 'confirmada', 'cancelada')),
    acompanantes    smallint    NOT NULL CONSTRAINT inscripciones_acompanantes CHECK (acompanantes >= 0),
    limite_pago     timestamptz,
    registrada_en   timestamptz NOT NULL,
    llegada_en      timestamptz,
    en_grupo_en     timestamptz,
    CONSTRAINT inscripciones_fecha FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES eventos.fechas_evento (empresa_id, id),
    CONSTRAINT inscripciones_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    -- El lead tiene que ser del mismo contacto: la clave incluye contacto_id. Con lead_id vacío no se comprueba.
    CONSTRAINT inscripciones_lead FOREIGN KEY (empresa_id, contacto_id, lead_id)
        REFERENCES seguimiento.leads (empresa_id, contacto_id, id),
    CONSTRAINT inscripciones_pedido_item FOREIGN KEY (empresa_id, pedido_item_id) REFERENCES ventas.pedido_items (empresa_id, id),
    CONSTRAINT inscripciones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT inscripciones_codigo_unico UNIQUE (empresa_id, codigo),
    CONSTRAINT inscripciones_una_por_contacto UNIQUE (empresa_id, fecha_evento_id, contacto_id),
    CONSTRAINT inscripciones_un_item UNIQUE (empresa_id, pedido_item_id)
);
CREATE INDEX inscripciones_por_contacto ON eventos.inscripciones (empresa_id, contacto_id);
CREATE INDEX inscripciones_por_lead ON eventos.inscripciones (empresa_id, lead_id);
CREATE INDEX inscripciones_por_contacto_y_lead ON eventos.inscripciones (empresa_id, contacto_id, lead_id);

-- Quién espera cupo en una fecha llena, en orden de llegada (`desde`). Una oferta vencida no se borra: la persona vuelve al final
-- de la cola (el orden sale de `ofrecido_hasta`). Una oferta cumplida tampoco: se deduce de que el contacto ya tiene una
-- inscripción no cancelada en esa fecha.
CREATE TABLE eventos.lista_espera (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT lista_espera_empresa REFERENCES empresas.empresas (id),
    fecha_evento_id uuid        NOT NULL,
    contacto_id     uuid        NOT NULL,
    desde           timestamptz NOT NULL,
    ofrecido_en     timestamptz,
    ofrecido_hasta  timestamptz,
    CONSTRAINT lista_espera_oferta_con_plazo CHECK (ofrecido_hasta > ofrecido_en),
    CONSTRAINT lista_espera_oferta_completa CHECK ((ofrecido_en IS NULL) = (ofrecido_hasta IS NULL)),
    CONSTRAINT lista_espera_fecha FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES eventos.fechas_evento (empresa_id, id),
    CONSTRAINT lista_espera_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    CONSTRAINT lista_espera_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT lista_espera_una_por_contacto UNIQUE (empresa_id, fecha_evento_id, contacto_id)
);
CREATE INDEX lista_espera_por_contacto ON eventos.lista_espera (empresa_id, contacto_id);

-- Avisos programados de una fecha: la confirmación, 24 h antes con el QR y 2 h antes. El envío real lo hace chats.
CREATE TABLE eventos.recordatorios (
    id              uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT recordatorios_empresa REFERENCES empresas.empresas (id),
    fecha_evento_id uuid        NOT NULL,
    plantilla_id    uuid,
    momento         text        NOT NULL CHECK (char_length(momento) BETWEEN 1 AND 60),
    programado_para timestamptz NOT NULL,
    estado          text        NOT NULL CHECK (estado IN ('programado', 'enviado', 'cancelado')),
    CONSTRAINT recordatorios_fecha FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES eventos.fechas_evento (empresa_id, id),
    CONSTRAINT recordatorios_plantilla FOREIGN KEY (empresa_id, plantilla_id) REFERENCES conversaciones.plantillas (empresa_id, id),
    CONSTRAINT recordatorios_de_empresa UNIQUE (empresa_id, id)
);
CREATE INDEX recordatorios_por_fecha ON eventos.recordatorios (empresa_id, fecha_evento_id);
CREATE INDEX recordatorios_por_plantilla ON eventos.recordatorios (empresa_id, plantilla_id);

-- A qué inscrito se le mandó cada aviso y con qué mensaje. La clave impide mandarlo dos veces a la misma inscripción.
CREATE TABLE eventos.recordatorio_envios (
    empresa_id      uuid NOT NULL CONSTRAINT recordatorio_envios_empresa REFERENCES empresas.empresas (id),
    recordatorio_id uuid NOT NULL,
    inscripcion_id  uuid NOT NULL,
    mensaje_id      uuid,
    PRIMARY KEY (empresa_id, recordatorio_id, inscripcion_id),
    CONSTRAINT recordatorio_envios_recordatorio FOREIGN KEY (empresa_id, recordatorio_id)
        REFERENCES eventos.recordatorios (empresa_id, id),
    CONSTRAINT recordatorio_envios_inscripcion FOREIGN KEY (empresa_id, inscripcion_id)
        REFERENCES eventos.inscripciones (empresa_id, id),
    CONSTRAINT recordatorio_envios_mensaje FOREIGN KEY (empresa_id, mensaje_id) REFERENCES conversaciones.mensajes (empresa_id, id)
);
CREATE INDEX recordatorio_envios_por_inscripcion ON eventos.recordatorio_envios (empresa_id, inscripcion_id);
CREATE INDEX recordatorio_envios_por_mensaje ON eventos.recordatorio_envios (empresa_id, mensaje_id);

-- Seguridad por fila: cada empresa ve y escribe solo lo suyo, también el dueño de la tabla (FORCE).
ALTER TABLE eventos.eventos ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos.eventos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos.eventos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE eventos.fechas_evento ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos.fechas_evento FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos.fechas_evento
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE eventos.inscripciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos.inscripciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos.inscripciones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE eventos.lista_espera ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos.lista_espera FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos.lista_espera
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE eventos.recordatorios ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos.recordatorios FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos.recordatorios
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE eventos.recordatorio_envios ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos.recordatorio_envios FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos.recordatorio_envios
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app no es dueño de las tablas, así que no apaga la seguridad por fila, no borra (borrar es desactivar) y
-- no cambia la estructura. Solo se actualiza lo que el flujo cambia. Las migraciones las corre crm_migraciones.
GRANT USAGE ON SCHEMA eventos TO crm_app;
GRANT SELECT, INSERT, UPDATE (dirige, porcentaje_separacion, enlace_grupo) ON eventos.eventos TO crm_app;
GRANT SELECT, INSERT, UPDATE (inicia_en, termina_en, modalidad, lugar, enlace, cupos) ON eventos.fechas_evento TO crm_app;
GRANT SELECT, INSERT, UPDATE (estado, llegada_en, en_grupo_en) ON eventos.inscripciones TO crm_app;
GRANT SELECT, INSERT, UPDATE (ofrecido_en, ofrecido_hasta) ON eventos.lista_espera TO crm_app;
GRANT SELECT, INSERT, UPDATE (programado_para, estado) ON eventos.recordatorios TO crm_app;
GRANT SELECT, INSERT ON eventos.recordatorio_envios TO crm_app;
