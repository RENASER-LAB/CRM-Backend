-- Módulo contactos (ARCH-04, spec 015): su esquema y su propio registro de migraciones (contactos._sqlx_migrations).
-- Depende de empresas.empresas: corre después de las migraciones de empresas. Una migración fusionada no se edita.
-- Forma de docs/bd/modelo.txt (contactos, contacto_identidades y consentimientos) más lo que pide la arquitectura: `version`
-- y `actualizado_en` para editar sin pisar a otro, y la auditoría de la pieza C de la fase 2 (spec 013, D3). Sin
-- `propietario_id` todavía (pregunta 1 de la spec 015).
CREATE SCHEMA IF NOT EXISTS contactos;

-- La persona, una sola vez por empresa. El documento va completo o vacío y no se repite en la empresa.
CREATE TABLE contactos.contactos (
    id               uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id       uuid        NOT NULL CONSTRAINT contactos_empresa REFERENCES empresas.empresas (id),
    nombre           text        CHECK (nombre IS NULL OR char_length(nombre) BETWEEN 2 AND 120),
    tipo_documento   text        CHECK (tipo_documento IN ('dni', 'ce', 'pasaporte')),
    numero_documento text        CHECK (numero_documento ~ '^[A-Z0-9]{4,20}$'),
    version          integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    creado_en        timestamptz NOT NULL DEFAULT now(),
    actualizado_en   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT contactos_documento_completo CHECK ((tipo_documento IS NULL) = (numero_documento IS NULL)),
    -- La clave incluye empresa_id: las demás tablas apuntan a ella y así no pueden mezclar empresas.
    CONSTRAINT contactos_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT contactos_documento_unico UNIQUE (empresa_id, tipo_documento, numero_documento)
);

-- Sus teléfonos, correos e id de WhatsApp. Cada valor es de un solo contacto por empresa.
CREATE TABLE contactos.contacto_identidades (
    id           uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id   uuid        NOT NULL CONSTRAINT identidades_empresa REFERENCES empresas.empresas (id),
    contacto_id  uuid        NOT NULL,
    tipo         text        NOT NULL CHECK (tipo IN ('telefono', 'whatsapp_id', 'email')),
    valor        text        NOT NULL CHECK (char_length(valor) BETWEEN 1 AND 254),
    es_principal boolean     NOT NULL,
    creado_en    timestamptz NOT NULL DEFAULT now(),
    -- El contacto tiene que ser de la misma empresa: la clave incluye empresa_id.
    CONSTRAINT identidades_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    -- De aquí sale el 409 «ya existe»: un teléfono, correo o id de WhatsApp no se repite en la empresa.
    CONSTRAINT identidades_unicas UNIQUE (empresa_id, tipo, valor),
    -- La base también exige un teléfono E.164 y un correo en minúsculas, por si algo se salta el dominio.
    CONSTRAINT identidades_telefono_e164 CHECK (tipo <> 'telefono' OR valor ~ '^\+[1-9][0-9]{7,14}$'),
    CONSTRAINT identidades_email_en_minusculas CHECK (tipo <> 'email' OR valor = lower(valor))
);

-- Un solo principal por tipo y contacto.
CREATE UNIQUE INDEX identidades_un_principal_por_tipo
    ON contactos.contacto_identidades (empresa_id, contacto_id, tipo) WHERE es_principal;
CREATE INDEX identidades_por_contacto ON contactos.contacto_identidades (empresa_id, contacto_id);

-- Si aceptó o dejó de aceptar mensajes: un historial al que solo se agregan filas. El vigente de cada par (finalidad,
-- canal) es el último. La hora la pone el servidor, no quien pide.
CREATE TABLE contactos.consentimientos (
    id            uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id    uuid        NOT NULL CONSTRAINT consentimientos_empresa REFERENCES empresas.empresas (id),
    contacto_id   uuid        NOT NULL,
    finalidad     text        NOT NULL CHECK (finalidad IN ('promociones', 'recordatorios', 'reclutamiento')),
    canal         text        NOT NULL CHECK (canal IN ('whatsapp', 'email', 'llamada')),
    otorgado      boolean     NOT NULL,
    fuente        text        NOT NULL CHECK (char_length(fuente) BETWEEN 1 AND 60),
    registrado_en timestamptz NOT NULL DEFAULT clock_timestamp(),
    CONSTRAINT consentimientos_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id)
);

CREATE INDEX consentimientos_vigentes
    ON contactos.consentimientos (empresa_id, contacto_id, finalidad, canal, registrado_en DESC, id DESC);

-- La auditoría de contactos, con la forma común de todos los módulos (spec 013). Se escribe en la MISMA transacción que el
-- cambio, nunca se corrige y solo la ve su empresa.
CREATE TABLE contactos.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    -- Quién originó el cambio: una persona del equipo, la IA (pide con una herramienta) o el sistema.
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_tipo CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    -- La persona que actuó o en cuyo nombre pidió la IA. Sin clave foránea: las personas son de otro módulo (ARCH-04).
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 60),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 60),
    entidad_id  uuid,
    -- {"antes": …, "despues": …} solo con los campos que cambiaron; nunca secretos, tokens ni datos personales.
    cambios     jsonb       CONSTRAINT auditoria_cambios_forma CHECK (
                                cambios IS NULL
                                OR (jsonb_typeof(cambios) = 'object' AND cambios ? 'antes' AND cambios ? 'despues')),
    herramienta text        CHECK (char_length(herramienta) BETWEEN 1 AND 80),
    resultado   text        NOT NULL CONSTRAINT auditoria_resultado CHECK (resultado IN ('hecho', 'negado')),
    -- El x-request-id, para cruzar con las trazas. Lo manda el cliente: por eso el tope.
    id_pedido   text        CONSTRAINT auditoria_id_pedido_largo CHECK (char_length(id_pedido) BETWEEN 1 AND 100),
    creado_en   timestamptz NOT NULL DEFAULT now(),
    -- La herramienta es solo de la IA y la IA siempre pide en nombre de una persona.
    CONSTRAINT auditoria_herramienta_solo_ia CHECK ((actor_tipo = 'ia') = (herramienta IS NOT NULL)),
    CONSTRAINT auditoria_ia_con_persona CHECK (actor_tipo <> 'ia' OR usuario_id IS NOT NULL),
    -- Lo negado no cambió nada.
    CONSTRAINT auditoria_negado_sin_cambios CHECK (resultado = 'hecho' OR cambios IS NULL)
);

-- La lista de una empresa, de la más nueva a la más vieja, que es como se lee y se pagina.
CREATE INDEX auditoria_por_empresa ON contactos.auditoria (empresa_id, creado_en DESC, id DESC);

-- Candado por empresa: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada. FORCE hace que
-- la regla valga también para el dueño de las tablas (no para un superusuario: la app no lo es).
ALTER TABLE contactos.contactos ENABLE ROW LEVEL SECURITY;
ALTER TABLE contactos.contactos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON contactos.contactos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE contactos.contacto_identidades ENABLE ROW LEVEL SECURITY;
ALTER TABLE contactos.contacto_identidades FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON contactos.contacto_identidades
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE contactos.consentimientos ENABLE ROW LEVEL SECURITY;
ALTER TABLE contactos.consentimientos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON contactos.consentimientos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE contactos.auditoria ENABLE ROW LEVEL SECURITY;
ALTER TABLE contactos.auditoria FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON contactos.auditoria
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app no es dueño de las tablas, así que no puede apagar la seguridad por fila, ni borrar, ni cambiar
-- la estructura. De `contactos` solo puede actualizar lo que de verdad se edita (nombre, documento, versión y fecha de
-- cambio): ni su id, ni su empresa, ni su fecha de creación. Las identidades, los consentimientos y la auditoría solo se
-- agregan y se leen: nada se corrige a escondidas ni se borra. Las migraciones las corre crm_migraciones.
GRANT USAGE ON SCHEMA contactos TO crm_app;
GRANT SELECT, INSERT ON contactos.contactos TO crm_app;
GRANT UPDATE (nombre, tipo_documento, numero_documento, version, actualizado_en) ON contactos.contactos TO crm_app;
GRANT SELECT, INSERT ON contactos.contacto_identidades, contactos.consentimientos, contactos.auditoria TO crm_app;
