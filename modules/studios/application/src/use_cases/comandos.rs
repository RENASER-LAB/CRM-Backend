//! Los comandos de Studios: pedir (idempotente), cancelar, aprobar, devolver, registrar material y guardar el perfil. Cada uno
//! comprueba el permiso con [`exigir`] y las marcas que la persona ve, pasa por el dominio y guarda con los puertos de
//! escritura, con su auditoría en la misma transacción (041-R14). No lee vistas (CQRS ligero). Implementan [`ComandosStudios`].

use super::acceso::{exigir, exigir_marca, marcas_del_actor};
use crate::ports::inbound::{
    ComandosStudios, DatosMaterialNuevo, DatosPedido, DatosPerfil, ErrorStudios, ResultadoMaterial,
    ResultadoProduccion,
};
use crate::ports::outbound::{
    ActorAuditoria, BuscarProduccion, Cambio, Carpetas, Creada, DatosAuditoria, ErrorPaso, ErrorRuta,
    EscribirProducciones, EstadoDeEmpresa, GuardarPerfil, LeerMarca, LeerMarcasVisibles, Materiales,
    Montador, NuevaRevision, NuevoId, Registrado, Reloj,
};
use kernel::{Actor, EmpresaId, MarcaId, Permiso};
use studios_domain::{
    DatosMaterial, DatosProduccion, ErrorProduccion, Estado, Formato, Material, Modo, PerfilMarca,
    Produccion, RutaRelativa,
};
use uuid::Uuid;

/// Los comandos, genéricos sobre sus puertos (DIP). `N` da la hora y los ids; `Mo` mide el video al registrarlo.
pub struct ServicioComandos<E, M, V, P, T, G, C, Mo, N> {
    empresas: E,
    marcas: M,
    visibles: V,
    producciones: P,
    materiales: T,
    perfiles: G,
    carpetas: C,
    montador: Mo,
    entorno: N,
}

impl<E, M, V, P, T, G, C, Mo, N> ServicioComandos<E, M, V, P, T, G, C, Mo, N> {
    /// Arma los comandos con la empresa, la marca, las marcas visibles, los repositorios, las carpetas, el montador y el entorno.
    #[allow(clippy::too_many_arguments)]
    pub fn nuevo(
        empresas: E,
        marcas: M,
        visibles: V,
        producciones: P,
        materiales: T,
        perfiles: G,
        carpetas: C,
        montador: Mo,
        entorno: N,
    ) -> Self {
        Self {
            empresas,
            marcas,
            visibles,
            producciones,
            materiales,
            perfiles,
            carpetas,
            montador,
            entorno,
        }
    }
}

/// Un dato que el dominio rechazó, como error de operación.
fn invalido(e: ErrorProduccion) -> ErrorStudios {
    match e {
        ErrorProduccion::Dato { campo, motivo } => ErrorStudios::Invalido { campo, motivo },
        otro => ErrorStudios::Conflicto("estado_invalido", otro.to_string()),
    }
}

/// El id de la persona del actor; sin persona enlazada no hay a nombre de quién actuar.
fn usuario(actor: &Actor) -> Result<Uuid, ErrorStudios> {
    actor.usuario.map(|u| u.valor()).ok_or(ErrorStudios::SinPermiso)
}

/// Datos de auditoría de una persona del equipo.
fn del_equipo(usuario: Uuid, accion: &'static str) -> DatosAuditoria {
    DatosAuditoria {
        actor: ActorAuditoria::Equipo,
        usuario: Some(usuario),
        accion,
    }
}

impl<E, M, V, P, T, G, C, Mo, N> ServicioComandos<E, M, V, P, T, G, C, Mo, N>
where
    E: EstadoDeEmpresa,
    M: LeerMarca,
    V: LeerMarcasVisibles,
    P: EscribirProducciones + BuscarProduccion,
    T: Materiales,
    G: GuardarPerfil,
    C: Carpetas,
    Mo: Montador,
    N: Reloj + NuevoId,
{
    /// Exige empresa y permiso, y que la marca sea de las que la persona ve y esté activa. Lo ajeno es `NoExiste`.
    async fn marca_para_pedir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
        permiso: Permiso,
    ) -> Result<(), ErrorStudios> {
        exigir(&self.empresas, actor, empresa, permiso).await?;
        let visibles = marcas_del_actor(&self.visibles, actor, empresa).await?;
        exigir_marca(&visibles, marca)?;
        match self.marcas.marca_activa(empresa, marca).await? {
            None => Err(ErrorStudios::NoExiste),
            Some(false) => Err(ErrorStudios::MarcaArchivada),
            Some(true) => Ok(()),
        }
    }

    /// Los materiales del pedido: todos existen, son de la misma marca y tienen permiso de uso vigente (041-R5).
    async fn materiales_del_pedido(
        &self,
        empresa: EmpresaId,
        marca: MarcaId,
        ids: &[Uuid],
    ) -> Result<(), ErrorStudios> {
        let hallados = self.materiales.por_ids(empresa, ids).await?;
        let ahora = self.entorno.ahora();
        for id in ids {
            let m = hallados
                .iter()
                .find(|m| m.id() == *id && m.marca() == marca)
                .ok_or(ErrorStudios::NoExiste)?;
            if !m.uso_vigente(ahora) {
                return Err(ErrorStudios::SinPermisoDeUso(*id));
            }
        }
        Ok(())
    }

    /// Carga la producción visible para la persona y le aplica `cambio`; guarda con control de versión y revisión opcional.
    async fn cambiar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
        (permiso, accion): (Permiso, &'static str),
        version: Option<i32>,
        cambio: impl FnOnce(&mut Produccion) -> Result<Option<NuevaRevision>, ErrorProduccion>,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        exigir(&self.empresas, actor, empresa, permiso).await?;
        let usuario = usuario(actor)?;
        let visibles = marcas_del_actor(&self.visibles, actor, empresa).await?;
        let mut p = self
            .producciones
            .buscar(empresa, id)
            .await?
            .ok_or(ErrorStudios::NoExiste)?;
        exigir_marca(&visibles, p.marca())?;
        if version.is_some_and(|v| v != p.version()) {
            return Err(ErrorStudios::Conflicto(
                "version",
                "la producción cambió: vuelve a leerla".into(),
            ));
        }
        let leida = p.version();
        let revision = cambio(&mut p).map_err(invalido)?;
        match self
            .producciones
            .cambiar(&p, leida, revision.as_ref(), &del_equipo(usuario, accion))
            .await?
        {
            Cambio::Hecho => Ok(ResultadoProduccion {
                id,
                estado: p.estado().como_texto(),
                nueva: false,
            }),
            Cambio::Conflicto => Err(ErrorStudios::Conflicto(
                "version",
                "la producción cambió: vuelve a leerla".into(),
            )),
        }
    }
}

impl<E, M, V, P, T, G, C, Mo, N> ComandosStudios for ServicioComandos<E, M, V, P, T, G, C, Mo, N>
where
    E: EstadoDeEmpresa,
    M: LeerMarca,
    V: LeerMarcasVisibles,
    P: EscribirProducciones + BuscarProduccion,
    T: Materiales,
    G: GuardarPerfil,
    C: Carpetas,
    Mo: Montador,
    N: Reloj + NuevoId,
{
    /// Pide una producción: permiso `studios:pedir`, marca visible y activa, modo y formato válidos, materiales de la marca
    /// con permiso de uso vigente, y creación idempotente por clave con auditoría (041-R1, R2, R5, R14).
    async fn pedir(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosPedido,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        self.marca_para_pedir(actor, empresa, datos.marca, Permiso::StudiosPedir)
            .await?;
        let usuario = usuario(actor)?;
        let dato = |campo, motivo: &str| ErrorStudios::Invalido {
            campo,
            motivo: motivo.into(),
        };
        let modo = Modo::desde_texto(&datos.modo).ok_or_else(|| dato("modo", "no es un modo conocido"))?;
        let formato = Formato::desde_texto(&datos.formato)
            .ok_or_else(|| dato("formato", "no es un formato conocido"))?;
        let produccion = Produccion::nueva(DatosProduccion {
            id: self.entorno.nuevo(),
            empresa,
            marca: datos.marca,
            solicitante: usuario,
            modo,
            formato,
            orden: datos.orden,
            duracion_ms: datos.duracion_ms,
            presupuesto_tokens: datos.presupuesto_tokens,
            clave: datos.clave,
            materiales: datos.materiales,
            ahora: self.entorno.ahora(),
        })
        .map_err(invalido)?;
        self.materiales_del_pedido(empresa, datos.marca, produccion.materiales())
            .await?;
        let creada = self
            .producciones
            .crear(&produccion, &del_equipo(usuario, "pedir_produccion"))
            .await?;
        match creada {
            Creada::Nueva(id) => Ok(ResultadoProduccion {
                id,
                estado: Estado::Pendiente.como_texto(),
                nueva: true,
            }),
            Creada::Repetida { id, estado } => Ok(ResultadoProduccion {
                id,
                estado: estado.como_texto(),
                nueva: false,
            }),
            Creada::Distinta => Err(ErrorStudios::Conflicto(
                "clave_reutilizada",
                "esa clave de pedido ya se usó con otro pedido: usa una clave nueva".into(),
            )),
        }
    }

    /// Cancela con [`Produccion::cancelar`]; permiso `studios:pedir`.
    async fn cancelar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        self.cambiar(
            actor,
            empresa,
            id,
            (Permiso::StudiosPedir, "cancelar_produccion"),
            None,
            |p| p.cancelar().map(|()| None),
        )
        .await
    }

    /// Aprueba con [`Produccion::aprobar`] y deja la revisión «aprobada»; permiso `studios:aprobar`.
    async fn aprobar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
        version: i32,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        let (revisor, ahora) = (usuario(actor)?, self.entorno.ahora());
        self.cambiar(
            actor,
            empresa,
            id,
            (Permiso::StudiosAprobar, "aprobar_produccion"),
            Some(version),
            |p| {
                p.aprobar()?;
                Ok(Some(NuevaRevision {
                    revisor,
                    decision: "aprobada",
                    nota: None,
                    decidida_en: ahora,
                }))
            },
        )
        .await
    }

    /// Devuelve con nota con [`Produccion::devolver`] (vuelve a la cola) y deja la revisión «devuelta».
    async fn devolver(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        id: Uuid,
        version: i32,
        nota: String,
    ) -> Result<ResultadoProduccion, ErrorStudios> {
        let (revisor, ahora) = (usuario(actor)?, self.entorno.ahora());
        self.cambiar(
            actor,
            empresa,
            id,
            (Permiso::StudiosAprobar, "devolver_produccion"),
            Some(version),
            |p| {
                p.devolver(&nota)?;
                Ok(Some(NuevaRevision {
                    revisor,
                    decision: "devuelta",
                    nota: p.nota().map(str::to_owned),
                    decidida_en: ahora,
                }))
            },
        )
        .await
    }

    /// Registra un material: ruta relativa válida, archivo real dentro de la carpeta ([`Carpetas::material`]), huella y
    /// duración con [`Montador::medir`]. El mismo archivo (misma huella) devuelve el ya registrado (041-R4).
    async fn registrar_material(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        datos: DatosMaterialNuevo,
    ) -> Result<ResultadoMaterial, ErrorStudios> {
        self.marca_para_pedir(actor, empresa, datos.marca, Permiso::StudiosPedir)
            .await?;
        let usuario = usuario(actor)?;
        let ruta = RutaRelativa::nueva(&datos.ruta).map_err(invalido)?;
        let real = self
            .carpetas
            .material(empresa, &ruta)
            .await
            .map_err(|e| match e {
                ErrorRuta::Fuera | ErrorRuta::DemasiadoGrande => ErrorStudios::Invalido {
                    campo: "ruta",
                    motivo: "el archivo no está en la carpeta de entrada".into(),
                },
                ErrorRuta::Almacen(a) => ErrorStudios::Almacen(a),
            })?;
        let (huella, duracion_ms) = self.montador.medir(&real).await.map_err(|e| match e {
            ErrorPaso::Invalido(m) => ErrorStudios::Invalido {
                campo: "ruta",
                motivo: m.into(),
            },
            ErrorPaso::Tiempo => ErrorStudios::NoDisponible(
                "medir el video tardó más de lo que permite un pedido: usa un video más corto o más liviano",
            ),
            _ => ErrorStudios::NoDisponible(
                "el servicio de video no está disponible (Studios apagado o FFmpeg sin responder): no se registra el material",
            ),
        })?;
        let material = Material::nuevo(DatosMaterial {
            id: self.entorno.nuevo(),
            empresa,
            marca: datos.marca,
            ruta,
            huella,
            duracion_ms,
            con_permiso_uso: datos.con_permiso_uso,
            permiso_vence_en: datos.permiso_vence_en,
            registrado_por: usuario,
        })
        .map_err(invalido)?;
        Ok(
            match self
                .materiales
                .registrar(&material, &del_equipo(usuario, "registrar_material"))
                .await?
            {
                Registrado::Nuevo => ResultadoMaterial {
                    id: material.id(),
                    nuevo: true,
                },
                Registrado::YaExistia(id) => ResultadoMaterial { id, nuevo: false },
                // Lo de otra marca se trata como un archivo que no está: ni su id ni que existe.
                Registrado::EnOtraMarca => {
                    return Err(ErrorStudios::Invalido {
                        campo: "ruta",
                        motivo: "el archivo no está en la carpeta de entrada".into(),
                    });
                }
            },
        )
    }

    /// Guarda el perfil de la marca con [`PerfilMarca::nuevo`]; permiso `marcas:manejar`; versión distinta, conflicto (041-R12).
    async fn guardar_perfil(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        marca: MarcaId,
        d: DatosPerfil,
    ) -> Result<(), ErrorStudios> {
        self.marca_para_pedir(actor, empresa, marca, Permiso::MarcasManejar)
            .await?;
        let usuario = usuario(actor)?;
        let perfil = PerfilMarca::nuevo(
            &d.publico,
            &d.voz,
            &d.paleta,
            &d.tipografia,
            &d.ofertas,
            &d.referencias,
        )
        .map_err(invalido)?;
        match self
            .perfiles
            .guardar(
                empresa,
                marca,
                &perfil,
                d.version,
                &del_equipo(usuario, "guardar_perfil_marca"),
            )
            .await?
        {
            Cambio::Hecho => Ok(()),
            Cambio::Conflicto => Err(ErrorStudios::Conflicto(
                "version",
                "el perfil cambió: vuelve a leerlo".into(),
            )),
        }
    }
}
