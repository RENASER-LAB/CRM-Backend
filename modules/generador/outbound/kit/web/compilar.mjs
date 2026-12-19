// Construcción local con entradas fijas. El servicio solo incluye los bytes que salen de este paso.
import { readFile, writeFile, mkdir } from "node:fs/promises";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { compile } from "@tailwindcss/node";
import { build } from "esbuild";

const base = import.meta.dirname;
const salida = join(base, "compilado");
const comprobar = process.argv.includes("--comprobar");
const fuentes = await readFile(join(base, "../fuentes.css"), "utf8");

// Compara byte por byte sin tocar los recursos incluidos cuando se verifica la reproducibilidad.
async function guardar(nombre, contenido) {
  const ruta = join(salida, nombre);
  const datos = Buffer.from(contenido);
  if (comprobar) {
    if (!datos.equals(await readFile(ruta))) throw new Error("Recompilar " + nombre);
  } else {
    await mkdir(salida, { recursive: true });
    await writeFile(ruta, datos);
  }
  console.log(nombre, datos.length, "bytes");
}

// El CSS reside en v/<huella>/sitio/. Las dos fuentes mantienen su licencia y no salen a la red.
async function separarFuentes() {
  let css = fuentes;
  const archivos = ["unbounded.woff2", "hanken.woff2"];
  for (const [origen, carga] of fuentes.matchAll(/data:font\/woff2;base64,([A-Za-z0-9+/=]+)/g)) {
    const nombre = archivos.shift();
    const bytes = Buffer.from(carga, "base64");
    if (!nombre || bytes.toString("ascii", 0, 4) !== "wOF2") throw new Error("Formato de fuente no previsto");
    const huella = createHash("sha256").update(bytes).digest("hex");
    css = css.replace(origen, "../../" + huella + "/sitio/" + nombre);
    await guardar(nombre, bytes);
  }
  if (archivos.length) throw new Error("Faltan fuentes del kit");
  await guardar("fuentes.css", css);
}

// La lista finita procede de medios.html y Carrusel.jsx. No se exploran datos del cliente ni del generador.
async function utilidades() {
  const t = await compile('@import "tailwindcss/utilities" layer(utilities);', {
    base, onDependency() {}
  });
  const css = t.build(["flex", "flex-wrap", "items-center", "justify-center", "gap-[6px]", "mt-[20px]",
    "sr-only", "overflow-x-auto", "overscroll-x-contain", "flex-none", "w-full", "snap-start"]);
  if (!css.includes(".sr-only") || !css.includes(".snap-start")) throw new Error("Faltan utilidades del carrusel");
  await guardar("utilidades.css", css);
}

// El ejemplo original importa el restablecimiento de Tailwind antes de la capa del kit.
async function baseOriginal() {
  const tema = await compile('@import "tailwindcss/preflight.css" layer(base);', {
    base, onDependency() {}
  });
  const licencia = await readFile(join(base, "node_modules/tailwindcss/LICENSE"), "utf8");
  await guardar("base.css", "/*!\n" + licencia + "\n*/\n" + tema.build([]));
}

// Se preservan los avisos de licencia de React, React DOM y su planificador.
async function componentes() {
  const licencias = new Set();
  for (const nombre of ["react", "react-dom", "scheduler"]) {
    licencias.add(await readFile(join(base, "node_modules", nombre, "LICENSE"), "utf8"));
  }
  const resultado = await build({
    absWorkingDir: base, entryPoints: ["Carrusel.jsx"], bundle: true, write: false, minify: true,
    platform: "browser", jsx: "automatic", format: "iife", target: "es2022", legalComments: "inline",
    define: { "process.env.NODE_ENV": '"production"' },
    banner: { js: "/*!\n" + [...licencias].join("\n") + "\n*/" },
  });
  await guardar("carrusel.js", resultado.outputFiles[0].contents);
}

await separarFuentes();
await utilidades();
await baseOriginal();
await componentes();
