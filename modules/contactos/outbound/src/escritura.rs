//! Lado de los comandos del adaptador de contactos: escribe en PostgreSQL con seguridad por fila. Toda operación corre en
//! una transacción fijada a su empresa ([`transaccion_de`]): las políticas solo dejan ver y escribir esa empresa. Implementa
//! [`GuardarContacto`], [`GuardarConsentimiento`] y [`RegistrarAuditoria`]; cada cambio anota su fila de
//! `contactos.auditoria` en esa MISMA transacción (015-R12). Lo que solo lee está en `lectura.rs`.

use crate::auditoria::{self, FilaCambio};
use crate::filas::leer_fila;
use contactos_application::ports::outbound::{
    ErrorAceptar, ErrorGuardar, GuardarAceptacionDeLanding, GuardarConsentimiento, GuardarContacto,
    GuardarIdentidad,
};
use contactos_domain::{
    AceptacionValida, CambiosContacto, Consentimiento, Contacto, FUENTE_DE_LANDING, IdentidadId,
    NuevaIdentidad, NuevoConsentimiento, NuevoContacto, Telefono,
};
use kernel::{Autor, ContactoId, EmpresaId, ErrorAlmacen, EventoAuditoria, RegistrarAuditoria, Version};
use plataforma::bd::{error_almacen, transaccion_de, viola_foranea, viola_unica};
use sqlx::PgConnection;
use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

/// Cuántas veces se intenta buscar o crear por teléfono cuando otro pedido a la vez creó el mismo: la segunda ya lo
/// encuentra. El tercero es solo margen; si se agotan, el error es «no disponible» (se puede reintentar).
const INTENTOS_DE_BUSCAR_O_CREAR: usize = 3;

/// Escribe un contacto (`UPDATE` con `RETURNING`) y devuelve cómo quedó, con los valores de antes, en una sola sentencia: la
/// escritura va en un `WITH` y el `SELECT` lee su `RETURNING` con las identidades y el consentimiento.
macro_rules! contacto_escrito_sql {
    ($escritura:literal) => {
        concat!(
            "WITH escrita AS (",
            $escritura,
            " RETURNING c.empresa_id, c.id, c.nombre, c.tipo_documento, c.numero_documento, c.version, c.creado_en,
                        v.nombre AS nombre_antes, v.tipo_documento AS tipo_documento_antes,
                        v.numero_documento AS numero_documento_antes) ",
            contacto_sql!(
                "escrita",
                ", c.nombre_antes, c.tipo_documento_antes, c.numero_documento_antes"
            )
        )
    };
}

/// Escritura de contactos en PostgreSQL.
#[derive(Clone)]
pub struct EscrituraContactosPg {
    pool: PgPool,
}

impl EscrituraContactosPg {
    /// Arma el adaptador de escritura sobre el pool de `apps/api`; lo usa `ServicioComandosContactos` como su almacén.
    pub fn nuevo(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Traduce el error de escribir por el nombre de su restricción.
fn error_al_guardar(e: sqlx::Error) -> ErrorGuardar {
    if viola_unica(&e, "identidades_unicas") {
        ErrorGuardar::IdentidadRepetida
    } else if viola_unica(&e, "contactos_documento_unico") {
        ErrorGuardar::DocumentoRepetido
    } else if viola_foranea(&e, "consentimientos_contacto") {
        ErrorGuardar::NoExiste
    } else {
        ErrorGuardar::Almacen(error_almacen(e))
    }
}

/// El contacto recién escrito no aparece al leerlo: no puede pasar dentro de la misma transacción.
fn no_aparece() -> ErrorGuardar {
    ErrorGuardar::Almacen(ErrorAlmacen::Interno("contacto recién escrito no aparece".into()))
}

impl GuardarContacto for EscrituraContactosPg {
    /// En una transacción fijada a la empresa: un solo `WITH` inserta el contacto y todas sus identidades (principales), lo
    /// lee con [`leer_fila`] y anota `crear`. Si una identidad o el documento ya existen, la base rechaza la sentencia
    /// entera por su restricción única y no queda ni el contacto.
    async fn crear(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        nuevo: &NuevoContacto,
    ) -> Result<Contacto, ErrorGuardar> {
        let (tipos, valores): (Vec<&str>, Vec<&str>) = nuevo
            .identidades()
            .into_iter()
            .map(|(t, v)| (t.como_texto(), v))
            .unzip();
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let id: Uuid = sqlx::query_scalar(
            "WITH nuevo AS (
                 INSERT INTO contactos.contactos (empresa_id, nombre, tipo_documento, numero_documento)
                 VALUES ($1, $2, $3, $4)
                 RETURNING id),
             identidades AS (
                 INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal)
                 SELECT $1, nuevo.id, i.tipo, i.valor, true
                 FROM nuevo, unnest($5::text[], $6::text[]) AS i(tipo, valor))
             SELECT id FROM nuevo",
        )
        .bind(empresa.valor())
        .bind(nuevo.nombre.as_ref().map(|n| n.como_texto()))
        .bind(nuevo.documento.as_ref().map(|d| d.tipo.como_texto()))
        .bind(nuevo.documento.as_ref().map(|d| d.numero.como_texto()))
        .bind(tipos)
        .bind(valores)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let fila = leer_fila(&mut tx, empresa, ContactoId::desde(id))
            .await?
            .ok_or_else(no_aparece)?;
        let contacto = fila.a_contacto()?;
        auditoria::anotar(&mut tx, &auditoria::al_crear(autor, empresa, &contacto)?).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(contacto)
    }

    /// Un solo `UPDATE … RETURNING` que exige la versión, ya con las identidades, el consentimiento y los valores de antes
    /// (se lee la fila de antes con `FROM` sobre la misma tabla: ve la fila sin cambiar). Anota `editar` con lo que cambió.
    /// Si no toca filas, lee con [`leer_fila`] para decir si no existe o si la versión cambió (solo en ese camino hay una
    /// segunda sentencia).
    async fn editar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        cambios: &CambiosContacto,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let nombre = cambios
            .nombre
            .as_ref()
            .and_then(|n| n.as_ref().map(|n| n.como_texto()));
        let tipo = cambios
            .documento
            .as_ref()
            .and_then(|d| d.as_ref().map(|d| d.tipo.como_texto()));
        let numero = cambios
            .documento
            .as_ref()
            .and_then(|d| d.as_ref().map(|d| d.numero.como_texto()));
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let cambiada: Option<FilaCambio> = sqlx::query_as(contacto_escrito_sql!(
            "UPDATE contactos.contactos c SET
                nombre = CASE WHEN $3 THEN $4 ELSE c.nombre END,
                tipo_documento = CASE WHEN $5 THEN $6 ELSE c.tipo_documento END,
                numero_documento = CASE WHEN $5 THEN $7 ELSE c.numero_documento END,
                version = c.version + 1,
                actualizado_en = now()
             FROM contactos.contactos v
             WHERE c.empresa_id = $1 AND c.id = $2 AND c.version = $8
               AND v.empresa_id = c.empresa_id AND v.id = c.id"
        ))
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(cambios.nombre.is_some())
        .bind(nombre)
        .bind(cambios.documento.is_some())
        .bind(tipo)
        .bind(numero)
        .bind(version.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let Some(cambio) = cambiada else {
            let existe = leer_fila(&mut tx, empresa, contacto).await?.is_some();
            tx.commit().await.map_err(error_almacen)?;
            return Err(if existe {
                ErrorGuardar::ConflictoVersion
            } else {
                ErrorGuardar::NoExiste
            });
        };
        let documento_antes = cambio
            .tipo_documento_antes
            .as_deref()
            .zip(cambio.numero_documento_antes.as_deref());
        let nuevo = cambio.fila.a_contacto()?;
        if let Some(evento) = auditoria::al_editar(
            autor,
            empresa,
            &nuevo,
            cambio.nombre_antes.as_deref(),
            documento_antes,
        )? {
            auditoria::anotar(&mut tx, &evento).await?;
        }
        tx.commit().await.map_err(error_almacen)?;
        Ok(nuevo)
    }

    /// Un solo `WITH` en una transacción ([`buscar_o_crear_en`]): devuelve el contacto que ya tiene ese teléfono o lo crea con él
    /// como identidad principal. Si otro pedido a la vez creó el mismo teléfono, la base rechaza el `INSERT` de la identidad por
    /// `identidades_unicas`, esta transacción se deshace entera (no queda un contacto huérfano) y se vuelve a buscar: ahora el
    /// contacto del otro ya está confirmado. Anota `crear` solo cuando crea.
    async fn buscar_o_crear_por_telefono(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
    ) -> Result<(Contacto, bool), ErrorGuardar> {
        for _ in 0..INTENTOS_DE_BUSCAR_O_CREAR {
            let mut tx = transaccion_de(&self.pool, empresa).await?;
            // Perdió la carrera: la transacción se deshace al soltarla y el siguiente intento encuentra al ganador.
            let Some((contacto, creado)) = buscar_o_crear_en(&mut tx, autor, empresa, telefono).await? else {
                continue;
            };
            tx.commit().await.map_err(error_almacen)?;
            return Ok((contacto, creado));
        }
        // Perder la carrera tres veces seguidas no es una falla interna: el contacto del que ganó existe, pero no se pudo
        // leer a tiempo. Se responde «no disponible» (503) y quien llama puede reintentar.
        Err(ErrorGuardar::Almacen(ErrorAlmacen::NoDisponible))
    }
}

/// Busca o crea el contacto con ese teléfono dentro de la transacción ya abierta: devuelve el contacto y si lo creó esta llamada, y
/// anota `crear` solo cuando crea. `None` si otro pedido a la vez creó el mismo teléfono (la base rechaza la identidad por
/// `identidades_unicas` y la transacción queda inservible: quien llama la suelta y vuelve a intentar con otra). La usan
/// [`GuardarContacto::buscar_o_crear_por_telefono`] (que confirma enseguida) y
/// [`GuardarAceptacionDeLanding::aceptar_desde_landing`] (que sigue con la aceptación en la MISMA transacción).
async fn buscar_o_crear_en(
    tx: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    telefono: &Telefono,
) -> Result<Option<(Contacto, bool)>, ErrorGuardar> {
    let resultado: Result<(Uuid, bool), sqlx::Error> = sqlx::query_as(
        "WITH existente AS (
             SELECT contacto_id AS id FROM contactos.contacto_identidades
             WHERE empresa_id = $1 AND tipo = 'telefono' AND valor = $2),
         nuevo AS (
             INSERT INTO contactos.contactos (empresa_id)
             SELECT $1 WHERE NOT EXISTS (SELECT 1 FROM existente)
             RETURNING id),
         identidad AS (
             INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal)
             SELECT $1, id, 'telefono', $2, true FROM nuevo)
         SELECT id, true FROM nuevo UNION ALL SELECT id, false FROM existente",
    )
    .bind(empresa.valor())
    .bind(telefono.como_texto())
    .fetch_one(&mut *tx)
    .await;
    let (id, creado) = match resultado {
        Ok(r) => r,
        Err(e) if viola_unica(&e, "identidades_unicas") => return Ok(None),
        Err(e) => return Err(error_al_guardar(e)),
    };
    let fila = leer_fila(tx, empresa, ContactoId::desde(id))
        .await?
        .ok_or_else(no_aparece)?;
    let contacto = fila.a_contacto()?;
    if creado {
        auditoria::anotar(tx, &auditoria::al_crear(autor, empresa, &contacto)?).await?;
    }
    Ok(Some((contacto, creado)))
}

/// Sube la versión del contacto solo si coincide con `version`, dentro de la transacción ya abierta. Es lo primero que hacen
/// agregar y quitar una identidad: el `UPDATE` bloquea la fila del contacto, así que dos cambios a la vez se ordenan y el segundo
/// ve la versión nueva (y falla con [`ErrorGuardar::ConflictoVersion`], o lee el estado ya cambiado). Si no toca la fila, una
/// lectura dice si el contacto no existe o si cambió la versión; en los dos casos el llamador no confirma la transacción.
async fn subir_version(
    tx: &mut PgConnection,
    empresa: EmpresaId,
    contacto: ContactoId,
    version: Version,
) -> Result<(), ErrorGuardar> {
    let subida: Option<Uuid> = sqlx::query_scalar(
        "UPDATE contactos.contactos SET version = version + 1, actualizado_en = now()
         WHERE empresa_id = $1 AND id = $2 AND version = $3
         RETURNING id",
    )
    .bind(empresa.valor())
    .bind(contacto.valor())
    .bind(version.0)
    .fetch_optional(&mut *tx)
    .await
    .map_err(error_al_guardar)?;
    if subida.is_some() {
        return Ok(());
    }
    let existe = leer_fila(tx, empresa, contacto).await?.is_some();
    Err(if existe {
        ErrorGuardar::ConflictoVersion
    } else {
        ErrorGuardar::NoExiste
    })
}

impl GuardarIdentidad for EscrituraContactosPg {
    /// En una transacción fijada a la empresa: sube la versión con [`subir_version`], inserta la identidad (principal de su
    /// tipo solo si no hay otra de ese tipo, decidido en el mismo `INSERT`), lee el contacto con [`leer_fila`] y anota
    /// `agregar_identidad`. Un valor que ya existe en la empresa rompe `identidades_unicas` y se deshace todo, la versión también.
    async fn agregar_identidad(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nueva: &NuevaIdentidad,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        subir_version(&mut tx, empresa, contacto, version).await?;
        let es_principal: bool = sqlx::query_scalar(
            "INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal)
             SELECT $1, $2, $3, $4, NOT EXISTS (
                 SELECT 1 FROM contactos.contacto_identidades
                 WHERE empresa_id = $1 AND contacto_id = $2 AND tipo = $3 AND es_principal)
             RETURNING es_principal",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(nueva.tipo.como_texto())
        .bind(&nueva.valor)
        .fetch_one(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let actual = leer_fila(&mut tx, empresa, contacto)
            .await?
            .ok_or_else(no_aparece)?
            .a_contacto()?;
        let evento = auditoria::al_agregar_identidad(autor, empresa, contacto, nueva.tipo, es_principal)?;
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(actual)
    }

    /// En una transacción fijada a la empresa: sube la versión con [`subir_version`] y borra la identidad solo si el contacto
    /// tiene otra (el `DELETE` cuenta sus identidades; la fila del contacto ya está bloqueada, así que dos bajas a la vez no
    /// pueden dejarlo en cero). Si no borró nada, una lectura dice si la identidad no es de ese contacto o era la última, y no
    /// se confirma nada. Si quitó la principal de su tipo, la más antigua de ese tipo pasa a ser la principal. Anota
    /// `quitar_identidad`.
    async fn quitar_identidad(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        identidad: IdentidadId,
        version: Version,
    ) -> Result<Contacto, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        subir_version(&mut tx, empresa, contacto, version).await?;
        let borrada: Option<(String, bool)> = sqlx::query_as(
            "DELETE FROM contactos.contacto_identidades d
             WHERE d.empresa_id = $1 AND d.contacto_id = $2 AND d.id = $3
               AND (SELECT count(*) FROM contactos.contacto_identidades x
                    WHERE x.empresa_id = $1 AND x.contacto_id = $2) > 1
             RETURNING d.tipo, d.es_principal",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(identidad.valor())
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let Some((tipo, era_principal)) = borrada else {
            let es_del_contacto: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM contactos.contacto_identidades
                                WHERE empresa_id = $1 AND contacto_id = $2 AND id = $3)",
            )
            .bind(empresa.valor())
            .bind(contacto.valor())
            .bind(identidad.valor())
            .fetch_one(&mut *tx)
            .await
            .map_err(error_almacen)?;
            tx.rollback().await.map_err(error_almacen)?;
            return Err(if es_del_contacto {
                ErrorGuardar::UltimaIdentidad
            } else {
                ErrorGuardar::IdentidadNoExiste
            });
        };
        if era_principal {
            sqlx::query(
                "UPDATE contactos.contacto_identidades SET es_principal = true
                 WHERE id = (SELECT id FROM contactos.contacto_identidades
                             WHERE empresa_id = $1 AND contacto_id = $2 AND tipo = $3
                             ORDER BY creado_en, id LIMIT 1)
                   AND empresa_id = $1",
            )
            .bind(empresa.valor())
            .bind(contacto.valor())
            .bind(&tipo)
            .execute(&mut *tx)
            .await
            .map_err(error_al_guardar)?;
        }
        let actual = leer_fila(&mut tx, empresa, contacto)
            .await?
            .ok_or_else(no_aparece)?
            .a_contacto()?;
        let evento = auditoria::al_quitar_identidad(autor, empresa, contacto, &tipo, era_principal)?;
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(actual)
    }
}

/// Bloquea la fila del contacto (`FOR UPDATE`) dentro de la transacción ya abierta y devuelve su nombre actual: `None` si el
/// contacto no es de la empresa. Es el candado común de todo lo que agrega al historial de consentimientos (alta o baja manual y
/// aceptación de una landing): dos a la vez se ordenan, y la hora que cada una pone (`registrado_en`) se toma ya con el candado,
/// así que el historial queda en el orden en que se decidió. Lo usan [`GuardarConsentimiento::registrar`] y
/// [`GuardarAceptacionDeLanding::aceptar_desde_landing`].
async fn bloquear_contacto(
    tx: &mut PgConnection,
    empresa: EmpresaId,
    contacto: ContactoId,
) -> Result<Option<Option<String>>, ErrorAlmacen> {
    sqlx::query_scalar("SELECT nombre FROM contactos.contactos WHERE empresa_id = $1 AND id = $2 FOR UPDATE")
        .bind(empresa.valor())
        .bind(contacto.valor())
        .fetch_optional(tx)
        .await
        .map_err(error_almacen)
}

impl GuardarConsentimiento for EscrituraContactosPg {
    /// En una transacción fijada a la empresa y con UNA sentencia que primero toma el candado del contacto (el mismo `FOR UPDATE`
    /// de [`bloquear_contacto`], en un `WITH` para no sumar un viaje a la base) y luego inserta en el historial con la hora del
    /// servidor (`registrado_en`, tomada ya con el candado): sin contacto en la empresa no inserta y es
    /// [`ErrorGuardar::NoExiste`]. Después anota su fila de auditoría. Nunca toca las filas anteriores.
    async fn registrar(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        contacto: ContactoId,
        nuevo: &NuevoConsentimiento,
    ) -> Result<Consentimiento, ErrorGuardar> {
        let mut tx = transaccion_de(&self.pool, empresa).await?;
        let registrado_en: Option<OffsetDateTime> = sqlx::query_scalar(
            "WITH candado AS (
                 SELECT id FROM contactos.contactos WHERE empresa_id = $1 AND id = $2 FOR UPDATE)
             INSERT INTO contactos.consentimientos (empresa_id, contacto_id, finalidad, canal, otorgado, fuente)
             SELECT $1, id, $3, $4, $5, $6 FROM candado
             RETURNING registrado_en",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(nuevo.finalidad.como_texto())
        .bind(nuevo.canal.como_texto())
        .bind(nuevo.otorgado)
        .bind(&nuevo.fuente)
        .fetch_optional(&mut *tx)
        .await
        .map_err(error_al_guardar)?;
        let Some(registrado_en) = registrado_en else {
            return Err(ErrorGuardar::NoExiste);
        };
        let registrado = Consentimiento {
            finalidad: nuevo.finalidad,
            canal: nuevo.canal,
            otorgado: nuevo.otorgado,
            fuente: nuevo.fuente.clone(),
            registrado_en,
        };
        let evento = auditoria::al_registrar_consentimiento(autor, empresa, contacto.valor(), &registrado)?;
        auditoria::anotar(&mut tx, &evento).await?;
        tx.commit().await.map_err(error_almacen)?;
        Ok(registrado)
    }
}

impl GuardarAceptacionDeLanding for EscrituraContactosPg {
    /// Busca o crea el contacto por su teléfono y registra su aceptación en UNA sola transacción fijada a la empresa: o queda todo
    /// (el contacto si era nuevo, su historial, su nombre y su correo) o no queda nada, nunca un contacto sin su aceptación. Reusa
    /// [`buscar_o_crear_en`], la misma lógica de [`GuardarContacto::buscar_o_crear_por_telefono`], y sigue con [`aceptar_en`]. Si
    /// otro pedido a la vez creó el mismo teléfono, suelta la transacción y reintenta (el segundo intento ya lo encuentra); si se
    /// agotan los intentos, [`ErrorAlmacen::NoDisponible`] y quien llama puede reintentar. Si `esperado` es `Some` y el teléfono
    /// resuelve a otro contacto (también uno recién creado), [`ErrorAceptar::ContactoDistinto`] y la transacción se suelta: no
    /// queda nada.
    async fn aceptar_desde_landing(
        &self,
        autor: &Autor,
        empresa: EmpresaId,
        telefono: &Telefono,
        esperado: Option<ContactoId>,
        a: &AceptacionValida,
    ) -> Result<ContactoId, ErrorAceptar> {
        for _ in 0..INTENTOS_DE_BUSCAR_O_CREAR {
            let mut tx = transaccion_de(&self.pool, empresa).await?;
            let found = buscar_o_crear_en(&mut tx, autor, empresa, telefono).await;
            let contacto = match found {
                Ok(Some((contacto, _))) => contacto.id,
                Ok(None) => continue,
                Err(ErrorGuardar::Almacen(e)) => return Err(e.into()),
                Err(otro) => return Err(ErrorAlmacen::Interno(format!("contactos: {otro}")).into()),
            };
            // Otro contacto que el esperado: la transacción se suelta sin confirmar y no queda ni el contacto nuevo.
            if esperado.is_some_and(|e| e != contacto) {
                return Err(ErrorAceptar::ContactoDistinto);
            }
            aceptar_en(&mut tx, autor, empresa, contacto, a).await?;
            tx.commit().await.map_err(error_almacen)?;
            return Ok(contacto);
        }
        Err(ErrorAlmacen::NoDisponible.into())
    }
}

/// La aceptación de una landing sobre un contacto ya buscado o creado, dentro de la transacción de quien llama: bloquea la fila del
/// contacto con [`bloquear_contacto`] (así una baja y una aceptación a la vez se ordenan), agrega al historial una fila «aceptó»
/// por cada cobertura, todas con la misma versión, texto e IP y en una sola sentencia: una cobertura cuyo último consentimiento ya
/// es esa misma prueba vigente no se repite (un reintento o dos pedidos a la vez no llenan el historial de filas iguales), y si el
/// último era una baja, la fila nueva se agrega y la baja no se toca. Luego suma el correo si es libre (`ON CONFLICT DO NOTHING`:
/// si es de otro contacto se ignora) y rellena el nombre solo si estaba vacío, subiendo la versión una vez si algo cambió; al final
/// anota `aceptar_desde_landing`.
async fn aceptar_en(
    tx: &mut PgConnection,
    autor: &Autor,
    empresa: EmpresaId,
    contacto: ContactoId,
    a: &AceptacionValida,
) -> Result<(), ErrorAlmacen> {
    let Some(nombre_actual) = bloquear_contacto(tx, empresa, contacto).await? else {
        // El contacto se acaba de buscar o crear en esta misma transacción: que no exista es una falla nuestra.
        return Err(ErrorAlmacen::Interno(
            "contactos: el contacto recién buscado no existe".into(),
        ));
    };
    let ip = a.ip.map(|ip| ip.to_string());
    let finalidades: Vec<&str> = a.cubre.iter().map(|c| c.finalidad.como_texto()).collect();
    let canales: Vec<&str> = a.cubre.iter().map(|c| c.canal.como_texto()).collect();
    let consentimientos_nuevos = sqlx::query(
            "INSERT INTO contactos.consentimientos
                 (empresa_id, contacto_id, finalidad, canal, otorgado, fuente, version_texto, texto, ip)
             SELECT $1, $2, c.finalidad, c.canal, true, $5, $6, $7, $8::inet
             FROM unnest($3::text[], $4::text[]) AS c(finalidad, canal)
             WHERE NOT EXISTS (
                 SELECT 1 FROM (
                     SELECT otorgado, version_texto, texto, ip FROM contactos.consentimientos k
                     WHERE k.empresa_id = $1 AND k.contacto_id = $2 AND k.finalidad = c.finalidad AND k.canal = c.canal
                     ORDER BY k.registrado_en DESC, k.id DESC LIMIT 1) ultimo
                 WHERE ultimo.otorgado AND ultimo.version_texto = $6 AND ultimo.texto = $7
                   AND ultimo.ip IS NOT DISTINCT FROM $8::inet)",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(finalidades)
        .bind(canales)
        .bind(FUENTE_DE_LANDING)
        .bind(&a.version)
        .bind(&a.texto)
        .bind(&ip)
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?
        .rows_affected();
    let correo_agregado = match &a.correo {
        Some(correo) => sqlx::query(
            "INSERT INTO contactos.contacto_identidades (empresa_id, contacto_id, tipo, valor, es_principal)
                     SELECT $1, $2, 'email', $3, NOT EXISTS (
                         SELECT 1 FROM contactos.contacto_identidades
                         WHERE empresa_id = $1 AND contacto_id = $2 AND tipo = 'email' AND es_principal)
                     ON CONFLICT ON CONSTRAINT identidades_unicas DO NOTHING",
        )
        .bind(empresa.valor())
        .bind(contacto.valor())
        .bind(correo.como_texto())
        .execute(&mut *tx)
        .await
        .map_err(error_almacen)?
        .rows_affected()
            == 1,
        None => false,
    };
    let nombre_completado = nombre_actual.is_none() && a.nombre.is_some();
    if nombre_completado || correo_agregado {
        sqlx::query(
                "UPDATE contactos.contactos SET nombre = COALESCE(nombre, $3), version = version + 1, actualizado_en = now()
                 WHERE empresa_id = $1 AND id = $2",
            )
            .bind(empresa.valor())
            .bind(contacto.valor())
            .bind(a.nombre.as_ref().map(|n| n.como_texto()))
            .execute(&mut *tx)
            .await
            .map_err(error_almacen)?;
    }
    let hecho = auditoria::QueHizoLaAceptacion {
        nombre_completado,
        correo_agregado,
        cubre: &a.cubre,
        consentimientos_nuevos,
    };
    let evento = auditoria::al_aceptar_desde_landing(autor, empresa, contacto, &hecho)?;
    auditoria::anotar(tx, &evento).await?;
    Ok(())
}

impl RegistrarAuditoria for EscrituraContactosPg {
    /// Guarda un evento suelto de una empresa en `contactos.auditoria`, en su propia transacción, con
    /// [`plataforma::auditoria::registrar_suelto`].
    async fn registrar(&self, evento: &EventoAuditoria) -> Result<(), ErrorAlmacen> {
        plataforma::auditoria::registrar_suelto(&self.pool, auditoria::SQL_INSERTAR, evento).await
    }
}
