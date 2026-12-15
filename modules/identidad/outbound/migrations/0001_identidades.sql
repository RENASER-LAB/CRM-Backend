-- Spec 003: enlace entre la cuenta de Keycloak (emisor y sujeto) y la persona del CRM. Se crea la primera vez que la
-- persona entra con su correo verificado; después se la reconoce por la cuenta aunque cambie el correo. Es global,
-- como usuarios.usuarios: no pertenece a ninguna empresa, así que no lleva seguridad por fila.
CREATE SCHEMA IF NOT EXISTS identidad;

CREATE TABLE identidad.identidades (
    emisor     text        NOT NULL CHECK (length(emisor) BETWEEN 1 AND 500),
    sujeto     text        NOT NULL CHECK (length(sujeto) BETWEEN 1 AND 255),
    usuario_id uuid        NOT NULL REFERENCES usuarios.usuarios (id),
    creado_en  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (emisor, sujeto),
    -- Una persona, una sola cuenta: si el correo pasa a otra cuenta (por ejemplo, se reasigna), no hereda a la persona.
    CONSTRAINT identidades_usuario_unico UNIQUE (usuario_id)
);

-- Mínimo privilegio: la app lee y crea enlaces; no los cambia ni los borra.
GRANT USAGE ON SCHEMA identidad TO crm_app;
GRANT SELECT, INSERT ON identidad.identidades TO crm_app;
