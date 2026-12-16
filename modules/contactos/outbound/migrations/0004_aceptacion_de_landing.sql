-- Spec 022 (registro desde la landing): la prueba del consentimiento que da quien llena una landing. Cada fila del historial puede
-- guardar la versión y el texto que la persona vio y la IP desde la que aceptó. Son nulos en lo anterior y en lo que se registra a
-- mano; si hay uno, hay la versión y el texto juntos. Solo se agregan columnas: los permisos no cambian (crm_app sigue sin UPDATE ni
-- DELETE en consentimientos) y la seguridad por fila de la tabla vale igual. La IP es un dato personal: va aquí y nunca a la auditoría.
ALTER TABLE contactos.consentimientos
    ADD COLUMN version_texto text CHECK (char_length(version_texto) BETWEEN 1 AND 40),
    ADD COLUMN texto         text CHECK (char_length(texto) BETWEEN 1 AND 2000),
    ADD COLUMN ip            inet,
    ADD CONSTRAINT consentimientos_prueba_completa CHECK ((version_texto IS NULL) = (texto IS NULL));
