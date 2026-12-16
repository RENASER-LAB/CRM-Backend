-- Módulo ia (ARCH-04): su esquema y su propio registro de migraciones (ia._sqlx_migrations). Spec 012, T4.
-- Depende de empresas.empresas y empresas.marcas: corre después de las migraciones de empresas. Una migración fusionada no
-- se edita.
-- Mismas tablas y columnas que docs/bd/ (conexiones_ia, ia_rutas, ia_trabajos, ia_ejecuciones, ia_llamadas), con estas
-- diferencias, todas por ARCH-04 (nadie consulta ni referencia tablas privadas de otro módulo):
--   * Sin FK a otros módulos que no sean empresas: `titular_id`, `solicitado_por`, `aprobada_por`, `publicacion_id` y
--     `conversacion_id` guardan solo el uuid. La FK a empresas.marcas sí va (empresas migra antes; marcas es de ese módulo y
--     expone UNIQUE (empresa_id, id)).
--   * ia_trabajos.publicacion_id es NOT NULL (ColaIa siempre trae la referencia de quien pide). Además suma `clave`
--     (idempotencia de ColaIa::encolar), `abandonos`, `arrendado_hasta` (el arriendo de la cola, como notificaciones),
--     `motivo_fallo` y `actualizado_en`.
--   * ia.auditoria: quién hizo qué, con la forma común a todos los módulos (spec 013).
CREATE SCHEMA IF NOT EXISTS ia;

-- Con qué cuenta de IA trabaja cada empresa. La llave nunca va en la base: `secreto_ref` apunta a dónde está guardada.
CREATE TABLE ia.conexiones_ia (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT conexiones_ia_empresa REFERENCES empresas.empresas (id),
    nombre         text        NOT NULL CHECK (char_length(nombre) BETWEEN 1 AND 120),
    proveedor      text        NOT NULL CHECK (proveedor IN ('openai', 'deepseek')),
    metodo         text        NOT NULL CHECK (metodo IN ('siwc', 'codex', 'clave_api')),
    titular_id     uuid,
    cuenta         text        CHECK (char_length(cuenta) <= 254),
    secreto_ref    text        CHECK (char_length(secreto_ref) <= 300),
    estado         text        NOT NULL DEFAULT 'por_vincular'
                               CHECK (estado IN ('por_vincular', 'activa', 'sin_cupo', 'vencida', 'revocada')),
    cupo_vuelve_en timestamptz,
    vinculada_en   timestamptz,
    creado_en      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT conexiones_ia_nombre_unico UNIQUE (empresa_id, nombre),
    CONSTRAINT conexiones_ia_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT conexiones_ia_con_metodo UNIQUE (empresa_id, id, proveedor, metodo),
    -- DeepSeek solo con clave de API: la suscripción es de ChatGPT.
    CONSTRAINT conexiones_ia_suscripcion_es_openai CHECK (metodo = 'clave_api' OR proveedor = 'openai'),
    -- Una conexión lista para usarse (o esperando cupo) tiene dónde está su llave.
    CONSTRAINT conexiones_ia_usable_con_secreto
        CHECK (estado NOT IN ('activa', 'sin_cupo') OR char_length(btrim(coalesce(secreto_ref, ''))) > 0)
);
CREATE INDEX conexiones_ia_por_titular ON ia.conexiones_ia (empresa_id, titular_id);

-- Qué conexión y qué modelo usa cada tarea, por empresa o por marca. `orden` 1 es la principal y 2 el respaldo.
CREATE TABLE ia.ia_rutas (
    id          uuid     PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid     NOT NULL CONSTRAINT ia_rutas_empresa REFERENCES empresas.empresas (id),
    tarea       text     NOT NULL CHECK (tarea IN ('texto', 'imagen', 'analisis', 'chatbot', 'embeddings')),
    marca_id    uuid,
    orden       smallint NOT NULL CHECK (orden IN (1, 2)),
    conexion_id uuid     NOT NULL,
    -- Se repiten de la conexión para que la base solo acepte el chatbot con DeepSeek y clave de API.
    proveedor   text     NOT NULL CHECK (proveedor IN ('openai', 'deepseek')),
    metodo      text     NOT NULL CHECK (metodo IN ('siwc', 'codex', 'clave_api')),
    modelo      text     NOT NULL CHECK (char_length(btrim(modelo)) BETWEEN 1 AND 100),
    CONSTRAINT ia_rutas_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT ia_rutas_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id),
    CONSTRAINT ia_rutas_conexion FOREIGN KEY (empresa_id, conexion_id, proveedor, metodo)
        REFERENCES ia.conexiones_ia (empresa_id, id, proveedor, metodo),
    CONSTRAINT ia_rutas_embeddings_con_clave CHECK (tarea <> 'embeddings' OR metodo = 'clave_api'),
    CONSTRAINT ia_rutas_chatbot_deepseek CHECK (tarea <> 'chatbot' OR (proveedor = 'deepseek' AND metodo = 'clave_api')),
    -- Una ruta por tarea, marca y orden (la marca vacía cuenta como un valor: toda la empresa).
    CONSTRAINT ia_rutas_unica UNIQUE NULLS NOT DISTINCT (empresa_id, tarea, marca_id, orden)
);
CREATE INDEX ia_rutas_por_marca ON ia.ia_rutas (empresa_id, marca_id);
CREATE INDEX ia_rutas_por_conexion ON ia.ia_rutas (empresa_id, conexion_id, proveedor, metodo);

-- La cola de contenido y análisis. `publicacion_id` es el registro de quien pide (la publicación), sin FK: es otro módulo.
CREATE TABLE ia.ia_trabajos (
    id                   uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id           uuid        NOT NULL CONSTRAINT ia_trabajos_empresa REFERENCES empresas.empresas (id),
    tarea                text        NOT NULL CHECK (tarea IN ('texto', 'imagen', 'analisis')),
    publicacion_id       uuid        NOT NULL,
    lamina_orden         smallint    CHECK (lamina_orden >= 1),
    conexion_id          uuid,
    solicitado_por       uuid,
    -- Identifica el pedido: la misma clave en la misma empresa es el mismo trabajo (ColaIa::encolar es idempotente).
    clave                text        NOT NULL CHECK (char_length(clave) BETWEEN 1 AND 200),
    estado               text        NOT NULL DEFAULT 'en_cola'
                                     CHECK (estado IN ('en_cola', 'en_curso', 'espera_cupo', 'terminado', 'fallido', 'cancelado')),
    entrada              jsonb       NOT NULL,
    resultado            jsonb,
    -- Cuántas veces se tomó. Es el candado: solo quien lo tomó último lo termina, lo falla o lo deja esperando cupo.
    intentos             smallint    NOT NULL DEFAULT 0 CHECK (intentos >= 0),
    -- Cuántas veces se retomó porque quien lo tenía se cayó (su arriendo venció en curso). Al tope, pasa a fallido.
    abandonos            smallint    NOT NULL DEFAULT 0 CHECK (abandonos >= 0),
    siguiente_intento_en timestamptz,
    -- Mientras está en curso, hasta cuándo es de quien lo tomó. Vencido, otro trabajador lo puede retomar.
    arrendado_hasta      timestamptz,
    motivo_fallo         text        CHECK (motivo_fallo IN ('sin_sesion', 'sesion_vencida', 'limite_plan', 'modelo_no_disponible', 'tiempo', 'otro')),
    creado_en            timestamptz NOT NULL DEFAULT now(),
    actualizado_en       timestamptz NOT NULL DEFAULT now(),
    terminado_en         timestamptz,
    CONSTRAINT ia_trabajos_clave_unica UNIQUE (empresa_id, clave),
    CONSTRAINT ia_trabajos_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT ia_trabajos_conexion FOREIGN KEY (empresa_id, conexion_id) REFERENCES ia.conexiones_ia (empresa_id, id),
    -- Coherencia de la máquina de estados: el arriendo solo existe en curso, la hora de espera solo esperando cupo, y la
    -- hora de término solo en los estados finales. Un UPDATE que se olvide de uno falla en vez de dejar basura.
    CONSTRAINT ia_trabajos_arriendo_coherente CHECK ((estado = 'en_curso') = (arrendado_hasta IS NOT NULL)),
    CONSTRAINT ia_trabajos_espera_coherente CHECK ((estado = 'espera_cupo') = (siguiente_intento_en IS NOT NULL)),
    CONSTRAINT ia_trabajos_final_coherente
        CHECK ((estado IN ('terminado', 'fallido', 'cancelado')) = (terminado_en IS NOT NULL))
);
-- El trabajador busca lo que está listo por su turno de llegada; solo los estados que todavía pueden tomarse.
CREATE INDEX ia_trabajos_por_turno ON ia.ia_trabajos (creado_en, id) WHERE estado IN ('en_cola', 'espera_cupo', 'en_curso');
CREATE INDEX ia_trabajos_por_publicacion ON ia.ia_trabajos (empresa_id, publicacion_id);
CREATE INDEX ia_trabajos_por_conexion ON ia.ia_trabajos (empresa_id, conexion_id);
-- Como mucho un trabajo en curso por conexión (con la suscripción va uno a la vez).
CREATE UNIQUE INDEX ia_trabajos_uno_en_curso_por_conexion ON ia.ia_trabajos (empresa_id, conexion_id) WHERE estado = 'en_curso';

-- Cada vez que trabaja un agente: modelo, consumo y resultado. `costo_usd` va vacío con la suscripción (no se cobra por uso).
CREATE TABLE ia.ia_ejecuciones (
    id             uuid          PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid          NOT NULL CONSTRAINT ia_ejecuciones_empresa REFERENCES empresas.empresas (id),
    conversacion_id uuid,
    trabajo_id     uuid,
    conexion_id    uuid          NOT NULL,
    solicitado_por uuid,
    agente         text          NOT NULL CHECK (char_length(agente) BETWEEN 1 AND 100),
    modelo         text          NOT NULL CHECK (char_length(modelo) BETWEEN 1 AND 100),
    estado         text          NOT NULL CHECK (estado IN ('en_curso', 'terminada', 'fallida', 'cancelada')),
    tokens_entrada integer       NOT NULL DEFAULT 0 CHECK (tokens_entrada >= 0),
    tokens_salida  integer       NOT NULL DEFAULT 0 CHECK (tokens_salida >= 0),
    costo_usd      numeric(12,6) CHECK (costo_usd >= 0),
    motivo_fallo   text          CHECK (motivo_fallo IN ('sin_sesion', 'sesion_vencida', 'limite_plan', 'modelo_no_disponible', 'tiempo', 'otro')),
    iniciada_en    timestamptz   NOT NULL,
    terminada_en   timestamptz,
    CONSTRAINT ia_ejecuciones_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT ia_ejecuciones_trabajo FOREIGN KEY (empresa_id, trabajo_id) REFERENCES ia.ia_trabajos (empresa_id, id),
    CONSTRAINT ia_ejecuciones_conexion FOREIGN KEY (empresa_id, conexion_id) REFERENCES ia.conexiones_ia (empresa_id, id),
    -- Una ejecución que falló dice por qué; una que no falló no trae motivo.
    CONSTRAINT ia_ejecuciones_motivo_coherente CHECK ((estado = 'fallida') = (motivo_fallo IS NOT NULL))
);
CREATE INDEX ia_ejecuciones_por_trabajo ON ia.ia_ejecuciones (empresa_id, trabajo_id);
CREATE INDEX ia_ejecuciones_por_conexion ON ia.ia_ejecuciones (empresa_id, conexion_id, iniciada_en);

-- Cada herramienta que usó una ejecución y si tenía permiso.
CREATE TABLE ia.ia_llamadas (
    empresa_id   uuid    NOT NULL CONSTRAINT ia_llamadas_empresa REFERENCES empresas.empresas (id),
    ejecucion_id uuid    NOT NULL,
    orden        integer NOT NULL CHECK (orden >= 1),
    herramienta  text    NOT NULL CHECK (char_length(herramienta) BETWEEN 1 AND 100),
    autorizada   boolean NOT NULL,
    aprobada_por uuid,
    resultado    text    NOT NULL CHECK (resultado IN ('ok', 'error', 'denegada')),
    PRIMARY KEY (empresa_id, ejecucion_id, orden),
    CONSTRAINT ia_llamadas_ejecucion FOREIGN KEY (empresa_id, ejecucion_id) REFERENCES ia.ia_ejecuciones (empresa_id, id)
);

-- Seguridad por fila en las cinco: solo se ve y se escribe la empresa fijada en app.empresa_id. Sin empresa fijada, nada.
-- FORCE hace que la regla valga también para el dueño de las tablas (no para un superusuario: la app no lo es).
ALTER TABLE ia.conexiones_ia ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.conexiones_ia FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_rutas ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_rutas FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_trabajos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_trabajos FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_ejecuciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_ejecuciones FORCE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_llamadas ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.ia_llamadas FORCE ROW LEVEL SECURITY;

CREATE POLICY por_empresa ON ia.conexiones_ia
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
CREATE POLICY por_empresa ON ia.ia_rutas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
CREATE POLICY por_empresa ON ia.ia_trabajos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
CREATE POLICY por_empresa ON ia.ia_ejecuciones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
CREATE POLICY por_empresa ON ia.ia_llamadas
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- El trabajador de la cola recorre los trabajos de todas las empresas, pero solo para ver y actualizar (nunca insertar) y
-- solo en una transacción que fije app.trabajador. Es el mismo mecanismo que usa notificaciones.envios: lo fija
-- únicamente el código de tomar_siguiente. Registrar el resultado (terminar, fallar, esperar cupo) ya va por la empresa.
CREATE POLICY del_trabajador_ver ON ia.ia_trabajos FOR SELECT
    USING (current_setting('app.trabajador', true) = 'ia');
CREATE POLICY del_trabajador_actualizar ON ia.ia_trabajos FOR UPDATE
    USING (current_setting('app.trabajador', true) = 'ia')
    WITH CHECK (current_setting('app.trabajador', true) = 'ia');

-- Quién hizo qué y cuándo, en el esquema de este módulo. Es la misma forma en todos los módulos (spec 013, sesión «crm
-- backend»). Se escribe en la MISMA transacción que el cambio auditado (aquí, cuando una conexión cambia de estado).
-- `cambios` lleva solo lo que cambió ({"antes": …, "despues": …}), nunca secretos ni tokens. crm_app solo lee e inserta:
-- una fila de auditoría no se edita ni se borra.
CREATE TABLE ia.auditoria (
    id          uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id  uuid        NOT NULL CONSTRAINT auditoria_empresa REFERENCES empresas.empresas (id),
    actor_tipo  text        NOT NULL CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
    usuario_id  uuid,
    accion      text        NOT NULL CHECK (char_length(accion) BETWEEN 1 AND 100),
    entidad     text        NOT NULL CHECK (char_length(entidad) BETWEEN 1 AND 100),
    entidad_id  uuid,
    cambios     jsonb,
    herramienta text,
    resultado   text        NOT NULL CHECK (resultado IN ('hecho', 'negado')),
    id_pedido   text,
    creado_en   timestamptz NOT NULL DEFAULT now(),
    -- La herramienta es de la IA: la lleva siempre que actuó la IA y nunca otro actor.
    CONSTRAINT auditoria_herramienta_solo_ia CHECK ((actor_tipo = 'ia') = (herramienta IS NOT NULL)),
    -- Lo que hace la IA lo pidió una persona: su id es obligatorio.
    CONSTRAINT auditoria_ia_con_usuario CHECK (actor_tipo <> 'ia' OR usuario_id IS NOT NULL),
    -- Un cambio negado no cambió nada: no lleva `cambios`.
    CONSTRAINT auditoria_cambios_solo_si_hecho CHECK (cambios IS NULL OR resultado = 'hecho'),
    CONSTRAINT auditoria_id_pedido_largo CHECK (char_length(id_pedido) <= 100),
    CONSTRAINT auditoria_herramienta_largo CHECK (char_length(herramienta) BETWEEN 1 AND 80)
);
CREATE INDEX auditoria_por_empresa ON ia.auditoria (empresa_id, creado_en);
CREATE INDEX auditoria_por_entidad ON ia.auditoria (empresa_id, entidad, entidad_id);
ALTER TABLE ia.auditoria ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.auditoria FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia.auditoria
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app no es dueño de las tablas y no borra nada (borrar es cambiar de estado). Solo puede cambiar las
-- columnas que cambian de verdad. El rol crm_app tiene que existir antes de migrar: lo crean deploy/local/bd-inicio.sql y
-- scripts/bd-prueba.sh.
GRANT USAGE ON SCHEMA ia TO crm_app;
GRANT SELECT, INSERT ON ia.conexiones_ia, ia.ia_rutas, ia.ia_trabajos, ia.ia_ejecuciones, ia.ia_llamadas TO crm_app;
GRANT SELECT, INSERT ON ia.auditoria TO crm_app;
GRANT UPDATE (nombre, titular_id, cuenta, secreto_ref, estado, cupo_vuelve_en, vinculada_en)
    ON ia.conexiones_ia TO crm_app;
GRANT UPDATE (conexion_id, proveedor, metodo, modelo) ON ia.ia_rutas TO crm_app;
GRANT UPDATE (conexion_id, estado, resultado, intentos, abandonos, siguiente_intento_en, arrendado_hasta, motivo_fallo,
              terminado_en, actualizado_en)
    ON ia.ia_trabajos TO crm_app;
GRANT UPDATE (estado, tokens_entrada, tokens_salida, costo_usd, motivo_fallo, terminada_en)
    ON ia.ia_ejecuciones TO crm_app;
