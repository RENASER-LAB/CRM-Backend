-- Spec 025 (RAG de documentos, aprobada por el dueño el 2026-12-17): los vectores de los fragmentos, a qué roles se entrega
-- cada documento y lo que necesita el trabajador que calcula los vectores. Corre después de la 0005 (las 0004 y 0005 son de
-- otra pieza). Las migraciones ya aplicadas no se editan: la 0002 dice que no había vectores porque el modelo no estaba
-- decidido; ahora lo está (text-embedding-3-small, 1536 dimensiones).
--
-- Diferencias con docs/bd/bd.sql:708-737, a propósito:
--   * Una fila de vector por fragmento (columnas `modelo` y `embedding` en documento_fragmentos), no la UNIQUE (…, modelo,
--     orden) del diseño: cambiar de modelo es recalcular el fragmento y la búsqueda compara solo con el modelo vigente.
--   * Las claves foráneas del diseño hacia `usuarios` van como las de la 0003 (issue #46): `documento_roles (empresa_id, rol_id)`
--     → `usuarios.roles (empresa_id, id)`, así la base impide entregar un documento a un rol de otra empresa (además del caso de
--     uso, que lo comprueba antes con la API de usuarios y responde 422); y `documentos.creado_por` → `usuarios.usuarios (id)`
--     (quien actuó, como `titular_id` y `solicitado_por` en la 0003: un admin de plataforma puede no ser miembro). Corre después
--     de usuarios (apps/api/src/lib.rs, `migrar`); los roles no se borran.
--   * Retirar un documento es el estado `archivado` (borrar es desactivar): no se borran documentos ni fragmentos.

-- La extensión `vector` no es «trusted»: solo la crea un superusuario (deploy/local/bd-inicio.sql, scripts/bd-prueba.sh).
-- Esta migración la exige y no la intenta crear.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_extension WHERE extname = 'vector') THEN
        RAISE EXCEPTION 'falta la extensión vector: créala como superusuario en esta base (CREATE EXTENSION vector; ver deploy/local/bd-inicio.sql)'
            USING ERRCODE = 'feature_not_supported';
    END IF;
END $$;

-- documentos: el estado `archivado`, quién lo subió y los datos del reintento de los vectores.
ALTER TABLE ia.documentos DROP CONSTRAINT documentos_estado_check;
ALTER TABLE ia.documentos
    ADD CONSTRAINT documentos_estado_valido CHECK (estado IN ('procesando', 'listo', 'fallido', 'archivado')),
    ADD COLUMN creado_por uuid,
    ADD COLUMN intentos smallint NOT NULL DEFAULT 0 CONSTRAINT documentos_intentos_validos CHECK (intentos >= 0),
    ADD COLUMN siguiente_intento_en timestamptz,
    ADD COLUMN motivo_fallo text CONSTRAINT documentos_motivo_valido
        CHECK (motivo_fallo IN ('sin_ruta', 'sin_cupo', 'sesion_vencida', 'tiempo', 'proveedor', 'otro'));
ALTER TABLE ia.documentos
    ADD CONSTRAINT documentos_creado_por FOREIGN KEY (creado_por) REFERENCES usuarios.usuarios (id);
COMMENT ON COLUMN ia.documentos.creado_por IS 'La persona que lo subió; vacía si lo cargó el sistema o un admin de plataforma sin persona.';
-- El trabajador busca los documentos que esperan vectores y cuya hora de intento llegó.
CREATE INDEX documentos_procesando ON ia.documentos (siguiente_intento_en NULLS FIRST, creado_en)
    WHERE estado = 'procesando';

-- fragmentos: el vector y con qué modelo se calculó; los dos vacíos hasta que el trabajador lo calcula.
ALTER TABLE ia.documento_fragmentos
    ADD COLUMN modelo text CONSTRAINT documento_fragmentos_modelo_largo CHECK (char_length(modelo) BETWEEN 1 AND 100),
    ADD COLUMN embedding vector(1536),
    ADD CONSTRAINT documento_fragmentos_vector_con_modelo CHECK ((modelo IS NULL) = (embedding IS NULL));
-- Índice aproximado por distancia coseno (HNSW admite hasta 2000 dimensiones). Las filas sin vector no se indexan.
CREATE INDEX documento_fragmentos_vector ON ia.documento_fragmentos USING hnsw (embedding vector_cosine_ops);
CREATE INDEX documento_fragmentos_pendientes ON ia.documento_fragmentos (empresa_id, documento_id, orden)
    WHERE embedding IS NULL;

-- A qué roles se puede entregar cada documento. SIN FILAS, NADIE lo recibe (docs/bd/modelo.txt).
CREATE TABLE ia.documento_roles (
    empresa_id   uuid NOT NULL CONSTRAINT documento_roles_empresa REFERENCES empresas.empresas (id),
    documento_id uuid NOT NULL,
    rol_id       uuid NOT NULL,
    PRIMARY KEY (empresa_id, documento_id, rol_id),
    CONSTRAINT documento_roles_documento FOREIGN KEY (empresa_id, documento_id) REFERENCES ia.documentos (empresa_id, id),
    CONSTRAINT documento_roles_rol FOREIGN KEY (empresa_id, rol_id) REFERENCES usuarios.roles (empresa_id, id)
);
CREATE INDEX documento_roles_por_rol ON ia.documento_roles (empresa_id, rol_id);
COMMENT ON COLUMN ia.documento_roles.rol_id IS 'Un rol de usuarios.roles de la misma empresa (la clave foránea lleva la empresa).';

ALTER TABLE ia.documento_roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia.documento_roles FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia.documento_roles
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- El trabajador de vectores recorre los documentos y fragmentos de todas las empresas para tomar los pendientes, solo en una
-- transacción que fije app.trabajador = 'ia' (el mismo mecanismo de ia.ia_trabajos). Solo ve y arrienda: guardar los
-- vectores y registrar un fallo va por la empresa.
CREATE POLICY del_trabajador_ver ON ia.documentos FOR SELECT
    USING (current_setting('app.trabajador', true) = 'ia');
CREATE POLICY del_trabajador_actualizar ON ia.documentos FOR UPDATE
    USING (current_setting('app.trabajador', true) = 'ia')
    WITH CHECK (current_setting('app.trabajador', true) = 'ia');
CREATE POLICY del_trabajador_ver ON ia.documento_fragmentos FOR SELECT
    USING (current_setting('app.trabajador', true) = 'ia');

-- Mínimo privilegio: crm_app no borra documentos ni fragmentos. `documento_roles` es una tabla de pertenencia: cambiar la
-- lista es reemplazar el conjunto (borrar e insertar), con su fila de auditoría en la misma transacción.
GRANT SELECT, INSERT, DELETE ON ia.documento_roles TO crm_app;
GRANT UPDATE (estado, intentos, siguiente_intento_en, motivo_fallo) ON ia.documentos TO crm_app;
GRANT UPDATE (modelo, embedding) ON ia.documento_fragmentos TO crm_app;
