-- Spec 015, decisión del dueño del 2026-12-16 (015-R17): un contacto ya creado puede agregar y quitar teléfonos, correos e ids de
-- WhatsApp. Agregar ya podía (`INSERT`). Para quitar hacen falta dos cosas, y solo estas dos, sobre contacto_identidades:
--   · DELETE, para quitar la fila de la identidad;
--   · UPDATE (es_principal), para que la más antigua de su tipo pase a ser la principal cuando se quita la principal.
-- El valor, el tipo y el contacto de una identidad siguen sin poder cambiarse (se quita y se agrega otra), y nada más se puede
-- borrar: contactos, consentimientos y auditoría siguen sin DELETE. La seguridad por fila (`por_empresa`, con FORCE) vale
-- también para este DELETE y este UPDATE: crm_app solo borra y cambia filas de la empresa fijada.
GRANT DELETE ON contactos.contacto_identidades TO crm_app;
GRANT UPDATE (es_principal) ON contactos.contacto_identidades TO crm_app;
