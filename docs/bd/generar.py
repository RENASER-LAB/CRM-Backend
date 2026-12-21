"""Genera, desde modelo.txt y er.txt, el SQL (bd.sql), las fases de normalización y la página del artifact.

Uso: python3 -I generar.py <carpeta de salida para index.html>
"""
import json, re, sys
from pathlib import Path

AQUI = Path(__file__).parent

# ---------- 1. El modelo ----------
def leer_modelo():
    T, M, cur = [], [], None
    for l in (AQUI / 'modelo.txt').read_text(encoding='utf-8').split('\n'):
        if not l.strip(): continue
        if l[0] == '@':
            a, b, c = l[1:].split('|'); M.append(dict(id=a, n=b, d=c)); continue
        if l[0] != ' ':
            h, d = l.split('|', 1); n, s = h.split()
            cur = dict(n=n, s=s, m=M[-1]['id'], d=d, c=[], pk=None, u=[], k=[], x=[]); T.append(cur); continue
        l = l.strip()
        if l.startswith('x '): cur['x'].append(l[2:]); continue
        if re.match(r'[puk] ', l):
            for p in l.split(';'):
                t, v = p.split(' ', 1)
                if t == 'p': cur['pk'] = v.split(',')
                elif t == 'u': cur['u'].append(v.split(','))
                else:
                    g = re.match(r'(.+?)>(\w+)\((.+)\)', v); cur['k'].append([g[1].split(','), g[2], g[3].split(',')])
            continue
        for p in re.split(r';(?=[a-z_0-9]+:)', l):
            g = re.match(r'(\w+):([a-z0-9(),\[\]]+?)(\?)?(?:>(\w+))?(?:=([\w,]+))?(?:#(.+))?$', p)
            assert g, (cur['n'], p)
            cur['c'].append(dict(n=g[1], t=g[2], o=bool(g[3]), f=g[4], v=g[5].split(',') if g[5] else None, q=g[6]))
    B = {t['n']: t for t in T}; assert len(B) == len(T)
    for t in T:
        if t['s'] == 'E': t['c'].insert(0, dict(n='empresa_id', t='uuid', o=False, f='empresas', v=None, q=None))
        if not t['pk']:
            t['c'].insert(0, dict(n='id', t='uuid', o=False, f=None, v=None, q=None)); t['pk'] = ['id']
            if t['s'] == 'E': t['u'].insert(0, ['empresa_id', 'id'])
        nombres = [c['n'] for c in t['c']]; assert len(nombres) == len(set(nombres)), t['n']
        for q in [t['pk']] + t['u']: assert all(c in nombres for c in q), (t['n'], q)
    return M, T, B

# ---------- 2. El SQL ----------
EXTRA = [
    "-- Como mucho un chat abierto por contacto y canal, y una identidad principal por tipo.",
    "CREATE UNIQUE INDEX ON conversaciones (empresa_id, contacto_id, canal_id) WHERE estado <> 'cerrada';",
    "CREATE UNIQUE INDEX ON contacto_identidades (empresa_id, contacto_id, tipo) WHERE es_principal;",
    "CREATE INDEX ON mensajes (empresa_id, conversacion_id, enviado_en);",
    "-- Los vectores, con clave; una ruta por tarea, marca y orden; un trabajo en curso por conexión.",
    "ALTER TABLE ia_rutas ADD CHECK (tarea <> 'embeddings' OR metodo = 'clave_api');",
    "ALTER TABLE conexiones_ia ADD CHECK (metodo = 'clave_api' OR proveedor = 'openai');",
    "CREATE UNIQUE INDEX ON ia_rutas (empresa_id, tarea, marca_id, orden) NULLS NOT DISTINCT;",
    "CREATE UNIQUE INDEX ON ia_trabajos (empresa_id, conexion_id) WHERE estado = 'en_curso';",
    "-- El cobro directo (spec 029) no tiene token; los demás proveedores sí, y no llevan datos de cobro.",
    "ALTER TABLE integraciones ADD CHECK (CASE WHEN proveedor = 'cobro_directo' THEN tipo_token IS NULL AND secreto_ref IS NULL ELSE tipo_token IS NOT NULL AND secreto_ref IS NOT NULL END);",
    "ALTER TABLE integraciones ADD CHECK (CASE WHEN proveedor = 'cobro_directo' THEN datos IS NOT NULL AND medios IS NOT NULL AND medios <@ ARRAY['yape', 'transferencia'] ELSE datos IS NULL AND medios IS NULL AND marca_id IS NULL END);",
    "-- Studios (spec 041): los topes de cada producción y lo que mira su trabajador.",
    "ALTER TABLE materiales ADD CHECK (duracion_ms > 0);",
    "ALTER TABLE producciones ADD CHECK (duracion_ms BETWEEN 5000 AND 600000);",
    "ALTER TABLE producciones ADD CHECK (correcciones BETWEEN 0 AND 2 AND reintentos BETWEEN 0 AND 2);",
    "ALTER TABLE producciones ADD CHECK (presupuesto_tokens > 0);",
    "CREATE INDEX ON producciones (creado_en, id) WHERE estado IN ('pendiente', 'procesando');",
]
NO_NEGATIVOS = r'(monto|precio|precio_unitario|descuento|cantidad|cupos|acompanantes)$'

def sql(T, B):
    out = ['-- Generado por docs/bd/generar.py desde modelo.txt. Borrador: falta separar por módulo y pasar a migraciones de SQLx.',
           'CREATE EXTENSION IF NOT EXISTS vector;']
    fks, idx = [], []
    for t in T:
        r = []
        for c in t['c']:
            s = f"  {c['n']} {c['t']}" + ('' if c['o'] else ' NOT NULL')
            if c['n'] == 'id': s += ' DEFAULT uuidv7()'
            if c['n'] == 'creado_en': s += ' DEFAULT now()'
            if c['v']: s += f" CHECK ({c['n']} IN (" + ', '.join("'" + v + "'" for v in c['v']) + '))'
            if re.match(NO_NEGATIVOS, c['n']): s += f" CHECK ({c['n']} >= 0)"
            r.append(s)
        r.append('  PRIMARY KEY (' + ', '.join(t['pk']) + ')')
        r += ['  UNIQUE (' + ', '.join(u) + ')' for u in t['u']]
        out.append(f"CREATE TABLE {t['n']} (\n" + ',\n'.join(r) + '\n);')
        vistas = []
        for c in t['c']:
            if not c['f']: continue
            o = B[c['f']]; clave = [k for k in o['pk'] if k != 'empresa_id']; assert len(clave) == 1, (t['n'], c['n'])
            if o['s'] == 'E' and t['s'] == 'G': raise Exception(t['n'])
            a, b = (['empresa_id', c['n']], ['empresa_id', clave[0]]) if t['s'] == 'E' and o['s'] == 'E' else ([c['n']], clave)
            fks.append(f"ALTER TABLE {t['n']} ADD FOREIGN KEY ({', '.join(a)}) REFERENCES {c['f']} ({', '.join(b)});"); vistas.append(a)
        for a, o, b in t['k']:
            fks.append(f"ALTER TABLE {t['n']} ADD FOREIGN KEY ({', '.join(a)}) REFERENCES {o} ({', '.join(b)});"); vistas.append(a)
        hay = [t['pk']] + t['u']
        for a in vistas:
            if not any(set(h[:len(a)]) == set(a) for h in hay):
                idx.append(f"CREATE INDEX ON {t['n']} ({', '.join(a)});"); hay.append(a)
    out += fks + EXTRA + idx
    out.append('-- Candado: cada consulta solo ve la empresa elegida. Sin empresa elegida, no ve nada.')
    e = "(empresa_id = NULLIF(current_setting('app.empresa_id', true), '')::uuid)"
    for t in T:
        if t['s'] == 'E':
            out.append(f"ALTER TABLE {t['n']} ENABLE ROW LEVEL SECURITY;\nALTER TABLE {t['n']} FORCE ROW LEVEL SECURITY;\n"
                       f"CREATE POLICY por_empresa ON {t['n']} USING {e} WITH CHECK {e};")
    return '\n'.join(out) + '\n', len(fks)

# ---------- 3. Las fases de normalización ----------
# Tabla que nace al normalizar: (norma, tabla del borrador donde estaba, columna con la lista)
NACE = {'linea_usos': (1, 'lineas_whatsapp', 'usos'), 'contacto_identidades': (1, 'contactos', 'telefono_1, telefono_2, correo'),
 'lead_respuestas': (1, 'leads', 'respuestas'), 'publicacion_hashtags': (1, 'publicaciones', 'hashtags'),
 'publicacion_laminas': (1, 'publicaciones', 'laminas'), 'publicacion_destinos': (5, 'publicaciones', 'cuentas, ubicaciones'),
 'destino_metricas': (1, 'publicaciones', 'resultados_por_dia'), 'publicacion_revisiones': (1, 'publicaciones', 'revisiones'),
 'mensaje_archivos': (1, 'mensajes', 'archivos'), 'landing_pasos': (1, 'landings', 'pasos_hechos'),
 'formulario_preguntas': (1, 'landings', 'preguntas'), 'documento_roles': (1, 'documentos', 'roles_permitidos'),
 'bot_textos_fijos': (1, 'bot_voces', 'textos_fijos'), 'pedido_items': (1, 'pedidos', 'productos, cantidades, precios'),
 'rol_permisos': (1, 'roles', 'permisos'), 'permisos': (2, 'roles', 'descripcion_de_cada_permiso'),
 'recordatorio_envios': (1, 'recordatorios', 'inscritos_avisados'), 'aprobacion_formatos': (1, 'empresas', 'formatos_con_aprobacion'),
 'oportunidad_etapas': (1, 'oportunidades', 'historial_etapas'), 'conversacion_pases': (1, 'conversaciones', 'historial_pases'),
 'calificaciones': (1, 'conversaciones', 'historial_calificaciones'), 'ia_llamadas': (1, 'ia_ejecuciones', 'herramientas_usadas'),
 'membresia_marcas': (4, 'membresias', 'marcas_y_numeros'), 'fechas_evento': (1, 'eventos', 'fechas, lugares, cupos'),
 'produccion_materiales': (1, 'producciones', 'materiales'), 'produccion_planes': (1, 'producciones', 'planes'),
 'produccion_revisiones': (1, 'producciones', 'revisiones')}
QUITA_3FN = {'campanas': 'marca', 'leads': 'producto', 'inscripciones': 'asistio', 'cuentas_anuncios': 'marca', 'pedidos': 'total'}
DESNORMALIZA = {'oportunidades': 'etapa', 'conversaciones': 'ultimo_mensaje_contacto_en', 'ia_rutas': 'proveedor metodo'}

def fases(T):
    den = lambda n: DESNORMALIZA.get(n, '').split()
    def borrador():
        r = []
        for t in T:
            if t['n'] in NACE: continue
            c = []
            for x in t['c']:
                if (x['n'] == 'empresa_id' and t['s'] == 'E') or x['n'] in den(t['n']) or (t['n'] == 'lineas_whatsapp' and x['n'] == 'responsable_id'): continue
                n, f = x['n'], x['f']
                if f == 'fechas_evento': c += [['evento_id', 'eventos', 0], ['fecha_elegida', None, 0]]; continue
                if f == 'pedido_items': n, f = 'pedido_id', 'pedidos'
                if f == 'publicacion_laminas': f = None
                c.append([n, f, 0])
            for k, (no, o, cols) in NACE.items():
                if o == t['n']: c += [[z, None, 1 if no < 3 else 1] for z in cols.split(', ')]
            if t['n'] in QUITA_3FN: c.append([QUITA_3FN[t['n']], None, 3])
            r.append(dict(n=t['n'], m=t['m'], c=c, p=[z for z in t['pk'] if z != 'empresa_id']))
        return r
    def estado(k):
        r = []
        for t in T:
            n = t['n']; pk = [z for z in t['pk'] if z != 'empresa_id']
            c = [[x['n'], x['f'], 0] for x in t['c'] if not (x['n'] == 'empresa_id' and t['s'] == 'E') and x['n'] not in den(n)]
            if n == 'permisos' and k < 2: continue
            if n == 'membresia_marcas' and k < 4:
                r.append(dict(n='persona_alcance', m='acceso', c=[['membresia_id', 'membresias', 0], ['marca_id', 'marcas', 4], ['linea_id', 'lineas_whatsapp', 4]], p=['membresia_id', 'marca_id', 'linea_id'])); continue
            if n == 'publicacion_destinos' and k < 5:
                r.append(dict(n='publicacion_canales', m='marketing', c=[['publicacion_id', 'publicaciones', 0], ['canal_id', 'canales', 5]], p=['publicacion_id', 'canal_id']))
                r.append(dict(n='publicacion_ubicaciones', m='marketing', c=[['publicacion_id', 'publicaciones', 0], ['ubicacion', None, 5]], p=['publicacion_id', 'ubicacion'])); continue
            if n == 'destino_metricas' and k < 5: c = [['publicacion_id', 'publicaciones', 5]] + c[1:]; pk = ['publicacion_id', 'medido_el']
            if n == 'lineas_whatsapp' and k < 4: c = [x for x in c if x[0] != 'responsable_id']
            if n == 'rol_permisos' and k < 2: c = [c[0], [c[1][0], None, 0], ['permiso_descripcion', None, 2], ['permiso_grupo', None, 2]]
            if n == 'pedido_items' and k < 2: c.append(['nombre_producto', None, 2])
            if n in QUITA_3FN and k < 3: c.append([QUITA_3FN[n], None, 3])
            if k == 6: c += [[z, None, 0] for z in den(n)]
            r.append(dict(n=n, m=t['m'], c=c, p=pk))
        return r
    F = [borrador()] + [estado(k) for k in range(1, 7)]
    for k, f in enumerate(F):
        ns = {t['n'] for t in f}; assert len(ns) == len(f)
        for t in f:
            for c in t['c']:
                assert c[1] is None or c[1] in ns, (k, t['n'], c)
                assert not c[2] or c[2] > k, (k, t['n'], c)
            assert all(z in [c[0] for c in t['c']] for z in t['p']), (k, t)
    return F

def er():
    r, g = {}, None
    for l in (AQUI / 'er.txt').read_text(encoding='utf-8').split('\n'):
        if not l.strip(): continue
        if l[0] == '@': g = l[1:]; r[g] = []; continue
        p = l.split('|'); assert len(p) == 5, l; r[g].append(p)
    return r

# ---------- 4. Todo junto ----------
if __name__ == '__main__':
    M, T, B = leer_modelo()
    texto_sql, n_fk = sql(T, B)
    (AQUI / 'bd.sql').write_text(texto_sql, encoding='utf-8')
    F = fases(T)
    E = er(); assert list(E) == [m['id'] for m in M]
    n_emp = sum(t['s'] == 'E' for t in T)
    datos = dict(m=M, t=T, er=E, f=F)
    cuentas = dict(BORRADOR=len(F[0]), F1=len(F[1]), F2=len(F[2]), F5=len(F[5]), FINAL=len(T), NACEN=len(NACE), EMPRESA=n_emp, FK=n_fk)
    pagina = (AQUI / 'pagina.html').read_text(encoding='utf-8')
    for k, v in cuentas.items(): pagina = pagina.replace('{{' + k + '}}', str(v))
    pagina = pagina.replace('__BD__', json.dumps(datos, ensure_ascii=False, separators=(',', ':')).replace('</', '<\\/')).replace('__SQL__', texto_sql)
    assert '{{' not in pagina
    if len(sys.argv) > 1:
        Path(sys.argv[1]).mkdir(parents=True, exist_ok=True); (Path(sys.argv[1]) / 'index.html').write_text(pagina, encoding='utf-8')
    print(cuentas, 'tablas por fase', [len(f) for f in F])
