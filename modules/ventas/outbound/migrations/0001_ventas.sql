-- Módulo ventas (ARCH-04, spec 020, T3): su esquema y su propio registro de migraciones (ventas._sqlx_migrations). Depende de
-- empresas.empresas y empresas.marcas, de usuarios.membresias, de contactos.contactos, de seguimiento.oportunidades y de
-- archivos.archivos: corre después de las migraciones de esos módulos. Una migración fusionada no se edita.
-- Forma de docs/bd/modelo.txt (productos, pedidos, pedido_items, enlaces_pago, pagos y reembolsos): mismas columnas, tipos y
-- relaciones. Nada calculado se guarda: el total, lo pagado, el saldo, el estado del cobro y la etapa de cobranza se calculan.
--
-- Diferencias con el diseño (todas del plan 020 §2, aprobado por el dueño, y de sus aclarados):
--   * CHECK nuevos: moneda IN ('PEN','USD') en productos y pedidos; cantidad > 0 y descuento <= precio_unitario * cantidad en
--     pedido_items; monto > 0 en reembolsos. El diseño decía `cantidad >= 0`: manda el plan.
--   * reembolsos suma `aprobado_por` y `aprobado_en` (nulos hasta aprobar), con dos CHECK: van juntos, y quien aprueba no es
--     quien lo pidió (aclarado 9).
--   * Claves únicas extra, sin columnas nuevas: `UNIQUE (empresa_id, id)` en cada tabla (las claves foráneas compuestas las
--     necesitan) y `enlaces_de_pedido` en enlaces_pago, para que un pago solo cite un enlace de SU pedido.
-- Las personas que HICIERON algo (`creado_por`, `solicitado_por`, `revisado_por`, `aprobado_por`) son claves foráneas reales a
-- `usuarios.membresias (empresa_id, usuario_id)`, como dice el diseño: por eso solo una persona con membresía en la empresa
-- queda anotada (el caso de uso deja `NULL` si no la tiene, y exige persona donde la columna es obligatoria).
-- Pendiente de OTRO módulo, a pedido del diseño: `seguimiento.oportunidades.producto_id` aún no apunta a `ventas.productos` (la
-- clave foránea la agrega seguimiento en una migración suya; esta tabla ya tiene `UNIQUE (empresa_id, marca_id, id)` para eso).
CREATE SCHEMA IF NOT EXISTS ventas;

-- Todo lo que se vende u ofrece. El precio es el de lista: cada pedido copia el del día en sus ítems.
CREATE TABLE ventas.productos (
    id             uuid          PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid          NOT NULL CONSTRAINT productos_empresa REFERENCES empresas.empresas (id),
    marca_id       uuid          NOT NULL,
    responsable_id uuid,
    nombre         text          NOT NULL,
    tipo           text          NOT NULL CHECK (tipo IN ('evento', 'curso', 'servicio', 'contenido_digital')),
    precio         numeric(12,2) NOT NULL CHECK (precio >= 0),
    moneda         char(3)       NOT NULL CONSTRAINT productos_moneda CHECK (moneda IN ('PEN', 'USD')),
    estado         text          NOT NULL CHECK (estado IN ('borrador', 'a_la_venta', 'cerrado')),
    creado_en      timestamptz   NOT NULL DEFAULT now(),
    CONSTRAINT productos_marca FOREIGN KEY (empresa_id, marca_id) REFERENCES empresas.marcas (empresa_id, id),
    CONSTRAINT productos_responsable FOREIGN KEY (empresa_id, responsable_id) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT productos_de_empresa UNIQUE (empresa_id, id),
    -- Seguimiento y campañas repiten la marca del producto en su clave foránea para que coincidan.
    CONSTRAINT productos_de_empresa_y_marca UNIQUE (empresa_id, marca_id, id)
);
CREATE INDEX productos_por_marca ON ventas.productos (empresa_id, marca_id, creado_en DESC, id DESC);

-- Cada compra de un contacto. El total se suma de sus ítems: no se guarda.
CREATE TABLE ventas.pedidos (
    id             uuid        PRIMARY KEY DEFAULT uuidv7(),
    empresa_id     uuid        NOT NULL CONSTRAINT pedidos_empresa REFERENCES empresas.empresas (id),
    contacto_id    uuid        NOT NULL,
    oportunidad_id uuid,
    estado         text        NOT NULL CHECK (estado IN ('abierto', 'confirmado', 'anulado')),
    moneda         char(3)     NOT NULL CONSTRAINT pedidos_moneda CHECK (moneda IN ('PEN', 'USD')),
    creado_por     uuid,
    creado_en      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT pedidos_contacto FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos.contactos (empresa_id, id),
    -- La oportunidad tiene que ser del mismo contacto: la clave incluye contacto_id. Con oportunidad_id vacío no se comprueba.
    CONSTRAINT pedidos_oportunidad FOREIGN KEY (empresa_id, contacto_id, oportunidad_id)
        REFERENCES seguimiento.oportunidades (empresa_id, contacto_id, id),
    CONSTRAINT pedidos_creado_por FOREIGN KEY (empresa_id, creado_por) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT pedidos_de_empresa UNIQUE (empresa_id, id)
);
CREATE INDEX pedidos_por_contacto ON ventas.pedidos (empresa_id, contacto_id, creado_en DESC, id DESC);

-- Qué productos lleva cada pedido y a qué precio se vendieron. `precio_unitario` es la foto del precio de ese día.
CREATE TABLE ventas.pedido_items (
    id              uuid          PRIMARY KEY DEFAULT uuidv7(),
    empresa_id      uuid          NOT NULL CONSTRAINT pedido_items_empresa REFERENCES empresas.empresas (id),
    pedido_id       uuid          NOT NULL,
    producto_id     uuid          NOT NULL,
    cantidad        integer       NOT NULL CONSTRAINT pedido_items_cantidad CHECK (cantidad > 0),
    precio_unitario numeric(12,2) NOT NULL CHECK (precio_unitario >= 0),
    descuento       numeric(12,2) NOT NULL CHECK (descuento >= 0),
    CONSTRAINT pedido_items_descuento_razonable CHECK (descuento <= precio_unitario * cantidad),
    CONSTRAINT pedido_items_pedido FOREIGN KEY (empresa_id, pedido_id) REFERENCES ventas.pedidos (empresa_id, id),
    CONSTRAINT pedido_items_producto FOREIGN KEY (empresa_id, producto_id) REFERENCES ventas.productos (empresa_id, id),
    CONSTRAINT pedido_items_de_empresa UNIQUE (empresa_id, id),
    CONSTRAINT pedido_items_un_producto_por_pedido UNIQUE (empresa_id, pedido_id, producto_id)
);

-- Enlaces de cobro enviados: el total, el saldo o la diferencia. Hoy se registran a mano.
CREATE TABLE ventas.enlaces_pago (
    id         uuid          PRIMARY KEY DEFAULT uuidv7(),
    empresa_id uuid          NOT NULL CONSTRAINT enlaces_pago_empresa REFERENCES empresas.empresas (id),
    pedido_id  uuid          NOT NULL,
    monto      numeric(12,2) NOT NULL CHECK (monto >= 0),
    url        text          NOT NULL,
    id_externo text,
    vence_en   timestamptz,
    enviado_en timestamptz,
    CONSTRAINT enlaces_pago_pedido FOREIGN KEY (empresa_id, pedido_id) REFERENCES ventas.pedidos (empresa_id, id),
    CONSTRAINT enlaces_pago_de_empresa UNIQUE (empresa_id, id),
    -- Para que un pago que cita un enlace cite uno de su mismo pedido.
    CONSTRAINT enlaces_de_pedido UNIQUE (empresa_id, pedido_id, id)
);

-- Cada pago recibido, por pasarela o con captura. Solo los aprobados cuentan como pagado.
CREATE TABLE ventas.pagos (
    id              uuid          PRIMARY KEY DEFAULT uuidv7(),
    empresa_id      uuid          NOT NULL CONSTRAINT pagos_empresa REFERENCES empresas.empresas (id),
    pedido_id       uuid          NOT NULL,
    enlace_pago_id  uuid,
    via             text          NOT NULL CHECK (via IN ('niubiz', 'hotmart', 'yape', 'transferencia')),
    monto           numeric(12,2) NOT NULL CHECK (monto >= 0),
    estado          text          NOT NULL CHECK (estado IN ('por_revisar', 'aprobado', 'rechazado')),
    id_externo      text,
    comprobante_id  uuid,
    revisado_por    uuid,
    revisado_en     timestamptz,
    recibido_en     timestamptz   NOT NULL,
    CONSTRAINT pagos_pedido FOREIGN KEY (empresa_id, pedido_id) REFERENCES ventas.pedidos (empresa_id, id),
    CONSTRAINT pagos_enlace FOREIGN KEY (empresa_id, pedido_id, enlace_pago_id)
        REFERENCES ventas.enlaces_pago (empresa_id, pedido_id, id),
    CONSTRAINT pagos_comprobante FOREIGN KEY (empresa_id, comprobante_id) REFERENCES archivos.archivos (empresa_id, id),
    CONSTRAINT pagos_revisado_por FOREIGN KEY (empresa_id, revisado_por) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT pagos_de_empresa UNIQUE (empresa_id, id),
    -- La misma operación externa no se registra dos veces (un id_externo vacío no cuenta).
    CONSTRAINT pagos_operacion_unica UNIQUE (empresa_id, via, id_externo)
);
CREATE INDEX pagos_por_pedido ON ventas.pagos (empresa_id, pedido_id, recibido_en, id);

-- Devoluciones, por ejemplo de un pago duplicado. Las pide una persona y las aprueba otra con permiso.
CREATE TABLE ventas.reembolsos (
    id            uuid          PRIMARY KEY DEFAULT uuidv7(),
    empresa_id    uuid          NOT NULL CONSTRAINT reembolsos_empresa REFERENCES empresas.empresas (id),
    pago_id       uuid          NOT NULL,
    monto         numeric(12,2) NOT NULL CONSTRAINT reembolsos_monto_positivo CHECK (monto > 0),
    motivo        text          NOT NULL,
    solicitado_por uuid         NOT NULL,
    id_externo    text,
    devuelto_en   timestamptz,
    creado_en     timestamptz   NOT NULL DEFAULT now(),
    aprobado_por  uuid,
    aprobado_en   timestamptz,
    CONSTRAINT reembolsos_aprobacion_completa CHECK ((aprobado_por IS NULL) = (aprobado_en IS NULL)),
    CONSTRAINT reembolsos_aprobador_distinto CHECK (aprobado_por IS NULL OR aprobado_por <> solicitado_por),
    CONSTRAINT reembolsos_pago FOREIGN KEY (empresa_id, pago_id) REFERENCES ventas.pagos (empresa_id, id),
    CONSTRAINT reembolsos_solicitado_por FOREIGN KEY (empresa_id, solicitado_por) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT reembolsos_aprobado_por FOREIGN KEY (empresa_id, aprobado_por) REFERENCES usuarios.membresias (empresa_id, usuario_id),
    CONSTRAINT reembolsos_de_empresa UNIQUE (empresa_id, id)
);
CREATE INDEX reembolsos_por_pago ON ventas.reembolsos (empresa_id, pago_id, creado_en, id);

-- Seguridad por fila (I-001): cada tabla solo deja ver y escribir lo de la empresa de la transacción, también al dueño de la tabla.
ALTER TABLE ventas.productos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ventas.productos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ventas.productos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE ventas.pedidos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ventas.pedidos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ventas.pedidos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE ventas.pedido_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE ventas.pedido_items FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ventas.pedido_items
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE ventas.enlaces_pago ENABLE ROW LEVEL SECURITY;
ALTER TABLE ventas.enlaces_pago FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ventas.enlaces_pago
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE ventas.pagos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ventas.pagos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ventas.pagos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

ALTER TABLE ventas.reembolsos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ventas.reembolsos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ventas.reembolsos
    USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)
    WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);

-- Mínimo privilegio: crm_app no es dueño de las tablas, así que no apaga la seguridad por fila, no borra y no cambia la
-- estructura. Solo se actualiza lo que el flujo cambia: el nombre, el precio, el responsable y el estado de un producto; el estado
-- de un pedido; la hora de envío de un enlace; la revisión de un pago; la aprobación y la devolución de un reembolso. Los ítems
-- nunca se corrigen. Las migraciones las corre crm_migraciones.
GRANT USAGE ON SCHEMA ventas TO crm_app;
GRANT SELECT, INSERT ON ventas.pedido_items TO crm_app;
GRANT SELECT, INSERT, UPDATE (nombre, precio, responsable_id, estado) ON ventas.productos TO crm_app;
GRANT SELECT, INSERT, UPDATE (estado) ON ventas.pedidos TO crm_app;
GRANT SELECT, INSERT, UPDATE (enviado_en) ON ventas.enlaces_pago TO crm_app;
GRANT SELECT, INSERT, UPDATE (estado, revisado_por, revisado_en) ON ventas.pagos TO crm_app;
GRANT SELECT, INSERT, UPDATE (aprobado_por, aprobado_en, devuelto_en) ON ventas.reembolsos TO crm_app;
