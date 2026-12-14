#!/usr/bin/env node
// Ganchos de Claude Code para el arnés en crm-backend (2026-12-14). Adaptados de los del backend de Renaser 90 días
// (`.arnes/scripts/ganchos.mjs`): la misma idea, con Rust en vez de Java y sin el cierre de worktrees, que aquí
// todavía no tiene scripts. Nunca rompen la sesión: ante cualquier problema salen con 0 y callan.
//
//   node scripts/ganchos.mjs inicio         SessionStart: dónde estás parado (rama, cambios sin commitear, siguiente
//                                           paso de PROGRESO.md), la tarea del arnés en curso y, si hay código y el
//                                           grafo de graphify está atrasado, lo pone al día en segundo plano
//   node scripts/ganchos.mjs tras-bash      PostToolUse(Bash): tras git commit/merge/pull/rebase, el grafo al día en
//                                           segundo plano; un `graphify query|path|explain` marca que ya se consultó
//   node scripts/ganchos.mjs antes-de-leer  PreToolUse(Read): si van UMBRAL archivos de código leídos sin consultar
//                                           el grafo, avisa una vez (no bloquea) y lo anota para medir «grafo primero»
//   node scripts/ganchos.mjs stop           Stop: `arnes gancho stop` (no se termina con la tarea en «verificar»)
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const UMBRAL = Number(process.env.ARNES_UMBRAL_LECTURAS || 8);
const AQUI = path.dirname(fileURLToPath(import.meta.url));
const RAIZ = process.env.CLAUDE_PROJECT_DIR || path.resolve(AQUI, '..');
const NUCLEO = process.env.ARNES_DIR || path.join(os.homedir(), 'Documentos', 'arnes');
const PERFIL = path.join(RAIZ, 'arnes.perfil.yaml');
const REGISTRO = path.join(os.homedir(), '.local', 'share', 'arnes', 'grafo-primero.jsonl');
const CODIGO = /\.(rs|sql)$/;

const hayCodigo = () => fs.existsSync(path.join(RAIZ, 'Cargo.toml'));
const hayGrafo = () => fs.existsSync(path.join(RAIZ, 'graphify-out', 'graph.json'));
const git = (...args) => spawnSync('git', args, { cwd: RAIZ, encoding: 'utf8', timeout: 5000 });

function entrada() {
  try { return JSON.parse(fs.readFileSync(0, 'utf8') || '{}'); } catch { return {}; }
}
function enSegundoPlano(script, args = []) {
  const p = path.join(AQUI, script);
  if (!fs.existsSync(p)) return;
  const hijo = spawn('bash', [p, ...args], { cwd: RAIZ, detached: true, stdio: 'ignore' });
  hijo.unref();
}
function marcaDeSesion(sesion) {
  return path.join(os.tmpdir(), `arnes-grafo-${(sesion || 'sin-sesion').replace(/[^\w-]/g, '')}.json`);
}
function leerMarca(sesion) {
  try { return JSON.parse(fs.readFileSync(marcaDeSesion(sesion), 'utf8')); } catch { return { consultado: false, lecturas: 0, avisado: false }; }
}
function guardarMarca(sesion, m) {
  try { fs.writeFileSync(marcaDeSesion(sesion), JSON.stringify(m)); } catch { /* sin disco: no importa */ }
}
/** El apartado «Siguiente paso» de PROGRESO.md, en una línea y recortado. */
function siguientePaso() {
  try {
    const lineas = fs.readFileSync(path.join(RAIZ, 'PROGRESO.md'), 'utf8').split('\n');
    const desde = lineas.findIndex((l) => l.startsWith('## Siguiente paso'));
    if (desde < 0) return '';
    const resto = lineas.slice(desde + 1);
    const hasta = resto.findIndex((l) => l.startsWith('## '));
    return (hasta < 0 ? resto : resto.slice(0, hasta)).join(' ').replace(/\s+/g, ' ').trim().replace(/^- /, '').slice(0, 400);
  } catch { return ''; }
}

const orden = process.argv[2];
try {
  if (orden === 'inicio') {
    const rama = git('symbolic-ref', '--short', 'HEAD').stdout?.trim() || '?';
    const sinCommits = git('rev-parse', '--verify', '-q', 'HEAD').status !== 0;
    const enWorktree = /\/worktrees\//.test(git('rev-parse', '--git-dir').stdout || '');
    const sucios = (git('status', '--porcelain').stdout || '').split('\n').filter((l) => l && !l.startsWith('?? graphify-out/')).length;
    const lineas = [
      'Estado al abrir la sesión (scripts/ganchos.mjs inicio; detalle en PROGRESO.md):',
      `- Rama: ${rama}${enWorktree ? ' (worktree)' : ''}${sinCommits ? ' (sin commits todavía)' : ''} · ${sucios} archivos con cambios sin commitear (no los mezcles con tu trabajo)`,
    ];
    if (hayCodigo()) {
      const estado = spawnSync('bash', [path.join(AQUI, 'grafo-al-dia.sh'), '--estado'], { cwd: RAIZ, encoding: 'utf8', timeout: 8000 });
      lineas.push(`- ${estado.stdout?.trim() || 'Grafo: graphify no disponible'}. Navega con graphify query/path/explain ANTES de abrir archivos.`);
      if (estado.status === 3 || estado.status === 4) {
        enSegundoPlano('grafo-al-dia.sh');
        lineas.push('  Se está poniendo al día en segundo plano (solo AST, sin costo).');
      }
    }
    lineas.push(`- Siguiente paso: ${siguientePaso() || '(PROGRESO.md no lo dice)'}`);
    lineas.push('- Nada está terminado sin scripts/verificar.sh en 0 y el E2E pasado.');
    console.log(lineas.join('\n'));
    const r = spawnSync('node', [path.join(NUCLEO, 'bin', 'arnes.mjs'), 'gancho', 'inicio', '--perfil', PERFIL],
      { cwd: RAIZ, encoding: 'utf8', timeout: 8000 });
    if (r.stdout?.trim()) console.log(r.stdout.trim());
  } else if (orden === 'tras-bash') {
    const e = entrada();
    const cmd = String(e?.tool_input?.command || '');
    if (hayCodigo() && /\bgit\s+(commit|merge|pull|rebase|cherry-pick)\b/.test(cmd)) enSegundoPlano('grafo-al-dia.sh');
    if (/\bgraphify\s+(query|path|explain)\b/.test(cmd)) {
      const m = leerMarca(e.session_id);
      m.consultado = true;
      guardarMarca(e.session_id, m);
    }
  } else if (orden === 'antes-de-leer') {
    const e = entrada();
    const archivo = String(e?.tool_input?.file_path || '');
    // Solo cuenta el código del repo, y solo si hay grafo que consultar: los docs y lo de fuera no están en él.
    if (!hayGrafo() || !archivo.startsWith(RAIZ) || !CODIGO.test(archivo)) process.exit(0);
    const m = leerMarca(e.session_id);
    if (m.consultado || m.avisado) process.exit(0);
    m.lecturas += 1;
    if (m.lecturas >= UMBRAL) {
      m.avisado = true;
      try {
        fs.mkdirSync(path.dirname(REGISTRO), { recursive: true });
        fs.appendFileSync(REGISTRO, JSON.stringify({ cuando: new Date().toISOString(), repo: path.basename(RAIZ), sesion: e.session_id, lecturas: m.lecturas }) + '\n');
      } catch { /* sin disco */ }
      process.stdout.write(JSON.stringify({
        hookSpecificOutput: {
          hookEventName: 'PreToolUse',
          additionalContext: `Arnés, «grafo primero»: llevas ${m.lecturas} archivos de código leídos sin consultar el grafo. Antes de seguir, corre \`graphify query "<tu pregunta>"\` (o path/explain) y lee solo lo que nombre.`,
        },
      }));
    }
    guardarMarca(e.session_id, m);
  } else if (orden === 'stop') {
    const r = spawnSync('node', [path.join(NUCLEO, 'bin', 'arnes.mjs'), 'gancho', 'stop', '--perfil', PERFIL],
      { cwd: RAIZ, encoding: 'utf8', input: fs.readFileSync(0, 'utf8'), timeout: 8000 });
    if (r.stdout) process.stdout.write(r.stdout);
  }
} catch { /* nunca rompe la sesión */ }
process.exit(0);
