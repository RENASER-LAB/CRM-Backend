-- Spec 015, decisión del dueño del 2026-12-16: el documento se valida por su tipo, también en la base. DNI, 8 dígitos; carné de
-- extranjería (ce), de 9 a 12 letras o dígitos; RUC, 11 dígitos; pasaporte, de 6 a 12 letras o dígitos; siempre en
-- mayúsculas. Es la misma regla de `contactos_domain::TipoDocumento::regla`. Se suma `ruc` a los tipos.
--
-- La 0001 no se toca (chats y seguimiento parten de esta rama y ya la corrieron): se sueltan sus dos CHECK de columna, que
-- eran más flojos, y se pone uno solo por fila. `contactos_documento_completo` (tipo y número, los dos o ninguno) se queda.
ALTER TABLE contactos.contactos DROP CONSTRAINT contactos_tipo_documento_check;
ALTER TABLE contactos.contactos DROP CONSTRAINT contactos_numero_documento_check;
ALTER TABLE contactos.contactos ADD CONSTRAINT contactos_documento_por_tipo CHECK (
    (tipo_documento IS NULL AND numero_documento IS NULL)
    OR (tipo_documento = 'dni' AND numero_documento ~ '^[0-9]{8}$')
    OR (tipo_documento = 'ce' AND numero_documento ~ '^[A-Z0-9]{9,12}$')
    OR (tipo_documento = 'ruc' AND numero_documento ~ '^[0-9]{11}$')
    OR (tipo_documento = 'pasaporte' AND numero_documento ~ '^[A-Z0-9]{6,12}$')
);
