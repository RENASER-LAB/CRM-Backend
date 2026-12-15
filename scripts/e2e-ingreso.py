"""Pruebas reales de las opciones de ingreso del realm «crm» (spec 011), contra Keycloak y Mailpit de prueba.

Uso (lo llama scripts/e2e.sh; solo biblioteca estándar):
    python3 -I scripts/e2e-ingreso.py URL_REALM URL_MAILPIT URL_REALM_CON_GOOGLE

Recorre las páginas de Keycloak como un navegador, sin JavaScript: lee el formulario de cada página, lo envía y sigue
las redirecciones. Imprime una línea «✔» o «✘» por comprobación y sale con el número de fallas.
"""
import base64, hashlib, hmac, html, http.cookiejar, json, re, secrets, struct, sys, time
import urllib.error, urllib.parse, urllib.request
from html.parser import HTMLParser

REALM, BUZON, REALM_GOOGLE = sys.argv[1:4]
ORIGEN = "{0.scheme}://{0.netloc}".format(urllib.parse.urlparse(REALM))
CALLBACK = "http://localhost:3000/auth/callback"
CLAVE = "solo-pruebas"
OTP_PRUEBA = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"  # el segundo factor de las cuentas de prueba del realm (RFC 4226, apéndice D)
fallas = 0
PAGINAS = []  # el HTML de cada página que recorre el script (para revisar el tuteo al final)
CORREOS = []  # y el asunto y el texto de cada correo que lee en Mailpit


def comprobar(descripcion, condicion, detalle=""):
    """Imprime el resultado de una comprobación y cuenta las que fallan."""
    global fallas
    if condicion:
        print(f"  ✔ {descripcion}")
    else:
        fallas += 1
        print(f"  ✘ {descripcion} {detalle}"[:300])


def totp(secreto_b32, desfase=0):
    """Código TOTP (RFC 6238: HMAC-SHA1, 6 dígitos, 30 s) de un secreto en base32; `desfase` en ventanas de 30 s."""
    clave = base64.b32decode(secreto_b32.replace(" ", "").upper())
    h = hmac.new(clave, struct.pack(">Q", int(time.time() // 30) + desfase), hashlib.sha1).digest()
    o = h[19] & 15
    return "%06d" % ((struct.unpack(">I", h[o:o + 4])[0] & 0x7FFFFFFF) % 1000000)


class _SinRedireccion(urllib.request.HTTPRedirectHandler):
    """Deja ver cada redirección en vez de seguirla sola: así se nota cuándo Keycloak entrega el código al frontend."""
    def redirect_request(self, *args, **kwargs):
        return None


class _Formularios(HTMLParser):
    """Junta los formularios de una página: id, acción y campos con su valor."""
    def __init__(self):
        super().__init__()
        self.formularios, self._actual = [], None

    def handle_starttag(self, etiqueta, atributos):
        a = dict(atributos)
        if etiqueta == "form":
            self._actual = {"id": a.get("id", ""), "accion": html.unescape(a.get("action", "")), "campos": {}}
            self.formularios.append(self._actual)
        elif etiqueta == "input" and self._actual is not None and a.get("name"):
            if a.get("type") not in ("checkbox", "radio", "submit", "button") or a.get("checked") is not None:
                self._actual["campos"][a["name"]] = a.get("value", "")

    def handle_endtag(self, etiqueta):
        if etiqueta == "form":
            self._actual = None


class Navegador:
    """Un navegador mínimo con su propia sesión de cookies."""
    def __init__(self):
        # Keycloak marca sus cookies «Secure» aun en http://127.0.0.1 (los navegadores lo aceptan en 127.0.0.1): se
        # le dice a la política que las mande también por http.
        jar = http.cookiejar.CookieJar(http.cookiejar.DefaultCookiePolicy(secure_protocols=("https", "wss", "http")))
        self.opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar), _SinRedireccion)
        self.pagina, self.url, self.codigo = "", "", 0

    def pedir(self, url, datos=None):
        """GET (o POST con `datos`) y sigue las redirecciones dentro de Keycloak. Si Keycloak redirige a otro origen
        (el frontend), se detiene y deja esa URL en `self.url` sin pedirla."""
        for _ in range(12):
            cuerpo = urllib.parse.urlencode(datos).encode() if datos is not None else None
            try:
                r = self.opener.open(urllib.request.Request(url, data=cuerpo), timeout=30)
                self.codigo, self.pagina, self.url = r.status, r.read().decode("utf-8", "replace"), url
                PAGINAS.append(self.pagina)
                return self.pagina
            except urllib.error.HTTPError as e:
                destino = e.headers.get("Location")
                if e.code in (301, 302, 303, 307) and destino:
                    url, datos = urllib.parse.urljoin(url, destino), None
                    if not url.startswith(ORIGEN):
                        self.codigo, self.pagina, self.url = e.code, "", url
                        return ""
                    continue
                self.codigo, self.pagina, self.url = e.code, e.read().decode("utf-8", "replace"), url
                PAGINAS.append(self.pagina)
                return self.pagina
        raise RuntimeError("demasiadas redirecciones")

    def formulario(self, id_):
        """Acción y campos del formulario `id_` de la página actual (None si no está)."""
        p = _Formularios(); p.feed(self.pagina)
        return next((f for f in p.formularios if f["id"] == id_), None)

    def enviar(self, id_, **campos):
        """Envía el formulario `id_` con sus campos ocultos y los `campos` dados."""
        f = self.formulario(id_)
        if f is None:
            raise RuntimeError(f"no hay formulario «{id_}» en la página ({self.url[:80]})")
        return self.pedir(urllib.parse.urljoin(self.url, f["accion"]), {**f["campos"], **campos})

    def entregó_código(self):
        """¿Keycloak mandó al frontend con un código de autorización?"""
        return self.url.startswith(CALLBACK) and "code=" in self.url


def url_de_ingreso(realm=REALM):
    """Pedido de login del cliente crm-frontend (código con PKCE), como lo hace el frontend."""
    reto = base64.urlsafe_b64encode(hashlib.sha256(secrets.token_urlsafe(48).encode()).digest()).rstrip(b"=").decode()
    q = {"client_id": "crm-frontend", "response_type": "code", "scope": "openid", "redirect_uri": CALLBACK,
         "code_challenge": reto, "code_challenge_method": "S256", "state": "e2e", "nonce": "e2e"}
    return f"{realm}/protocol/openid-connect/auth?" + urllib.parse.urlencode(q)


def admin(metodo, ruta, cuerpo=None, realm="crm"):  # `ruta` empieza con «/»; realm "" = el servidor entero
    """Llama a la API de administración de Keycloak (cuenta de arranque de prueba) y devuelve (estado, json)."""
    t = json.load(urllib.request.urlopen(urllib.request.Request(
        f"{ORIGEN}/realms/master/protocol/openid-connect/token",
        urllib.parse.urlencode({"grant_type": "password", "client_id": "admin-cli", "username": "admin", "password": "solo-desarrollo"}).encode())))
    pedido = urllib.request.Request(f"{ORIGEN}/admin/realms/{realm}{ruta}", method=metodo,
        data=json.dumps(cuerpo).encode() if cuerpo is not None else None,
        headers={"authorization": "Bearer " + t["access_token"], "content-type": "application/json"})
    try:
        r = urllib.request.urlopen(pedido); datos = r.read()
        return r.status, (json.loads(datos) if datos else None)
    except urllib.error.HTTPError as e:
        return e.code, None


def correo_para(destino, desde=0):
    """Espera en Mailpit el último correo para `destino` (más nuevo que `desde` mensajes) y devuelve su texto."""
    for _ in range(40):
        lista = json.load(urllib.request.urlopen(f"{BUZON}/api/v1/search?query=" + urllib.parse.quote(f"to:{destino}")))
        if lista["messages_count"] > desde:
            mensaje = json.load(urllib.request.urlopen(f"{BUZON}/api/v1/message/{lista['messages'][0]['ID']}"))
            CORREOS.append(mensaje["Subject"] + "\n" + mensaje["Text"] + "\n" + mensaje["HTML"])
            return mensaje
        time.sleep(0.5)
    return None


def ingresar_con_clave(correo, clave=CLAVE):
    """Abre el login, envía correo y clave y devuelve el navegador, parado en lo que Keycloak pida después."""
    n = Navegador(); n.pedir(url_de_ingreso()); n.enviar("kc-form-login", username=correo, password=clave)
    return n


def elegir_metodo(n, titulo):
    """En «Pruebe de otra manera», elige el método que se llama `titulo` (la lista sale en el orden de las credenciales)."""
    n.enviar("kc-select-try-another-way-form")
    for bloque in re.findall(r'<li class="pf-v5-c-data-list__item.*?</li>', n.pagina, re.S):
        if titulo in html.unescape(bloque):
            p = _Formularios(); p.feed(bloque)
            return n.pedir(urllib.parse.urljoin(n.url, p.formularios[0]["accion"]), p.formularios[0]["campos"])
    raise RuntimeError(f"no hay el método «{titulo}»")


def pedir_otp(n):
    """Deja el navegador en el formulario del código de la app: tras recuperar la contraseña, Keycloak ofrece primero
    los códigos de respaldo (su credencial es más vieja) y hay que cambiar de método."""
    if n.formulario("kc-otp-login-form") is None:
        elegir_metodo(n, "App autenticadora")


def abrir_recuperacion(destino):
    """Pide «¿Olvidaste tu contraseña?» para `destino`, lee el correo en Mailpit y abre su enlace: devuelve (navegador, correo)."""
    n = Navegador(); n.pedir(url_de_ingreso())
    n.pedir(urllib.parse.urljoin(n.url, html.unescape(re.search(r'href="([^"]*reset-credentials[^"]*)"', n.pagina).group(1))))
    n.enviar("kc-reset-password-form", username=destino)
    mensaje = correo_para(destino)
    n.pedir(enlace_de_correo(mensaje))
    return n, mensaje


def tokens_otp(correo_cuenta):
    """Etiquetas de los OTP que la cuenta tiene guardados, según la API de administración."""
    _, usuarios = admin("GET", "/users?exact=true&username=" + urllib.parse.quote(correo_cuenta))
    _, credenciales = admin("GET", f"/users/{usuarios[0]['id']}/credentials")
    return [c["userLabel"] for c in credenciales if c["type"] == "otp"]


def secreto_de(n):
    """Clave base32 de la página de configurar OTP. Sin JavaScript hay que abrir «¿No consigues escanear?» (modo manual)."""
    manual = re.search(r'<a href="([^"]+)" id="mode-manual"', n.pagina)
    n.pedir(urllib.parse.urljoin(n.url, html.unescape(manual.group(1))))
    return re.search(r'id="kc-totp-secret-key">([^<]+)<', n.pagina).group(1).replace(" ", "")


def enlace_de_correo(mensaje):
    """Primer enlace del texto de un correo de Mailpit (el de «restablecer contraseña» de Keycloak)."""
    return html.unescape(re.search(r"https?://\S+", mensaje["Text"]).group(0))


# ---------------------------------------------------------------------------------------------------------------
print("Sin registro abierto (spec 011-R3)")
n = Navegador(); n.pedir(url_de_ingreso())
comprobar("la página de login no ofrece registrarse", "kc-registration" not in n.pagina and "registrations" not in n.pagina)
n.pedir(REALM + "/protocol/openid-connect/registrations?client_id=crm-frontend&response_type=code&redirect_uri=" + urllib.parse.quote(CALLBACK))
comprobar("pedir la página de registro no la muestra", n.formulario("kc-register-form") is None, f"(estado {n.codigo})")

print("Continuar con Google (spec 011-R1)")
sin = Navegador().pedir(url_de_ingreso())
comprobar("sin variables, el botón de Google NO aparece", "social-google" not in sin and "Continuar con Google" not in sin)
n = Navegador(); n.pedir(url_de_ingreso(REALM_GOOGLE)); login_google = n.pagina
comprobar("con variables, aparece «Continuar con Google»", 'id="social-google"' in n.pagina and "Continuar con Google" in n.pagina)
enlace = re.search(r'id="social-google"[^>]*href="([^"]+)"', n.pagina) or re.search(r'href="([^"]+)"[^>]*id="social-google"', n.pagina)
n.pedir(urllib.parse.urljoin(n.url, html.unescape(enlace.group(1))))  # se detiene al salir hacia Google
destino = n.url
comprobar("el botón lleva a Google con el id de cliente de las variables (sin ir a Google)",
          destino.startswith("https://accounts.google.com/") and "client_id=id-de-mentira.apps.googleusercontent.com" in destino, destino[:120])

print("Tema: placeholder, subtítulo y errores anunciados (spec 011-R6)")
comprobar("el campo del correo trae su placeholder", 'placeholder="Tu correo"' in sin)
comprobar("el subtítulo sin Google dice «Entra con tu correo de la empresa»", "Entra con tu correo de la empresa" in sin and "Entra con Google" not in sin)
comprobar("el subtítulo con Google dice «Entra con Google o con tu correo de la empresa»", "Entra con Google o con tu correo de la empresa" in login_google)
mala = ingresar_con_clave("nadie@renaser.pe", "mala")
comprobar("el error del formulario va en role=\"alert\" (el lector de pantalla lo anuncia)", re.search(r'role="alert"[^>]*>\s*<div[^>]*>\s*<div[^>]*id="input-error-username"', mala.pagina) is not None)

print("Segundo factor obligatorio (spec 011-R2)")
correo = f"nueva-{secrets.token_hex(3)}@renaser.pe"
estado, _ = admin("POST", "/users", {"username": correo, "email": correo, "emailVerified": True, "enabled": True, "firstName": "Nueva", "lastName": "Cuenta",
                                    "credentials": [{"type": "password", "value": CLAVE, "temporary": False}]})
comprobar("la empresa crea una cuenta con correo y contraseña", estado == 201, f"(estado {estado})")
n = ingresar_con_clave(correo)
comprobar("con solo la contraseña NO entra: Keycloak pide configurar el OTP", n.formulario("kc-totp-settings-form") is not None and not n.entregó_código())
secreto = secreto_de(n)
n.enviar("kc-totp-settings-form", totp=totp(secreto), userLabel="E2E")
codigos = re.findall(r"<li>([A-Z0-9]{4}-[A-Z0-9]{4}-[A-Z0-9]{4})</li>", n.pagina)
comprobar("tras el OTP ofrece 12 códigos de respaldo", len(codigos) == 12 and n.formulario("kc-recovery-codes-settings-form") is not None, f"({len(codigos)})")
n.enviar("kc-recovery-codes-settings-form")
comprobar("al guardar los códigos, entra (el frontend recibe el código de autorización)", n.entregó_código(), n.url[:100])

n = ingresar_con_clave(correo)
comprobar("el siguiente ingreso con contraseña pide el código de la app", n.formulario("kc-otp-login-form") is not None and not n.entregó_código())
n.enviar("kc-otp-login-form", otp="000000")
comprobar("un código malo no entra", n.formulario("kc-otp-login-form") is not None and not n.entregó_código())
n.enviar("kc-otp-login-form", otp=totp(secreto, +1))  # la ventana siguiente: la actual ya se usó al configurar
comprobar("con el código de la app entra", n.entregó_código(), n.url[:100])

n = ingresar_con_clave(correo)
elegir_metodo(n, "Código de respaldo")
comprobar("pide un código de respaldo", n.formulario("kc-recovery-code-login-form") is not None, n.pagina[:200])
n.enviar("kc-recovery-code-login-form", recoveryCodeInput=codigos[0])
comprobar("con el código de respaldo #1 entra", n.entregó_código(), n.url[:100])

print("Recuperar contraseña (spec 011-R4)")
n = Navegador(); n.pedir(url_de_ingreso())
comprobar("el enlace «¿Olvidaste tu contraseña?» está visible", "¿Olvidaste tu contraseña?" in n.pagina and "reset-credentials" in n.pagina)
ruta = html.unescape(re.search(r'href="([^"]*reset-credentials[^"]*)"', n.pagina).group(1))
n.pedir(urllib.parse.urljoin(n.url, ruta))
antes = json.load(urllib.request.urlopen(f"{BUZON}/api/v1/messages"))["total"]
n.enviar("kc-reset-password-form", username=correo)
mensaje = correo_para(correo)
comprobar("Keycloak envía el correo por SMTP y Mailpit lo atrapa (se lee por su API)", mensaje is not None and "action-token" in mensaje["Text"])
n.pedir(enlace_de_correo(mensaje))
comprobar("el enlace lleva a configurar un OTP nuevo (el correo reemplaza también el segundo factor)", n.formulario("kc-totp-settings-form") is not None)
secreto2 = secreto_de(n)
n.enviar("kc-totp-settings-form", totp=totp(secreto2), userLabel="E2E nuevo")
nueva = "Nueva-" + secrets.token_hex(4)
comprobar("luego pide la contraseña nueva", n.formulario("kc-passwd-update-form") is not None)
n.enviar("kc-passwd-update-form", **{"password-new": nueva, "password-confirm": nueva})
comprobar("con la contraseña nueva entra", n.entregó_código(), n.url[:100])
comprobar("el reinicio dejó UN solo OTP y es el nuevo (se lee por la API de administración)", tokens_otp(correo) == ["E2E nuevo"], str(tokens_otp(correo)))
n = ingresar_con_clave(correo, nueva); pedir_otp(n)
n.enviar("kc-otp-login-form", otp=totp(secreto2, +1))
comprobar("el OTP nuevo sí", n.entregó_código(), n.url[:100])
n = ingresar_con_clave(correo, CLAVE)
comprobar("la contraseña vieja ya no sirve", n.formulario("kc-otp-login-form") is None and not n.entregó_código())

# Una cuenta con contraseña y SIN OTP (recién creada por la empresa, o creada por Google y con contraseña puesta después) no
# puede saltarse el segundo factor por el correo: el flujo exige configurar el OTP antes de entregar el código.
sin_otp = f"sinotp-{secrets.token_hex(3)}@renaser.pe"
admin("POST", "/users", {"username": sin_otp, "email": sin_otp, "emailVerified": True, "enabled": True, "firstName": "Sin", "lastName": "Otp",
                         "credentials": [{"type": "password", "value": CLAVE, "temporary": False}]})
n, _ = abrir_recuperacion(sin_otp)
comprobar("una cuenta SIN OTP que recupera su contraseña por correo debe configurar el OTP (no entra solo con el correo)",
          n.formulario("kc-totp-settings-form") is not None and not n.entregó_código(), n.url[:100])
secreto3 = secreto_de(n)
n.enviar("kc-totp-settings-form", totp=totp(secreto3), userLabel="E2E sin OTP")
if n.formulario("kc-recovery-codes-settings-form") is not None:
    n.enviar("kc-recovery-codes-settings-form")
comprobar("y la contraseña nueva; solo entonces recibe el código de autorización", n.formulario("kc-passwd-update-form") is not None and not n.entregó_código())
n.enviar("kc-passwd-update-form", **{"password-new": nueva, "password-confirm": nueva})
if n.formulario("kc-recovery-codes-settings-form") is not None:  # «agregar códigos de respaldo» pide los códigos al final
    n.enviar("kc-recovery-codes-settings-form")
comprobar("al terminar entra", n.entregó_código(), n.url[:100])
comprobar("y la cuenta quedó con un OTP", tokens_otp(sin_otp) == ["E2E sin OTP"])

print("Password grant solo local y fuerza bruta (spec 011-R5)")


def pedir_token(cliente, usuario, clave, otp=None, realm=REALM):
    """Password grant: devuelve el JSON de respuesta (con access_token o con error); si Keycloak niega con una página HTML
    (cuenta sin OTP: «Acceso denegado», 401), devuelve {"error": "acceso_denegado"}."""
    datos = {"grant_type": "password", "client_id": cliente, "username": usuario, "password": clave}
    if otp:
        datos["totp"] = otp
    try:
        return json.load(urllib.request.urlopen(urllib.request.Request(realm + "/protocol/openid-connect/token", urllib.parse.urlencode(datos).encode())))
    except urllib.error.HTTPError as e:
        cuerpo = e.read()
        PAGINAS.append(cuerpo.decode("utf-8", "replace"))  # la página «Acceso denegado» también se revisa en el tuteo
        try:
            return json.loads(cuerpo)
        except ValueError:
            return {"error": "acceso_denegado" if e.code == 401 else f"http_{e.code}"}


sin_otp2 = f"sinotp2-{secrets.token_hex(3)}@renaser.pe"
admin("POST", "/users", {"username": sin_otp2, "email": sin_otp2, "emailVerified": True, "enabled": True, "firstName": "Sin", "lastName": "Otp",
                         "credentials": [{"type": "password", "value": CLAVE, "temporary": False}]})
comprobar("el password grant NO da token a una cuenta sin OTP aunque la contraseña sea buena (acceso denegado, 401)", pedir_token("crm-pruebas", sin_otp2, CLAVE).get("error") == "acceso_denegado")
comprobar("ni con un código OTP inventado", "access_token" not in pedir_token("crm-pruebas", sin_otp2, CLAVE, "123456"))
comprobar("el password grant con cuenta de prueba, contraseña y OTP sí da token", "access_token" in pedir_token("crm-pruebas", "plataforma", CLAVE, totp(OTP_PRUEBA, +1)))
comprobar("admin-cli no tiene password grant en el realm «crm»", pedir_token("admin-cli", "plataforma", CLAVE, totp(OTP_PRUEBA, -1)).get("error") == "unauthorized_client")


def cuenta_con_otp(secreto_b32):
    """Crea por la API de administración una cuenta con contraseña y un OTP de secreto conocido (mismo formato que el import del realm)."""
    c = f"bruta-{secrets.token_hex(3)}@renaser.pe"
    estado, _ = admin("POST", "/users", {"username": c, "email": c, "emailVerified": True, "enabled": True, "firstName": "Bruta", "lastName": "Fuerza",
        "credentials": [{"type": "password", "value": CLAVE, "temporary": False},
                        {"type": "otp", "userLabel": "E2E", "secretData": json.dumps({"value": secreto_b32}),
                         "credentialData": json.dumps({"subType": "totp", "digits": 6, "counter": 0, "period": 30, "algorithm": "HmacSHA1", "secretEncoding": "BASE32"})}]})
    assert estado == 201, estado
    return c


# La cuenta tiene contraseña buena Y OTP bueno: lo único que puede frenarla es la fuerza bruta (control: otra igual, sin malos intentos, entra).
secreto_bruta = base64.b32encode(secrets.token_bytes(20)).decode()
control, atacada = cuenta_con_otp(secreto_bruta), cuenta_con_otp(secreto_bruta)
comprobar("control: una cuenta con contraseña y OTP buenos, sin malos intentos, obtiene token", "access_token" in pedir_token("crm-pruebas", control, CLAVE, totp(secreto_bruta, 0)))
fuerza = [pedir_token("crm-pruebas", atacada, CLAVE, "000000").get("error") for _ in range(6)]
comprobar("la fuerza bruta bloquea la cuenta tras varios intentos malos: ni la contraseña y el OTP buenos entran", all(fuerza) and "access_token" not in pedir_token("crm-pruebas", atacada, CLAVE, totp(secreto_bruta, 0)))
_, bloqueo = admin("GET", "/attack-detection/brute-force/users/" + admin("GET", "/users?exact=true&username=" + urllib.parse.quote(atacada))[1][0]["id"])
ingresar_con_clave(atacada)  # la pantalla de una cuenta bloqueada también se revisa en el tuteo
comprobar("y la API de administración la ve bloqueada", bloqueo is not None and bloqueo.get("disabled") is True, str(bloqueo))

print("Primer ingreso con un proveedor externo, sin enlazar solo (spec 011-R1)")
# La cuenta externa tiene el correo de «juan» (cuenta de prueba que ya existe, con OTP). Google real no se puede usar en pruebas:
# se arma un proveedor OIDC falso (otro realm del mismo Keycloak) y se lo cuelga
# del flujo de primer ingreso del realm «crm», el mismo que usa Google. El container habla con Keycloak por localhost:8080.
sin_otp4 = f"sinotp4-{secrets.token_hex(3)}@renaser.pe"  # cuenta con contraseña y SIN OTP, con el correo de una cuenta externa
admin("POST", "/users", {"username": sin_otp4, "email": sin_otp4, "emailVerified": True, "enabled": True, "firstName": "Sin", "lastName": "Otp",
                         "credentials": [{"type": "password", "value": CLAVE, "temporary": False}]})
ext = "http://localhost:8080/realms/idpfalso/protocol/openid-connect"
admin("POST", "", {"realm": "idpfalso", "enabled": True,
      "clients": [{"clientId": "crm-kc", "enabled": True, "publicClient": False, "secret": "secreto-falso", "standardFlowEnabled": True,
                   "redirectUris": [f"{REALM}/broker/falso/endpoint"]}],
      "users": [{"username": "externa", "email": "juan@renaser.pe", "emailVerified": True, "enabled": True, "firstName": "Ana", "lastName": "Externa",
                 "credentials": [{"type": "password", "value": "x", "temporary": False}]},
                {"username": "externasin", "email": sin_otp4, "emailVerified": True, "enabled": True, "firstName": "Ana", "lastName": "Sin",
                 "credentials": [{"type": "password", "value": "x", "temporary": False}]},
                {"username": "nuevo", "email": f"nuevo-{secrets.token_hex(3)}@externo.pe", "emailVerified": True, "enabled": True, "firstName": "Nuevo", "lastName": "Externo",
                 "credentials": [{"type": "password", "value": "x", "temporary": False}]}]}, realm="")
estado, _ = admin("POST", "/identity-provider/instances", {"alias": "falso", "providerId": "oidc", "enabled": True, "trustEmail": True,
      "firstBrokerLoginFlowAlias": "first broker login crm",
      "config": {"clientId": "crm-kc", "clientSecret": "secreto-falso", "clientAuthMethod": "client_secret_post", "validateSignature": "false",
                 "authorizationUrl": f"{ORIGEN}/realms/idpfalso/protocol/openid-connect/auth", "tokenUrl": ext + "/token", "defaultScope": "openid profile email"}})
comprobar("se arma el proveedor falso con el flujo «first broker login crm»", estado == 201, f"(estado {estado})")


def por_proveedor(usuario):
    """Entra por el botón del proveedor falso con la cuenta externa `usuario`; deja el navegador donde pare Keycloak."""
    n = Navegador(); n.pedir(url_de_ingreso())
    n.pedir(urllib.parse.urljoin(n.url, html.unescape(re.search(r'id="social-falso"[^>]*href="([^"]+)"', n.pagina).group(1))))
    n.enviar("kc-form-login", username=usuario, password="x")
    return n


n = por_proveedor("externa")
comprobar("con el correo de una cuenta que ya existe NO la enlaza solo: pide confirmar", n.formulario("kc-register-form") is not None and not n.entregó_código())
n.enviar("kc-register-form", submitAction="linkAccount")
comprobar("luego pide re-autenticarse con la contraseña de la cuenta (no por correo)", n.formulario("kc-form-login") is not None and "password" in n.pagina and not n.entregó_código())
n.enviar("kc-form-login", username="juan@renaser.pe", password=CLAVE)
comprobar("y su segundo factor", (n.formulario("kc-otp-login-form") is not None or n.formulario("kc-recovery-code-login-form") is not None) and not n.entregó_código())
pedir_otp(n)
n.enviar("kc-otp-login-form", otp=totp(OTP_PRUEBA, +1))  # +1: el +0 lo usa el E2E al pedir el token de juan
comprobar("con todo eso queda vinculada y entra", n.entregó_código(), n.url[:100])
n = por_proveedor("externa")
comprobar("la vez siguiente entra directo con el proveedor, sin pedir el OTP de Keycloak (basta el segundo factor del proveedor)", n.entregó_código(), n.url[:100])
n = por_proveedor("externasin")
n.enviar("kc-register-form", submitAction="linkAccount")
n.enviar("kc-form-login", username=sin_otp4, password=CLAVE)
comprobar("enlazar un proveedor a una cuenta con contraseña y SIN OTP obliga a configurar el OTP antes de entregar el código",
          n.formulario("kc-totp-settings-form") is not None and not n.entregó_código(), n.url[:100])
secreto4 = secreto_de(n)
n.enviar("kc-totp-settings-form", totp=totp(secreto4), userLabel="E2E enlace")
while n.formulario("kc-recovery-codes-settings-form") is not None:
    n.enviar("kc-recovery-codes-settings-form")
comprobar("y solo entonces entra, y la cuenta queda con su OTP", n.entregó_código() and tokens_otp(sin_otp4) == ["E2E enlace"], n.url[:100])
n = por_proveedor("nuevo")
comprobar("una cuenta externa sin cuenta local también entra sin OTP de Keycloak (no recibe datos: el backend no la enlaza a ninguna persona)", n.entregó_código(), n.url[:100])

print("Tuteo en español de Perú (spec 011-R6)")
todo = "\n".join(PAGINAS)
for texto in ("Configura tu app autenticadora", "Debes configurar tu app autenticadora para activar tu cuenta.", "código QR", "Escribe el código de un solo uso que te muestra la app",
              "Tus códigos de respaldo", "Prueba de otra manera", "Elige cómo ingresar", "¿Olvidaste tu contraseña?", "Ya existe una cuenta con", "Ingresa para vincular tu cuenta con"):
    comprobar(f"las pantallas dicen «{texto}»", texto in todo)
comprobar("ninguna pantalla dice «código de barras» ni «aplicación de identificación móvil»", "código de barras" not in todo and "identificación móvil" not in todo)
comprobar("el correo de recuperar contraseña está en tuteo («Restablece tu contraseña», «Si fuiste tú»)", any("Restablece tu contraseña" in c and "Si fuiste tú" in c for c in CORREOS))
# Keycloak pasa el plazo ya con su unidad («5 minutos»): el texto no debe repetirla («5 minutos minutos»).
comprobar("el correo dice el plazo del enlace una sola vez, con su unidad («vence en 5 minutos»)",
          any(re.search(r"vence en \d+ (minutos?|horas?|días?)\b", c) for c in CORREOS)
          and not any(re.search(r"(minutos?|horas?|días?) (minutos?|horas?|días?)", c) for c in CORREOS))
PROHIBIDO = re.compile(r"\busted\b|\bsu (cuenta|contraseña|correo)\b|\bintroduzca\b|\bhaga (clic|click)\b|\bpruebe\b|\bingrese\b|\btiene que\b", re.I)
mal = sorted({m.group(0).lower() for texto in PAGINAS + CORREOS for m in PROHIBIDO.finditer(texto)})
comprobar(f"ninguna de las {len(PAGINAS)} páginas ni de los {len(CORREOS)} correos recorridos usa «usted» («su cuenta», «Introduzca», «haga clic», «Pruebe»...)", not mal, str(mal))

sys.exit(fallas)
