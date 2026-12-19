-- La clave del diseño (docs/bd/bd.sql) que faltaba entre seguimiento y ventas:
--   seguimiento.oportunidades (empresa_id, marca_id, producto_id) → ventas.productos (empresa_id, marca_id, id)
-- Repite la marca: el producto de una oportunidad tiene que ser de SU empresa y de SU marca (para eso 0001 dejó en productos la
-- clave única `productos_de_empresa_y_marca`). Cubre también la del diseño (empresa_id, producto_id) → productos (empresa_id, id).
-- Con `producto_id` vacío no se comprueba (MATCH SIMPLE): una oportunidad puede no tener producto. Esto reemplaza lo que decía el
-- comentario de 0001 («la agrega seguimiento en una migración suya»): decisión del dueño del 2026-12-17.
--
-- EXCEPCIÓN A ARCH-04 (decisión del dueño, 2026-12-17). ARCH-04 dice que cada módulo posee sus tablas y sus migraciones; esta
-- migración de VENTAS agrega una restricción a una tabla de SEGUIMIENTO. Motivo: la clave no se puede poner desde seguimiento.
-- Seguimiento migra ANTES que ventas (apps/api/src/lib.rs, `migrar`) porque ventas.pedidos y eventos.inscripciones apuntan a
-- seguimiento.oportunidades; si seguimiento apuntara a ventas.productos en una migración suya, cada módulo necesitaría al otro ya
-- migrado y se formaría un círculo. Por eso la pone el módulo de destino (ventas), que corre después. Alcance de la excepción: solo
-- esta clave; no crea, no cambia ni lee filas de seguimiento, y el código de ventas sigue sin consultar sus tablas.
--
-- Bases con datos (el patrón de seguimiento 0007): con la seguridad por fila FORZADA quien migra no ve ninguna fila (no hay empresa
-- fijada) y PostgreSQL daría la clave por buena aunque haya huérfanas. Por eso se quita FORCE solo mientras se agrega la clave, dentro
-- de la transacción de la migración, y se vuelve a poner. Si una oportunidad vieja apunta a un producto que no existe o de otra
-- marca o empresa, la migración falla mostrando la clave y se deshace entera, también el FORCE: el arranque se detiene a la vista y
-- no se pierde ni se cambia ningún dato. Se corrige la fila y se vuelve a arrancar.
--
-- Sin índice nuevo: el índice de una clave en la tabla que apunta solo sirve al borrar o cambiar la fila apuntada, y un producto no
-- se borra (se desactiva) ni cambia de marca (ventas no actualiza `marca_id`).
ALTER TABLE seguimiento.oportunidades NO FORCE ROW LEVEL SECURITY;
ALTER TABLE ventas.productos NO FORCE ROW LEVEL SECURITY;

ALTER TABLE seguimiento.oportunidades
    ADD CONSTRAINT oportunidades_producto FOREIGN KEY (empresa_id, marca_id, producto_id)
    REFERENCES ventas.productos (empresa_id, marca_id, id);

ALTER TABLE seguimiento.oportunidades FORCE ROW LEVEL SECURITY;
ALTER TABLE ventas.productos FORCE ROW LEVEL SECURITY;

COMMENT ON COLUMN seguimiento.oportunidades.producto_id IS
    'Producto de la oportunidad, de la misma empresa y marca (clave oportunidades_producto, que agrega la migración 0004 de ventas por excepción a ARCH-04). Nulo si no tiene.';
