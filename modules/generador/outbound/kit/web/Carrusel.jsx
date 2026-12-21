// Solo React crea los controles. La lista de diapositivas ya es HTML legible sin ejecutar este archivo.
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

// Conserva las flechas del kit con botones de nombre accesible y foco estable.
function Flecha({ anterior, cambiar }) {
  return <button type="button" aria-label={anterior ? "Anterior" : "Siguiente"} onClick={cambiar}>
    <svg aria-hidden="true" viewBox="0 0 24 24">
      <path d={anterior ? "m15 4-8 8 8 8" : "m9 4 8 8-8 8"} fill="none" stroke="currentColor" strokeWidth="2" />
    </svg>
  </button>;
}

// El gesto táctil, las flechas y los botones mueven la misma lista. Nunca se avanza automáticamente.
function Controles({ pista }) {
  const total = pista.children.length;
  const [actual, seleccionar] = useState(0);

  // Una pulsación desde el último extremo vuelve al otro sin mover el foco.
  function ir(indice) {
    const n = (indice + total) % total;
    const suave = window.matchMedia("(prefers-reduced-motion: no-preference)").matches;
    pista.scrollTo({ left: n * pista.clientWidth, behavior: suave ? "smooth" : "instant" });
    seleccionar(n);
  }

  useEffect(() => {
    let espera;
    // Se espera al reposo para anunciar la posición final de un gesto táctil.
    function sincronizar() {
      clearTimeout(espera);
      espera = setTimeout(() => {
        if (pista.clientWidth) seleccionar(Math.min(total - 1, Math.max(0, Math.round(pista.scrollLeft / pista.clientWidth))));
      }, 160);
    }
    // La pista conserva el desplazamiento del documento para el resto de las teclas.
    function navegar(e) {
      if (e.target !== pista || e.ctrlKey || e.altKey || e.metaKey) return;
      const destino = { ArrowLeft: actual - 1, ArrowRight: actual + 1, Home: 0, End: total - 1 };
      if (!Object.hasOwn(destino, e.key)) return;
      e.preventDefault();
      ir(destino[e.key]);
    }
    pista.addEventListener("scroll", sincronizar, { passive: true });
    pista.addEventListener("keydown", navegar);
    return () => {
      clearTimeout(espera);
      pista.removeEventListener("scroll", sincronizar);
      pista.removeEventListener("keydown", navegar);
    };
  }, [pista, actual, total]);

  return <div className="rn-controles flex flex-wrap items-center justify-center gap-[6px] mt-[20px]"
      role="group" aria-label="Controles del carrusel" data-rn-react="carrusel">
    <Flecha anterior cambiar={() => ir(actual - 1)} />
    {Array.from({ length: total }, (_, n) => <button key={n} type="button"
      aria-current={actual === n ? "true" : undefined}
      aria-label={"Mostrar " + (n + 1) + " de " + total}
      onClick={() => ir(n)}>{n + 1}</button>)}
    <Flecha cambiar={() => ir(actual + 1)} />
    <span className="sr-only" role="status" aria-atomic="true">{actual + 1} de {total}</span>
  </div>;
}

// Los valores de la campaña permanecen en el HTML. El componente recibe solo la pista ya construida por Rust.
for (const region of document.querySelectorAll("[data-rn-carrusel]")) {
  const pista = region.querySelector(".rn-tira");
  const controles = region.querySelector("[data-rn-controles]");
  if (controles && pista?.children.length > 1) createRoot(controles).render(<Controles pista={pista} />);
}
