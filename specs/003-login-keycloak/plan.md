# Plan de implementación: Login con Keycloak y permisos

**Rama**: `feature/login-keycloak` | **Fecha**: 2026-12-15 | **Spec**: [spec.md](spec.md)

## Resumen
Cada pedido a `/v1` trae `Authorization: Bearer <token>`. Un middleware pregunta a Keycloak si el token es válido
(introspección, RFC 7662) y arma el **actor**: la persona del CRM, si es admin-plataforma y sus membresías. Los casos de
uso de empresas y de usuarios reciben el actor y deciden el permiso (ARCH-02: «la autorización definitiva vive en el
caso de uso»).

## Contexto técnico
**Lenguaje/versión**: Rust 1.100.1 (workspace de la fase 1).
**Dependencias nuevas** (aprobadas el 2026-12-15): `oauth2` 5.0 (introspección) y `reqwest` 0.12.28 (su cliente HTTP).
Se empezó con `openidconnect` 4.1, pero trae `rsa` 0.9 (RUSTSEC-2023-0071) y solo se usaba su `oauth2`: el dueño lo
cambió. `chrono`, que trae `oauth2`, queda como excepción anotada en el ADR 0001.
**Almacenamiento**: PostgreSQL 18; esquema nuevo `identidad` con la tabla `identidades` (emisor, sujeto → persona).
**Pruebas**: `cargo test`; Keycloak de mentira (un servidor Axum en la prueba) para la integración; Keycloak real en
Docker solo en el E2E.
**Plataforma**: servicio Linux en Docker.
**Restricciones**: sin Keycloak no se atiende (503); una sesión cerrada deja de servir en menos de 30 s (caché de 15 s).

## Revisión de la constitución
| Principio | Cumple | Cómo |
|---|---|---|
| I Arquitectura | Sí | Módulo `identidad` con 4 crates (sin `api`: ningún otro módulo lo usa); empresas y usuarios no dependen de él: reciben el actor del `kernel`. Sin ciclos |
| II Stack | Sí | Solo `oauth2` 5.0 y `reqwest` 0.12.28, aprobados |
| III No inventar | Sí | La validación es la introspección de `oauth2`; nada de validar tokens a mano |
| IV Seguridad | Sí | Se niega por defecto; 401, 403 y 404 sin revelar empresas ajenas; correo verificado; función limitada en la base |
| V Calidad | Sí | Pruebas de política, de casos de uso, de integración y E2E con Keycloak real |
| VI Trazable | Sí | Una feature, un commit por pieza |

## Diseño

### Actor (en `kernel`)
`Actor { usuario: UsuarioId, admin_plataforma: bool, membresias: Vec<Membresia { empresa, rol, activa }> }` con reglas
puras: `puede_ver_empresa`, `puede_manejar_personas` (admin-plataforma, o Administrador activo de esa empresa).

### Módulo `identidad`
- **domain**: lo que dice Keycloak de un token (`activa`, `sujeto`, `emisor`, `correo`, `correo_verificado`, roles) y
  la regla de enlace: sin correo verificado no se enlaza (FR-010).
- **application**: `ResolverActor`: introspección → identidad enlazada o enlace por correo → membresías → actor.
  Puertos: `IntrospeccionTokens`, `Identidades`, `PersonasDelCrm`.
- **outbound**: introspección con `oauth2` (cliente confidencial `crm-backend`) y caché de 15 s; repositorio de
  `identidades` (esquema `identidad`); `PersonasDelCrm` por la API de usuarios.
- **inbound**: middleware de Axum que lee `Authorization`, resuelve el actor y lo deja en el pedido; 401 si falta o no
  sirve, 503 si Keycloak no responde.
- **Sin `api`**: `ResolverActor` vive en application y lo usan su inbound y `apps/api`. Empresas y usuarios solo
  reciben `kernel::Actor`; un crate `api` vacío no tendría responsabilidad real (`arquitectura.md`, sección 2).

### Usuarios
`usuarios-api` gana `ConsultaPersonas` (buscar por correo y membresías de una persona). Las membresías de una persona en
todas sus empresas se leen con una función `SECURITY DEFINER` de la base (`usuarios.membresias_de`), porque se leen
antes de saber la empresa y la seguridad por fila no lo permitiría.

### Permisos en los casos de uso
- Empresas: crear y listar todas → admin-plataforma (403 si no); ver → admin-plataforma o miembro activo de una
  empresa activa (404 si no); editar, suspender y activar → admin-plataforma (FR-013).
- Usuarios: ver → miembro activo de una empresa activa o admin-plataforma (404 si no); agregar, cambiar rol, suspender
  y activar → Administrador activo o admin-plataforma (403 si es miembro con otro rol, 404 si no es miembro).

### Configuración
`KEYCLOAK_EMISOR`, `KEYCLOAK_INTROSPECCION`, `KEYCLOAK_CLIENTE` y `KEYCLOAK_SECRETO` (este último, solo por entorno).
Realm de desarrollo `crm` en `deploy/local/keycloak/` con el cliente `crm-backend`, el rol `admin-plataforma` y cuentas
de prueba.

## Estructura
```text
modules/identidad/{domain,application,inbound,outbound}
modules/identidad/outbound/migrations/0001_identidades.sql
modules/usuarios/outbound/migrations/0003_membresias_propias.sql
shared/kernel/src/actor.rs
deploy/local/keycloak/realm-crm.json
```

## Seguimiento de complejidad
| Qué | Por qué hace falta | Alternativa más simple descartada |
|---|---|---|
| Función `SECURITY DEFINER` | Leer las membresías de una persona antes de saber la empresa | Abrir la seguridad por fila: rompe el aislamiento |
| Caché de 15 s | No llamar a Keycloak en cada pedido | Sin caché: una llamada a Keycloak por pedido |
