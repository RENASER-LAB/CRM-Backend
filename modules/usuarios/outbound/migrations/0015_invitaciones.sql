-- Spec 013, pieza B: invitaciones por correo. Una persona se invita con un rol y entra a la empresa al aceptar. El número 0015
-- lo reservó el coordinador para esta pieza (de la 0010 a la 0014 son de la pieza D y la fase 5); se acepta el salto.
--
-- El token NUNCA se guarda: solo su SHA-256 en hexadecimal, que calcula PostgreSQL (`sha256`, de serie desde la 11), así no
-- hace falta ningún crate de criptografía. «Vencida» no es un estado: se calcula con `expira_en`.
CREATE TABLE usuarios.invitaciones (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT invitaciones_empresa REFERENCES empresas.empresas (id),
    email          text        NOT NULL CHECK (email = lower(email) AND char_length(email) <= 254),
    nombre         text        NOT NULL CHECK (char_length(nombre) BETWEEN 2 AND 120),
    rol_id         uuid        NOT NULL,
    -- Cómo entrará: con contraseña (el backend le crea la cuenta en Keycloak, D2) o con Google (solo acepta).
    acceso         text        NOT NULL CHECK (acceso IN ('contrasena', 'google')),
    token_hash     text        NOT NULL CONSTRAINT invitaciones_token_unico UNIQUE CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    estado         text        NOT NULL DEFAULT 'pendiente' CHECK (estado IN ('pendiente', 'aceptada', 'anulada')),
    -- Quién invitó. Nulo si lo hizo admin-plataforma sin membresía.
    invitado_por   uuid        CONSTRAINT invitaciones_invitado_por REFERENCES usuarios.usuarios (id),
    -- Cuántas veces se mandó: 1 al invitar, más uno por cada reenvío. Identifica el correo (clave idempotente del aviso).
    envios         integer     NOT NULL DEFAULT 1 CHECK (envios >= 1),
    -- Cuándo se mandó por última vez (la hora del Reloj del caso de uso): con `envios` y `creado_en`, los topes contra el abuso
    -- del correo (máximo de envíos por invitación, espera entre dos envíos y máximo de invitaciones por empresa y día).
    ultimo_envio_en timestamptz NOT NULL DEFAULT now(),
    expira_en      timestamptz NOT NULL,
    aceptada_en    timestamptz,
    anulada_en     timestamptz,
    creado_en      timestamptz NOT NULL DEFAULT now(),
    actualizado_en timestamptz NOT NULL DEFAULT now(),
    -- El rol tiene que ser de la misma empresa: la clave incluye empresa_id.
    CONSTRAINT invitaciones_rol FOREIGN KEY (empresa_id, rol_id) REFERENCES usuarios.roles (empresa_id, id),
    CONSTRAINT invitaciones_fechas_de_estado CHECK (
        (estado = 'aceptada') = (aceptada_en IS NOT NULL) AND (estado = 'anulada') = (anulada_en IS NOT NULL))
);

-- Una sola invitación pendiente por correo y empresa: invitar dos veces al mismo correo no deja dos enlaces vivos.
CREATE UNIQUE INDEX invitaciones_una_pendiente ON usuarios.invitaciones (empresa_id, email) WHERE estado = 'pendiente';
-- La lista de una empresa, de la más nueva a la más vieja.
CREATE INDEX invitaciones_por_empresa ON usuarios.invitaciones (empresa_id, creado_en DESC, id DESC);

-- Candado por empresa, como el resto: solo se ve y se escribe la empresa fijada en app.empresa_id.
ALTER TABLE usuarios.invitaciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE usuarios.invitaciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON usuarios.invitaciones
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Quien acepta todavía no tiene empresa fijada (la empresa se sabe por la invitación): como con `propias` (0003), una política
-- de SOLO LECTURA deja ver la fila cuyo hash es el del token que esa transacción fijó en app.token_hash. Sin él, no deja ver
-- nada. Para escribir, la transacción fija después la empresa de la invitación y vale `por_empresa`.
CREATE POLICY por_token ON usuarios.invitaciones FOR SELECT
    USING (token_hash = NULLIF(current_setting('app.token_hash', true), ''));

-- Mínimo privilegio: sin DELETE (anular no borra) y UPDATE solo de las columnas que cambian al reenviar, anular y aceptar.
GRANT SELECT, INSERT ON usuarios.invitaciones TO crm_app;
GRANT UPDATE (token_hash, estado, envios, ultimo_envio_en, expira_en, aceptada_en, anulada_en, actualizado_en)
    ON usuarios.invitaciones TO crm_app;
