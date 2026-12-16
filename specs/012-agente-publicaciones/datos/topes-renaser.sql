-- Spec 012, aclarado 17 (dueño, 2026-12-15): topes de hashtags y de caracteres por red y formato que hoy usa n8n para
-- Renaser, cargados como DATOS de la empresa (no es una migración). Después los cambia el cliente desde la aplicación.
--
-- Uso (ver README.md):  psql "$URL_CRM_APP" -v ON_ERROR_STOP=1 -v empresa_id=<uuid de la empresa> -f topes-renaser.sql
--
-- Qué hace: por CADA marca ACTIVA de la empresa inserta una fila de publicaciones.reglas_red por red y formato.
-- Idempotente: ON CONFLICT DO NOTHING no pisa lo que el cliente ya cambió y repetirlo no duplica nada. Una marca nueva
-- o activada después se completa volviendo a correrlo. Corre como crm_app (no superusuario): la seguridad por fila se
-- cumple fijando app.empresa_id, igual que lo hace la aplicación en cada transacción.
\if :{?empresa_id}
\else
  \echo 'Falta la variable: psql ... -v empresa_id=<uuid de la empresa> -f topes-renaser.sql'
  \set ON_ERROR_STOP on
  SELECT 'falta empresa_id' AS error, 1 / 0;
\endif

BEGIN;
-- Local a la transacción (true): se borra sola al terminar, como en bd::transaccion_de.
SELECT set_config('app.empresa_id', :'empresa_id', true);

-- carrusel e imagen: instagram 10/2200, facebook 15/5000, tiktok 5/4000; flyer: instagram 5/2200, facebook 3/5000, tiktok 5/4000.
INSERT INTO publicaciones.reglas_red (empresa_id, marca_id, plataforma, formato, max_hashtags, max_caracteres)
SELECT m.empresa_id, m.id, t.plataforma, t.formato, t.max_hashtags, t.max_caracteres
  FROM empresas.marcas m
 CROSS JOIN (VALUES
        ('instagram', 'carrusel', 10, 2200),
        ('facebook',  'carrusel', 15, 5000),
        ('tiktok',    'carrusel',  5, 4000),
        ('instagram', 'imagen',   10, 2200),
        ('facebook',  'imagen',   15, 5000),
        ('tiktok',    'imagen',    5, 4000),
        ('instagram', 'flyer',     5, 2200),
        ('facebook',  'flyer',     3, 5000),
        ('tiktok',    'flyer',     5, 4000)
    ) AS t (plataforma, formato, max_hashtags, max_caracteres)
 WHERE m.empresa_id = :'empresa_id'::uuid
   AND m.estado = 'activa'
ON CONFLICT (empresa_id, marca_id, plataforma, formato) DO NOTHING;
COMMIT;

-- Resumen: filas de topes que tiene ahora cada marca activa (9 si está completa).
BEGIN;
SELECT set_config('app.empresa_id', :'empresa_id', true);
SELECT m.nombre AS marca, count(r.*) AS topes
  FROM empresas.marcas m
  LEFT JOIN publicaciones.reglas_red r ON r.empresa_id = m.empresa_id AND r.marca_id = m.id
 WHERE m.empresa_id = :'empresa_id'::uuid AND m.estado = 'activa'
 GROUP BY m.nombre ORDER BY m.nombre;
COMMIT;
