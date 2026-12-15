-- Módulo notificaciones (ARCH-04): su esquema y su propio registro de migraciones (notificaciones._sqlx_migrations).
-- Depende de empresas.empresas: corre después de las migraciones de empresas. Una migración fusionada no se edita.
CREATE SCHEMA IF NOT EXISTS notificaciones;

-- La cola de salida: un correo por fila. El trabajador la lleva de pendiente a enviado o fallido (spec 010).
CREATE TABLE notificaciones.envios (
    id                  uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id          uuid        NOT NULL CONSTRAINT envios_empresa REFERENCES empresas.empresas (id),
    -- Identifica el hecho que origina el correo: el mismo hecho dos veces no deja dos envíos (010-R2).
    clave               text        NOT NULL CONSTRAINT envios_clave_unica UNIQUE
                                    CHECK (char_length(clave) BETWEEN 1 AND 200),
    destinatario_correo text        NOT NULL CHECK (destinatario_correo = lower(destinatario_correo)
                                                    AND char_length(destinatario_correo) <= 254),
    destinatario_nombre text        NOT NULL CHECK (char_length(destinatario_nombre) BETWEEN 1 AND 120),
    asunto              text        NOT NULL CHECK (char_length(asunto) BETWEEN 1 AND 200),
    cuerpo              text        NOT NULL CHECK (char_length(cuerpo) BETWEEN 1 AND 10000),
    estado              text        NOT NULL DEFAULT 'pendiente' CHECK (estado IN ('pendiente', 'enviado', 'fallido')),
    -- Cuántas veces se tomó para enviarse. Al registrar el resultado vale de candado: solo gana quien lo tomó último.
    intentos            integer     NOT NULL DEFAULT 0 CHECK (intentos >= 0),
    -- Cuándo vuelve a estar disponible. Al tomarlo se corre hacia adelante (el arriendo) y al reintentar, la espera.
    proximo_intento     timestamptz NOT NULL DEFAULT now(),
    -- Un motivo corto y fijo, nunca el correo del destinatario ni el texto del servidor (010-R14).
    ultimo_error        text        CHECK (char_length(ultimo_error) <= 200),
    creado_en           timestamptz NOT NULL DEFAULT now(),
    actualizado_en      timestamptz NOT NULL DEFAULT now(),
    enviado_en          timestamptz,
    CONSTRAINT envios_enviado_coherente CHECK ((estado = 'enviado') = (enviado_en IS NOT NULL))
);

-- El trabajador busca los pendientes por su turno.
CREATE INDEX envios_por_turno ON notificaciones.envios (proximo_intento) WHERE estado = 'pendiente';
CREATE INDEX envios_por_empresa ON notificaciones.envios (empresa_id, creado_en);

-- Seguridad por fila (010-R12). Sin empresa fijada ni trabajador, no se ve ni se escribe nada. FORCE hace que la regla
-- valga también para el dueño de las tablas (no para un superusuario: la app no lo es).
ALTER TABLE notificaciones.envios ENABLE ROW LEVEL SECURITY;
ALTER TABLE notificaciones.envios FORCE ROW LEVEL SECURITY;

-- Los pedidos: solo la empresa fijada en app.empresa_id, para ver y para escribir (así se encola).
CREATE POLICY por_empresa ON notificaciones.envios
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- El trabajador recorre todas las empresas, pero solo para ver y actualizar (nunca insertar) y solo en una transacción
-- que fije app.trabajador. Mismo patrón que app.usuario_id en la spec 003: lo fija únicamente el código del trabajador.
CREATE POLICY del_trabajador_ver ON notificaciones.envios FOR SELECT
    USING (current_setting('app.trabajador', true) = 'notificaciones');
CREATE POLICY del_trabajador_actualizar ON notificaciones.envios FOR UPDATE
    USING (current_setting('app.trabajador', true) = 'notificaciones')
    WITH CHECK (current_setting('app.trabajador', true) = 'notificaciones');

-- Mínimo privilegio: crm_app no es dueño de la tabla, no borra y, una vez encolado un correo, solo puede cambiar lo que
-- cambia el trabajador (estado, intentos, próximo intento, último error y fechas): ni el destinatario ni el texto.
-- El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA notificaciones TO crm_app;
GRANT SELECT, INSERT ON notificaciones.envios TO crm_app;
GRANT UPDATE (estado, intentos, proximo_intento, ultimo_error, actualizado_en, enviado_en)
    ON notificaciones.envios TO crm_app;
