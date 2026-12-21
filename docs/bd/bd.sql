-- Generado por docs/bd/generar.py desde modelo.txt. Borrador: falta separar por módulo y pasar a migraciones de SQLx.
CREATE EXTENSION IF NOT EXISTS vector;
CREATE TABLE empresas (
  id uuid NOT NULL DEFAULT uuidv7(),
  nombre text NOT NULL,
  slug text NOT NULL,
  ruc text,
  plan text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('activa', 'suspendida')),
  zona_horaria text NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (slug),
  UNIQUE (ruc)
);
CREATE TABLE usuarios (
  id uuid NOT NULL DEFAULT uuidv7(),
  email text NOT NULL,
  nombre text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('activo', 'bloqueado')),
  ultimo_acceso timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (email)
);
CREATE TABLE identidades (
  id uuid NOT NULL DEFAULT uuidv7(),
  usuario_id uuid NOT NULL,
  emisor text NOT NULL,
  sujeto text NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (emisor, sujeto)
);
CREATE TABLE sesiones (
  id uuid NOT NULL DEFAULT uuidv7(),
  usuario_id uuid NOT NULL,
  empresa_id uuid,
  token_hash text NOT NULL,
  expira_en timestamptz NOT NULL,
  ip inet,
  agente text,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (token_hash)
);
CREATE TABLE roles (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  nombre text NOT NULL,
  es_sistema boolean NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, nombre)
);
CREATE TABLE permisos (
  codigo text NOT NULL,
  descripcion text NOT NULL,
  grupo text NOT NULL,
  PRIMARY KEY (codigo)
);
CREATE TABLE rol_permisos (
  empresa_id uuid NOT NULL,
  rol_id uuid NOT NULL,
  permiso_codigo text NOT NULL,
  PRIMARY KEY (empresa_id, rol_id, permiso_codigo)
);
CREATE TABLE membresias (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  usuario_id uuid NOT NULL,
  rol_id uuid NOT NULL,
  estado text NOT NULL CHECK (estado IN ('activa', 'suspendida')),
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, usuario_id),
  UNIQUE (usuario_id, empresa_id)
);
CREATE TABLE invitaciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  email text NOT NULL,
  nombre text NOT NULL,
  rol_id uuid NOT NULL,
  token_hash text NOT NULL,
  invitado_por uuid NOT NULL,
  expira_en timestamptz NOT NULL,
  aceptada_en timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (token_hash)
);
CREATE TABLE marcas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  nombre text NOT NULL,
  nombre_corto text NOT NULL,
  color text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('activa', 'archivada')),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, nombre)
);
CREATE TABLE membresia_marcas (
  empresa_id uuid NOT NULL,
  membresia_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  PRIMARY KEY (empresa_id, membresia_id, marca_id)
);
CREATE TABLE integraciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  proveedor text NOT NULL CHECK (proveedor IN ('meta', 'tiktok', 'cobro_directo')),
  tipo_token text CHECK (tipo_token IN ('bisu', 'usuario', 'tiktok_usuario')),
  id_externo text NOT NULL,
  secreto_ref text,
  marca_id uuid,
  datos jsonb,
  medios text[],
  conectada_por uuid NOT NULL,
  estado text NOT NULL CHECK (estado IN ('activa', 'por_renovar', 'vencida', 'revocada')),
  expira_en timestamptz,
  verificada_en timestamptz,
  conectada_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, proveedor, id_externo)
);
CREATE TABLE cuentas_anuncios (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  integracion_id uuid,
  plataforma text NOT NULL CHECK (plataforma IN ('meta', 'tiktok')),
  nombre text NOT NULL,
  id_externo text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('conectada', 'desconectada')),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (plataforma, id_externo)
);
CREATE TABLE canales (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid,
  plataforma text NOT NULL CHECK (plataforma IN ('facebook', 'instagram', 'tiktok', 'whatsapp')),
  nombre text NOT NULL,
  id_externo text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('conectado', 'desconectado')),
  requiere_autorizacion boolean NOT NULL,
  integracion_id uuid,
  cuenta_anuncios_id uuid,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (plataforma, id_externo)
);
CREATE TABLE lineas_whatsapp (
  empresa_id uuid NOT NULL,
  canal_id uuid NOT NULL,
  telefono_e164 text NOT NULL,
  responsable_id uuid,
  PRIMARY KEY (empresa_id, canal_id),
  UNIQUE (telefono_e164)
);
CREATE TABLE linea_usos (
  empresa_id uuid NOT NULL,
  canal_id uuid NOT NULL,
  uso text NOT NULL,
  PRIMARY KEY (empresa_id, canal_id, uso)
);
CREATE TABLE contactos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  nombre text,
  tipo_documento text CHECK (tipo_documento IN ('dni', 'ce', 'ruc', 'pasaporte')),
  numero_documento text,
  version integer NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  actualizado_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, tipo_documento, numero_documento)
);
CREATE TABLE contacto_identidades (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  tipo text NOT NULL CHECK (tipo IN ('telefono', 'whatsapp_id', 'email')),
  valor text NOT NULL,
  es_principal boolean NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, tipo, valor)
);
CREATE TABLE consentimientos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  finalidad text NOT NULL CHECK (finalidad IN ('promociones', 'recordatorios', 'reclutamiento')),
  canal text NOT NULL CHECK (canal IN ('whatsapp', 'email', 'llamada')),
  otorgado boolean NOT NULL,
  fuente text NOT NULL,
  version_texto text,
  texto text,
  ip inet,
  registrado_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE leads (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  campana_id uuid,
  publicacion_id uuid,
  canal_id uuid,
  origen text NOT NULL CHECK (origen IN ('landing', 'formulario_meta', 'clic_whatsapp', 'whatsapp', 'importacion')),
  id_externo text,
  datos_originales jsonb,
  marca_id uuid,
  calificado boolean,
  puntaje integer,
  recibido_en timestamptz NOT NULL,
  completado_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, origen, id_externo),
  UNIQUE (empresa_id, contacto_id, id)
);
CREATE TABLE lead_respuestas (
  empresa_id uuid NOT NULL,
  lead_id uuid NOT NULL,
  pregunta_id uuid NOT NULL,
  respuesta text NOT NULL,
  PRIMARY KEY (empresa_id, lead_id, pregunta_id)
);
CREATE TABLE oportunidades (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  producto_id uuid,
  lead_id uuid,
  asesor_id uuid,
  etapa text NOT NULL CHECK (etapa IN ('nuevo', 'contactado', 'inscrito', 'asistio', 'cliente', 'perdido')),
  motivo_perdida text,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, contacto_id, id)
);
CREATE TABLE oportunidad_etapas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  oportunidad_id uuid NOT NULL,
  etapa text NOT NULL CHECK (etapa IN ('nuevo', 'contactado', 'inscrito', 'asistio', 'cliente', 'perdido')),
  cambiado_por uuid,
  cambiado_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE tareas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  oportunidad_id uuid NOT NULL,
  responsable_id uuid,
  canal text NOT NULL CHECK (canal IN ('whatsapp', 'llamada', 'correo')),
  paso_cadencia smallint,
  texto text NOT NULL,
  vence_en timestamptz NOT NULL,
  hecha_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE interacciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  autor_id uuid NOT NULL,
  tipo text NOT NULL CHECK (tipo IN ('llamada', 'nota', 'correo')),
  texto text NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE productos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  responsable_id uuid,
  nombre text NOT NULL,
  tipo text NOT NULL CHECK (tipo IN ('evento', 'curso', 'servicio', 'contenido_digital')),
  precio numeric(12,2) NOT NULL CHECK (precio >= 0),
  moneda char(3) NOT NULL,
  estado text NOT NULL CHECK (estado IN ('borrador', 'a_la_venta', 'cerrado')),
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, marca_id, id)
);
CREATE TABLE eventos (
  empresa_id uuid NOT NULL,
  producto_id uuid NOT NULL,
  dirige text,
  porcentaje_separacion smallint NOT NULL,
  enlace_grupo text,
  PRIMARY KEY (empresa_id, producto_id)
);
CREATE TABLE fechas_evento (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  producto_id uuid NOT NULL,
  inicia_en timestamptz NOT NULL,
  termina_en timestamptz,
  modalidad text NOT NULL CHECK (modalidad IN ('presencial', 'virtual', 'mixta')),
  lugar text,
  enlace text,
  cupos integer CHECK (cupos >= 0),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE inscripciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  fecha_evento_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  lead_id uuid,
  pedido_item_id uuid,
  codigo text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('registrada', 'confirmada', 'cancelada')),
  acompanantes smallint NOT NULL CHECK (acompanantes >= 0),
  limite_pago timestamptz,
  registrada_en timestamptz NOT NULL,
  llegada_en timestamptz,
  en_grupo_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (codigo),
  UNIQUE (empresa_id, fecha_evento_id, contacto_id),
  UNIQUE (empresa_id, pedido_item_id)
);
CREATE TABLE lista_espera (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  fecha_evento_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  desde timestamptz NOT NULL,
  ofrecido_en timestamptz,
  ofrecido_hasta timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, fecha_evento_id, contacto_id)
);
CREATE TABLE recordatorios (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  fecha_evento_id uuid NOT NULL,
  plantilla_id uuid NOT NULL,
  momento text NOT NULL,
  programado_para timestamptz NOT NULL,
  estado text NOT NULL CHECK (estado IN ('programado', 'enviado', 'cancelado')),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE recordatorio_envios (
  empresa_id uuid NOT NULL,
  recordatorio_id uuid NOT NULL,
  inscripcion_id uuid NOT NULL,
  mensaje_id uuid,
  PRIMARY KEY (empresa_id, recordatorio_id, inscripcion_id)
);
CREATE TABLE pedidos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  oportunidad_id uuid,
  estado text NOT NULL CHECK (estado IN ('abierto', 'confirmado', 'anulado')),
  moneda char(3) NOT NULL,
  creado_por uuid,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE pedido_items (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  pedido_id uuid NOT NULL,
  producto_id uuid NOT NULL,
  cantidad integer NOT NULL CHECK (cantidad >= 0),
  precio_unitario numeric(12,2) NOT NULL CHECK (precio_unitario >= 0),
  descuento numeric(12,2) NOT NULL CHECK (descuento >= 0),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, pedido_id, producto_id)
);
CREATE TABLE enlaces_pago (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  pedido_id uuid NOT NULL,
  monto numeric(12,2) NOT NULL CHECK (monto >= 0),
  url text NOT NULL,
  id_externo text,
  vence_en timestamptz,
  enviado_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE pagos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  pedido_id uuid NOT NULL,
  enlace_pago_id uuid,
  via text NOT NULL CHECK (via IN ('niubiz', 'hotmart', 'yape', 'transferencia')),
  monto numeric(12,2) NOT NULL CHECK (monto >= 0),
  estado text NOT NULL CHECK (estado IN ('por_revisar', 'aprobado', 'rechazado')),
  id_externo text,
  comprobante_id uuid,
  revisado_por uuid,
  revisado_en timestamptz,
  recibido_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, via, id_externo)
);
CREATE TABLE reembolsos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  pago_id uuid NOT NULL,
  monto numeric(12,2) NOT NULL CHECK (monto >= 0),
  motivo text NOT NULL,
  solicitado_por uuid NOT NULL,
  id_externo text,
  devuelto_en timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE campanas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  producto_id uuid NOT NULL,
  fecha_evento_id uuid,
  cuenta_anuncios_id uuid,
  nombre text NOT NULL,
  codigo text NOT NULL,
  frase text,
  id_externo text,
  estado text NOT NULL CHECK (estado IN ('borrador', 'publicada', 'terminada')),
  inicia_en date,
  termina_en date,
  creado_por uuid NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (codigo)
);
CREATE TABLE landings (
  empresa_id uuid NOT NULL,
  campana_id uuid NOT NULL,
  titular text NOT NULL,
  descripcion text NOT NULL,
  registro text NOT NULL CHECK (registro IN ('formulario', 'cuestionario')),
  publicada_en timestamptz,
  PRIMARY KEY (empresa_id, campana_id)
);
CREATE TABLE landing_pasos (
  empresa_id uuid NOT NULL,
  campana_id uuid NOT NULL,
  paso text NOT NULL CHECK (paso IN ('pagina', 'revision', 'medicion', 'enlace', 'aprobar', 'comprobar')),
  completado_por uuid NOT NULL,
  completado_en timestamptz NOT NULL,
  PRIMARY KEY (empresa_id, campana_id, paso)
);
CREATE TABLE formulario_preguntas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  campana_id uuid NOT NULL,
  orden smallint NOT NULL,
  pregunta text NOT NULL,
  tipo text NOT NULL CHECK (tipo IN ('texto', 'opcion', 'numero')),
  obligatoria boolean NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, campana_id, orden)
);
CREATE TABLE publicaciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  autor_id uuid NOT NULL,
  campana_id uuid,
  formato text NOT NULL CHECK (formato IN ('carrusel', 'imagen', 'flyer', 'leads', 'reel')),
  origen text NOT NULL CHECK (origen IN ('ia', 'subida')),
  proporcion text NOT NULL CHECK (proporcion IN ('retrato', 'cuadrada')),
  titulo text NOT NULL,
  texto text NOT NULL,
  destino text NOT NULL CHECK (destino IN ('ninguno', 'whatsapp', 'landing')),
  codigo text,
  estado text NOT NULL CHECK (estado IN ('borrador', 'por_aprobar', 'con_cambios', 'aprobada', 'descartada')),
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (codigo)
);
CREATE TABLE publicacion_laminas (
  empresa_id uuid NOT NULL,
  publicacion_id uuid NOT NULL,
  orden smallint NOT NULL,
  archivo_id uuid,
  titulo text,
  PRIMARY KEY (empresa_id, publicacion_id, orden)
);
CREATE TABLE publicacion_hashtags (
  empresa_id uuid NOT NULL,
  publicacion_id uuid NOT NULL,
  hashtag text NOT NULL,
  PRIMARY KEY (empresa_id, publicacion_id, hashtag)
);
CREATE TABLE publicacion_destinos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  publicacion_id uuid NOT NULL,
  canal_id uuid NOT NULL,
  ubicacion text NOT NULL CHECK (ubicacion IN ('feed', 'historia', 'reel')),
  estado text NOT NULL CHECK (estado IN ('programada', 'publicada', 'fallida')),
  programada_para timestamptz,
  publicada_en timestamptz,
  id_externo text,
  error text,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, publicacion_id, canal_id, ubicacion)
);
CREATE TABLE publicacion_revisiones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  publicacion_id uuid NOT NULL,
  revisor_id uuid NOT NULL,
  decision text NOT NULL CHECK (decision IN ('aprobada', 'devuelta')),
  nota text,
  enviada_en timestamptz NOT NULL,
  decidida_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE destino_metricas (
  empresa_id uuid NOT NULL,
  destino_id uuid NOT NULL,
  medido_el date NOT NULL,
  alcance integer NOT NULL,
  visualizaciones integer NOT NULL,
  interacciones integer NOT NULL,
  clics integer NOT NULL,
  PRIMARY KEY (empresa_id, destino_id, medido_el)
);
CREATE TABLE aprobacion_formatos (
  empresa_id uuid NOT NULL,
  formato text NOT NULL CHECK (formato IN ('carrusel', 'imagen', 'flyer', 'leads', 'reel')),
  PRIMARY KEY (empresa_id, formato)
);
CREATE TABLE metas_publicacion (
  empresa_id uuid NOT NULL,
  canal_id uuid NOT NULL,
  mes date NOT NULL,
  meta smallint NOT NULL,
  piloto_activo boolean NOT NULL,
  PRIMARY KEY (empresa_id, canal_id, mes)
);
CREATE TABLE recursos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid,
  tipo text NOT NULL CHECK (tipo IN ('foto', 'logo', 'texto')),
  nombre text NOT NULL,
  archivo_id uuid,
  texto text,
  tiene_permiso boolean NOT NULL,
  permiso_vence_el date,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE conversaciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  contacto_id uuid NOT NULL,
  canal_id uuid NOT NULL,
  tema text NOT NULL CHECK (tema IN ('cliente', 'contratacion')),
  estado text NOT NULL CHECK (estado IN ('esperando', 'equipo', 'cerrada')),
  asesor_id uuid,
  motivo_cierre text CHECK (motivo_cierre IN ('inscrito', 'no_interesa', 'no_responde')),
  leida_hasta timestamptz,
  ultimo_mensaje_contacto_en timestamptz,
  iniciada_en timestamptz NOT NULL,
  cerrada_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE mensajes (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  conversacion_id uuid NOT NULL,
  autor_tipo text NOT NULL CHECK (autor_tipo IN ('contacto', 'equipo', 'sistema')),
  autor_id uuid,
  desde text CHECK (desde IN ('app', 'crm')),
  plantilla_id uuid,
  tipo text NOT NULL CHECK (tipo IN ('texto', 'imagen', 'audio', 'video', 'documento', 'plantilla')),
  contenido text,
  id_externo text,
  estado_entrega text CHECK (estado_entrega IN ('enviado', 'entregado', 'leido', 'fallido')),
  enviado_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, id_externo)
);
CREATE TABLE mensaje_archivos (
  empresa_id uuid NOT NULL,
  mensaje_id uuid NOT NULL,
  archivo_id uuid NOT NULL,
  PRIMARY KEY (empresa_id, mensaje_id, archivo_id)
);
CREATE TABLE conversacion_pases (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  conversacion_id uuid NOT NULL,
  de_id uuid,
  a_id uuid,
  destino text NOT NULL CHECK (destino IN ('persona', 'cola')),
  motivo text NOT NULL,
  resumen text,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE calificaciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  conversacion_id uuid NOT NULL,
  temperatura text NOT NULL CHECK (temperatura IN ('caliente', 'tibio', 'frio')),
  razon text NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE plantillas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  canal_id uuid NOT NULL,
  nombre text NOT NULL,
  idioma text NOT NULL,
  categoria text NOT NULL CHECK (categoria IN ('utilidad', 'marketing', 'autenticacion')),
  cuerpo text NOT NULL,
  estado_meta text NOT NULL CHECK (estado_meta IN ('pendiente', 'aprobada', 'rechazada')),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, canal_id, nombre, idioma)
);
CREATE TABLE respuestas_rapidas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid,
  titulo text NOT NULL,
  texto text NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE bot_voces (
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  asistente text NOT NULL,
  voz text NOT NULL,
  instrucciones text NOT NULL,
  PRIMARY KEY (empresa_id, marca_id)
);
CREATE TABLE bot_textos_fijos (
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  clave text NOT NULL CHECK (clave IN ('persona', 'equipo', 'sin_dato', 'archivo', 'no_puede')),
  texto text NOT NULL,
  PRIMARY KEY (empresa_id, marca_id, clave)
);
CREATE TABLE flujo_versiones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  campana_id uuid NOT NULL,
  version integer NOT NULL,
  definicion jsonb NOT NULL,
  creado_por uuid NOT NULL,
  publicada_en timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, campana_id, version)
);
CREATE TABLE flujo_ejecuciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  conversacion_id uuid NOT NULL,
  flujo_version_id uuid NOT NULL,
  nodo_actual text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('activa', 'esperando', 'terminada')),
  proximo_paso_en timestamptz,
  iniciada_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE preguntas_frecuentes (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  pregunta text NOT NULL,
  respuesta text NOT NULL,
  activa boolean NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE documentos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid,
  titulo text NOT NULL,
  archivo_id uuid,
  estado text NOT NULL CHECK (estado IN ('procesando', 'listo', 'fallido')),
  creado_por uuid NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE documento_roles (
  empresa_id uuid NOT NULL,
  documento_id uuid NOT NULL,
  rol_id uuid NOT NULL,
  PRIMARY KEY (empresa_id, documento_id, rol_id)
);
CREATE TABLE documento_fragmentos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  documento_id uuid NOT NULL,
  orden integer NOT NULL,
  texto text NOT NULL,
  modelo text NOT NULL,
  embedding vector NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, documento_id, modelo, orden)
);
CREATE TABLE conexiones_ia (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  nombre text NOT NULL,
  proveedor text NOT NULL CHECK (proveedor IN ('openai', 'deepseek')),
  metodo text NOT NULL CHECK (metodo IN ('siwc', 'codex', 'clave_api')),
  titular_id uuid,
  cuenta text,
  secreto_ref text,
  estado text NOT NULL CHECK (estado IN ('por_vincular', 'activa', 'sin_cupo', 'vencida', 'revocada')),
  cupo_vuelve_en timestamptz,
  vinculada_en timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, nombre),
  UNIQUE (empresa_id, id, proveedor, metodo)
);
CREATE TABLE ia_rutas (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  tarea text NOT NULL CHECK (tarea IN ('texto', 'imagen', 'analisis', 'embeddings')),
  marca_id uuid,
  orden smallint NOT NULL,
  conexion_id uuid NOT NULL,
  proveedor text NOT NULL CHECK (proveedor IN ('openai', 'deepseek')),
  metodo text NOT NULL CHECK (metodo IN ('siwc', 'codex', 'clave_api')),
  modelo text NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE ia_trabajos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  tarea text NOT NULL CHECK (tarea IN ('texto', 'imagen', 'analisis')),
  publicacion_id uuid,
  lamina_orden smallint,
  conexion_id uuid,
  solicitado_por uuid,
  estado text NOT NULL CHECK (estado IN ('en_cola', 'en_curso', 'espera_cupo', 'terminado', 'fallido', 'cancelado')),
  entrada jsonb NOT NULL,
  resultado jsonb,
  intentos smallint NOT NULL,
  siguiente_intento_en timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  terminado_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE ia_ejecuciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  trabajo_id uuid,
  conexion_id uuid NOT NULL,
  solicitado_por uuid,
  agente text NOT NULL,
  modelo text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('en_curso', 'terminada', 'fallida', 'cancelada')),
  tokens_entrada integer NOT NULL,
  tokens_salida integer NOT NULL,
  costo_usd numeric(12,6),
  motivo_fallo text CHECK (motivo_fallo IN ('sin_sesion', 'sesion_vencida', 'limite_plan', 'modelo_no_disponible', 'tiempo', 'otro')),
  iniciada_en timestamptz NOT NULL,
  terminada_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE ia_llamadas (
  empresa_id uuid NOT NULL,
  ejecucion_id uuid NOT NULL,
  orden integer NOT NULL,
  herramienta text NOT NULL,
  autorizada boolean NOT NULL,
  aprobada_por uuid,
  resultado text NOT NULL CHECK (resultado IN ('ok', 'error', 'denegada')),
  PRIMARY KEY (empresa_id, ejecucion_id, orden)
);
CREATE TABLE materiales (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  ruta text NOT NULL,
  huella text NOT NULL,
  duracion_ms integer NOT NULL,
  con_permiso_uso boolean NOT NULL,
  permiso_vence_en timestamptz,
  registrado_por uuid NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, huella),
  UNIQUE (empresa_id, marca_id, id)
);
CREATE TABLE transcripciones (
  empresa_id uuid NOT NULL,
  material_id uuid NOT NULL,
  palabras jsonb NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (empresa_id, material_id)
);
CREATE TABLE perfiles_marca (
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  publico text NOT NULL,
  voz text NOT NULL,
  paleta text NOT NULL,
  tipografia text NOT NULL,
  ofertas text NOT NULL,
  referencias text NOT NULL,
  version integer NOT NULL,
  actualizado_por uuid,
  actualizado_en timestamptz NOT NULL,
  PRIMARY KEY (empresa_id, marca_id)
);
CREATE TABLE producciones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  solicitante_id uuid NOT NULL,
  modo text NOT NULL CHECK (modo IN ('automatico', 'reels', 'meta_ads', 'tiktok', 'trailer', 'testimonio')),
  formato text NOT NULL CHECK (formato IN ('vertical', 'retrato', 'cuadrado', 'horizontal')),
  orden text NOT NULL,
  duracion_ms integer NOT NULL,
  presupuesto_tokens bigint,
  clave text NOT NULL,
  estado text NOT NULL CHECK (estado IN ('pendiente', 'procesando', 'revision', 'lista', 'fallida', 'cancelada')),
  etapa text NOT NULL CHECK (etapa IN ('transcribir', 'planear', 'montar', 'controlar', 'revision')),
  intento smallint NOT NULL,
  correcciones smallint NOT NULL,
  pasos smallint NOT NULL,
  reintentos smallint NOT NULL,
  tokens bigint NOT NULL,
  nota text,
  motivo_fallo text,
  skill_clave text,
  skill_version text,
  ruta_video text,
  version integer NOT NULL,
  arriendo_hasta timestamptz,
  espera_hasta timestamptz,
  iniciado_en timestamptz,
  creado_en timestamptz NOT NULL DEFAULT now(),
  actualizado_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, marca_id, id),
  UNIQUE (empresa_id, solicitante_id, clave)
);
CREATE TABLE produccion_materiales (
  empresa_id uuid NOT NULL,
  marca_id uuid NOT NULL,
  produccion_id uuid NOT NULL,
  material_id uuid NOT NULL,
  orden smallint NOT NULL,
  PRIMARY KEY (empresa_id, produccion_id, material_id)
);
CREATE TABLE produccion_planes (
  empresa_id uuid NOT NULL,
  produccion_id uuid NOT NULL,
  numero smallint NOT NULL,
  titulo text NOT NULL,
  cortes jsonb NOT NULL,
  con_subtitulos boolean NOT NULL,
  resultado text NOT NULL CHECK (resultado IN ('plan_invalido', 'plan_aprobado', 'control_fallido', 'control_ok')),
  problemas jsonb NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (empresa_id, produccion_id, numero)
);
CREATE TABLE produccion_revisiones (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  produccion_id uuid NOT NULL,
  revisor_id uuid NOT NULL,
  decision text NOT NULL CHECK (decision IN ('aprobada', 'devuelta')),
  nota text,
  decidida_en timestamptz NOT NULL,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE archivos (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  ruta text NOT NULL,
  tipo_mime text NOT NULL,
  bytes bigint NOT NULL,
  huella text NOT NULL,
  subido_por uuid,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id),
  UNIQUE (empresa_id, huella)
);
CREATE TABLE webhooks_recibidos (
  id uuid NOT NULL DEFAULT uuidv7(),
  proveedor text NOT NULL,
  id_externo text NOT NULL,
  empresa_id uuid,
  contenido jsonb NOT NULL,
  recibido_en timestamptz NOT NULL,
  procesado_en timestamptz,
  error text,
  PRIMARY KEY (id),
  UNIQUE (proveedor, id_externo)
);
CREATE TABLE eventos_salida (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  tipo text NOT NULL,
  entidad_id uuid NOT NULL,
  contenido jsonb NOT NULL,
  creado_en timestamptz NOT NULL DEFAULT now(),
  enviado_en timestamptz,
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
CREATE TABLE auditoria (
  id uuid NOT NULL DEFAULT uuidv7(),
  empresa_id uuid NOT NULL,
  actor_tipo text NOT NULL CHECK (actor_tipo IN ('equipo', 'ia', 'sistema')),
  membresia_id uuid,
  accion text NOT NULL,
  entidad text NOT NULL,
  entidad_id uuid,
  cambios jsonb,
  creado_en timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (id),
  UNIQUE (empresa_id, id)
);
ALTER TABLE identidades ADD FOREIGN KEY (usuario_id) REFERENCES usuarios (id);
ALTER TABLE sesiones ADD FOREIGN KEY (usuario_id) REFERENCES usuarios (id);
ALTER TABLE sesiones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE sesiones ADD FOREIGN KEY (usuario_id, empresa_id) REFERENCES membresias (usuario_id, empresa_id);
ALTER TABLE roles ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE rol_permisos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE rol_permisos ADD FOREIGN KEY (empresa_id, rol_id) REFERENCES roles (empresa_id, id);
ALTER TABLE rol_permisos ADD FOREIGN KEY (permiso_codigo) REFERENCES permisos (codigo);
ALTER TABLE membresias ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE membresias ADD FOREIGN KEY (usuario_id) REFERENCES usuarios (id);
ALTER TABLE membresias ADD FOREIGN KEY (empresa_id, rol_id) REFERENCES roles (empresa_id, id);
ALTER TABLE invitaciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE invitaciones ADD FOREIGN KEY (empresa_id, rol_id) REFERENCES roles (empresa_id, id);
ALTER TABLE invitaciones ADD FOREIGN KEY (empresa_id, invitado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE marcas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE membresia_marcas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE membresia_marcas ADD FOREIGN KEY (empresa_id, membresia_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE membresia_marcas ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE integraciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE integraciones ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE integraciones ADD FOREIGN KEY (empresa_id, conectada_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE cuentas_anuncios ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE cuentas_anuncios ADD FOREIGN KEY (empresa_id, integracion_id) REFERENCES integraciones (empresa_id, id);
ALTER TABLE canales ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE canales ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE canales ADD FOREIGN KEY (empresa_id, integracion_id) REFERENCES integraciones (empresa_id, id);
ALTER TABLE canales ADD FOREIGN KEY (empresa_id, cuenta_anuncios_id) REFERENCES cuentas_anuncios (empresa_id, id);
ALTER TABLE lineas_whatsapp ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE lineas_whatsapp ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);
ALTER TABLE lineas_whatsapp ADD FOREIGN KEY (empresa_id, responsable_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE linea_usos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE linea_usos ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES lineas_whatsapp (empresa_id, canal_id);
ALTER TABLE contactos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE contacto_identidades ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE contacto_identidades ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE consentimientos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE consentimientos ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE leads ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE leads ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE leads ADD FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas (empresa_id, id);
ALTER TABLE leads ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);
ALTER TABLE leads ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);
ALTER TABLE leads ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE lead_respuestas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE lead_respuestas ADD FOREIGN KEY (empresa_id, lead_id) REFERENCES leads (empresa_id, id);
ALTER TABLE lead_respuestas ADD FOREIGN KEY (empresa_id, pregunta_id) REFERENCES formulario_preguntas (empresa_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, producto_id) REFERENCES productos (empresa_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, lead_id) REFERENCES leads (empresa_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, asesor_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, marca_id, producto_id) REFERENCES productos (empresa_id, marca_id, id);
ALTER TABLE oportunidades ADD FOREIGN KEY (empresa_id, contacto_id, lead_id) REFERENCES leads (empresa_id, contacto_id, id);
ALTER TABLE oportunidad_etapas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE oportunidad_etapas ADD FOREIGN KEY (empresa_id, oportunidad_id) REFERENCES oportunidades (empresa_id, id);
ALTER TABLE oportunidad_etapas ADD FOREIGN KEY (empresa_id, cambiado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE tareas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE tareas ADD FOREIGN KEY (empresa_id, oportunidad_id) REFERENCES oportunidades (empresa_id, id);
ALTER TABLE tareas ADD FOREIGN KEY (empresa_id, responsable_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE interacciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE interacciones ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE interacciones ADD FOREIGN KEY (empresa_id, autor_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE productos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE productos ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE productos ADD FOREIGN KEY (empresa_id, responsable_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE eventos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE eventos ADD FOREIGN KEY (empresa_id, producto_id) REFERENCES productos (empresa_id, id);
ALTER TABLE fechas_evento ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE fechas_evento ADD FOREIGN KEY (empresa_id, producto_id) REFERENCES eventos (empresa_id, producto_id);
ALTER TABLE inscripciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE inscripciones ADD FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES fechas_evento (empresa_id, id);
ALTER TABLE inscripciones ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE inscripciones ADD FOREIGN KEY (empresa_id, lead_id) REFERENCES leads (empresa_id, id);
ALTER TABLE inscripciones ADD FOREIGN KEY (empresa_id, pedido_item_id) REFERENCES pedido_items (empresa_id, id);
ALTER TABLE inscripciones ADD FOREIGN KEY (empresa_id, contacto_id, lead_id) REFERENCES leads (empresa_id, contacto_id, id);
ALTER TABLE lista_espera ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE lista_espera ADD FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES fechas_evento (empresa_id, id);
ALTER TABLE lista_espera ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE recordatorios ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE recordatorios ADD FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES fechas_evento (empresa_id, id);
ALTER TABLE recordatorios ADD FOREIGN KEY (empresa_id, plantilla_id) REFERENCES plantillas (empresa_id, id);
ALTER TABLE recordatorio_envios ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE recordatorio_envios ADD FOREIGN KEY (empresa_id, recordatorio_id) REFERENCES recordatorios (empresa_id, id);
ALTER TABLE recordatorio_envios ADD FOREIGN KEY (empresa_id, inscripcion_id) REFERENCES inscripciones (empresa_id, id);
ALTER TABLE recordatorio_envios ADD FOREIGN KEY (empresa_id, mensaje_id) REFERENCES mensajes (empresa_id, id);
ALTER TABLE pedidos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE pedidos ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE pedidos ADD FOREIGN KEY (empresa_id, oportunidad_id) REFERENCES oportunidades (empresa_id, id);
ALTER TABLE pedidos ADD FOREIGN KEY (empresa_id, creado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE pedidos ADD FOREIGN KEY (empresa_id, contacto_id, oportunidad_id) REFERENCES oportunidades (empresa_id, contacto_id, id);
ALTER TABLE pedido_items ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE pedido_items ADD FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos (empresa_id, id);
ALTER TABLE pedido_items ADD FOREIGN KEY (empresa_id, producto_id) REFERENCES productos (empresa_id, id);
ALTER TABLE enlaces_pago ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE enlaces_pago ADD FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos (empresa_id, id);
ALTER TABLE pagos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE pagos ADD FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos (empresa_id, id);
ALTER TABLE pagos ADD FOREIGN KEY (empresa_id, enlace_pago_id) REFERENCES enlaces_pago (empresa_id, id);
ALTER TABLE pagos ADD FOREIGN KEY (empresa_id, comprobante_id) REFERENCES archivos (empresa_id, id);
ALTER TABLE pagos ADD FOREIGN KEY (empresa_id, revisado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE reembolsos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE reembolsos ADD FOREIGN KEY (empresa_id, pago_id) REFERENCES pagos (empresa_id, id);
ALTER TABLE reembolsos ADD FOREIGN KEY (empresa_id, solicitado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE campanas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE campanas ADD FOREIGN KEY (empresa_id, producto_id) REFERENCES productos (empresa_id, id);
ALTER TABLE campanas ADD FOREIGN KEY (empresa_id, fecha_evento_id) REFERENCES fechas_evento (empresa_id, id);
ALTER TABLE campanas ADD FOREIGN KEY (empresa_id, cuenta_anuncios_id) REFERENCES cuentas_anuncios (empresa_id, id);
ALTER TABLE campanas ADD FOREIGN KEY (empresa_id, creado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE landings ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE landings ADD FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas (empresa_id, id);
ALTER TABLE landing_pasos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE landing_pasos ADD FOREIGN KEY (empresa_id, campana_id) REFERENCES landings (empresa_id, campana_id);
ALTER TABLE landing_pasos ADD FOREIGN KEY (empresa_id, completado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE formulario_preguntas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE formulario_preguntas ADD FOREIGN KEY (empresa_id, campana_id) REFERENCES landings (empresa_id, campana_id);
ALTER TABLE publicaciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE publicaciones ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE publicaciones ADD FOREIGN KEY (empresa_id, autor_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE publicaciones ADD FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas (empresa_id, id);
ALTER TABLE publicacion_laminas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE publicacion_laminas ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);
ALTER TABLE publicacion_laminas ADD FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos (empresa_id, id);
ALTER TABLE publicacion_hashtags ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE publicacion_hashtags ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);
ALTER TABLE publicacion_destinos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE publicacion_destinos ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);
ALTER TABLE publicacion_destinos ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);
ALTER TABLE publicacion_revisiones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE publicacion_revisiones ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);
ALTER TABLE publicacion_revisiones ADD FOREIGN KEY (empresa_id, revisor_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE destino_metricas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE destino_metricas ADD FOREIGN KEY (empresa_id, destino_id) REFERENCES publicacion_destinos (empresa_id, id);
ALTER TABLE aprobacion_formatos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE metas_publicacion ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE metas_publicacion ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);
ALTER TABLE recursos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE recursos ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE recursos ADD FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos (empresa_id, id);
ALTER TABLE conversaciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE conversaciones ADD FOREIGN KEY (empresa_id, contacto_id) REFERENCES contactos (empresa_id, id);
ALTER TABLE conversaciones ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);
ALTER TABLE conversaciones ADD FOREIGN KEY (empresa_id, asesor_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE mensajes ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE mensajes ADD FOREIGN KEY (empresa_id, conversacion_id) REFERENCES conversaciones (empresa_id, id);
ALTER TABLE mensajes ADD FOREIGN KEY (empresa_id, autor_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE mensajes ADD FOREIGN KEY (empresa_id, plantilla_id) REFERENCES plantillas (empresa_id, id);
ALTER TABLE mensaje_archivos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE mensaje_archivos ADD FOREIGN KEY (empresa_id, mensaje_id) REFERENCES mensajes (empresa_id, id);
ALTER TABLE mensaje_archivos ADD FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos (empresa_id, id);
ALTER TABLE conversacion_pases ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE conversacion_pases ADD FOREIGN KEY (empresa_id, conversacion_id) REFERENCES conversaciones (empresa_id, id);
ALTER TABLE conversacion_pases ADD FOREIGN KEY (empresa_id, de_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE conversacion_pases ADD FOREIGN KEY (empresa_id, a_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE calificaciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE calificaciones ADD FOREIGN KEY (empresa_id, conversacion_id) REFERENCES conversaciones (empresa_id, id);
ALTER TABLE plantillas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE plantillas ADD FOREIGN KEY (empresa_id, canal_id) REFERENCES canales (empresa_id, id);
ALTER TABLE respuestas_rapidas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE respuestas_rapidas ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE bot_voces ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE bot_voces ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE bot_textos_fijos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE bot_textos_fijos ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES bot_voces (empresa_id, marca_id);
ALTER TABLE flujo_versiones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE flujo_versiones ADD FOREIGN KEY (empresa_id, campana_id) REFERENCES campanas (empresa_id, id);
ALTER TABLE flujo_versiones ADD FOREIGN KEY (empresa_id, creado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE flujo_ejecuciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE flujo_ejecuciones ADD FOREIGN KEY (empresa_id, conversacion_id) REFERENCES conversaciones (empresa_id, id);
ALTER TABLE flujo_ejecuciones ADD FOREIGN KEY (empresa_id, flujo_version_id) REFERENCES flujo_versiones (empresa_id, id);
ALTER TABLE preguntas_frecuentes ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE preguntas_frecuentes ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE documentos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE documentos ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE documentos ADD FOREIGN KEY (empresa_id, archivo_id) REFERENCES archivos (empresa_id, id);
ALTER TABLE documentos ADD FOREIGN KEY (empresa_id, creado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE documento_roles ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE documento_roles ADD FOREIGN KEY (empresa_id, documento_id) REFERENCES documentos (empresa_id, id);
ALTER TABLE documento_roles ADD FOREIGN KEY (empresa_id, rol_id) REFERENCES roles (empresa_id, id);
ALTER TABLE documento_fragmentos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE documento_fragmentos ADD FOREIGN KEY (empresa_id, documento_id) REFERENCES documentos (empresa_id, id);
ALTER TABLE conexiones_ia ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE conexiones_ia ADD FOREIGN KEY (empresa_id, titular_id) REFERENCES membresias (empresa_id, id);
ALTER TABLE ia_rutas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE ia_rutas ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE ia_rutas ADD FOREIGN KEY (empresa_id, conexion_id) REFERENCES conexiones_ia (empresa_id, id);
ALTER TABLE ia_rutas ADD FOREIGN KEY (empresa_id, conexion_id, proveedor, metodo) REFERENCES conexiones_ia (empresa_id, id, proveedor, metodo);
ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id, publicacion_id) REFERENCES publicaciones (empresa_id, id);
ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id, conexion_id) REFERENCES conexiones_ia (empresa_id, id);
ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id, solicitado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE ia_trabajos ADD FOREIGN KEY (empresa_id, publicacion_id, lamina_orden) REFERENCES publicacion_laminas (empresa_id, publicacion_id, orden);
ALTER TABLE ia_ejecuciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE ia_ejecuciones ADD FOREIGN KEY (empresa_id, trabajo_id) REFERENCES ia_trabajos (empresa_id, id);
ALTER TABLE ia_ejecuciones ADD FOREIGN KEY (empresa_id, conexion_id) REFERENCES conexiones_ia (empresa_id, id);
ALTER TABLE ia_ejecuciones ADD FOREIGN KEY (empresa_id, solicitado_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE ia_llamadas ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE ia_llamadas ADD FOREIGN KEY (empresa_id, ejecucion_id) REFERENCES ia_ejecuciones (empresa_id, id);
ALTER TABLE ia_llamadas ADD FOREIGN KEY (empresa_id, aprobada_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE materiales ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE materiales ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE materiales ADD FOREIGN KEY (registrado_por) REFERENCES usuarios (id);
ALTER TABLE transcripciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE transcripciones ADD FOREIGN KEY (empresa_id, material_id) REFERENCES materiales (empresa_id, id);
ALTER TABLE perfiles_marca ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE perfiles_marca ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE perfiles_marca ADD FOREIGN KEY (actualizado_por) REFERENCES usuarios (id);
ALTER TABLE producciones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE producciones ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE producciones ADD FOREIGN KEY (solicitante_id) REFERENCES usuarios (id);
ALTER TABLE produccion_materiales ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE produccion_materiales ADD FOREIGN KEY (empresa_id, marca_id) REFERENCES marcas (empresa_id, id);
ALTER TABLE produccion_materiales ADD FOREIGN KEY (empresa_id, produccion_id) REFERENCES producciones (empresa_id, id);
ALTER TABLE produccion_materiales ADD FOREIGN KEY (empresa_id, material_id) REFERENCES materiales (empresa_id, id);
ALTER TABLE produccion_materiales ADD FOREIGN KEY (empresa_id, marca_id, produccion_id) REFERENCES producciones (empresa_id, marca_id, id);
ALTER TABLE produccion_materiales ADD FOREIGN KEY (empresa_id, marca_id, material_id) REFERENCES materiales (empresa_id, marca_id, id);
ALTER TABLE produccion_planes ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE produccion_planes ADD FOREIGN KEY (empresa_id, produccion_id) REFERENCES producciones (empresa_id, id);
ALTER TABLE produccion_revisiones ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE produccion_revisiones ADD FOREIGN KEY (empresa_id, produccion_id) REFERENCES producciones (empresa_id, id);
ALTER TABLE produccion_revisiones ADD FOREIGN KEY (revisor_id) REFERENCES usuarios (id);
ALTER TABLE archivos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE archivos ADD FOREIGN KEY (empresa_id, subido_por) REFERENCES membresias (empresa_id, id);
ALTER TABLE webhooks_recibidos ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE eventos_salida ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE auditoria ADD FOREIGN KEY (empresa_id) REFERENCES empresas (id);
ALTER TABLE auditoria ADD FOREIGN KEY (empresa_id, membresia_id) REFERENCES membresias (empresa_id, id);
-- Como mucho un chat abierto por contacto y canal, y una identidad principal por tipo.
CREATE UNIQUE INDEX ON conversaciones (empresa_id, contacto_id, canal_id) WHERE estado <> 'cerrada';
CREATE UNIQUE INDEX ON contacto_identidades (empresa_id, contacto_id, tipo) WHERE es_principal;
CREATE INDEX ON mensajes (empresa_id, conversacion_id, enviado_en);
-- Los vectores, con clave; una ruta por tarea, marca y orden; un trabajo en curso por conexión.
ALTER TABLE ia_rutas ADD CHECK (tarea <> 'embeddings' OR metodo = 'clave_api');
ALTER TABLE conexiones_ia ADD CHECK (metodo = 'clave_api' OR proveedor = 'openai');
CREATE UNIQUE INDEX ON ia_rutas (empresa_id, tarea, marca_id, orden) NULLS NOT DISTINCT;
CREATE UNIQUE INDEX ON ia_trabajos (empresa_id, conexion_id) WHERE estado = 'en_curso';
-- El cobro directo (spec 029) no tiene token; los demás proveedores sí, y no llevan datos de cobro.
ALTER TABLE integraciones ADD CHECK (CASE WHEN proveedor = 'cobro_directo' THEN tipo_token IS NULL AND secreto_ref IS NULL ELSE tipo_token IS NOT NULL AND secreto_ref IS NOT NULL END);
ALTER TABLE integraciones ADD CHECK (CASE WHEN proveedor = 'cobro_directo' THEN datos IS NOT NULL AND medios IS NOT NULL AND medios <@ ARRAY['yape', 'transferencia'] ELSE datos IS NULL AND medios IS NULL AND marca_id IS NULL END);
-- Studios (spec 041): los topes de cada producción y lo que mira su trabajador.
ALTER TABLE materiales ADD CHECK (duracion_ms > 0);
ALTER TABLE producciones ADD CHECK (duracion_ms BETWEEN 5000 AND 600000);
ALTER TABLE producciones ADD CHECK (correcciones BETWEEN 0 AND 2 AND reintentos BETWEEN 0 AND 2);
ALTER TABLE producciones ADD CHECK (presupuesto_tokens > 0);
CREATE INDEX ON producciones (creado_en, id) WHERE estado IN ('pendiente', 'procesando');
CREATE INDEX ON identidades (usuario_id);
CREATE INDEX ON sesiones (usuario_id);
CREATE INDEX ON sesiones (empresa_id);
CREATE INDEX ON sesiones (usuario_id, empresa_id);
CREATE INDEX ON rol_permisos (permiso_codigo);
CREATE INDEX ON membresias (empresa_id, rol_id);
CREATE INDEX ON invitaciones (empresa_id, rol_id);
CREATE INDEX ON invitaciones (empresa_id, invitado_por);
CREATE INDEX ON membresia_marcas (empresa_id, marca_id);
CREATE INDEX ON integraciones (empresa_id, marca_id);
CREATE INDEX ON integraciones (empresa_id, conectada_por);
CREATE INDEX ON cuentas_anuncios (empresa_id, integracion_id);
CREATE INDEX ON canales (empresa_id, marca_id);
CREATE INDEX ON canales (empresa_id, integracion_id);
CREATE INDEX ON canales (empresa_id, cuenta_anuncios_id);
CREATE INDEX ON lineas_whatsapp (empresa_id, responsable_id);
CREATE INDEX ON contacto_identidades (empresa_id, contacto_id);
CREATE INDEX ON consentimientos (empresa_id, contacto_id);
CREATE INDEX ON leads (empresa_id, campana_id);
CREATE INDEX ON leads (empresa_id, publicacion_id);
CREATE INDEX ON leads (empresa_id, canal_id);
CREATE INDEX ON leads (empresa_id, marca_id);
CREATE INDEX ON lead_respuestas (empresa_id, pregunta_id);
CREATE INDEX ON oportunidades (empresa_id, marca_id);
CREATE INDEX ON oportunidades (empresa_id, producto_id);
CREATE INDEX ON oportunidades (empresa_id, lead_id);
CREATE INDEX ON oportunidades (empresa_id, asesor_id);
CREATE INDEX ON oportunidades (empresa_id, marca_id, producto_id);
CREATE INDEX ON oportunidades (empresa_id, contacto_id, lead_id);
CREATE INDEX ON oportunidad_etapas (empresa_id, oportunidad_id);
CREATE INDEX ON oportunidad_etapas (empresa_id, cambiado_por);
CREATE INDEX ON tareas (empresa_id, oportunidad_id);
CREATE INDEX ON tareas (empresa_id, responsable_id);
CREATE INDEX ON interacciones (empresa_id, contacto_id);
CREATE INDEX ON interacciones (empresa_id, autor_id);
CREATE INDEX ON productos (empresa_id, responsable_id);
CREATE INDEX ON fechas_evento (empresa_id, producto_id);
CREATE INDEX ON inscripciones (empresa_id, contacto_id);
CREATE INDEX ON inscripciones (empresa_id, lead_id);
CREATE INDEX ON inscripciones (empresa_id, contacto_id, lead_id);
CREATE INDEX ON lista_espera (empresa_id, contacto_id);
CREATE INDEX ON recordatorios (empresa_id, fecha_evento_id);
CREATE INDEX ON recordatorios (empresa_id, plantilla_id);
CREATE INDEX ON recordatorio_envios (empresa_id, inscripcion_id);
CREATE INDEX ON recordatorio_envios (empresa_id, mensaje_id);
CREATE INDEX ON pedidos (empresa_id, contacto_id);
CREATE INDEX ON pedidos (empresa_id, oportunidad_id);
CREATE INDEX ON pedidos (empresa_id, creado_por);
CREATE INDEX ON pedidos (empresa_id, contacto_id, oportunidad_id);
CREATE INDEX ON pedido_items (empresa_id, producto_id);
CREATE INDEX ON enlaces_pago (empresa_id, pedido_id);
CREATE INDEX ON pagos (empresa_id, pedido_id);
CREATE INDEX ON pagos (empresa_id, enlace_pago_id);
CREATE INDEX ON pagos (empresa_id, comprobante_id);
CREATE INDEX ON pagos (empresa_id, revisado_por);
CREATE INDEX ON reembolsos (empresa_id, pago_id);
CREATE INDEX ON reembolsos (empresa_id, solicitado_por);
CREATE INDEX ON campanas (empresa_id, producto_id);
CREATE INDEX ON campanas (empresa_id, fecha_evento_id);
CREATE INDEX ON campanas (empresa_id, cuenta_anuncios_id);
CREATE INDEX ON campanas (empresa_id, creado_por);
CREATE INDEX ON landing_pasos (empresa_id, completado_por);
CREATE INDEX ON publicaciones (empresa_id, marca_id);
CREATE INDEX ON publicaciones (empresa_id, autor_id);
CREATE INDEX ON publicaciones (empresa_id, campana_id);
CREATE INDEX ON publicacion_laminas (empresa_id, archivo_id);
CREATE INDEX ON publicacion_destinos (empresa_id, canal_id);
CREATE INDEX ON publicacion_revisiones (empresa_id, publicacion_id);
CREATE INDEX ON publicacion_revisiones (empresa_id, revisor_id);
CREATE INDEX ON recursos (empresa_id, marca_id);
CREATE INDEX ON recursos (empresa_id, archivo_id);
CREATE INDEX ON conversaciones (empresa_id, contacto_id);
CREATE INDEX ON conversaciones (empresa_id, canal_id);
CREATE INDEX ON conversaciones (empresa_id, asesor_id);
CREATE INDEX ON mensajes (empresa_id, conversacion_id);
CREATE INDEX ON mensajes (empresa_id, autor_id);
CREATE INDEX ON mensajes (empresa_id, plantilla_id);
CREATE INDEX ON mensaje_archivos (empresa_id, archivo_id);
CREATE INDEX ON conversacion_pases (empresa_id, conversacion_id);
CREATE INDEX ON conversacion_pases (empresa_id, de_id);
CREATE INDEX ON conversacion_pases (empresa_id, a_id);
CREATE INDEX ON calificaciones (empresa_id, conversacion_id);
CREATE INDEX ON respuestas_rapidas (empresa_id, marca_id);
CREATE INDEX ON flujo_versiones (empresa_id, creado_por);
CREATE INDEX ON flujo_ejecuciones (empresa_id, conversacion_id);
CREATE INDEX ON flujo_ejecuciones (empresa_id, flujo_version_id);
CREATE INDEX ON preguntas_frecuentes (empresa_id, marca_id);
CREATE INDEX ON documentos (empresa_id, marca_id);
CREATE INDEX ON documentos (empresa_id, archivo_id);
CREATE INDEX ON documentos (empresa_id, creado_por);
CREATE INDEX ON documento_roles (empresa_id, rol_id);
CREATE INDEX ON conexiones_ia (empresa_id, titular_id);
CREATE INDEX ON ia_rutas (empresa_id, marca_id);
CREATE INDEX ON ia_rutas (empresa_id, conexion_id);
CREATE INDEX ON ia_rutas (empresa_id, conexion_id, proveedor, metodo);
CREATE INDEX ON ia_trabajos (empresa_id, publicacion_id);
CREATE INDEX ON ia_trabajos (empresa_id, conexion_id);
CREATE INDEX ON ia_trabajos (empresa_id, solicitado_por);
CREATE INDEX ON ia_trabajos (empresa_id, publicacion_id, lamina_orden);
CREATE INDEX ON ia_ejecuciones (empresa_id, trabajo_id);
CREATE INDEX ON ia_ejecuciones (empresa_id, conexion_id);
CREATE INDEX ON ia_ejecuciones (empresa_id, solicitado_por);
CREATE INDEX ON ia_llamadas (empresa_id, aprobada_por);
CREATE INDEX ON materiales (registrado_por);
CREATE INDEX ON perfiles_marca (actualizado_por);
CREATE INDEX ON producciones (solicitante_id);
CREATE INDEX ON produccion_materiales (empresa_id, marca_id);
CREATE INDEX ON produccion_materiales (empresa_id, material_id);
CREATE INDEX ON produccion_materiales (empresa_id, marca_id, produccion_id);
CREATE INDEX ON produccion_materiales (empresa_id, marca_id, material_id);
CREATE INDEX ON produccion_revisiones (empresa_id, produccion_id);
CREATE INDEX ON produccion_revisiones (revisor_id);
CREATE INDEX ON archivos (empresa_id, subido_por);
CREATE INDEX ON webhooks_recibidos (empresa_id);
CREATE INDEX ON auditoria (empresa_id, membresia_id);
-- Candado: cada consulta solo ve la empresa elegida. Sin empresa elegida, no ve nada.
ALTER TABLE roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE roles FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON roles USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE rol_permisos ENABLE ROW LEVEL SECURITY;
ALTER TABLE rol_permisos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON rol_permisos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE membresias ENABLE ROW LEVEL SECURITY;
ALTER TABLE membresias FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON membresias USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE invitaciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE invitaciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON invitaciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE marcas ENABLE ROW LEVEL SECURITY;
ALTER TABLE marcas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON marcas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE membresia_marcas ENABLE ROW LEVEL SECURITY;
ALTER TABLE membresia_marcas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON membresia_marcas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE integraciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE integraciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON integraciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE cuentas_anuncios ENABLE ROW LEVEL SECURITY;
ALTER TABLE cuentas_anuncios FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON cuentas_anuncios USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE canales ENABLE ROW LEVEL SECURITY;
ALTER TABLE canales FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON canales USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE lineas_whatsapp ENABLE ROW LEVEL SECURITY;
ALTER TABLE lineas_whatsapp FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON lineas_whatsapp USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE linea_usos ENABLE ROW LEVEL SECURITY;
ALTER TABLE linea_usos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON linea_usos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE contactos ENABLE ROW LEVEL SECURITY;
ALTER TABLE contactos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON contactos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE contacto_identidades ENABLE ROW LEVEL SECURITY;
ALTER TABLE contacto_identidades FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON contacto_identidades USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE consentimientos ENABLE ROW LEVEL SECURITY;
ALTER TABLE consentimientos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON consentimientos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE leads ENABLE ROW LEVEL SECURITY;
ALTER TABLE leads FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON leads USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE lead_respuestas ENABLE ROW LEVEL SECURITY;
ALTER TABLE lead_respuestas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON lead_respuestas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE oportunidades ENABLE ROW LEVEL SECURITY;
ALTER TABLE oportunidades FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON oportunidades USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE oportunidad_etapas ENABLE ROW LEVEL SECURITY;
ALTER TABLE oportunidad_etapas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON oportunidad_etapas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE tareas ENABLE ROW LEVEL SECURITY;
ALTER TABLE tareas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON tareas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE interacciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE interacciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON interacciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE productos ENABLE ROW LEVEL SECURITY;
ALTER TABLE productos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON productos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE eventos ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE fechas_evento ENABLE ROW LEVEL SECURITY;
ALTER TABLE fechas_evento FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON fechas_evento USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE inscripciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE inscripciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON inscripciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE lista_espera ENABLE ROW LEVEL SECURITY;
ALTER TABLE lista_espera FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON lista_espera USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE recordatorios ENABLE ROW LEVEL SECURITY;
ALTER TABLE recordatorios FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON recordatorios USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE recordatorio_envios ENABLE ROW LEVEL SECURITY;
ALTER TABLE recordatorio_envios FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON recordatorio_envios USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE pedidos ENABLE ROW LEVEL SECURITY;
ALTER TABLE pedidos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON pedidos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE pedido_items ENABLE ROW LEVEL SECURITY;
ALTER TABLE pedido_items FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON pedido_items USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE enlaces_pago ENABLE ROW LEVEL SECURITY;
ALTER TABLE enlaces_pago FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON enlaces_pago USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE pagos ENABLE ROW LEVEL SECURITY;
ALTER TABLE pagos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON pagos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE reembolsos ENABLE ROW LEVEL SECURITY;
ALTER TABLE reembolsos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON reembolsos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE campanas ENABLE ROW LEVEL SECURITY;
ALTER TABLE campanas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON campanas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE landings ENABLE ROW LEVEL SECURITY;
ALTER TABLE landings FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON landings USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE landing_pasos ENABLE ROW LEVEL SECURITY;
ALTER TABLE landing_pasos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON landing_pasos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE formulario_preguntas ENABLE ROW LEVEL SECURITY;
ALTER TABLE formulario_preguntas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON formulario_preguntas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE publicaciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicaciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicaciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE publicacion_laminas ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicacion_laminas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicacion_laminas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE publicacion_hashtags ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicacion_hashtags FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicacion_hashtags USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE publicacion_destinos ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicacion_destinos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicacion_destinos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE publicacion_revisiones ENABLE ROW LEVEL SECURITY;
ALTER TABLE publicacion_revisiones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON publicacion_revisiones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE destino_metricas ENABLE ROW LEVEL SECURITY;
ALTER TABLE destino_metricas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON destino_metricas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE aprobacion_formatos ENABLE ROW LEVEL SECURITY;
ALTER TABLE aprobacion_formatos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON aprobacion_formatos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE metas_publicacion ENABLE ROW LEVEL SECURITY;
ALTER TABLE metas_publicacion FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON metas_publicacion USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE recursos ENABLE ROW LEVEL SECURITY;
ALTER TABLE recursos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON recursos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE conversaciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE conversaciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON conversaciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE mensajes ENABLE ROW LEVEL SECURITY;
ALTER TABLE mensajes FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON mensajes USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE mensaje_archivos ENABLE ROW LEVEL SECURITY;
ALTER TABLE mensaje_archivos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON mensaje_archivos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE conversacion_pases ENABLE ROW LEVEL SECURITY;
ALTER TABLE conversacion_pases FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON conversacion_pases USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE calificaciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE calificaciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON calificaciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE plantillas ENABLE ROW LEVEL SECURITY;
ALTER TABLE plantillas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON plantillas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE respuestas_rapidas ENABLE ROW LEVEL SECURITY;
ALTER TABLE respuestas_rapidas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON respuestas_rapidas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE bot_voces ENABLE ROW LEVEL SECURITY;
ALTER TABLE bot_voces FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON bot_voces USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE bot_textos_fijos ENABLE ROW LEVEL SECURITY;
ALTER TABLE bot_textos_fijos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON bot_textos_fijos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE flujo_versiones ENABLE ROW LEVEL SECURITY;
ALTER TABLE flujo_versiones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON flujo_versiones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE flujo_ejecuciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE flujo_ejecuciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON flujo_ejecuciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE preguntas_frecuentes ENABLE ROW LEVEL SECURITY;
ALTER TABLE preguntas_frecuentes FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON preguntas_frecuentes USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE documentos ENABLE ROW LEVEL SECURITY;
ALTER TABLE documentos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON documentos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE documento_roles ENABLE ROW LEVEL SECURITY;
ALTER TABLE documento_roles FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON documento_roles USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE documento_fragmentos ENABLE ROW LEVEL SECURITY;
ALTER TABLE documento_fragmentos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON documento_fragmentos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE conexiones_ia ENABLE ROW LEVEL SECURITY;
ALTER TABLE conexiones_ia FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON conexiones_ia USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE ia_rutas ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia_rutas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia_rutas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE ia_trabajos ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia_trabajos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia_trabajos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE ia_ejecuciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia_ejecuciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia_ejecuciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE ia_llamadas ENABLE ROW LEVEL SECURITY;
ALTER TABLE ia_llamadas FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON ia_llamadas USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE materiales ENABLE ROW LEVEL SECURITY;
ALTER TABLE materiales FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON materiales USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE transcripciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE transcripciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON transcripciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE perfiles_marca ENABLE ROW LEVEL SECURITY;
ALTER TABLE perfiles_marca FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON perfiles_marca USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE producciones ENABLE ROW LEVEL SECURITY;
ALTER TABLE producciones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON producciones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE produccion_materiales ENABLE ROW LEVEL SECURITY;
ALTER TABLE produccion_materiales FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON produccion_materiales USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE produccion_planes ENABLE ROW LEVEL SECURITY;
ALTER TABLE produccion_planes FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON produccion_planes USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE produccion_revisiones ENABLE ROW LEVEL SECURITY;
ALTER TABLE produccion_revisiones FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON produccion_revisiones USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE archivos ENABLE ROW LEVEL SECURITY;
ALTER TABLE archivos FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON archivos USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE eventos_salida ENABLE ROW LEVEL SECURITY;
ALTER TABLE eventos_salida FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON eventos_salida USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
ALTER TABLE auditoria ENABLE ROW LEVEL SECURITY;
ALTER TABLE auditoria FORCE ROW LEVEL SECURITY;
CREATE POLICY por_empresa ON auditoria USING (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid) WITH CHECK (empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid);
