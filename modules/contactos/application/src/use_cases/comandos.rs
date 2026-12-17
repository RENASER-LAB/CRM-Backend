//! Los comandos de contactos: validan con el dominio y guardan por los puertos de escritura. Toda escritura exige que la
//! empresa exista y esté activa y que el actor tenga `contactos:manejar`. También implementa lo que contactos ofrece a los
//! demás módulos por [`BuscarOCrearContacto`], sin actor.

use super::acceso::estado_empresa;
use super::error::ErrorContactos;
use crate::ports::inbound::{
    AgregarIdentidad, ComandosContactos, CrearContacto, EditarContacto, RegistrarConsentimiento,
};
use crate::ports::outbound::{
    ConsultaEmpresa, ErrorAceptar, ErrorGuardar, EstadoEmpresa, GuardarAceptacionDeLanding,
    GuardarConsentimiento, GuardarContacto, GuardarIdentidad,
};
use crate::vista::{ConsentimientoVista, ContactoVista, IdentidadVista, resumen_de};
use contactos_api::{
    AceptacionDeLanding, BuscarOCrearContacto, ContactoBuscado, ErrorAceptacion, ErrorBuscarOCrear,
    RegistrarAceptacionDeLanding,
};
use contactos_domain::{
    AceptacionValida, CambiosContacto, Consentimiento, Contacto, DatosCambio, DatosContacto, IdentidadId,
    NuevaIdentidad, NuevoConsentimiento, NuevoContacto, Telefono,
};
use kernel::{Acceso, Actor, Autor, ContactoId, EmpresaId, ErrorAlmacen, Permiso, Version};

impl From<ErrorGuardar> for ErrorContactos {
    /// Pasa el error del almacén a uno del caso de uso.
    fn from(e: ErrorGuardar) -> Self {
        match e {
            ErrorGuardar::IdentidadRepetida => Self::IdentidadRepetida,
            ErrorGuardar::DocumentoRepetido => Self::DocumentoRepetido,
            ErrorGuardar::NoExiste => Self::NoExiste,
            ErrorGuardar::ConflictoVersion => Self::ConflictoVersion,
            ErrorGuardar::IdentidadNoExiste => Self::IdentidadNoExiste,
            ErrorGuardar::UltimaIdentidad => Self::UltimaIdentidad,
            ErrorGuardar::Almacen(a) => Self::Almacen(a),
        }
    }
}

impl From<&Consentimiento> for ConsentimientoVista {
    /// Copia el consentimiento a texto plano: la respuesta de registrarlo y una parte de la de todo contacto.
    fn from(c: &Consentimiento) -> Self {
        Self {
            finalidad: c.finalidad.como_texto(),
            canal: c.canal.como_texto(),
            otorgado: c.otorgado,
            fuente: c.fuente.clone(),
            registrado_en: c.registrado_en,
        }
    }
}

impl From<&Contacto> for ContactoVista {
    /// Copia la entidad a texto plano, con sus identidades y su consentimiento vigente: la respuesta de todo comando.
    fn from(c: &Contacto) -> Self {
        Self {
            id: c.id,
            nombre: c.nombre.as_ref().map(|n| n.como_texto().to_owned()),
            tipo_documento: c.documento.as_ref().map(|d| d.tipo.como_texto()),
            numero_documento: c.documento.as_ref().map(|d| d.numero.como_texto().to_owned()),
            identidades: c
                .identidades
                .iter()
                .map(|i| IdentidadVista {
                    id: i.id,
                    tipo: i.tipo.como_texto(),
                    valor: i.valor.clone(),
                    es_principal: i.es_principal,
                })
                .collect(),
            consentimientos: c.consentimientos.iter().map(ConsentimientoVista::from).collect(),
            version: c.version,
            creado_en: c.creado_en,
        }
    }
}

/// Los comandos, genéricos sobre el almacén de escritura y la consulta a empresas (DIP).
pub struct ServicioComandosContactos<A, E> {
    almacen: A,
    empresas: E,
}

impl<A, E> ServicioComandosContactos<A, E>
where
    E: ConsultaEmpresa,
{
    /// Arma el servicio con el almacén de escritura y la consulta a empresas; `apps/api` le pasa los de `contactos-outbound`.
    pub fn nuevo(almacen: A, empresas: E) -> Self {
        Self { almacen, empresas }
    }

    /// Para cambiar algo: el actor tiene `contactos:manejar` ([`Actor::puede`]) y la empresa está activa. Otro miembro
    /// recibe «sin permiso»; quien no la ve, «no existe»; una empresa suspendida no admite cambios. Cada negación queda en
    /// las trazas con [`Acceso::registrar`].
    async fn exigir(&self, actor: &Actor, empresa: EmpresaId) -> Result<(), ErrorContactos> {
        let estado = estado_empresa(&self.empresas, empresa).await?;
        match actor
            .puede(
                empresa,
                Permiso::ContactosManejar,
                estado == EstadoEmpresa::Activa,
            )
            .registrar(actor, Some(empresa))
        {
            Acceso::Oculto => Err(ErrorContactos::EmpresaNoExiste),
            Acceso::SinPermiso => Err(ErrorContactos::SinPermiso),
            Acceso::Permitido if estado == EstadoEmpresa::Suspendida => {
                Err(ErrorContactos::EmpresaSuspendida)
            }
            Acceso::Permitido => Ok(()),
        }
    }
}

impl<A, E> ComandosContactos for ServicioComandosContactos<A, E>
where
    A: GuardarContacto + GuardarConsentimiento + GuardarIdentidad,
    E: ConsultaEmpresa,
{
    /// Primero el permiso ([`Self::exigir`]), después los datos ([`NuevoContacto::validar`]) y al final
    /// [`GuardarContacto::crear`]: a quien no tiene permiso no se le dice nada de los datos.
    async fn crear(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        d: CrearContacto,
    ) -> Result<ContactoVista, ErrorContactos> {
        self.exigir(actor, empresa).await?;
        let nuevo = NuevoContacto::validar(DatosContacto {
            nombre: d.nombre.as_deref(),
            tipo_documento: d.tipo_documento.as_deref(),
            numero_documento: d.numero_documento.as_deref(),
            telefono: d.telefono.as_deref(),
            correo: d.correo.as_deref(),
            whatsapp_id: d.whatsapp_id.as_deref(),
        })?;
        let c = self.almacen.crear(&Autor::equipo(actor), empresa, &nuevo).await?;
        Ok(ContactoVista::from(&c))
    }

    /// Primero el permiso, después los cambios ([`CambiosContacto::validar`]) y al final [`GuardarContacto::editar`], que
    /// exige la versión.
    async fn editar(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        d: EditarContacto,
    ) -> Result<ContactoVista, ErrorContactos> {
        self.exigir(actor, empresa).await?;
        let cambios = CambiosContacto::validar(DatosCambio {
            nombre: d.nombre.as_ref().map(Option::as_deref),
            tipo_documento: d.tipo_documento.as_ref().map(Option::as_deref),
            numero_documento: d.numero_documento.as_ref().map(Option::as_deref),
        })?;
        let c = self
            .almacen
            .editar(&Autor::equipo(actor), empresa, contacto, &cambios, d.version)
            .await?;
        Ok(ContactoVista::from(&c))
    }

    /// Primero el permiso, después el tipo y el valor ([`NuevaIdentidad::validar`]) y al final
    /// [`GuardarIdentidad::agregar_identidad`], que exige la versión del contacto y rechaza un valor repetido en la empresa.
    async fn agregar_identidad(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        d: AgregarIdentidad,
    ) -> Result<ContactoVista, ErrorContactos> {
        self.exigir(actor, empresa).await?;
        let nueva = NuevaIdentidad::validar(&d.tipo, &d.valor)?;
        let c = self
            .almacen
            .agregar_identidad(&Autor::equipo(actor), empresa, contacto, &nueva, d.version)
            .await?;
        Ok(ContactoVista::from(&c))
    }

    /// Primero el permiso y después [`GuardarIdentidad::quitar_identidad`], que exige la versión del contacto y no deja a
    /// ninguno sin identidades.
    async fn quitar_identidad(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        identidad: IdentidadId,
        version: Version,
    ) -> Result<ContactoVista, ErrorContactos> {
        self.exigir(actor, empresa).await?;
        let c = self
            .almacen
            .quitar_identidad(&Autor::equipo(actor), empresa, contacto, identidad, version)
            .await?;
        Ok(ContactoVista::from(&c))
    }

    /// Primero el permiso, después los textos ([`NuevoConsentimiento::validar`]) y al final
    /// [`GuardarConsentimiento::registrar`], que agrega una fila sin tocar las anteriores.
    async fn registrar_consentimiento(
        &self,
        actor: &Actor,
        empresa: EmpresaId,
        contacto: ContactoId,
        d: RegistrarConsentimiento,
    ) -> Result<ConsentimientoVista, ErrorContactos> {
        self.exigir(actor, empresa).await?;
        let nuevo = NuevoConsentimiento::validar(&d.finalidad, &d.canal, d.otorgado, &d.fuente)?;
        let c = self
            .almacen
            .registrar(&Autor::equipo(actor), empresa, contacto, &nuevo)
            .await?;
        Ok(ConsentimientoVista::from(&c))
    }
}

impl<A, E> BuscarOCrearContacto for ServicioComandosContactos<A, E>
where
    A: GuardarContacto,
    E: ConsultaEmpresa,
{
    /// Lo que otros módulos piden por la API de contactos. Valida el teléfono ([`Telefono::nuevo`]), exige que la empresa
    /// exista y esté activa y busca o crea con [`GuardarContacto::buscar_o_crear_por_telefono`], que es idempotente. No
    /// comprueba permisos: no hay actor, quien llama ya los decidió. El autor del cambio es el sistema.
    async fn buscar_o_crear_por_telefono(
        &self,
        empresa: EmpresaId,
        telefono: &str,
    ) -> Result<ContactoBuscado, ErrorBuscarOCrear> {
        let telefono = Telefono::nuevo(telefono).map_err(|_| ErrorBuscarOCrear::TelefonoInvalido)?;
        match self.empresas.estado(empresa).await? {
            None => return Err(ErrorBuscarOCrear::EmpresaNoExiste),
            Some(EstadoEmpresa::Suspendida) => return Err(ErrorBuscarOCrear::EmpresaSuspendida),
            Some(EstadoEmpresa::Activa) => {}
        }
        let (contacto, creado) = self
            .almacen
            .buscar_o_crear_por_telefono(&Autor::sistema(), empresa, &telefono)
            .await
            .map_err(|e| match e {
                ErrorGuardar::Almacen(a) => a,
                // Buscar o crear por teléfono no puede chocar con una unicidad ni con una versión: lo que llegue es una falla.
                otro => ErrorAlmacen::Interno(otro.to_string()),
            })?;
        Ok(ContactoBuscado {
            contacto: resumen_de(&contacto),
            creado,
        })
    }
}

impl<A, E> RegistrarAceptacionDeLanding for ServicioComandosContactos<A, E>
where
    A: GuardarAceptacionDeLanding,
    E: ConsultaEmpresa,
{
    /// Lo que seguimiento pide por la API de contactos al registrar a quien llega de una landing. Primero valida el teléfono
    /// ([`Telefono::nuevo`]) y los textos ([`AceptacionValida::validar`]), luego exige que la empresa exista y esté activa y al final
    /// [`GuardarAceptacionDeLanding::aceptar_desde_landing`], que busca o crea el contacto y guarda la aceptación en una sola
    /// transacción. Sin actor: quien llama ya decidió; el autor del cambio es el sistema.
    async fn registrar_aceptacion_de_landing(
        &self,
        empresa: EmpresaId,
        telefono: &str,
        a: AceptacionDeLanding,
    ) -> Result<ContactoId, ErrorAceptacion> {
        let telefono = Telefono::nuevo(telefono).map_err(|_| ErrorAceptacion::TelefonoInvalido)?;
        let valida = AceptacionValida::validar(
            a.nombre.as_deref(),
            a.correo.as_deref(),
            &a.version,
            &a.texto,
            a.ip,
            &a.cubre,
        )
        .map_err(|e| ErrorAceptacion::DatoInvalido { campo: e.campo })?;
        match self.empresas.estado(empresa).await? {
            None => return Err(ErrorAceptacion::EmpresaNoExiste),
            Some(EstadoEmpresa::Suspendida) => return Err(ErrorAceptacion::EmpresaSuspendida),
            Some(EstadoEmpresa::Activa) => {}
        }
        self.almacen
            .aceptar_desde_landing(
                &Autor::sistema(),
                empresa,
                &telefono,
                a.contacto_esperado,
                &valida,
            )
            .await
            .map_err(|e| match e {
                ErrorAceptar::ContactoDistinto => ErrorAceptacion::ContactoDistinto,
                ErrorAceptar::Almacen(a) => ErrorAceptacion::Almacen(a),
            })
    }
}
