//! El lado de leer de campañas: vistas armadas por SQL con la empresa fijada (arquitectura §8), y la ubicación pública de un
//! código con `campanas.ubicar_publica` (la política de lectura por código, plan §4.8: devuelve solo los ids). Implementa
//! [`LeerCampanas`] y la auditoría de campañas ([`ConsultaAuditoria`]).

use crate::auditoria::SQL_LEER;
use crate::filas::{FilaPregunta, columnas_pregunta, consentimiento_de_json, etapas_de_json};
use campanas_application::{DatosLanding, FiltroCampanas, LeerCampanas, VistaCampana, VistaLanding};
use campanas_domain::{EstadoCampana, Registro};
use kernel::{
    CampanaId, ConsultaAuditoria, CursorAuditoria, EmpresaId, ErrorAlmacen, Limite, RegistroAuditoria,
};
use plataforma::bd::{error_almacen, transaccion_de};
use sqlx::{FromRow, PgPool};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

macro_rules! columnas_campana {
    () => {
        "id, codigo, nombre, estado, producto_id, fecha_evento_id, cuenta_anuncios_id, frase, inicia_en, termina_en, \
         plantilla_confirmacion, id_externo, version, creado_en"
    };
}

const SQL_LISTAR: &str = concat!(
    "SELECT ",
    columnas_campana!(),
    " FROM campanas.campanas WHERE empresa_id = $1 AND ($2::text IS NULL OR estado = $2)
      AND ($3::uuid IS NULL OR id < $3)
      AND ($5::uuid IS NULL OR cuenta_anuncios_id = $5)
      AND ($6::text IS NULL OR strpos(lower(nombre),lower($6)) > 0 OR strpos(lower(codigo),lower($6)) > 0)
      AND producto_id = ANY($7) ORDER BY id DESC LIMIT $4"
);
const SQL_CAMPANA: &str = concat!(
    "SELECT ",
    columnas_campana!(),
    " FROM campanas.campanas WHERE empresa_id = $1 AND id = $2"
);
const SQL_LANDING: &str = "SELECT l.campana_id, l.ajustes::text AS ajustes, l.titular, l.descripcion, l.registro, l.link_pago, l.dominio_url, l.ruta_url, l.direccion,
        l.prefijo_eventos, l.etapas::text AS etapas, l.filtro, l.puntaje_minimo, l.consentimiento::text AS consentimiento,
        l.pixel_recurso_id, l.origen, l.archivo_id, l.archivo_aprobado_id, l.publicada_en, l.revision_estado, l.revision_huella,
        l.abrio_en, l.meta_visto_en, l.prueba_en,l.revisada_en,l.montaje_aprobado::text AS montaje,
        (SELECT d.huella FROM campanas.landing_disenos d
          WHERE d.empresa_id=l.empresa_id AND d.campana_id=l.campana_id AND d.archivo_id=l.archivo_id
            AND l.origen='generador' AND d.origen='generador') AS huella_guardada,
        (SELECT p.completado_en FROM campanas.landing_pasos p
          WHERE p.empresa_id = l.empresa_id AND p.campana_id = l.campana_id AND p.paso = 'enlace') AS enlace_en,
        (SELECT p.completado_en FROM campanas.landing_pasos p
          WHERE p.empresa_id = l.empresa_id AND p.campana_id = l.campana_id AND p.paso = 'aprobar'
            AND (l.origen NOT IN ('generador','subida') OR p.completado_en >= l.revisada_en)) AS aprobada_en,
        EXISTS (SELECT 1 FROM campanas.landing_hallazgos h
          WHERE h.empresa_id = l.empresa_id AND h.campana_id = l.campana_id AND h.archivo_id = l.archivo_id
            AND h.creado_en=l.revisada_en AND h.severidad = 'bloqueante' AND h.estado = 'abierto') AS bloqueantes_abiertos
    FROM campanas.landings l WHERE l.empresa_id = $1 AND l.campana_id = ANY($2)";
const SQL_PREGUNTAS: &str = concat!(
    "SELECT campana_id, ",
    columnas_pregunta!(),
    " FROM campanas.formulario_preguntas WHERE empresa_id = $1 AND campana_id = ANY($2) ORDER BY campana_id, retirada_en NULLS FIRST, paso, orden, id"
);
const SQL_UBICAR: &str = "SELECT empresa_id, campana_id FROM campanas.ubicar_publica($1)";

#[derive(FromRow)]
struct FilaCampana {
    id: Uuid,
    codigo: String,
    nombre: String,
    estado: String,
    producto_id: Uuid,
    fecha_evento_id: Option<Uuid>,
    cuenta_anuncios_id: Option<Uuid>,
    frase: Option<String>,
    inicia_en: Option<Date>,
    termina_en: Option<Date>,
    plantilla_confirmacion: Option<String>,
    id_externo: Option<String>,
    version: i32,
    creado_en: OffsetDateTime,
}

impl FilaCampana {
    fn vista(self) -> Result<VistaCampana, ErrorAlmacen> {
        Ok(VistaCampana {
            id: CampanaId::desde(self.id),
            codigo: self.codigo,
            nombre: self.nombre,
            estado: EstadoCampana::desde_texto(&self.estado)
                .ok_or_else(|| ErrorAlmacen::Interno("estado desconocido".into()))?,
            producto: self.producto_id,
            fecha_evento: self.fecha_evento_id,
            cuenta: self.cuenta_anuncios_id,
            frase: self.frase,
            inicia_en: self.inicia_en,
            termina_en: self.termina_en,
            plantilla_confirmacion: self.plantilla_confirmacion,
            id_externo: self.id_externo,
            version: self.version,
            creado_en: self.creado_en,
        })
    }
}

#[derive(FromRow)]
struct PreguntaDeCampana {
    campana_id: Uuid,
    #[sqlx(flatten)]
    pregunta: FilaPregunta,
}

#[derive(FromRow)]
struct FilaLanding {
    ajustes: Option<String>,
    campana_id: Uuid,
    titular: String,
    descripcion: String,
    registro: String,
    link_pago: Option<String>,
    dominio_url: Option<String>,
    ruta_url: Option<String>,
    direccion: Option<String>,
    prefijo_eventos: Option<String>,
    etapas: String,
    filtro: bool,
    puntaje_minimo: Option<i16>,
    consentimiento: Option<String>,
    pixel_recurso_id: Option<Uuid>,
    origen: Option<String>,
    archivo_id: Option<Uuid>,
    archivo_aprobado_id: Option<Uuid>,
    publicada_en: Option<OffsetDateTime>,
    revision_estado: Option<String>,
    revision_huella: Option<String>,
    huella_guardada: Option<String>,
    revisada_en: Option<OffsetDateTime>,
    montaje: Option<String>,
    abrio_en: Option<OffsetDateTime>,
    meta_visto_en: Option<OffsetDateTime>,
    prueba_en: Option<OffsetDateTime>,
    enlace_en: Option<OffsetDateTime>,
    aprobada_en: Option<OffsetDateTime>,
    bloqueantes_abiertos: bool,
}

/// El adaptador de lectura sobre el pool de la app.
#[derive(Clone)]
pub struct LecturaCampanasPg {
    pool: PgPool,
}

impl LecturaCampanasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[derive(FromRow)]
struct FilaRegistro {
    producto_id: Uuid,
    fecha_evento_id: Option<Uuid>,
    cuenta_anuncios_id: Option<Uuid>,
    pixel_recurso_id: Option<Uuid>,
    codigo: String,
    plantilla_confirmacion: Option<String>,
    consentimiento: Option<String>,
}

impl LeerCampanas for LecturaCampanasPg {
    /// La selección de productos permitidos procede de ventas. La consulta no lee tablas de otro módulo.
    async fn ultimo_paquete(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        productos: &[Uuid],
    ) -> Result<Option<Uuid>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let archivo = sqlx::query_scalar(
            "SELECT l.archivo_id FROM campanas.landings l
            JOIN campanas.campanas c ON c.empresa_id=l.empresa_id AND c.id=l.campana_id
            WHERE l.empresa_id=$1 AND l.campana_id<>$2 AND c.producto_id=ANY($3) AND l.origen='generador'
            AND l.archivo_id IS NOT NULL AND l.revision_estado='sin_hallazgos'
            ORDER BY l.revisada_en DESC,l.campana_id DESC LIMIT 1",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .bind(productos)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(archivo)
    }

    /// Todos los ids deben haber estado activos juntos y al menos uno se retiró en este cambio.
    /// Si no hay historial, el archivo debe ser el aprobado y proceder de un trabajo de esta misma campaña.
    async fn filtro_anterior(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        preguntas: &[Uuid],
        aprobada: Option<Uuid>,
    ) -> Result<campanas_application::ports::ReglaRetirada, ErrorAlmacen> {
        use campanas_application::ports::ReglaRetirada;
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let regla: Option<(bool, bool, Option<i16>)> = sqlx::query_as(
            "SELECT q->'ids' @> to_jsonb($3::uuid[]) AS compatible, (q->>'filtro')::boolean, (q->>'puntaje_minimo')::smallint
             FROM (SELECT cambios->'antes'->'cuestionario' AS q FROM campanas.auditoria
                   WHERE empresa_id=$1 AND entidad='campana' AND entidad_id=$2
                   AND accion='editar_landing' AND resultado='hecho') AS ediciones
             WHERE q->'retiradas' ?| $3::uuid[]::text[] AND q ? 'ids'
               AND q ? 'puntaje_minimo' AND q->>'filtro' IS NOT NULL
             ORDER BY compatible DESC LIMIT 1",
        )
        .bind(empresa.valor()).bind(campana.valor()).bind(preguntas)
        .fetch_optional(&mut *tx).await.map_err(error_almacen)?;
        let origen = if let Some((compatible, filtro, minimo)) = regla {
            if compatible {
                ReglaRetirada::Auditada(filtro, minimo)
            } else {
                ReglaRetirada::Mezcla
            }
        } else if let Some(archivo) = aprobada {
            let codigo: Option<String> = sqlx::query_scalar(
                "SELECT c.codigo FROM campanas.campanas c JOIN campanas.landings l
                 ON c.empresa_id=l.empresa_id AND c.id=l.campana_id
                 WHERE c.empresa_id=$1 AND c.id=$2 AND l.archivo_aprobado_id=$3 AND EXISTS (
                    SELECT 1 FROM campanas.auditoria a WHERE a.empresa_id=c.empresa_id AND a.entidad_id=c.id
                    AND a.entidad='campana' AND a.accion='generar_pagina' AND a.resultado='hecho'
                    AND a.cambios->'despues'->>'archivo_id'=$3::uuid::text
                    AND a.cambios->'despues'->>'origen'='generador'
                    AND a.cambios->'despues'->>'trabajo_id' IS NOT NULL)",
            )
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(archivo)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            codigo.map_or(ReglaRetirada::Manual, |codigo| ReglaRetirada::Paquete {
                archivo,
                codigo,
            })
        } else {
            ReglaRetirada::Manual
        };
        tx.commit().await.map_err(error_almacen)?;
        Ok(origen)
    }

    /// El índice de dirección no concede permiso. La transacción conserva la empresa habilitada.
    async fn sitio(
        &self,
        empresa: EmpresaId,
        dominio: &str,
        rutas: &[String],
        pasivo: bool,
    ) -> Result<Option<campanas_application::ports::SitioAsignado>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas = sqlx::query_as::<_, (Uuid, String, String, Uuid, String, Option<Uuid>, Option<String>)>(
            "SELECT c.id, c.codigo, l.ruta_url, c.producto_id, c.estado, l.archivo_aprobado_id, l.montaje_aprobado::text
             FROM campanas.landings l JOIN campanas.campanas c ON c.empresa_id=l.empresa_id AND c.id=l.campana_id
             WHERE l.empresa_id=$1 AND l.dominio_url=$2 AND l.ruta_url=ANY($3) ORDER BY length(rtrim(l.ruta_url, '/')) DESC LIMIT 2",
        )
        .bind(empresa.valor()).bind(dominio).bind(rutas)
        .fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        // Un activo anidado pertenece a la base más específica. Dos asignaciones equivalentes son ambiguas.
        let Some((id, codigo, ruta, producto, estado, archivo, montaje)) = filas.first() else {
            return Ok(None);
        };
        if filas
            .get(1)
            .is_some_and(|otra| !pasivo || ruta.trim_end_matches('/') == otra.2.trim_end_matches('/'))
        {
            return Ok(None);
        }
        let Some(estado) = EstadoCampana::desde_texto(estado) else {
            return Ok(None);
        };
        Ok(Some(campanas_application::ports::SitioAsignado {
            campana: CampanaId::desde(*id),
            codigo: codigo.clone(),
            ruta: ruta.clone(),
            producto: *producto,
            estado,
            archivo: *archivo,
            montaje: montaje
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|_| ErrorAlmacen::Interno("montaje inválido".into()))?,
        }))
    }

    /// Solo una lectura autorizada aporta los cuatro identificadores de la ronda.
    async fn hallazgos(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        archivo: Uuid,
        ronda: OffsetDateTime,
    ) -> Result<Vec<serde_json::Value>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas=sqlx::query_scalar::<_,String>(
            "SELECT jsonb_build_object('id',id,'tipo',tipo,'severidad',severidad,'origen',origen,
                'fragmento',fragmento,'sugerencia',sugerencia,'estado',estado,'motivo_descarte',motivo_descarte,
                'descartado_por',descartado_por,'descartado_en',descartado_en)::text
             FROM campanas.landing_hallazgos WHERE empresa_id=$1 AND campana_id=$2 AND archivo_id=$3 AND creado_en=$4 ORDER BY id")
            .bind(empresa.valor()).bind(campana.valor()).bind(archivo).bind(ronda).fetch_all(&mut *tx).await.map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas
            .into_iter()
            .map(|f| serde_json::from_str(&f).map_err(|_| ErrorAlmacen::Interno("hallazgo inválido".into())))
            .collect()
    }

    /// La atribución del registro lee solo los campos usados por captación. Evaluar carga las preguntas una vez.
    async fn registro(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Option<campanas_application::ports::VistaRegistro>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila = sqlx::query_as::<_, FilaRegistro>(
            "SELECT c.producto_id, c.fecha_evento_id, c.cuenta_anuncios_id, l.pixel_recurso_id,
                    c.codigo, c.plantilla_confirmacion, l.consentimiento::text AS consentimiento
             FROM campanas.campanas c JOIN campanas.landings l
               ON l.empresa_id = c.empresa_id AND l.campana_id = c.id
             WHERE c.empresa_id = $1 AND c.id = $2",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|f| {
            Ok(campanas_application::ports::VistaRegistro {
                producto: f.producto_id,
                fecha_evento: f.fecha_evento_id,
                cuenta: f.cuenta_anuncios_id,
                pixel: f.pixel_recurso_id,
                codigo: f.codigo,
                plantilla_confirmacion: f.plantilla_confirmacion,
                consentimiento: f
                    .consentimiento
                    .as_deref()
                    .map(consentimiento_de_json)
                    .transpose()?,
            })
        })
        .transpose()
    }

    /// La campaña sigue identificada aunque falte la declaración específica de Meta.
    /// El consentimiento de un cuestionario o de una página web no cubre un formulario externo.
    async fn por_id_meta(
        &self,
        empresa: EmpresaId,
        externo: &str,
    ) -> Result<Option<campanas_application::ports::VistaFormulario>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(Uuid, Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT c.id, c.producto_id, c.codigo, l.consentimiento::text FROM campanas.campanas c
            LEFT JOIN campanas.landings l ON l.empresa_id = c.empresa_id AND l.campana_id = c.id
               AND c.estado = 'publicada' AND l.registro = 'formulario' AND l.archivo_id IS NULL
            WHERE c.empresa_id = $1 AND c.id_externo = $2 AND c.estado <> 'terminada'",
        )
        .bind(empresa.valor())
        .bind(externo)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(|(id, producto, codigo, consentimiento)| {
            Ok(campanas_application::ports::VistaFormulario {
                campana: CampanaId::desde(id),
                producto,
                codigo,
                consentimiento: consentimiento
                    .as_deref()
                    .map(consentimiento_de_json)
                    .transpose()?,
            })
        })
        .transpose()
    }

    /// La marca del trabajo se insertó en la misma transacción que el cambio de archivo.
    async fn entregada(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
        trabajo: Uuid,
    ) -> Result<bool, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let existe = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM campanas.auditoria
            WHERE empresa_id=$1 AND entidad='campana' AND entidad_id=$2 AND accion='generar_pagina'
            AND resultado='hecho' AND cambios->'despues'->>'trabajo_id'=$3::uuid::text)",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .bind(trabajo)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(existe)
    }

    /// Solo las referencias a ventas, incluso si un producto se usa en cientos de campañas.
    async fn productos_de_campanas(&self, empresa: EmpresaId) -> Result<Vec<Uuid>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let ids =
            sqlx::query_scalar("SELECT DISTINCT producto_id FROM campanas.campanas WHERE empresa_id = $1")
                .bind(empresa.valor())
                .fetch_all(&mut *tx)
                .await
                .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(ids)
    }

    /// Filtra por los productos autorizados y por lo que escribió el usuario antes de recortar la página.
    async fn listar(
        &self,
        empresa: EmpresaId,
        productos: &[Uuid],
        filtro: &FiltroCampanas,
        despues: Option<Uuid>,
        limite: i64,
    ) -> Result<Vec<VistaCampana>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaCampana> = sqlx::query_as(SQL_LISTAR)
            .bind(empresa.valor())
            .bind(filtro.estado.map(EstadoCampana::como_texto))
            .bind(despues)
            .bind(limite)
            .bind(filtro.cuenta)
            .bind(filtro.buscar.as_deref())
            .bind(productos)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        filas.into_iter().map(FilaCampana::vista).collect()
    }

    async fn campana(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Option<VistaCampana>, ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaCampana> = sqlx::query_as(SQL_CAMPANA)
            .bind(empresa.valor())
            .bind(campana.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        fila.map(FilaCampana::vista).transpose()
    }

    /// Una ficha individual usa las mismas consultas y el mismo orden de preguntas que el listado.
    async fn landing(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<Option<VistaLanding>, ErrorAlmacen> {
        Ok(self
            .landings(empresa, &[campana.valor()])
            .await?
            .pop()
            .map(|(_, l)| l))
    }

    /// Reúne las preguntas por campaña antes de calcular el avance. Las activas conservan su orden.
    async fn landings(
        &self,
        empresa: EmpresaId,
        ids: &[Uuid],
    ) -> Result<Vec<(Uuid, VistaLanding)>, ErrorAlmacen> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let filas: Vec<FilaLanding> = sqlx::query_as(SQL_LANDING)
            .bind(empresa.valor())
            .bind(ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        if filas.is_empty() {
            tx.commit().await.map_err(error_almacen)?;
            return Ok(Vec::new());
        }
        let preguntas: Vec<PreguntaDeCampana> = sqlx::query_as(SQL_PREGUNTAS)
            .bind(empresa.valor())
            .bind(ids)
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        let mut grupos = std::collections::BTreeMap::<_, Vec<_>>::new();
        for p in preguntas {
            grupos.entry(p.campana_id).or_default().push(p.pregunta);
        }
        filas
            .into_iter()
            .map(|f| {
                let id = f.campana_id;
                let preguntas = grupos.remove(&id).unwrap_or_default();
                Ok((id, vista_de_landing(f, preguntas)?))
            })
            .collect()
    }

    /// Ubica el código con la política de lectura pública, en una transacción propia (la marca `app.codigo_publico` vale solo
    /// dentro de ella). Solo devuelve los ids.
    async fn ubicar_publica(&self, codigo: &str) -> Result<Option<(EmpresaId, CampanaId)>, ErrorAlmacen> {
        let mut tx = self.pool.begin().await.map_err(error_almacen)?;
        let fila: Option<(Uuid, Uuid)> = sqlx::query_as(SQL_UBICAR)
            .bind(codigo)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(fila.map(|(e, c)| (EmpresaId::desde(e), CampanaId::desde(c))))
    }
}

impl ConsultaAuditoria for LecturaCampanasPg {
    /// La auditoría de campañas de la empresa, para `GET …/auditoria`.
    async fn auditoria(
        &self,
        empresa: EmpresaId,
        despues: Option<CursorAuditoria>,
        limite: Limite,
    ) -> Result<Vec<RegistroAuditoria>, ErrorAlmacen> {
        plataforma::auditoria::leer(&self.pool, SQL_LEER, empresa, despues, limite).await
    }
}

/// Convierte una landing y sus preguntas ordenadas a la vista que usa el dominio.
fn vista_de_landing(f: FilaLanding, preguntas: Vec<FilaPregunta>) -> Result<VistaLanding, ErrorAlmacen> {
    let datos = DatosLanding {
        titular: f.titular,
        descripcion: f.descripcion,
        registro: Registro::desde_texto(&f.registro)
            .ok_or_else(|| ErrorAlmacen::Interno("registro desconocido".into()))?,
        link_pago: f.link_pago,
        dominio_url: f.dominio_url,
        ruta_url: f.ruta_url,
        direccion: f.direccion,
        prefijo_eventos: f.prefijo_eventos,
        etapas: etapas_de_json(&f.etapas)?,
        filtro: f.filtro,
        puntaje_minimo: f.puntaje_minimo,
        consentimiento: f
            .consentimiento
            .as_deref()
            .map(consentimiento_de_json)
            .transpose()?,
        pixel: f.pixel_recurso_id,
    };
    Ok(VistaLanding {
        ajustes: f.ajustes,
        agenda: vec![],
        revisada_en: f.revisada_en,
        montaje: f
            .montaje
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| ErrorAlmacen::Interno("montaje inválido".into()))?,
        datos,
        origen: f.origen,
        archivo: f.archivo_id,
        archivo_aprobado: f.archivo_aprobado_id,
        publicada_en: f.publicada_en,
        revision_estado: f.revision_estado,
        revision_huella: f.revision_huella,
        huella_guardada: f.huella_guardada,
        bloqueantes_abiertos: f.bloqueantes_abiertos,
        abrio_en: f.abrio_en,
        meta_visto_en: f.meta_visto_en,
        prueba_en: f.prueba_en,
        enlace_en: f.enlace_en,
        aprobada_en: f.aprobada_en,
        preguntas: preguntas
            .into_iter()
            .map(FilaPregunta::a_pregunta)
            .collect::<Result<_, _>>()?,
    })
}
