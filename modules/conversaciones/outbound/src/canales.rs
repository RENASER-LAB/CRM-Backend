//! Lado de escritura de los canales de redes (spec 026): da de alta y edita canales de Facebook, Instagram y TikTok en PostgreSQL.
//! Cada operación es UNA transacción fijada a su empresa y anota su fila de `conversaciones.auditoria` en esa MISMA transacción.
//! Editar exige la versión que se leyó (`UPDATE … WHERE version = …`) y no toca los canales de WhatsApp, que se editan por su línea.
//! En lo auditado van el nombre, la marca, el estado y la autorización; nunca un secreto (el canal no guarda ninguno).

use crate::auditoria;
use crate::duplicados::{self, Repetido};
use crate::escritura::EscrituraChatsPg;
use crate::filas::FilaCanal;
use conversaciones_application::CanalVista;
use conversaciones_application::ports::outbound::{ErrorGuardar, GuardarCanal};
use conversaciones_domain::{CambiosCanal, NuevoCanal};
use kernel::{Autor, Cambios, CanalId, EmpresaId, ErrorAlmacen, MarcaId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use serde_json::{Value, json};
use sqlx::FromRow;
use uuid::Uuid;

/// Crea el canal (nace `conectado`, que es el valor por defecto) y devuelve cómo quedó, en UNA sentencia.
const SQL_CREAR: &str = concat!(
    "INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo, marca_id, requiere_autorizacion)
     VALUES ($1, $2, $3, $4, $5, $6) RETURNING ",
    columnas_canal!()
);

/// Cambia el canal solo si su versión es la que se leyó y no es de WhatsApp. Las banderas (`$4`, `$6`, `$8`, `$10`) dicen qué
/// campos cambian: así se distingue «no vino» de «vino vacío». Devuelve cómo quedó y lo que valía antes, para la auditoría.
const SQL_EDITAR: &str = concat!(
    "UPDATE conversaciones.canales SET
        nombre = CASE WHEN $4::boolean THEN $5::text ELSE nombre END,
        marca_id = CASE WHEN $6::boolean THEN $7::uuid ELSE marca_id END,
        estado = CASE WHEN $8::boolean THEN $9::text ELSE estado END,
        requiere_autorizacion = CASE WHEN $10::boolean THEN $11::boolean ELSE requiere_autorizacion END,
        version = version + 1
     WHERE empresa_id = $1 AND id = $2 AND version = $3 AND plataforma <> 'whatsapp'
     RETURNING ",
    columnas_canal!(),
    ", old.nombre AS antes_nombre, old.marca_id AS antes_marca_id, old.estado AS antes_estado,
       old.requiere_autorizacion AS antes_requiere_autorizacion"
);

/// Cómo quedó un canal editado y lo que valía antes de lo que se puede cambiar.
#[derive(FromRow)]
struct FilaEditada {
    #[sqlx(flatten)]
    ahora: FilaCanal,
    antes_nombre: String,
    antes_marca_id: Option<Uuid>,
    antes_estado: String,
    antes_requiere_autorizacion: bool,
}

/// Traduce el error de escribir un canal por el nombre de su restricción: la cuenta (plataforma e `id_externo`) repetida es «ya
/// existe» y una marca que no es de la empresa es «marca no existe».
fn error_de_canal(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "canales_externo_unico") {
        ErrorGuardar::YaExiste("id_externo")
    } else if viola_foranea(&e, "canales_marca") {
        ErrorGuardar::MarcaNoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

/// Los cambios de lo de antes a lo de ahora por campo (queda solo lo que cambió).
fn diferencias(
    campos: impl IntoIterator<Item = (&'static str, Value, Value)>,
) -> Result<Cambios, ErrorAlmacen> {
    Cambios::diferencias(campos)
        .map_err(|e| ErrorAlmacen::Interno(format!("auditoría de chats inválida: {e}")))
}

impl GuardarCanal for EscrituraChatsPg {
    /// [`SQL_CREAR`] y la fila `crear` de la entidad `canal`, en una transacción; devuelve cómo quedó.
    async fn crear_canal(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevoCanal,
    ) -> Result<CanalVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let creado = sqlx::query_as(SQL_CREAR)
            .bind(empresa.valor())
            .bind(n.red.codigo())
            .bind(n.nombre.como_texto())
            .bind(n.id_externo.como_texto())
            .bind(n.marca.map(MarcaId::valor))
            .bind(n.requiere_autorizacion)
            .fetch_one(&mut *tx)
            .await;
        let fila: FilaCanal = match creado {
            Ok(fila) => fila,
            Err(e) => {
                let cuenta = Repetido::Cuenta {
                    plataforma: n.red.codigo(),
                    id_externo: n.id_externo.como_texto(),
                };
                return Err(
                    duplicados::resolver(&self.pool, empresa, tx, error_de_canal(e), &[cuenta]).await,
                );
            }
        };
        let vista = fila.a_vista()?;
        let despues = json!({
            "plataforma": n.red.codigo(), "nombre": n.nombre.como_texto(), "id_externo": n.id_externo.como_texto(),
            "marca_id": n.marca.map(MarcaId::valor), "estado": "conectado",
            "requiere_autorizacion": n.requiere_autorizacion,
        });
        let evento = auditoria::evento(
            empresa,
            autor,
            "crear",
            ENTIDAD_CANAL,
            Some(vista.id.valor()),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(vista)
    }

    /// El `UPDATE` con versión de [`SQL_EDITAR`]; si no toca ninguna fila, una lectura dice si el canal no existe, es de WhatsApp o
    /// cambió. Anota la fila `editar` con lo que cambió y devuelve cómo quedó.
    async fn editar_canal(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        canal: CanalId,
        version: Version,
        c: &CambiosCanal,
    ) -> Result<CanalVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaEditada> = sqlx::query_as(SQL_EDITAR)
            .bind(empresa.valor())
            .bind(canal.valor())
            .bind(version.0)
            .bind(c.nombre.is_some())
            .bind(c.nombre.as_ref().map(|n| n.como_texto()))
            .bind(c.marca.is_some())
            .bind(c.marca.flatten().map(MarcaId::valor))
            .bind(c.estado.is_some())
            .bind(c.estado.map(|e| e.codigo()))
            .bind(c.requiere_autorizacion.is_some())
            .bind(c.requiere_autorizacion)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_de_canal)?;
        let Some(f) = fila else {
            let existe: Option<String> = sqlx::query_scalar(
                "SELECT plataforma FROM conversaciones.canales WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(canal.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            return Err(match existe.as_deref() {
                None => ErrorGuardar::NoExiste,
                Some("whatsapp") => ErrorGuardar::CanalDeWhatsapp,
                Some(_) => ErrorGuardar::ConflictoVersion,
            });
        };
        let vista = f.ahora.a_vista()?;
        let campos = [
            ("nombre", json!(f.antes_nombre), json!(vista.nombre)),
            (
                "marca_id",
                json!(f.antes_marca_id),
                json!(vista.marca_id.map(MarcaId::valor)),
            ),
            ("estado", json!(f.antes_estado), json!(vista.estado.codigo())),
            (
                "requiere_autorizacion",
                json!(f.antes_requiere_autorizacion),
                json!(vista.requiere_autorizacion),
            ),
        ];
        let evento = auditoria::evento(
            empresa,
            autor,
            "editar",
            ENTIDAD_CANAL,
            Some(vista.id.valor()),
            diferencias(campos)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(vista)
    }
}

/// Lo que cambia es un canal: su `entidad_id` es el id del canal, como lo nombra la API (`…/canales/{c}`).
const ENTIDAD_CANAL: &str = "canal";
