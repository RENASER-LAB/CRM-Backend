//! Lado de la administración del adaptador de chats: da de alta y edita números, plantillas y respuestas rápidas en PostgreSQL.
//! Cada operación corre en una transacción fijada a su empresa y anota su fila de `conversaciones.auditoria` en esa MISMA
//! transacción. Editar exige la versión que se leyó (`UPDATE … WHERE version = …`). En lo auditado van ids, nombres de negocio y
//! lo que cambió; nunca el texto de una plantilla o respuesta ni el teléfono.

use crate::auditoria::{self};
use crate::duplicados::{self, Repetido};
use crate::escritura::EscrituraChatsPg;
use crate::filas::{FilaLinea, FilaPlantilla};
use conversaciones_application::ports::outbound::{
    ErrorGuardar, GuardarLinea, GuardarPlantilla, GuardarRespuestaRapida,
};
use conversaciones_application::{LineaVista, PlantillaVista, RespuestaRapidaVista};
use conversaciones_domain::{
    CambiosLinea, CambiosPlantilla, CambiosRespuesta, NuevaLinea, NuevaPlantilla, NuevaRespuesta,
};
use kernel::{Autor, Cambios, CanalId, EmpresaId, ErrorAlmacen, PlantillaId, UsuarioId, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

/// Crea el canal, la línea y sus usos en UNA sentencia. Hasta conectar Meta, el `id_externo` del canal es el teléfono. La marca
/// (`$5`) va en la línea y en su canal, que es donde la lee la API pública de canales (spec 026).
const SQL_CREAR_LINEA: &str = "WITH c AS (
        INSERT INTO conversaciones.canales (empresa_id, plataforma, nombre, id_externo, marca_id)
        VALUES ($1, 'whatsapp', $2, $3, $5) RETURNING id),
    l AS (
        INSERT INTO conversaciones.lineas_whatsapp (empresa_id, canal_id, telefono_e164, responsable_id, marca_id, client_id)
        SELECT $1, c.id, $3, $4, $5, $6 FROM c RETURNING canal_id),
    u AS (
        INSERT INTO conversaciones.linea_usos (empresa_id, canal_id, uso)
        SELECT $1, l.canal_id, uso FROM l, unnest($7::text[]) AS uso)
    SELECT canal_id FROM l";

/// Cambia el número solo si su versión es la que se leyó. Las banderas (`$4`, `$6`, `$8`) dicen qué campos cambian: así se
/// distingue «no vino» de «vino vacío». Devuelve lo de antes y lo de ahora, para la auditoría.
const SQL_EDITAR_LINEA: &str = "UPDATE conversaciones.lineas_whatsapp SET
        responsable_id = CASE WHEN $4::boolean THEN $5::uuid ELSE responsable_id END,
        marca_id = CASE WHEN $6::boolean THEN $7::uuid ELSE marca_id END,
        client_id = CASE WHEN $8::boolean THEN $9::text ELSE client_id END,
        version = version + 1
    WHERE empresa_id = $1 AND canal_id = $2 AND version = $3
    RETURNING old.responsable_id, responsable_id, old.marca_id, marca_id, old.client_id, client_id";

type CambiosDeLinea = (
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<String>,
    Option<String>,
);

const SQL_PLANTILLA: &str = "id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta, version";
/// La fila de editar una plantilla: los ocho campos de [`FilaPlantilla`] seguidos de lo que valían antes el nombre, el idioma,
/// la categoría y el estado. Va plana: una tupla dentro de otra la lee PostgreSQL como un registro y no como columnas.
type FilaEditada = (
    Uuid,
    Uuid,
    String,
    String,
    String,
    String,
    String,
    i32,
    String,
    String,
    String,
    String,
);

/// Traduce el error de escribir un número por el nombre de su restricción: el teléfono (también el del canal) o el `client_id`
/// repetidos son «ya existe» y una marca que no es de la empresa (la clave foránea del canal) es «marca no existe».
fn error_de_linea(e: sqlx::Error) -> ErrorGuardar {
    if viola_foranea(&e, "canales_marca") {
        ErrorGuardar::MarcaNoExiste
    } else if viola_unica(&e, "lineas_telefono_unico") || viola_unica(&e, "canales_externo_unico") {
        ErrorGuardar::YaExiste("teléfono")
    } else if viola_unica(&e, "lineas_cliente_unico") {
        ErrorGuardar::YaExiste("client_id")
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

fn error_de_plantilla(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "plantillas_pkey") || viola_unica(&e, "plantillas_unica") {
        ErrorGuardar::YaExiste("nombre")
    } else if viola_foranea(&e, "plantillas_linea") {
        ErrorGuardar::LineaNoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

/// Los cambios de un `antes` a un `despues` por campo (`diferencias` deja solo lo que cambió).
fn diferencias(
    campos: impl IntoIterator<Item = (&'static str, Value, Value)>,
) -> Result<Cambios, ErrorAlmacen> {
    Cambios::diferencias(campos)
        .map_err(|e| ErrorAlmacen::Interno(format!("auditoría de chats inválida: {e}")))
}

/// Cómo quedó un número, dentro de la transacción en curso.
async fn linea_de(
    con: &mut PgConnection,
    empresa: EmpresaId,
    canal: Uuid,
) -> Result<LineaVista, ErrorAlmacen> {
    let fila: FilaLinea = sqlx::query_as(linea_sql!("AND l.canal_id = $2"))
        .bind(empresa.valor())
        .bind(canal)
        .fetch_one(con)
        .await
        .map_err(error_almacen)?;
    Ok(fila.into())
}

impl GuardarLinea for EscrituraChatsPg {
    /// Una sola sentencia ([`SQL_CREAR_LINEA`]) y la fila `crear`; devuelve cómo quedó con [`linea_de`].
    async fn crear_linea(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevaLinea,
    ) -> Result<LineaVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let usos: Vec<&str> = n.usos.iter().map(|u| u.como_texto()).collect();
        let creada = sqlx::query_scalar(SQL_CREAR_LINEA)
            .bind(empresa.valor())
            .bind(n.nombre.como_texto())
            .bind(n.telefono.como_texto())
            .bind(n.responsable.map(UsuarioId::valor))
            .bind(n.marca)
            .bind(n.cliente.as_ref().map(|c| c.como_texto()))
            .bind(&usos)
            .fetch_one(&mut *tx)
            .await;
        let canal: Uuid = match creada {
            Ok(canal) => canal,
            Err(e) => {
                let mut repetidos = vec![Repetido::Telefono(n.telefono.como_texto())];
                repetidos.extend(n.cliente.as_ref().map(|c| Repetido::ClienteBot(c.como_texto())));
                return Err(
                    duplicados::resolver(&self.pool, empresa, tx, error_de_linea(e), &repetidos).await,
                );
            }
        };
        let despues = json!({
            "nombre": n.nombre.como_texto(), "marca_id": n.marca, "responsable_id": n.responsable.map(UsuarioId::valor),
            "client_id": n.cliente.as_ref().map(|c| c.como_texto()), "usos": usos,
        });
        let evento = auditoria::evento(
            empresa,
            autor,
            "crear",
            "linea",
            Some(canal),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        let vista = linea_de(&mut tx, empresa, canal).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(vista)
    }

    /// El `UPDATE` con versión de [`SQL_EDITAR_LINEA`]; si no toca ninguna fila, una lectura dice si no existe o cambió. Después
    /// el nombre (en el canal) y los usos (se reemplazan enteros), la fila `editar` con lo que cambió y cómo quedó.
    async fn editar_linea(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        linea: CanalId,
        version: Version,
        c: &CambiosLinea,
    ) -> Result<LineaVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cliente = c.cliente.as_ref().map(|x| x.as_ref().map(|c| c.como_texto()));
        let editada = sqlx::query_as(SQL_EDITAR_LINEA)
            .bind(empresa.valor())
            .bind(linea.valor())
            .bind(version.0)
            .bind(c.responsable.is_some())
            .bind(c.responsable.flatten().map(UsuarioId::valor))
            .bind(c.marca.is_some())
            .bind(c.marca.flatten())
            .bind(cliente.is_some())
            .bind(cliente.flatten())
            .fetch_optional(&mut *tx)
            .await;
        let fila: Option<CambiosDeLinea> = match editada {
            Ok(fila) => fila,
            Err(e) => {
                let repetidos: Vec<_> = cliente.flatten().map(Repetido::ClienteBot).into_iter().collect();
                return Err(
                    duplicados::resolver(&self.pool, empresa, tx, error_de_linea(e), &repetidos).await,
                );
            }
        };
        let Some((r_antes, r_ahora, m_antes, m_ahora, c_antes, c_ahora)) = fila else {
            let existe: Option<i32> = sqlx::query_scalar(
                "SELECT version FROM conversaciones.lineas_whatsapp WHERE empresa_id = $1 AND canal_id = $2",
            )
            .bind(empresa.valor())
            .bind(linea.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            return Err(if existe.is_some() {
                ErrorGuardar::ConflictoVersion
            } else {
                ErrorGuardar::NoExiste
            });
        };
        let mut campos = vec![
            ("responsable_id", json!(r_antes), json!(r_ahora)),
            ("marca_id", json!(m_antes), json!(m_ahora)),
            ("client_id", json!(c_antes), json!(c_ahora)),
        ];
        if c.marca.is_some() {
            // La marca vive también en el canal (la lee la API pública de canales): se cambia en la misma transacción.
            sqlx::query("UPDATE conversaciones.canales SET marca_id = $3 WHERE empresa_id = $1 AND id = $2")
                .bind(empresa.valor())
                .bind(linea.valor())
                .bind(c.marca.flatten())
                .execute(&mut *tx)
                .await
                .map_err(error_de_linea)?;
        }
        if let Some(nombre) = &c.nombre {
            let antes: Option<String> = sqlx::query_scalar(
                "UPDATE conversaciones.canales SET nombre = $3 WHERE empresa_id = $1 AND id = $2 RETURNING old.nombre",
            )
            .bind(empresa.valor())
            .bind(linea.valor())
            .bind(nombre.como_texto())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            campos.push(("nombre", json!(antes), json!(nombre.como_texto())));
        }
        if let Some(usos) = &c.usos {
            let antes: Vec<String> = sqlx::query_scalar(
                "DELETE FROM conversaciones.linea_usos WHERE empresa_id = $1 AND canal_id = $2 RETURNING uso",
            )
            .bind(empresa.valor())
            .bind(linea.valor())
            .fetch_all(&mut *tx)
            .await
            .map_err(error_almacen)?;
            let nuevos: Vec<&str> = usos.iter().map(|u| u.como_texto()).collect();
            sqlx::query(
                "INSERT INTO conversaciones.linea_usos (empresa_id, canal_id, uso) SELECT $1, $2, uso FROM unnest($3::text[]) AS uso",
            )
            .bind(empresa.valor())
            .bind(linea.valor())
            .bind(&nuevos)
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
            let (mut a, mut d) = (antes, nuevos.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
            a.sort();
            d.sort();
            campos.push(("usos", json!(a), json!(d)));
        }
        let evento = auditoria::evento(
            empresa,
            autor,
            "editar",
            "linea",
            Some(linea.valor()),
            diferencias(campos)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        let vista = linea_de(&mut tx, empresa, linea.valor()).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(vista)
    }
}

/// Pasa la fila de una plantilla a la vista.
fn plantilla_vista(
    (id, canal, nombre, idioma, categoria, cuerpo, estado_meta, version): FilaPlantilla,
) -> PlantillaVista {
    PlantillaVista {
        id: PlantillaId::desde(id),
        linea_id: CanalId::desde(canal),
        nombre,
        idioma,
        categoria,
        cuerpo,
        estado_meta,
        version: Version(version),
    }
}

impl GuardarPlantilla for EscrituraChatsPg {
    /// Inserta la plantilla en su número (la clave foránea compuesta rechaza un número de otra empresa) y anota `crear`.
    async fn crear_plantilla(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevaPlantilla,
    ) -> Result<PlantillaVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: FilaPlantilla = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO conversaciones.plantillas (empresa_id, canal_id, nombre, idioma, categoria, cuerpo, estado_meta)
             VALUES ($1, $2, $3, $4, $5, $6, $7) RETURNING {SQL_PLANTILLA}"
        )))
        .bind(empresa.valor())
        .bind(n.linea.valor())
        .bind(n.nombre.como_texto())
        .bind(n.idioma.como_texto())
        .bind(n.categoria.codigo())
        .bind(n.cuerpo.como_texto())
        .bind(n.estado.codigo())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_de_plantilla)?;
        let despues = json!({"linea_id": n.linea.valor(), "nombre": n.nombre.como_texto(), "idioma": n.idioma.como_texto(),
                             "categoria": n.categoria.codigo(), "estado_meta": n.estado.codigo()});
        let evento = auditoria::evento(
            empresa,
            autor,
            "crear",
            "plantilla",
            Some(fila.0),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(plantilla_vista(fila))
    }

    /// `UPDATE … WHERE version = …` con `COALESCE` (lo que no vino no cambia); devuelve lo de antes para la auditoría. Si cambia
    /// el nombre, el idioma, la categoría o el cuerpo y no viene un `estado_meta`, la plantilla vuelve a `pendiente` (Meta tiene
    /// que aprobar el texto nuevo); el `estado_meta` explícito solo lo manda el caso de uso para admin-plataforma. Sin fila, una
    /// lectura dice si no existe o cambió.
    async fn editar_plantilla(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        plantilla: PlantillaId,
        version: Version,
        c: &CambiosPlantilla,
    ) -> Result<PlantillaVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<FilaEditada> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "UPDATE conversaciones.plantillas SET
                 nombre = COALESCE($4, nombre), idioma = COALESCE($5, idioma), categoria = COALESCE($6, categoria),
                 cuerpo = COALESCE($7, cuerpo), version = version + 1,
                 estado_meta = CASE
                     WHEN $8::text IS NOT NULL THEN $8::text
                     WHEN COALESCE($4, nombre) IS DISTINCT FROM nombre OR COALESCE($5, idioma) IS DISTINCT FROM idioma
                       OR COALESCE($6, categoria) IS DISTINCT FROM categoria OR COALESCE($7, cuerpo) IS DISTINCT FROM cuerpo
                         THEN 'pendiente'
                     ELSE estado_meta END
             WHERE empresa_id = $1 AND id = $2 AND version = $3
             RETURNING {SQL_PLANTILLA}, old.nombre, old.idioma, old.categoria, old.estado_meta"
        )))
        .bind(empresa.valor())
        .bind(plantilla.valor())
        .bind(version.0)
        .bind(c.nombre.as_ref().map(|x| x.como_texto()))
        .bind(c.idioma.as_ref().map(|x| x.como_texto()))
        .bind(c.categoria.map(|x| x.codigo()))
        .bind(c.cuerpo.as_ref().map(|x| x.como_texto()))
        .bind(c.estado.map(|x| x.codigo()))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_de_plantilla)?;
        let Some((id, canal, n, i, cat, cuerpo, est, v, nombre, idioma, categoria, estado)) = fila else {
            let existe: Option<i32> = sqlx::query_scalar(
                "SELECT version FROM conversaciones.plantillas WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(plantilla.valor())
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            return Err(if existe.is_some() {
                ErrorGuardar::ConflictoVersion
            } else {
                ErrorGuardar::NoExiste
            });
        };
        let fila: FilaPlantilla = (id, canal, n, i, cat, cuerpo, est, v);
        let cambios = diferencias([
            ("nombre", json!(nombre), json!(fila.2)),
            ("idioma", json!(idioma), json!(fila.3)),
            ("categoria", json!(categoria), json!(fila.4)),
            ("estado_meta", json!(estado), json!(fila.6)),
            ("cuerpo_editado", json!(false), json!(c.cuerpo.is_some())),
        ])?;
        let evento = auditoria::evento(empresa, autor, "editar", "plantilla", Some(fila.0), cambios);
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(plantilla_vista(fila))
    }
}

impl GuardarRespuestaRapida for EscrituraChatsPg {
    /// Inserta la respuesta rápida y anota `crear` (con su título, sin el texto).
    async fn crear_respuesta_rapida(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        n: &NuevaRespuesta,
    ) -> Result<RespuestaRapidaVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let (id, version): (Uuid, i32) = sqlx::query_as(
            "INSERT INTO conversaciones.respuestas_rapidas (empresa_id, titulo, texto) VALUES ($1, $2, $3) RETURNING id, version",
        )
        .bind(empresa.valor())
        .bind(n.titulo.como_texto())
        .bind(n.texto.como_texto())
        .fetch_one(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let despues = json!({"titulo": n.titulo.como_texto()});
        let evento = auditoria::evento(
            empresa,
            autor,
            "crear",
            "respuesta_rapida",
            Some(id),
            auditoria::cambios(Value::Null, despues)?,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(RespuestaRapidaVista {
            id,
            titulo: n.titulo.como_texto().to_owned(),
            texto: n.texto.como_texto().to_owned(),
            version: Version(version),
        })
    }

    /// `UPDATE … WHERE version = …` con `COALESCE`; sin fila, una lectura dice si no existe o cambió.
    async fn editar_respuesta_rapida(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        respuesta: Uuid,
        version: Version,
        c: &CambiosRespuesta,
    ) -> Result<RespuestaRapidaVista, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let fila: Option<(String, String, i32, String)> = sqlx::query_as(
            "UPDATE conversaciones.respuestas_rapidas SET
                 titulo = COALESCE($4, titulo), texto = COALESCE($5, texto), version = version + 1
             WHERE empresa_id = $1 AND id = $2 AND version = $3
             RETURNING titulo, texto, version, old.titulo",
        )
        .bind(empresa.valor())
        .bind(respuesta)
        .bind(version.0)
        .bind(c.titulo.as_ref().map(|x| x.como_texto()))
        .bind(c.texto.as_ref().map(|x| x.como_texto()))
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_almacen)?;
        let Some((titulo, texto, nueva, titulo_antes)) = fila else {
            let existe: Option<i32> = sqlx::query_scalar(
                "SELECT version FROM conversaciones.respuestas_rapidas WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(respuesta)
            .fetch_optional(&mut *tx)
            .await
            .map_err(error_almacen)?;
            return Err(if existe.is_some() {
                ErrorGuardar::ConflictoVersion
            } else {
                ErrorGuardar::NoExiste
            });
        };
        let cambios = diferencias([
            ("titulo", json!(titulo_antes), json!(titulo)),
            ("texto_editado", json!(false), json!(c.texto.is_some())),
        ])?;
        let evento = auditoria::evento(
            empresa,
            autor,
            "editar",
            "respuesta_rapida",
            Some(respuesta),
            cambios,
        );
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(RespuestaRapidaVista {
            id: respuesta,
            titulo,
            texto,
            version: Version(nueva),
        })
    }
}
