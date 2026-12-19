//! El lado de escribir de campañas. Cada comando es una transacción corta con la empresa fijada ([`transaccion_de`]) y su fila
//! de auditoría. Lo que depende del estado (editar datos, preguntas, publicar) toma primero el candado de la fila de la campaña
//! (`SELECT … FOR UPDATE`) y decide con el dominio bajo ese candado (plan §4.8: publicar y editar no se cruzan).

use crate::auditoria::anotar;
use crate::filas::{FilaPregunta, columnas_pregunta, consentimiento_a_json, etapas_a_json, opciones_a_json};
use campanas_application::{
    CambioGuardado, Comprobacion, DatosLanding, ErrorGuardar, GuardarCampanas, NuevaCampana, PasoCompletado,
};
use campanas_domain::{
    Clave, ErrorCampanas, EstadoCampana, LandingParaPublicar, Operacion, Pregunta, Registro,
    falta_para_publicar, plan_de_preguntas, puede_editar_datos,
};
use kernel::{Autor, CampanaId, EmpresaId, ErrorAlmacen, PreguntaId, UsuarioId};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

const SQL_CREAR: &str =
    "INSERT INTO campanas.campanas (empresa_id, producto_id, fecha_evento_id, cuenta_anuncios_id, nombre,
        codigo, frase, estado, inicia_en, termina_en, creado_por, plantilla_confirmacion, id_externo)
    VALUES ($1, $2, $3, $4, $5, $6, $7, 'borrador', $8, $9, $10, $11, $12) RETURNING id";
const SQL_CANDADO: &str =
    "SELECT estado, version, frase FROM campanas.campanas WHERE empresa_id = $1 AND id = $2 FOR UPDATE";
const SQL_EDITAR: &str = "UPDATE campanas.campanas SET producto_id = $3, fecha_evento_id = $4, cuenta_anuncios_id = $5,
        nombre = $6, frase = $7, inicia_en = $8, termina_en = $9, plantilla_confirmacion = $10, id_externo = $11, version = version + 1
    WHERE empresa_id = $1 AND id = $2";
const SQL_SUBIR_VERSION: &str = "UPDATE campanas.campanas SET version = version + 1 WHERE empresa_id = $1 AND id = $2 RETURNING id_externo IS NOT NULL";
/// La apertura solo acredita la dirección visitada. Al moverla se conserva el archivo público aprobado.
const SQL_LANDING: &str = "INSERT INTO campanas.landings AS l (empresa_id, campana_id, titular, descripcion, registro, link_pago,
        dominio_url, ruta_url, direccion, prefijo_eventos, etapas, filtro, puntaje_minimo, consentimiento, pixel_recurso_id)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11::text::jsonb, $12, $13, $14::text::jsonb, $15)
    ON CONFLICT (empresa_id, campana_id) DO UPDATE SET titular = EXCLUDED.titular, descripcion = EXCLUDED.descripcion,
        registro = EXCLUDED.registro, link_pago = EXCLUDED.link_pago, dominio_url = EXCLUDED.dominio_url,
        ruta_url = EXCLUDED.ruta_url, direccion = EXCLUDED.direccion, prefijo_eventos = EXCLUDED.prefijo_eventos,
        etapas = EXCLUDED.etapas, filtro = EXCLUDED.filtro, puntaje_minimo = EXCLUDED.puntaje_minimo,
        consentimiento = EXCLUDED.consentimiento, pixel_recurso_id = EXCLUDED.pixel_recurso_id,
        abrio_en = CASE WHEN (l.dominio_url, l.ruta_url) IS NOT DISTINCT FROM (EXCLUDED.dominio_url, EXCLUDED.ruta_url)
            THEN l.abrio_en END,
        publicada_en = CASE WHEN (l.dominio_url, l.ruta_url) IS NOT DISTINCT FROM (EXCLUDED.dominio_url, EXCLUDED.ruta_url)
            THEN l.publicada_en END
    RETURNING archivo_id IS NULL, OLD.registro = 'cuestionario' AND OLD.filtro, OLD.puntaje_minimo";
const SQL_ACTIVAS: &str = concat!(
    "SELECT ",
    columnas_pregunta!(),
    " FROM campanas.formulario_preguntas WHERE empresa_id = $1 AND campana_id = $2 AND retirada_en IS NULL FOR UPDATE"
);
const SQL_RETIRAR: &str = "UPDATE campanas.formulario_preguntas SET retirada_en = $3
    WHERE empresa_id = $1 AND id = $2 AND retirada_en IS NULL";
const SQL_APARTAR_ORDEN: &str =
    "UPDATE campanas.formulario_preguntas SET orden = orden + 1000 WHERE empresa_id = $1 AND id = $2";
const SQL_EN_SITIO: &str =
    "UPDATE campanas.formulario_preguntas SET orden = $3, pregunta = $4, tipo = $5, obligatoria = $6,
        paso = $7, ayuda = $8, palabra = $9, opciones = $10::text::jsonb
    WHERE empresa_id = $1 AND id = $2";
const SQL_CREAR_PREGUNTA: &str =
    "INSERT INTO campanas.formulario_preguntas (empresa_id, campana_id, orden, pregunta, tipo,
        obligatoria, paso, ayuda, palabra, opciones)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10::text::jsonb)";
const SQL_PAGINA_ACTUAL: &str =
    "SELECT archivo_id FROM campanas.landings WHERE empresa_id = $1 AND campana_id = $2 FOR UPDATE";
const SQL_SUBIR_PAGINA: &str =
    "UPDATE campanas.landings SET archivo_id = $3, origen = 'subida', revision_estado = NULL,
        revision_huella = NULL, revisada_en = NULL, publicada_en = NULL
    WHERE empresa_id = $1 AND campana_id = $2";
const SQL_REVISAR: &str =
    "UPDATE campanas.landings SET revision_estado = $3, revision_huella = $4, revisada_en = $5,
        publicada_en=CASE WHEN origen='subida' THEN NULL ELSE publicada_en END
    WHERE empresa_id = $1 AND campana_id = $2 AND archivo_id = $6
      AND (origen IS DISTINCT FROM 'subida' OR ($7 AND revisada_en IS NOT DISTINCT FROM $8))";
const SQL_PASO: &str =
    "INSERT INTO campanas.landing_pasos (empresa_id, campana_id, paso, completado_por, completado_en)
    VALUES ($1, $2, $3, $4, $5)
    ON CONFLICT (empresa_id, campana_id, paso) DO UPDATE SET completado_por = EXCLUDED.completado_por,
        completado_en = EXCLUDED.completado_en";
const SQL_APROBAR: &str = "UPDATE campanas.landings SET archivo_aprobado_id = $3, publicada_en = NULL
        ,montaje_aprobado=$5::text::jsonb
    WHERE empresa_id = $1 AND campana_id = $2 AND archivo_id = $3
      AND (origen IS DISTINCT FROM 'generador' OR revisada_en <= $4)
      AND (origen IS DISTINCT FROM 'subida' OR ($5 IS NOT NULL AND revisada_en=$6 AND revision_huella=$7
          AND NOT EXISTS(SELECT 1 FROM campanas.landing_hallazgos h WHERE h.empresa_id=$1 AND h.campana_id=$2
          AND h.archivo_id=$3 AND h.creado_en=$6 AND h.estado='abierto' AND h.severidad='bloqueante')))";
const SQL_ABRIO: &str =
    "UPDATE campanas.landings SET abrio_en = $3 WHERE empresa_id = $1 AND campana_id = $2";
const SQL_META: &str = "UPDATE campanas.landings SET meta_visto_en = $3, meta_visto_por = $4 WHERE empresa_id = $1 AND campana_id = $2";
const SQL_PRUEBA: &str =
    "UPDATE campanas.landings SET prueba_en = $3 WHERE empresa_id = $1 AND campana_id = $2";
/// Con las tres comprobaciones posteriores a la aprobación de la página vigente, la landing queda Publicada (una sola vez).
pub(crate) const SQL_PUBLICAR_LANDING: &str = "UPDATE campanas.landings l SET publicada_en = COALESCE(l.publicada_en, $3)
    FROM campanas.landing_pasos p
    WHERE l.empresa_id = $1 AND l.campana_id = $2 AND p.empresa_id = l.empresa_id AND p.campana_id = l.campana_id
      AND p.paso = 'aprobar' AND l.archivo_aprobado_id = l.archivo_id
      AND (l.origen IS DISTINCT FROM 'generador' OR p.completado_en >= l.revisada_en)
      AND (l.origen IS DISTINCT FROM 'subida' OR p.completado_en>=l.revisada_en)
      AND l.abrio_en >= p.completado_en AND l.meta_visto_en >= p.completado_en AND l.prueba_en >= p.completado_en";
const SQL_LANDING_PARA_PUBLICAR: &str = "SELECT registro, archivo_id IS NOT NULL,
        publicada_en IS NOT NULL AND archivo_aprobado_id IS NOT NULL AND archivo_aprobado_id = archivo_id
        AND (origen IS DISTINCT FROM 'generador' OR EXISTS (SELECT 1 FROM campanas.landing_pasos p
            WHERE p.empresa_id=l.empresa_id AND p.campana_id=l.campana_id AND p.paso='aprobar'
                AND p.completado_en >= l.revisada_en)),
        consentimiento IS NOT NULL
    FROM campanas.landings l WHERE empresa_id = $1 AND campana_id = $2 FOR UPDATE";
const SQL_ESTADO: &str =
    "UPDATE campanas.campanas SET estado = $3, version = version + 1 WHERE empresa_id = $1 AND id = $2
     RETURNING id_externo IS NOT NULL";

/// La API une ambos adaptadores igual que ventas y eventos. Solo el dueño de la cola conoce su SQL.
type Reprocesar = for<'a> fn(
    &'a mut PgConnection,
    EmpresaId,
)
    -> std::pin::Pin<Box<dyn Future<Output = Result<(), ErrorAlmacen>> + Send + 'a>>;

/// El adaptador de escritura sobre el pool de la app (`crm_app`).
#[derive(Clone)]
pub struct EscrituraCampanasPg {
    pool: PgPool,
    avisos: Option<Reprocesar>,
}

impl EscrituraCampanasPg {
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool, avisos: None }
    }

    /// Monta la operación local de webhooks que participa en la transacción de la campaña.
    pub fn con_avisos(mut self, avisos: Reprocesar) -> Self {
        self.avisos = Some(avisos);
        self
    }

    /// Si el reproceso falla también se revierte el cambio que lo habría habilitado.
    async fn reprocesar(&self, tx: &mut PgConnection, empresa: EmpresaId) -> Result<(), ErrorGuardar> {
        if let Some(avisos) = self.avisos {
            avisos(tx, empresa).await?;
        }
        Ok(())
    }
}

/// Traduce un error de la base a [`ErrorGuardar`]: código repetido, lo nombrado que no es de la empresa y dirección repetida.
fn traducir(e: sqlx::Error) -> ErrorGuardar {
    let foraneas = [
        ("campanas_producto", "producto_id"),
        ("campanas_fecha_evento", "fecha_evento_id"),
        ("campanas_cuenta", "cuenta_anuncios_id"),
        ("campanas_creado_por", "creado_por"),
        ("landings_pixel", "pixel_recurso_id"),
    ];
    if viola_unica(&e, "campanas_meta_unica") {
        return ErrorGuardar::Regla(ErrorCampanas::Dato {
            campo: "id_externo",
            motivo: "la empresa ya vinculó esa campaña de Meta".into(),
        });
    }
    if viola_unica(&e, "campanas_codigo_unico") {
        return ErrorGuardar::CodigoRepetido;
    }
    if viola_unica(&e, "landings_direccion_unica") {
        return ErrorGuardar::DireccionRepetida;
    }
    if viola_unica(&e, "formulario_preguntas_orden_activo") {
        return ErrorGuardar::Regla(ErrorCampanas::Dato {
            campo: "preguntas.orden",
            motivo: "dos preguntas con el mismo orden".into(),
        });
    }
    for (restriccion, campo) in foraneas {
        if viola_foranea(&e, restriccion) {
            return ErrorGuardar::NoExiste(campo);
        }
    }
    ErrorGuardar::Almacen(error_almacen(e))
}

/// Toma el candado de la campaña: su estado, su versión y su frase; [`ErrorGuardar::NoExiste`] si no es de la empresa.
async fn candado(
    c: &mut PgConnection,
    empresa: EmpresaId,
    campana: CampanaId,
) -> Result<(EstadoCampana, i32, Option<String>), ErrorGuardar> {
    let fila: Option<(String, i32, Option<String>)> = sqlx::query_as(SQL_CANDADO)
        .bind(empresa.valor())
        .bind(campana.valor())
        .fetch_optional(c)
        .await
        .map_err(error_almacen)?;
    let (estado, version, frase) = fila.ok_or(ErrorGuardar::NoExiste("campana"))?;
    let estado = EstadoCampana::desde_texto(&estado)
        .ok_or_else(|| ErrorAlmacen::Interno("estado de campaña desconocido".into()))?;
    Ok((estado, version, frase))
}

/// El mismo ZIP puede volver a elegirse. Serializa su revisión y aprobación con el uso que sube la versión.
async fn proteger_edicion(
    c: &mut PgConnection,
    empresa: EmpresaId,
    campana: CampanaId,
    vista: Option<i32>,
) -> Result<(), ErrorGuardar> {
    if let Some(version) = vista
        && candado(c, empresa, campana).await?.1 != version
    {
        return Err(ErrorGuardar::Version);
    }
    Ok(())
}

/// Aplica las operaciones de [`plan_de_preguntas`]: retira, aparta el orden de las que se editan en su sitio (para no chocar
/// con el índice único mientras se reordenan), las edita y crea las nuevas. Devuelve cuántas retiró y creó.
async fn aplicar_preguntas(
    c: &mut PgConnection,
    empresa: EmpresaId,
    campana: CampanaId,
    ops: &[Operacion],
    ahora: OffsetDateTime,
) -> Result<(usize, usize), ErrorGuardar> {
    let (mut retiradas, mut creadas) = (0, 0);
    for op in ops {
        match op {
            Operacion::Retirar(id) => {
                sqlx::query(SQL_RETIRAR)
                    .bind(empresa.valor())
                    .bind(id.valor())
                    .bind(ahora)
                    .execute(&mut *c)
                    .await
                    .map_err(traducir)?;
                retiradas += 1;
            }
            Operacion::EnSitio(q) => {
                sqlx::query(SQL_APARTAR_ORDEN)
                    .bind(empresa.valor())
                    .bind(q.id.valor())
                    .execute(&mut *c)
                    .await
                    .map_err(traducir)?;
            }
            Operacion::Igual(_) | Operacion::Crear(_) => {}
        }
    }
    for op in ops {
        match op {
            Operacion::EnSitio(q) => {
                bind_pregunta(
                    sqlx::query(SQL_EN_SITIO).bind(empresa.valor()).bind(q.id.valor()),
                    q,
                )
                .execute(&mut *c)
                .await
                .map_err(traducir)?;
            }
            Operacion::Crear(q) => {
                bind_pregunta(
                    sqlx::query(SQL_CREAR_PREGUNTA)
                        .bind(empresa.valor())
                        .bind(campana.valor()),
                    q,
                )
                .execute(&mut *c)
                .await
                .map_err(traducir)?;
                creadas += 1;
            }
            Operacion::Igual(_) | Operacion::Retirar(_) => {}
        }
    }
    Ok((retiradas, creadas))
}

/// Liga la definición de una pregunta en el orden de [`SQL_EN_SITIO`] y [`SQL_CREAR_PREGUNTA`] (desde el tercer parámetro).
fn bind_pregunta<'q>(
    q: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    p: &Pregunta,
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    q.bind(p.orden)
        .bind(p.etiqueta.clone())
        .bind(p.tipo.como_texto())
        .bind(p.obligatoria)
        .bind(p.paso)
        .bind(p.ayuda.clone())
        .bind(p.palabra.clone())
        .bind(opciones_a_json(&p.opciones))
}

impl GuardarCampanas for EscrituraCampanasPg {
    /// El candado de entrega impide publicar una generación que leyó ajustes anteriores.
    async fn guardar_ajustes(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        ajustes: &str,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (estado, actual, _) = candado(&mut tx, empresa, campana).await?;
        if actual != version || estado == EstadoCampana::Terminada {
            return Err(ErrorGuardar::Version);
        }
        let filas = sqlx::query(
            "UPDATE campanas.landings SET ajustes=$3::text::jsonb WHERE empresa_id=$1 AND campana_id=$2",
        )
        .bind(empresa.valor())
        .bind(campana.valor())
        .bind(ajustes)
        .execute(&mut *tx)
        .await
        .map_err(traducir)?;
        if filas.rows_affected() != 1 {
            return Err(ErrorGuardar::NoExiste("landing"));
        }
        sqlx::query(SQL_SUBIR_VERSION)
            .bind(empresa.valor())
            .bind(campana.valor())
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        anotar(
            &mut tx,
            autor,
            empresa,
            "editar_ajustes",
            campana.valor(),
            json!({"version":actual}),
            json!({"version":actual+1}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Un descarte concurrente de otra ronda nunca afecta los hallazgos de la revisión vigente.
    async fn descartar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        d: campanas_application::systeme::Descarte,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        if candado(&mut tx, empresa, campana).await?.1 != d.version {
            return Err(ErrorGuardar::Version);
        }
        let fila=sqlx::query_scalar::<_,String>(
            "WITH vigente AS (SELECT archivo_id,revisada_en FROM campanas.landings WHERE empresa_id=$1 AND campana_id=$2 FOR UPDATE)
             UPDATE campanas.landing_hallazgos h SET estado='descartado',motivo_descarte=$6,descartado_por=$7,descartado_en=now()
             FROM vigente v WHERE h.empresa_id=$1 AND h.campana_id=$2 AND h.archivo_id=$3 AND h.creado_en=$4 AND h.id=$5
             AND h.archivo_id=v.archivo_id AND h.creado_en=v.revisada_en AND h.estado='abierto' AND h.tipo<>'formulario'
             RETURNING h.tipo")
            .bind(empresa.valor()).bind(campana.valor()).bind(d.archivo).bind(d.ronda).bind(d.id)
            .bind(&d.motivo).bind(d.usuario.valor()).fetch_optional(&mut *tx).await.map_err(traducir)?
            .ok_or(ErrorGuardar::NoExiste("hallazgo"))?;
        anotar(
            &mut tx,
            autor,
            empresa,
            "descartar_hallazgo",
            campana.valor(),
            Value::Null,
            json!({"hallazgo_id":d.id,"tipo":fila}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Inserta la campaña en borrador y anota `crear` con producto, cuenta y estado (nunca la frase).
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        creado_por: UsuarioId,
        n: &NuevaCampana,
    ) -> Result<CampanaId, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let d = &n.datos;
        let id: Uuid = sqlx::query_scalar(SQL_CREAR)
            .bind(empresa.valor())
            .bind(n.producto)
            .bind(n.fecha_evento)
            .bind(n.cuenta)
            .bind(&d.nombre)
            .bind(&n.codigo)
            .bind(&d.frase)
            .bind(d.inicia_en)
            .bind(d.termina_en)
            .bind(creado_por.valor())
            .bind(&d.plantilla_confirmacion)
            .bind(&d.id_externo)
            .fetch_one(&mut *tx)
            .await
            .map_err(traducir)?;
        let despues =
            json!({"producto_id": n.producto, "cuenta_anuncios_id": n.cuenta, "estado": "borrador"});
        anotar(&mut tx, autor, empresa, "crear", id, Value::Null, despues).await?;
        if d.id_externo.is_some() {
            self.reprocesar(&mut tx, empresa).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(CampanaId::desde(id))
    }

    /// Bajo el candado: solo en borrador y con la versión al día; anota `editar` con los nombres de los campos que se mandaron.
    async fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        cambio: &CambioGuardado,
    ) -> Result<(), ErrorGuardar> {
        let (version, producto, fecha_evento, cuenta, d) = (
            cambio.version,
            cambio.producto,
            cambio.fecha_evento,
            cambio.cuenta,
            &cambio.datos,
        );
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (estado, actual, _) = candado(&mut tx, empresa, campana).await?;
        puede_editar_datos(estado)?;
        if actual != version {
            return Err(ErrorGuardar::Version);
        }
        sqlx::query(SQL_EDITAR)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(producto)
            .bind(fecha_evento)
            .bind(cuenta)
            .bind(&d.nombre)
            .bind(&d.frase)
            .bind(d.inicia_en)
            .bind(d.termina_en)
            .bind(&d.plantilla_confirmacion)
            .bind(&d.id_externo)
            .execute(&mut *tx)
            .await
            .map_err(traducir)?;
        let despues = json!({"version": actual + 1, "producto_id": producto, "cuenta_anuncios_id": cuenta});
        anotar(
            &mut tx,
            autor,
            empresa,
            "editar",
            campana.valor(),
            json!({"version": actual}),
            despues,
        )
        .await?;
        if d.id_externo.is_some() {
            self.reprocesar(&mut tx, empresa).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Bajo el candado: versión al día, crea o cambia la landing y aplica la regla de preguntas con el estado leído ahí.
    async fn guardar_landing(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        l: &DatosLanding,
        preguntas: &[(Option<PreguntaId>, Pregunta)],
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (estado, actual, _) = candado(&mut tx, empresa, campana).await?;
        if actual != version {
            return Err(ErrorGuardar::Version);
        }
        let (sin_pagina, filtro, minimo): (bool, Option<bool>, Option<i16>) = sqlx::query_as(SQL_LANDING)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(&l.titular)
            .bind(&l.descripcion)
            .bind(l.registro.como_texto())
            .bind(&l.link_pago)
            .bind(&l.dominio_url)
            .bind(&l.ruta_url)
            .bind(&l.direccion)
            .bind(&l.prefijo_eventos)
            .bind(etapas_a_json(&l.etapas))
            .bind(l.filtro)
            .bind(l.puntaje_minimo)
            .bind(l.consentimiento.as_ref().map(consentimiento_a_json))
            .bind(l.pixel)
            .fetch_one(&mut *tx)
            .await
            .map_err(traducir)?;
        let filas: Vec<FilaPregunta> = sqlx::query_as(SQL_ACTIVAS)
            .bind(empresa.valor())
            .bind(campana.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let activas = filas
            .into_iter()
            .map(FilaPregunta::a_pregunta)
            .collect::<Result<Vec<_>, _>>()?;
        let ops = plan_de_preguntas(estado, &activas, preguntas)?;
        let ahora = OffsetDateTime::now_utc();
        let (retiradas, creadas) = aplicar_preguntas(&mut tx, empresa, campana, &ops, ahora).await?;
        let vinculada: bool = sqlx::query_scalar(SQL_SUBIR_VERSION)
            .bind(empresa.valor())
            .bind(campana.valor())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        // La fila retirada conserva sus opciones. La auditoría de la misma transacción conserva su regla de calificación.
        let mut antes = json!({"version": actual});
        if retiradas > 0 {
            let ids: Vec<_> = activas.iter().map(|p| p.id.valor()).collect();
            let retiradas: Vec<_> = ops
                .iter()
                .filter_map(|op| match op {
                    Operacion::Retirar(id) => Some(id.valor()),
                    _ => None,
                })
                .collect();
            antes["cuestionario"] =
                json!({"ids":ids,"retiradas":retiradas,"filtro":filtro,"puntaje_minimo":minimo});
        }
        let despues = json!({"registro": l.registro.como_texto(), "preguntas": preguntas.len(), "retiradas": retiradas,
            "creadas": creadas, "version": actual + 1, "con_consentimiento": l.consentimiento.is_some()});
        anotar(
            &mut tx,
            autor,
            empresa,
            "editar_landing",
            campana.valor(),
            antes,
            despues,
        )
        .await?;
        // La publicación despierta los avisos del borrador. Una página web no declara permisos para Meta.
        if vinculada
            && sin_pagina
            && estado == EstadoCampana::Publicada
            && l.registro == Registro::Formulario
            && l.consentimiento.is_some()
        {
            self.reprocesar(&mut tx, empresa).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Conserva el archivo aprobado. Comprueba la versión y la edición al entregar el paquete revisado.
    async fn entregar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        version: i32,
        anterior: Option<Uuid>,
        revision: &campanas_application::ports::RevisionDePagina,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (estado, actual, _) = candado(&mut tx, empresa, campana).await?;
        if actual != version || estado == EstadoCampana::Terminada {
            return Err(ErrorGuardar::Version);
        }
        let r=sqlx::query("UPDATE campanas.landings SET archivo_id=$3, origen='generador', revision_estado=$4,
            revision_huella=$5, revisada_en=$6 WHERE empresa_id=$1 AND campana_id=$2 AND archivo_id IS NOT DISTINCT FROM $7")
            .bind(empresa.valor()).bind(campana.valor()).bind(revision.archivo).bind(revision.estado)
            .bind(&revision.huella).bind(revision.ahora).bind(anterior).execute(&mut *tx).await.map_err(traducir)?;
        if r.rows_affected() != 1 {
            return Err(ErrorGuardar::Version);
        }
        anotar(
            &mut tx,
            autor,
            empresa,
            "generar_pagina",
            campana.valor(),
            json!({"archivo_id":anterior}),
            json!({"archivo_id":revision.archivo,"origen":"generador","trabajo_id":revision.trabajo,
                "huella_generacion":revision.huella_generacion}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// La subida manual reemplaza la edición y exige una nueva revisión.
    async fn subir_pagina(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        archivo: Uuid,
    ) -> Result<bool, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let actual: Option<Option<Uuid>> = sqlx::query_scalar(SQL_PAGINA_ACTUAL)
            .bind(empresa.valor())
            .bind(campana.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let anterior = actual.ok_or(ErrorGuardar::NoExiste("campana"))?;
        if anterior == Some(archivo) {
            return Ok(false);
        }
        sqlx::query(SQL_SUBIR_PAGINA)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(archivo)
            .execute(&mut *tx)
            .await
            .map_err(traducir)?;
        anotar(
            &mut tx,
            autor,
            empresa,
            "subir_version",
            campana.valor(),
            json!({"archivo_id": anterior}),
            json!({"archivo_id": archivo, "origen": "subida"}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(true)
    }

    /// Si la página cambió, el filtro de SQL_REVISAR evita acreditar la revisión del archivo anterior.
    async fn revisar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        revision: &campanas_application::ports::RevisionDePagina,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        proteger_edicion(&mut tx, empresa, campana, revision.version_generada).await?;
        if let Some(ronda) = &revision.subida
            && candado(&mut tx, empresa, campana).await?.1 != ronda.version
        {
            return Err(ErrorGuardar::Version);
        }
        let r = sqlx::query(SQL_REVISAR)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(revision.estado)
            .bind(&revision.huella)
            .bind(revision.ahora)
            .bind(revision.archivo)
            .bind(revision.subida.is_some())
            .bind(revision.subida.as_ref().and_then(|s| s.anterior))
            .execute(&mut *tx)
            .await
            .map_err(traducir)?;
        if r.rows_affected() == 0 {
            return Err(ErrorGuardar::Version);
        }
        if let Some(s) = &revision.subida
            && !s.hallazgos.is_empty()
        {
            let filas = s
                .hallazgos
                .iter()
                .map(|h| {
                    json!({"tipo":h.tipo,"severidad":if h.bloquea{"bloqueante"}else{"aviso"},
                "origen":if h.ia{"ia"}else{"determinista"},"fragmento":h.cita,"sugerencia":h.sugerencia})
                })
                .collect::<Vec<_>>();
            sqlx::query("INSERT INTO campanas.landing_hallazgos(empresa_id,campana_id,archivo_id,creado_en,tipo,severidad,origen,fragmento,sugerencia,estado)
                SELECT $1,$2,$3,$4,tipo,severidad,origen,fragmento,sugerencia,'abierto' FROM jsonb_to_recordset($5::text::jsonb)
                    AS x(tipo text,severidad text,origen text,fragmento text,sugerencia text)")
                .bind(empresa.valor()).bind(campana.valor()).bind(revision.archivo).bind(revision.ahora)
                .bind(Value::Array(filas).to_string()).execute(&mut *tx).await.map_err(traducir)?;
        }
        anotar(
            &mut tx,
            autor,
            empresa,
            "revisar",
            campana.valor(),
            Value::Null,
            json!({"revision_estado": revision.estado}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Anota el paso 4 o el 5; el 5 deja aprobada la página `archivo` solo si sigue siendo la vigente.
    async fn completar_paso(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        p: &PasoCompletado,
    ) -> Result<(), ErrorGuardar> {
        let (quien, paso, archivo, ahora) = (p.quien, p.paso, p.archivo, p.ahora);
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        if paso == Clave::Aprobar {
            proteger_edicion(&mut tx, empresa, campana, p.version_generada).await?;
            let m = p.montaje.as_ref();
            if let Some(v) = m
                && candado(&mut tx, empresa, campana).await?.1 != v.version
            {
                return Err(ErrorGuardar::Version);
            }
            let r = sqlx::query(SQL_APROBAR)
                .bind(empresa.valor())
                .bind(campana.valor())
                .bind(archivo)
                .bind(ahora)
                .bind(m.map(|v| v.datos.to_string()))
                .bind(m.map(|v| v.ronda))
                .bind(m.map(|v| &v.huella))
                .execute(&mut *tx)
                .await
                .map_err(traducir)?;
            if r.rows_affected() == 0 {
                return Err(ErrorCampanas::PasoFueraDeOrden(1).into());
            }
        }
        sqlx::query(SQL_PASO)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(paso.como_texto())
            .bind(quien.valor())
            .bind(ahora)
            .execute(&mut *tx)
            .await
            .map_err(traducir)?;
        let accion = if paso == Clave::Aprobar {
            "aprobar_version"
        } else {
            "completar_paso"
        };
        anotar(
            &mut tx,
            autor,
            empresa,
            accion,
            campana.valor(),
            Value::Null,
            json!({"paso": paso.como_texto(), "archivo_id": archivo}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Marca la comprobación y, con las tres al día, deja la landing Publicada.
    async fn comprobar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        cual: &Comprobacion,
        ahora: OffsetDateTime,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (sql, accion, detalle) = match cual {
            Comprobacion::AbrioDominio { .. } => (
                "UPDATE campanas.landings l SET abrio_en=$3 FROM campanas.landing_pasos p
                WHERE l.empresa_id=$1 AND l.campana_id=$2 AND l.archivo_aprobado_id=$4 AND l.archivo_id=$4
                AND l.dominio_url=$5 AND l.ruta_url=$6 AND p.empresa_id=l.empresa_id AND p.campana_id=l.campana_id
                AND p.paso='aprobar' AND (l.abrio_en IS NULL OR l.abrio_en < p.completado_en)",
                "comprobar",json!({"clave":"abrio","origen":"dominio"}),
            ),
            Comprobacion::Abrio => (SQL_ABRIO, "comprobar", json!({"clave": "abrio"})),
            Comprobacion::Meta(_) => (SQL_META, "comprobar", json!({"clave": "meta"})),
            Comprobacion::Prueba(solicitante, dominio) => (
                SQL_PRUEBA,
                "prueba_recibida",
                json!({"dominio": dominio, "solicitado_por": solicitante.valor()}),
            ),
        };
        let mut q = sqlx::query(sql)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(ahora);
        if let Comprobacion::Meta(quien) = cual {
            q = q.bind(quien.valor());
        }
        if let Comprobacion::AbrioDominio {
            archivo,
            dominio,
            ruta,
        } = cual
        {
            q = q.bind(archivo).bind(dominio).bind(ruta);
        }
        let r = q.execute(&mut *tx).await.map_err(traducir)?;
        if r.rows_affected() == 0 {
            if matches!(cual, Comprobacion::AbrioDominio { .. }) {
                return Ok(());
            }
            return Err(ErrorGuardar::NoExiste("campana"));
        }
        sqlx::query(SQL_PUBLICAR_LANDING)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(ahora)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
        anotar(
            &mut tx,
            autor,
            empresa,
            accion,
            campana.valor(),
            Value::Null,
            detalle,
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Lee el registro y el archivo bajo el candado de la campaña para que el dominio decida si se puede publicar.
    async fn cambiar_estado(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        campana: CampanaId,
        hacia: EstadoCampana,
        cuenta_conectada: bool,
    ) -> Result<(), ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (estado, _, frase) = candado(&mut tx, empresa, campana).await?;
        let nuevo = match hacia {
            EstadoCampana::Publicada => {
                let nuevo = estado.publicar()?;
                let landing: Option<(String, bool, bool, bool)> = sqlx::query_as(SQL_LANDING_PARA_PUBLICAR)
                    .bind(empresa.valor())
                    .bind(campana.valor())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(error_almacen)?;
                let landing = match landing {
                    Some((registro, con_archivo, publicada, consentimiento)) => Some(LandingParaPublicar {
                        registro: Registro::desde_texto(&registro)
                            .ok_or_else(|| ErrorAlmacen::Interno("registro desconocido".into()))?,
                        con_archivo,
                        publicada,
                        consentimiento,
                    }),
                    None => None,
                };
                let motivos = falta_para_publicar(cuenta_conectada, frase.as_deref(), landing);
                if !motivos.is_empty() {
                    return Err(ErrorCampanas::FaltaParaPublicar(motivos).into());
                }
                nuevo
            }
            EstadoCampana::Terminada => estado.terminar()?,
            EstadoCampana::Borrador => {
                return Err(ErrorCampanas::Transicion {
                    desde: estado.como_texto(),
                    hacia: "borrador",
                }
                .into());
            }
        };
        let vinculada: bool = sqlx::query_scalar(SQL_ESTADO)
            .bind(empresa.valor())
            .bind(campana.valor())
            .bind(nuevo.como_texto())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
        let accion = if nuevo == EstadoCampana::Publicada {
            "publicar"
        } else {
            "terminar"
        };
        anotar(
            &mut tx,
            autor,
            empresa,
            accion,
            campana.valor(),
            json!({"estado": estado.como_texto()}),
            json!({"estado": nuevo.como_texto()}),
        )
        .await?;
        if vinculada && nuevo == EstadoCampana::Publicada {
            self.reprocesar(&mut tx, empresa).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }

    /// Anota `registro_con_marca_invalida` (actor `sistema`), sin datos de la persona.
    async fn anotar_marca_invalida(
        &self,
        empresa: EmpresaId,
        campana: CampanaId,
    ) -> Result<(), ErrorAlmacen> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        anotar(
            &mut tx,
            &Autor::sistema(),
            empresa,
            "registro_con_marca_invalida",
            campana.valor(),
            Value::Null,
            json!({"marca_prueba": "invalida"}),
        )
        .await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(())
    }
}

#[path = "escritura_disenos.rs"]
mod disenos;
