-- Módulo conversaciones (ARCH-04, spec 017): su esquema y su propio registro de migraciones
-- (conversaciones._sqlx_migrations). Corre DESPUÉS de empresas, usuarios y contactos: sus claves foráneas apuntan a
-- `empresas.empresas`, `usuarios.membresias` y `contactos.contactos`. Una migración fusionada no se edita.
-- Forma de docs/bd/modelo.txt (canales, lineas_whatsapp, linea_usos, conversaciones, mensajes, conversacion_pases,
-- calificaciones, plantillas y respuestas_rapidas) más lo que pide la arquitectura: `version` para que dos cambios del mismo
-- chat no se pisen, la cola de salida (`salidas`), las notas del equipo y la auditoría de la pieza C de la fase 2 (spec 013, D3).
-- Donde el modelo dice `membresias` (asesor_id, responsable_id, autor_id, de_id, a_id) la columna guarda el id de la PERSONA
-- (`usuario_id`), que es como la API nombra a una membresía dentro de una empresa. Sin `marca_id` todavía (la tabla `marcas`
-- aún no está en esta base; pregunta 2 de la spec).
CREATE SCHEMA IF NOT EXISTS conversaciones;

-- Cada red o número conectado. Solo las columnas que chats usa; la pieza de canales con Meta suma las suyas.
CREATE TABLE conversaciones.canales (
    id         uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id uuid        NOT NULL CONSTRAINT canales_empresa REFERENCES empresas.empresas (id),
    plataforma text        NOT NULL CHECK (plataforma IN ('facebook', 'instagram', 'tiktok', 'whatsapp')),
    nombre     text        NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 120),
    id_externo text        NOT NULL CHECK (char_length(id_externo) BETWEEN 1 AND 200),
    estado     text        NOT NULL DEFAULT 'conectado' CHECK (estado IN ('conectado', 'desconectado')),
    creado_en  timestamptz NOT NULL DEFAULT now(),
    -- La clave incluye empresa_id: las demás tablas apuntan a ella y así no pueden mezclar empresas.
    CONSTRAINT canales_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT canales_externo_unico UNIQUE (plataforma, id_externo)
);

-- Lo propio de un canal de WhatsApp: su número (único) y quien lo responde (una sola persona o ninguna).
CREATE TABLE conversaciones.lineas_whatsapp (
    empresa_id     uuid NOT NULL,
    canal_id       uuid NOT NULL,
    telefono_e164  text NOT NULL CONSTRAINT lineas_telefono_unico UNIQUE
                       CHECK (telefono_e164 ~ '^\+[1-9][0-9]{7,14}$'),
    responsable_id uuid,
    -- La marca de la empresa a la que pertenece el número (de ella sale la marca de sus chats). Sin clave foránea: la tabla
    -- `marcas` todavía no está en esta base (spec 017, pregunta abierta 3).
    marca_id       uuid,
    -- El cliente de Keycloak (`client_id`) de la cuenta de servicio de este número: el bot que lo atiende solo ve y escribe lo
    -- de este número (spec 017, D9). Único: una cuenta, un número.
    client_id      text CONSTRAINT lineas_cliente_unico UNIQUE CHECK (char_length(client_id) BETWEEN 1 AND 100),
    version        integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    PRIMARY KEY (empresa_id, canal_id),
    CONSTRAINT lineas_canal FOREIGN KEY (empresa_id, canal_id) REFERENCES conversaciones.canales (empresa_id, id),
    -- El responsable tiene que ser de la misma empresa.
    CONSTRAINT lineas_responsable FOREIGN KEY (empresa_id, responsable_id)
        REFERENCES usuarios.membresias (empresa_id, usuario_id)
);

-- Para qué sirve cada número: eventos, cursos, contratación…
CREATE TABLE conversaciones.linea_usos (
    empresa_id uuid NOT NULL,
    canal_id   uuid NOT NULL,
    uso        text NOT NULL CHECK (char_length(uso) BETWEEN 1 AND 120),
    PRIMARY KEY (empresa_id, canal_id, uso),
    CONSTRAINT usos_linea FOREIGN KEY (empresa_id, canal_id)
        REFERENCES conversaciones.lineas_whatsapp (empresa_id, canal_id)
);

-- Plantillas de WhatsApp: lo único que se puede mandar con la ventana de 24 h cerrada, si Meta las aprobó.
CREATE TABLE conversaciones.plantillas (
    id          uuid NOT NULL DEFAULT uuidv7(),
    empresa_id  uuid NOT NULL CONSTRAINT plantillas_empresa REFERENCES empresas.empresas (id),
    canal_id    uuid NOT NULL,
    nombre      text NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 120),
    idioma      text NOT NULL CHECK (char_length(idioma) BETWEEN 2 AND 12),
    categoria   text NOT NULL CHECK (categoria IN ('utilidad', 'marketing', 'autenticacion')),
    cuerpo      text NOT NULL CHECK (char_length(cuerpo) BETWEEN 1 AND 1024),
    estado_meta text NOT NULL DEFAULT 'pendiente' CHECK (estado_meta IN ('pendiente', 'aprobada', 'rechazada')),
    version     integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    PRIMARY KEY (empresa_id, id),
    CONSTRAINT plantillas_linea FOREIGN KEY (empresa_id, canal_id)
        REFERENCES conversaciones.lineas_whatsapp (empresa_id, canal_id),
    CONSTRAINT plantillas_unica UNIQUE (empresa_id, canal_id, nombre, idioma)
);

-- Textos listos para que el asesor responda.
CREATE TABLE conversaciones.respuestas_rapidas (
    id         uuid NOT NULL DEFAULT uuidv7(),
    empresa_id uuid NOT NULL CONSTRAINT respuestas_empresa REFERENCES empresas.empresas (id),
    titulo     text NOT NULL CHECK (char_length(titulo) BETWEEN 1 AND 80),
    texto      text NOT NULL CHECK (char_length(texto) BETWEEN 1 AND 4096),
    version    integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    PRIMARY KEY (empresa_id, id)
);

-- Cada chat con un contacto en un canal. El estado manda sobre el asesor (`equipo` siempre lo tiene; `bot` y `esperando`,
-- nunca) y solo un chat resuelto lleva su motivo y su fecha de cierre. `ultimo_mensaje_*` se guardan aquí porque la bandeja
-- los pide en cada fila y de `ultimo_mensaje_contacto_en` sale la ventana de 24 h. `contacto_nombre` y `contacto_telefono` son
-- una copia del contacto (se actualiza con cada mensaje que llega): así se lista y se busca sin leer tablas de contactos.
CREATE TABLE conversaciones.conversaciones (
    id                         uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id                 uuid        NOT NULL CONSTRAINT conversaciones_empresa REFERENCES empresas.empresas (id),
    contacto_id                uuid        NOT NULL,
    canal_id                   uuid        NOT NULL,
    tema                       text        NOT NULL DEFAULT 'cliente' CHECK (tema IN ('cliente', 'contratacion')),
    estado                     text        NOT NULL DEFAULT 'bot' CHECK (estado IN ('bot', 'esperando', 'equipo', 'cerrada')),
    asesor_id                  uuid,
    motivo_cierre              text        CHECK (motivo_cierre IN ('inscrito', 'no_interesa', 'no_responde', 'bot')),
    leida_hasta                timestamptz,
    ultimo_mensaje_contacto_en timestamptz,
    ultimo_mensaje_en          timestamptz NOT NULL DEFAULT now(),
    contacto_nombre            text        CHECK (char_length(contacto_nombre) <= 120),
    contacto_telefono          text        CHECK (char_length(contacto_telefono) <= 20),
    version                    integer     NOT NULL DEFAULT 1 CHECK (version >= 1),
    iniciada_en                timestamptz NOT NULL DEFAULT now(),
    cerrada_en                 timestamptz,
    PRIMARY KEY (empresa_id, id),
    CONSTRAINT conversaciones_contacto FOREIGN KEY (empresa_id, contacto_id)
        REFERENCES contactos.contactos (empresa_id, id),
    CONSTRAINT conversaciones_canal FOREIGN KEY (empresa_id, canal_id)
        REFERENCES conversaciones.canales (empresa_id, id),
    CONSTRAINT conversaciones_asesor FOREIGN KEY (empresa_id, asesor_id)
        REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT conversaciones_estado_asesor CHECK (
        (estado = 'equipo' AND asesor_id IS NOT NULL)
        OR estado = 'cerrada'
        OR (estado IN ('bot', 'esperando') AND asesor_id IS NULL)),
    CONSTRAINT conversaciones_cierre CHECK (
        (estado = 'cerrada' AND motivo_cierre IS NOT NULL AND cerrada_en IS NOT NULL)
        OR (estado <> 'cerrada' AND motivo_cierre IS NULL AND cerrada_en IS NULL))
);

-- Un solo chat abierto por contacto y número: de aquí sale que dos mensajes a la vez abran un solo chat.
CREATE UNIQUE INDEX conversaciones_una_abierta
    ON conversaciones.conversaciones (empresa_id, contacto_id, canal_id) WHERE estado <> 'cerrada';
-- La bandeja de un número y la de toda la empresa, por estado y mensaje más reciente.
CREATE INDEX conversaciones_bandeja_por_linea
    ON conversaciones.conversaciones (empresa_id, canal_id, estado, ultimo_mensaje_en DESC);
CREATE INDEX conversaciones_bandeja
    ON conversaciones.conversaciones (empresa_id, estado, ultimo_mensaje_en DESC, id DESC);

-- Cada mensaje: de la persona, del equipo, de la IA o del sistema. Una vez guardado no se corrige: solo cambian el estado
-- de la entrega y el id de WhatsApp (los da quien lo envía).
CREATE TABLE conversaciones.mensajes (
    id              uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT mensajes_empresa REFERENCES empresas.empresas (id),
    conversacion_id uuid        NOT NULL,
    autor_tipo      text        NOT NULL CHECK (autor_tipo IN ('contacto', 'equipo', 'ia', 'sistema')),
    autor_id        uuid,
    desde           text        CHECK (desde IN ('app', 'crm')),
    plantilla_id    uuid,
    tipo            text        NOT NULL CHECK (tipo IN ('texto', 'imagen', 'audio', 'video', 'documento', 'plantilla')),
    contenido       text        CHECK (char_length(contenido) BETWEEN 1 AND 4096),
    id_externo      text        CHECK (char_length(id_externo) BETWEEN 1 AND 200),
    estado_entrega  text        CHECK (estado_entrega IN ('enviado', 'entregado', 'leido', 'fallido')),
    enviado_en      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (empresa_id, id),
    CONSTRAINT mensajes_conversacion FOREIGN KEY (empresa_id, conversacion_id)
        REFERENCES conversaciones.conversaciones (empresa_id, id),
    CONSTRAINT mensajes_plantilla FOREIGN KEY (empresa_id, plantilla_id)
        REFERENCES conversaciones.plantillas (empresa_id, id),
    CONSTRAINT mensajes_autor FOREIGN KEY (empresa_id, autor_id)
        REFERENCES usuarios.membresias (empresa_id, usuario_id),
    -- De aquí sale que un `id_externo` repetido no duplique un mensaje (idempotencia del bot).
    CONSTRAINT mensajes_externo_unico UNIQUE (empresa_id, id_externo),
    -- Lo que es solo de los mensajes del equipo: su autor, desde dónde salió y cómo va su entrega.
    CONSTRAINT mensajes_solo_equipo CHECK (
        autor_tipo = 'equipo' OR (autor_id IS NULL AND desde IS NULL AND estado_entrega IS NULL)),
    CONSTRAINT mensajes_plantilla_coherente CHECK ((tipo = 'plantilla') = (plantilla_id IS NOT NULL)),
    -- Un texto o una plantilla siempre dicen algo; una imagen o un audio pueden ir sin pie.
    CONSTRAINT mensajes_con_contenido CHECK (tipo NOT IN ('texto', 'plantilla') OR contenido IS NOT NULL)
);

-- Los mensajes de un chat, de los más nuevos hacia atrás (así se pagina).
CREATE INDEX mensajes_por_conversacion
    ON conversaciones.mensajes (empresa_id, conversacion_id, enviado_en DESC, id DESC);

-- La cola de salida: un mensaje del equipo por fila, hasta que quien lo envía confirma. `arrendada_hasta` es el arriendo:
-- hasta entonces nadie más la recibe; `intentos` cuenta los arriendos para darla por fallida si nadie confirma (spec 017).
CREATE TABLE conversaciones.salidas (
    empresa_id      uuid        NOT NULL,
    mensaje_id      uuid        NOT NULL,
    estado          text        NOT NULL DEFAULT 'pendiente' CHECK (estado IN ('pendiente', 'arrendada', 'terminada')),
    intentos        integer     NOT NULL DEFAULT 0 CHECK (intentos >= 0),
    arrendada_hasta timestamptz,
    creado_en       timestamptz NOT NULL DEFAULT now(),
    actualizado_en  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (empresa_id, mensaje_id),
    CONSTRAINT salidas_mensaje FOREIGN KEY (empresa_id, mensaje_id)
        REFERENCES conversaciones.mensajes (empresa_id, id),
    CONSTRAINT salidas_arriendo CHECK ((estado = 'arrendada') = (arrendada_hasta IS NOT NULL))
);

-- Lo que falta enviar de cada empresa, en su orden.
CREATE INDEX salidas_por_turno ON conversaciones.salidas (empresa_id, creado_en, mensaje_id) WHERE estado <> 'terminada';

-- Cada vez que el chat cambia de manos, con su motivo (y su resumen, si lo da la IA).
CREATE TABLE conversaciones.conversacion_pases (
    id              uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT pases_empresa REFERENCES empresas.empresas (id),
    conversacion_id uuid        NOT NULL,
    de_id           uuid,
    a_id            uuid,
    destino         text        NOT NULL CHECK (destino IN ('persona', 'cola', 'bot')),
    motivo          text        NOT NULL CHECK (char_length(motivo) BETWEEN 1 AND 500),
    resumen         text        CHECK (char_length(resumen) BETWEEN 1 AND 2000),
    creado_en       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (empresa_id, id),
    CONSTRAINT pases_conversacion FOREIGN KEY (empresa_id, conversacion_id)
        REFERENCES conversaciones.conversaciones (empresa_id, id),
    CONSTRAINT pases_de FOREIGN KEY (empresa_id, de_id) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT pases_a FOREIGN KEY (empresa_id, a_id) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT pases_destino_a CHECK ((destino = 'persona') = (a_id IS NOT NULL))
);

CREATE INDEX pases_por_conversacion ON conversaciones.conversacion_pases (empresa_id, conversacion_id, creado_en DESC, id DESC);

-- Qué tan cerca está de comprar y por qué, según la IA. Un historial: la vigente es la última.
CREATE TABLE conversaciones.calificaciones (
    id              uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT calificaciones_empresa REFERENCES empresas.empresas (id),
    conversacion_id uuid        NOT NULL,
    temperatura     text        NOT NULL CHECK (temperatura IN ('caliente', 'tibio', 'frio')),
    razon           text        NOT NULL CHECK (char_length(razon) BETWEEN 1 AND 1000),
    creado_en       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (empresa_id, id),
    CONSTRAINT calificaciones_conversacion FOREIGN KEY (empresa_id, conversacion_id)
        REFERENCES conversaciones.conversaciones (empresa_id, id)
);

CREATE INDEX calificaciones_por_conversacion
    ON conversaciones.calificaciones (empresa_id, conversacion_id, creado_en DESC, id DESC);

-- Apuntes del equipo sobre una persona (la persona no los ve). Van atados al contacto: se leen en todos sus chats.
CREATE TABLE conversaciones.notas (
    id              uuid        NOT NULL DEFAULT uuidv7(),
    empresa_id      uuid        NOT NULL CONSTRAINT notas_empresa REFERENCES empresas.empresas (id),
    conversacion_id uuid        NOT NULL,
    contacto_id     uuid        NOT NULL,
    autor_id        uuid        NOT NULL,
    texto           text        NOT NULL CHECK (char_length(texto) BETWEEN 1 AND 2000),
    creado_en       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (empresa_id, id),
    CONSTRAINT notas_conversacion FOREIGN KEY (empresa_id, conversacion_id)
        REFERENCES conversaciones.conversaciones (empresa_id, id),
    CONSTRAINT notas_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    CONSTRAINT notas_autor FOREIGN KEY (empresa_id, autor_id) REFERENCES usuarios.membresias (empresa_id, usuario_id)
);

CREATE INDEX notas_por_contacto ON conversaciones.notas (empresa_id, contacto_id, creado_en DESC, id DESC);

-- La auditoría de chats, con la forma común de todos los módulos (spec 013). Se escribe en la MISMA transacción que el
-- cambio, nunca se corrige y solo la ve su empresa.
CREATE TABLE conversaciones.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    -- Quién originó el cambio: una persona del equipo, la IA (pide con una herramienta) o el sistema (el bot).
    actor_tipo  text        NOT NULL CONSTRAINT auditoria_actor_tipo CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    -- La persona que actuó o en cuyo nombre pidió la IA. Sin clave foránea: las personas son de otro módulo (ARCH-04).
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 60),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 60),
    entidad_id  uuid,
    -- {"antes": …, "despues": …} solo con los campos que cambiaron; nunca secretos, tokens, textos de mensajes ni teléfonos.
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
CREATE INDEX auditoria_por_empresa ON conversaciones.auditoria (empresa_id, creado_en DESC, id DESC);

-- Candado por empresa: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada. FORCE hace que
-- la regla valga también para el dueño de las tablas (no para un superusuario: la app no lo es).
DO $$
DECLARE tabla text;
BEGIN
    FOREACH tabla IN ARRAY ARRAY[
        'canales', 'lineas_whatsapp', 'linea_usos', 'plantillas', 'respuestas_rapidas', 'conversaciones', 'mensajes',
        'salidas', 'conversacion_pases', 'calificaciones', 'notas', 'auditoria']
    LOOP
        EXECUTE format('ALTER TABLE conversaciones.%I ENABLE ROW LEVEL SECURITY', tabla);
        EXECUTE format('ALTER TABLE conversaciones.%I FORCE ROW LEVEL SECURITY', tabla);
        EXECUTE format(
            'CREATE POLICY por_empresa ON conversaciones.%I
                 USING (empresa_id = NULLIF(current_setting(''app.empresa_id'', true), '''')::uuid)
                 WITH CHECK (empresa_id = NULLIF(current_setting(''app.empresa_id'', true), '''')::uuid)',
            tabla);
    END LOOP;
END $$;

-- Con el token de la cuenta de servicio del bot aún no se sabe la empresa (la ruta no manda: sale del número de la cuenta), así
-- que una política de SOLO LECTURA deja ver el número cuyo client_id es el que fijó `linea_del_cliente`. Mismo patrón que
-- `app.usuario_id` en usuarios (spec 003). Sin app.cliente_bot, nada.
CREATE POLICY del_cliente_bot ON conversaciones.lineas_whatsapp FOR SELECT
    USING (client_id IS NOT NULL AND client_id = NULLIF(current_setting('app.cliente_bot', true), ''));

-- De qué número es una cuenta de servicio, en una sola sentencia: fija app.cliente_bot (vale hasta el final de la sentencia) y
-- lee. SECURITY INVOKER (el valor por defecto): corre con los derechos de crm_app, así que la política sigue decidiendo.
CREATE FUNCTION conversaciones.linea_del_cliente(p_cliente text)
RETURNS TABLE (empresa_id uuid, canal_id uuid, telefono_e164 text)
LANGUAGE sql VOLATILE
AS $$
    SELECT set_config('app.cliente_bot', p_cliente, true);
    SELECT l.empresa_id, l.canal_id, l.telefono_e164 FROM conversaciones.lineas_whatsapp l WHERE l.client_id = p_cliente;
$$;

REVOKE EXECUTE ON FUNCTION conversaciones.linea_del_cliente(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION conversaciones.linea_del_cliente(text) TO crm_app;

-- Mínimo privilegio: crm_app no es dueño, no puede apagar la seguridad por fila ni borrar nada. Lee todo. Los números, las
-- plantillas y las respuestas rápidas los da de alta y los edita el Administrador (`chats:administrar`, decisión D8): la app los
-- escribe, pero solo las columnas que se editan, y lo único que se borra es el uso de un número (`linea_usos`, una lista sin
-- historia que se reemplaza entera).
-- Agrega mensajes, pases, calificaciones, notas y auditoría, que nunca se corrigen; de `mensajes` solo cambian el estado de
-- la entrega y el id de WhatsApp. Del chat solo cambia lo que cambian sus transiciones y su último mensaje.
-- El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA conversaciones TO crm_app;
GRANT SELECT ON ALL TABLES IN SCHEMA conversaciones TO crm_app;
GRANT INSERT ON conversaciones.conversaciones, conversaciones.mensajes, conversaciones.salidas,
    conversaciones.conversacion_pases, conversaciones.calificaciones, conversaciones.notas,
    conversaciones.auditoria TO crm_app;
GRANT UPDATE (estado, asesor_id, motivo_cierre, leida_hasta, ultimo_mensaje_contacto_en, ultimo_mensaje_en,
    contacto_nombre, contacto_telefono, version, cerrada_en) ON conversaciones.conversaciones TO crm_app;
GRANT UPDATE (estado_entrega, id_externo) ON conversaciones.mensajes TO crm_app;
GRANT INSERT ON conversaciones.canales, conversaciones.lineas_whatsapp, conversaciones.linea_usos,
    conversaciones.plantillas, conversaciones.respuestas_rapidas TO crm_app;
GRANT UPDATE (nombre) ON conversaciones.canales TO crm_app;
GRANT UPDATE (responsable_id, marca_id, client_id, version) ON conversaciones.lineas_whatsapp TO crm_app;
GRANT DELETE ON conversaciones.linea_usos TO crm_app;
GRANT UPDATE (nombre, idioma, categoria, cuerpo, estado_meta, version) ON conversaciones.plantillas TO crm_app;
GRANT UPDATE (titulo, texto, version) ON conversaciones.respuestas_rapidas TO crm_app;
GRANT UPDATE (estado, intentos, arrendada_hasta, actualizado_en) ON conversaciones.salidas TO crm_app;
