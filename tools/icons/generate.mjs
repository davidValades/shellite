// Design sources. t=0 is the resting glyph. Positive t runs through one gesture.
import { Resvg } from "@resvg/resvg-js";
import { svgPathProperties } from "svg-path-properties";
import { writeFileSync } from "node:fs";
const icons = new Map();
function add(id, name, draw) {
  icons.set(id, { name, draw });
}
const clamp = (x) => Math.max(0, Math.min(1, x));
const smooth = (x) => ((x = clamp(x)), x * x * (3 - 2 * x));
const ramp = (t, a, b) => smooth((t - a) / (b - a));
const pulse = (t, a, b, c) => ramp(t, a, b) - ramp(t, b, c);
const lerp = (a, b, t) => a + (b - a) * t;
const p = (d) => `<path d="${d}"/>`;
const ring = (x, y, r) => `<circle cx="${x}" cy="${y}" r="${r}"/>`;
const rect = (x, y, w, h, r = 1.6) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}"/>`;
const fill = (s, o = 1) => `<g fill="currentColor" stroke="none"${o !== 1 ? ` opacity="${o}"` : ""}>${s}</g>`;
const grp = (s, tr = "", op = 1) => `<g${tr ? ` transform="${tr}"` : ""}${op !== 1 ? ` opacity="${op}"` : ""}>${s}</g>`;
const move = (s, x, y) => grp(s, `translate(${x} ${y})`);
const rot = (s, d, x = 12, y = 12) => grp(s, `rotate(${d} ${x} ${y})`);
const scale = (s, k, x = 12, y = 12) => grp(s, `translate(${x} ${y}) scale(${k}) translate(${-x} ${-y})`);
const trace = (d, t) => (t <= 0 ? "" : t >= 1 ? p(d) : `<path d="${d}" pathLength="1" stroke-dasharray="${t} 2"/>`);
const wrapSvg = (s, sw = 1.72) =>
  `<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="${sw}" stroke-linecap="round" stroke-linejoin="round">${s}</svg>`;
const GEAR_PATH =
  ring(12, 12, 3.1) +
  p(
    "M10.6 2.5h2.8l.5 2.2a7.3 7.3 0 0 1 2 .8l1.9-1.2 2 2-1.2 1.9a7.3 7.3 0 0 1 .8 2l2.1.5v2.8l-2.1.5a7.3 7.3 0 0 1-.8 2l1.2 1.9-2 2-1.9-1.2a7.3 7.3 0 0 1-2 .8l-.5 2.1h-2.8l-.5-2.1a7.3 7.3 0 0 1-2-.8l-1.9 1.2-2-2 1.2-1.9a7.3 7.3 0 0 1-.8-2l-2.1-.5v-2.8l2.1-.5a7.3 7.3 0 0 1 .8-2L4.2 6.3l2-2 1.9 1.2a7.3 7.3 0 0 1 2-.8Z",
  );
const HORN = p("M2.3 9.5H5.8L10.6 5v14L5.8 14.5H2.3Z");
const GAUGE_BASE = p("M3.5 17a9 9 0 1 1 17 0M6.2 12h1.1m4.7-5.6v1.1m5.8 4.5h-1.1") + ring(12, 16, 1.45);
const lit = (s, a) => '<g stroke="currentColor" opacity="' + a + '">' + s + "</g>";
const solid = (s, a) => '<g fill="currentColor" stroke="none" opacity="' + a + '">' + s + "</g>";
let volume = 3,
  signal = 5,
  charge = 10;
const base = [
  [
    "Inicio (Casa)",
    "Puerta se entreabre y encaja",
    (t) => {
      const a = pulse(t, 0, 0.48, 1);
      return p("M3 10 12 2l9 8v10q0 1-1 1h-5v-8H9v8H4q-1 0-1-1Z") + p(`M9 13l${6 - 3 * a} ${1.5 * a}v${8 - 3 * a}L9 21`);
    },
  ],
  [
    "Repositorios (Lateral)",
    "Rama crece del tronco al nodo",
    (t) => {
      const u = t === 0 ? 1 : ramp(t, 0, 0.8),
        v = t === 0 ? 1 : ramp(t, 0.65, 0.95);
      return (
        p("M6 6.25v11.5") +
        ring(6, 4, 2.2) +
        ring(6, 20, 2.2) +
        trace("M6 15C13.5 15 18 12.5 18 6.25", u) +
        scale(ring(18, 4, 2.2), v, 18, 4)
      );
    },
  ],
  [
    "Escritorio / Pantalla",
    "Ventana se expande en monitor",
    (t) => {
      const a = ramp(t, 0, 0.75),
        y = 11 - 4 * a,
        w = 4 + 8 * a;
      return (
        rect(2, 4, 20, 14, 2) +
        p("M12 18v3m-4 0h8") +
        (t > 0 && t < 1 ? grp(rect(6 - a, y, w, 15 - y, 0.8), "", pulse(t, 0, 0.3, 1)) : "")
      );
    },
  ],
  [
    "Descargas",
    "Flecha cae sobre bandeja fija",
    (t) => {
      const y = -3 * pulse(t, 0, 0.25, 0.55) + 2.2 * pulse(t, 0.25, 0.56, 0.84);
      return move(p("M12 4v13m-5.5-5.5L12 17l5.5-5.5"), 0, y) + p("M4 21h16");
    },
  ],
  [
    "Acceso fijado (D3)",
    "Anilla pasa por ojal y tira",
    (t) => {
      const tilt = 9 * pulse(t, 0, 0.32, 0.52) - 11 * pulse(t, 0.36, 0.6, 0.82);
      return rot(p("M2.8 11.6V4.2q0-1.6 1.6-1.6h7.4L21.5 12.5 12.6 21.5Z") + ring(7.7, 7.5, 1.6), tilt, 7.7, 7.5);
    },
  ],
  [
    "Documentos / Archivo",
    "Esquina doblada se levanta",
    (t) => {
      const a = 5 + 3.8 * pulse(t, 0, 0.48, 1);
      return p(`M5 2.5h${14 - a}l${a} ${a}V21.5H5ZM${19 - a} 2.5v${a}h${a}M8 15h8m-8 3h5`);
    },
  ],
  [
    "Imágenes",
    "Sol asoma tras la montaña",
    (t) => {
      const a = t === 0 ? 1 : ramp(t, 0.06, 0.88);
      return (
        rect(2.5, 3, 19, 18, 2.4) +
        p("M3 17l5-5 8.5 9m-3.5-4 4-4 4.5 4.5") +
        grp(ring(12 + 3 * a, 13 - 5 * a, 1.9), "", t === 0 ? 1 : ramp(t, 0.06, 0.42))
      );
    },
  ],
  [
    "Música",
    "Corcheas alternan «ta-tá»",
    (t) => {
      const a = -3 * pulse(t, 0, 0.3, 0.65),
        b = -2.2 * pulse(t, 0.26, 0.61, 1);
      return (
        p(`M9 ${18 + a}V${6 + a}L20 ${3.8 + b}V${15 + b}M9 ${10 + a}l11 ${-2.2 + b - a}`) +
        ring(6, 18 + a, 2.8) +
        ring(17, 15 + b, 2.8)
      );
    },
  ],
  [
    "Vídeos",
    "Tira avanza un fotograma",
    (t) =>
      rect(2.5, 2.5, 19, 19, 2) +
      p("M7.5 3v18m9-18v18M4.6 7.5h.8m13.2 0h.8M4.6 12h.8m13.2 0h.8M4.6 16.5h.8m13.2 0h.8") +
      p(`M7.5 ${12 + 4 * pulse(t, 0, 0.5, 1)}h9`),
  ],
  [
    "OneDrive",
    "Destello recorre los pliegues",
    (t) =>
      p(
        "M3.2 17.5C-.5 14.3 1.8 8.6 6.6 8.6q1.5 0 3 1L13 12l3-1.6c4.8-2.3 8.3 3.7 5 7.1q-1.2 1.4-3 1.4H6.6q-2.1 0-3.4-1.4ZM5.4 8.8C7.3 2.3 17.2 2.7 18.5 10",
      ) + grp(p("M3.2 17.5 13 12l8 5.5"), "", 0.35 + 0.65 * pulse(t, 0, 0.48, 1)),
  ],
  [
    "Papelera / Eliminar",
    "Tapa gira y da toque al cerrar",
    (t) => {
      const a = pulse(t, 0, 0.38, 0.72) + 0.16 * pulse(t, 0.72, 0.85, 1);
      return (
        p("M5.2 7.2l1.4 12q.1 1.5 1.9 1.5h7q1.8 0 1.9-1.5l1.4-11.2M10 11v6.5m4-6.5v6.5") +
        rot(p("M3.2 7.2h17.6M9.2 7.2V4.6h5.6v2.6"), 17 * a, 20, 7.2)
      );
    },
  ],
  [
    "Este equipo (C1)",
    "Vacío en reposo · >_ en hover/clic",
    (t) =>
      rect(4, 2.2, 16, 10.8, 1.6) +
      p("M12 13v3.5") +
      rect(2, 16.5, 20, 5.2, 1.4) +
      p("M5.2 19.1h1.2M15 19.1h3.8") +
      (t > 0 ? trace("M7.8 5.2l2.8 2.3-2.8 2.3", ramp(t, 0, 0.55)) + trace("M12.4 9.8h3.6", ramp(t, 0.55, 0.92)) : ""),
  ],
  [
    "Unidades / Disco duro",
    "Plato gira + brazo desde lateral",
    (t) => {
      const k = pulse(t, 0, 0.45, 1);
      return (
        rect(3, 1.5, 18, 21, 2.3) +
        ring(11.2, 10, 5.9) +
        fill(ring(11.2, 10, 1.3)) +
        rot(p("M17.1 18.3 16.8 10.2") + ring(17.1, 18.3, 1.7), 5 - 28 * k, 17.1, 18.3)
      );
    },
  ],
  [
    "Equipos de la red",
    "Nodo superior → líneas → nodos",
    (t) => {
      if (t === 0)
        return (
          rect(9, 2, 6, 5.6, 1.1) +
          p("M12 7.6V12M12 12H5.2v4M12 12h6.8v4") +
          rect(2.2, 16, 6, 5.6, 1.1) +
          rect(15.8, 16, 6, 5.6, 1.1)
        );
      return (
        scale(rect(9, 2, 6, 5.6, 1.1), 0.2 + 0.8 * ramp(t, 0, 0.22), 12, 4.8) +
        trace("M12 7.6V12", ramp(t, 0.2, 0.35)) +
        trace("M12 12H5.2v4", ramp(t, 0.35, 0.72)) +
        trace("M12 12h6.8v4", ramp(t, 0.35, 0.72)) +
        scale(rect(2.2, 16, 6, 5.6, 1.1), ramp(t, 0.72, 1), 5.2, 16) +
        scale(rect(15.8, 16, 6, 5.6, 1.1), ramp(t, 0.72, 1), 18.8, 16)
      );
    },
  ],
  [
    "AirDrop (Futuro)",
    "Tres ondas salen del emisor",
    (t) => {
      if (t === 0) return fill(p("M12 13.3l5.2 8.2H6.8Z")) + p("M8.5 14.5a4.5 4.5 0 1 1 7 0M5.8 17a8 8 0 1 1 12.4 0");
      let s = fill(p("M12 13.3l5.2 8.2H6.8Z"));
      for (let j = 0; j < 3; j++) {
        const v = ramp(t, 0.1 + 0.2 * j, 0.55 + 0.22 * j);
        if (!v) continue;
        const r = 3.3 + j * 3.2 - 1.4 * (1 - v),
          x = 0.63 * r,
          y = 11.5 + 0.77 * r;
        s += grp(p(`M${12 - x} ${y}a${r} ${r} 0 1 1 ${2 * x} 0`), "", v);
      }
      return s;
    },
  ],
  [
    "Volumen / Sonido",
    "Ondas salen progresivamente",
    (t) => {
      const w = ["M13.8 9.6a3.8 3.8 0 0 1 0 4.8", "M16.7 7.3a7.3 7.3 0 0 1 0 9.4", "M19.6 5a10.8 10.8 0 0 1 0 14"].slice(
        0,
        volume,
      );
      if (t === 0) return HORN + w.map(p).join("");
      return (
        HORN +
        w
          .map((d, i) => {
            const v = ramp(t, i * 0.22, Math.min(1, i * 0.22 + 0.52));
            return v > 0 ? grp(move(scale(p(d), 0.72 + 0.28 * v, 10.6, 12), -2.2 * (1 - v), 0), "", v) : "";
          })
          .join("")
      );
    },
  ],
  [
    "Wi-Fi (forma clásica)",
    "Forma clásica de 3 arcos + punto aumentando hasta la señal",
    (t) => {
      const arcs = [
        () => fill(ring(12, 19.0, 1.65)),
        () => p("M8.39 15.39a5.1 5.1 0 0 1 7.22 0"),
        () => p("M5.42 12.42a9.3 9.3 0 0 1 13.16 0"),
        () => p("M2.45 9.45a13.5 13.5 0 0 1 19.1 0"),
      ];
      if (signal <= 0) {
        return grp(arcs.map((f) => f()).join(""), "", 0.35);
      }
      const active = arcs.slice(0, Math.min(4, signal));
      if (t === 0) return active.map((f) => f()).join("");
      const step = 0.64 / Math.max(1, active.length);
      return active
        .map((f, i) => {
          const v = ramp(t, i * step, Math.min(1, i * step + 0.38));
          return v > 0 ? grp(scale(f(), 0.62 + 0.38 * v, 12, 19.0), "", v) : "";
        })
        .join("");
    },
  ],
  [
    "Silencio (Mute)",
    "Del altavoz se dibuja la ✕",
    (t) =>
      t === 0
        ? HORN + p("M15.2 9.3l5.4 5.4M20.6 9.3l-5.4 5.4")
        : HORN +
          move(
            trace("M15.2 9.3l5.4 5.4", ramp(t, 0.05, 0.52)) + trace("M20.6 9.3l-5.4 5.4", ramp(t, 0.45, 0.96)),
            -1.6 * (1 - ramp(t, 0, 0.45)),
            0,
          ),
  ],
  [
    "Admin. de tareas",
    "Aguja oscila de lado a lado",
    (t) =>
      GAUGE_BASE +
      rot(p("M12 14.6V8.3"), t === 0 ? 28 : 28 - 96 * pulse(t, 0, 0.24, 0.52) + 42 * pulse(t, 0.38, 0.68, 0.96), 12, 16),
  ],
  [
    "Bluetooth",
    "Se dibuja de un solo trazo",
    (t) => {
      const d = "M6.5 7l11 10-5.5 4.5v-19L17.5 7l-11 10";
      return t === 0 ? p(d) : trace(d, ramp(t, 0, 0.96));
    },
  ],
  [
    "Tráfico de red (↑↓)",
    "↑ sube desde abajo · ↓ baja",
    (t) => {
      const up = p("M7 19V5M3.5 8.5 7 5l3.5 3.5"),
        dn = p("M17 5v14m-3.5-3.5L17 19l3.5-3.5");
      if (t === 0) return up + dn;
      const vu = ramp(t, 0, 0.86),
        vd = ramp(t, 0.12, 0.98);
      return grp(move(up, 0, 7.5 * (1 - vu)), "", vu) + grp(move(dn, 0, -7.5 * (1 - vd)), "", vd);
    },
  ],
  [
    "Batería",
    "Se llena hasta su carga real",
    (t) =>
      rect(2, 6.5, 17.5, 11, 2) +
      p("M21.8 10v4") +
      fill(rect(4.6, 9.2, charge * 1.23 * (t === 0 ? 1 : ramp(t, 0.04, 0.94)), 5.6, 0.85)),
  ],
  [
    "Batería cargando",
    "Aparece el rayo de carga",
    (t) => {
      const sh = p("M8.5 6.5H4a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h3.2M15.2 6.5h2.3a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-4.2M21.8 10v4"),
        bd = "M12.8 3.5 8.4 12h5.2l-3.6 8.5";
      if (t === 0) return sh + p(bd);
      const v = ramp(t, 0.08, 0.86);
      return sh + grp(scale(trace(bd, v), 1 + 0.15 * pulse(t, 0.45, 0.74, 1), 11, 12), "", clamp(v * 2.5));
    },
  ],
  [
    "Botón Inicio (4 gotas)",
    "Las 4 gotas giran en órbita",
    (t) => {
      const dr = fill(
        rect(3.6, 3.6, 7.1, 7.1, 2.8) +
          rect(13.3, 3.6, 7.1, 7.1, 2.8) +
          rect(3.6, 13.3, 7.1, 7.1, 2.8) +
          rect(13.3, 13.3, 7.1, 7.1, 2.8),
      );
      return t === 0 ? dr : rot(scale(dr, 1 - 0.09 * pulse(t, 0, 0.48, 1), 12, 12), 90 * smooth(t), 12, 12);
    },
  ],
  [
    "Avisos (Campana)",
    "Oscilación aprobada",
    (t) => {
      const s = p("M4.8 17q1.8-1.8 1.8-5.5V9a5.4 5.4 0 0 1 10.8 0v2.5q0 3.7 1.8 5.5ZM10 20a2.2 2.2 0 0 0 4 0");
      return t === 0
        ? s
        : rot(s, 16 * pulse(t, 0, 0.22, 0.5) - 12 * pulse(t, 0.22, 0.5, 0.76) + 6 * pulse(t, 0.5, 0.76, 1), 12, 3.5);
    },
  ],
  [
    "Reloj / Recientes",
    "Se mueven las dos manecillas",
    (t) =>
      ring(12, 12, 8.8) +
      rot(p("M12 12V6.6"), t === 0 ? 0 : 360 * smooth(t), 12, 12) +
      rot(p("M12 12V8.2"), t === 0 ? 120 : 30 + 90 * smooth(t), 12, 12),
  ],
  [
    "Temporizador",
    "Aprieta botón + gira aguja",
    (t) =>
      ring(12, 13.6, 7.4) +
      move(p("M9.8 2.3h4.4M12 2.3V5.8"), 0, 1.8 * pulse(t, 0, 0.2, 0.45)) +
      p("M17.5 8.1l1.7-1.7") +
      rot(p("M12 13.6V9.2"), t === 0 ? 45 : 45 + 360 * ramp(t, 0.16, 0.98), 12, 13.6),
  ],
  [
    "Concentración",
    "Se crean círculos concéntricos",
    (t) => {
      if (t === 0) return ring(12, 12, 8.6) + ring(12, 12, 4.6) + fill(ring(12, 12, 1.5));
      const c1 = ramp(t, 0, 0.34),
        c2 = ramp(t, 0.22, 0.68),
        c3 = ramp(t, 0.46, 0.98);
      return (
        grp(scale(fill(ring(12, 12, 1.5)), c1), "", c1) +
        (c2 > 0 ? grp(scale(ring(12, 12, 4.6), 0.45 + 0.55 * c2), "", c2) : "") +
        (c3 > 0 ? grp(scale(ring(12, 12, 8.6), 0.6 + 0.4 * c3), "", c3) : "")
      );
    },
  ],
  ["Ajustes (Engranaje)", "Giro de 30° aprobado", (t) => (t === 0 ? GEAR_PATH : rot(GEAR_PATH, 30 * smooth(t)))],
  [
    "Energía (Velocímetro)",
    "Sube la aguja del velocímetro",
    (t) =>
      GAUGE_BASE + rot(p("M12 14.6V8.3"), t === 0 ? 34 : -72 + 106 * ramp(t, 0, 0.82) + 12 * pulse(t, 0.58, 0.82, 1), 12, 16),
  ],
  [
    "Selector de color",
    "Se aprieta la pipeta y cae gota",
    (t) => {
      const br = p("M4.5 16.8 13.8 7.5l2.7 2.7L7.2 19.5H4.5ZM12.2 6l5.8 5.8"),
        sq = pulse(t, 0, 0.32, 0.72),
        bl = move(scale(p("M14.8 7.2l2.9-2.9a2.05 2.05 0 0 1 2.9 2.9l-2.9 2.9"), 1 - 0.14 * sq, 16.2, 8.6), -sq, sq);
      if (t === 0) return br + bl;
      const dy = 19.6 + 3.2 * ramp(t, 0.24, 0.98);
      return (
        br +
        bl +
        grp(
          fill(p(`M4.5 ${dy - 1.5}C3.4 ${dy - 0.2} 3.3 ${dy + 1.2} 4.5 ${dy + 1.2}S5.6 ${dy - 0.2} 4.5 ${dy - 1.5}Z`)),
          "",
          pulse(t, 0.22, 0.5, 1),
        )
      );
    },
  ],
  [
    "Pausar (▶ → ❚❚)",
    "Pasa de Reproducir a Pausa",
    (t) => {
      if (t === 0) return rect(6, 4.5, 4, 15, 1) + rect(14, 4.5, 4, 15, 1);
      const u = ramp(t, 0.08, 0.92),
        lx1 = lerp(6.5, 6, u),
        lx2 = lerp(12.6, 10, u),
        lyT = lerp(8.2, 4.5, u),
        lyB = lerp(15.8, 19.5, u),
        rx1 = lerp(12.6, 14, u),
        rx2 = lerp(19, 18, u),
        ryT = lerp(12, 4.5, u),
        ryB = lerp(12, 19.5, u),
        sm = clamp((u - 0.1) * 2.2);
      return (
        p(`M${lx2} ${lyT}L${lx1} 4.5L${lx1} 19.5L${lx2} ${lyB}`) +
        p(`M${rx1} ${lyT}L${rx2} ${ryT}L${rx2} ${ryB}L${rx1} ${lyB}`) +
        (sm > 0 ? grp(p(`M${lx2} ${lyT}V${lyB}M${rx1} ${lyT}V${lyB}`), "", sm) : "")
      );
    },
  ],
  [
    "Siguiente pista",
    "Triángulo viene y choca barra",
    (t) => {
      if (t === 0) return p("M5 5l10.5 7L5 19ZM18.5 5v14");
      const ap = ramp(t, 0, 0.56),
        rb = ramp(t, 0.56, 0.98);
      return (
        move(p("M5 5l10.5 7L5 19Z"), -5.5 * (1 - ap) + 2.8 * (ap - rb), 0) + move(p("M18.5 5v14"), pulse(t, 0.48, 0.62, 0.88), 0)
      );
    },
  ],
  [
    "Pista anterior",
    "Triángulo viene der. y choca",
    (t) => {
      if (t === 0) return p("M5.5 5v14M19 5 8.5 12 19 19Z");
      const ap = ramp(t, 0, 0.56),
        rb = ramp(t, 0.56, 0.98);
      return (
        move(p("M5.5 5v14"), -pulse(t, 0.48, 0.62, 0.88), 0) + move(p("M19 5 8.5 12 19 19Z"), 5.5 * (1 - ap) - 2.8 * (ap - rb), 0)
      );
    },
  ],
  [
    "Apagar",
    "Círculo cerrado → sale barra",
    (t) => {
      const op = t === 0 ? 1 : ramp(t, 0.12, 0.65),
        ang = (lerp(2, 34.4, op) * Math.PI) / 180,
        r = 8.5,
        cx = 12,
        cy = 12.8,
        xL = cx - r * Math.sin(ang),
        yT = cy - r * Math.cos(ang),
        xR = cx + r * Math.sin(ang),
        bar = t === 0 ? 1 : ramp(t, 0.25, 0.95);
      return (
        p(`M${xR.toFixed(2)} ${yT.toFixed(2)}A${r} ${r} 0 1 1 ${xL.toFixed(2)} ${yT.toFixed(2)}`) +
        (bar > 0 ? trace("M12 2.5v9", bar) : "")
      );
    },
  ],
  [
    "Reiniciar",
    "Vuelta 360° aprobada",
    (t) => {
      const s = p("M4.5 5.5v5.5H10M4.8 11a8 8 0 1 1 1 5.8");
      return t === 0 ? s : rot(s, -360 * smooth(t));
    },
  ],
  [
    "Bloquear (Candado)",
    "El arco baja y cierra candado",
    (t) => {
      const sn = t === 0 ? 1 : ramp(t, 0.15, 0.72),
        st = 0.75 * pulse(t, 0.64, 0.78, 0.96);
      return (
        move(p("M7.5 10.5V7.5a4.5 4.5 0 0 1 9 0v3"), 0, -3.8 * (1 - sn) + st) +
        move(rect(4.5, 10.5, 15, 10.5, 2) + p("M12 14.5v2.5"), 0, st)
      );
    },
  ],
  [
    "Cerrar sesión",
    "La flecha sale por la puerta",
    (t) => {
      const dr = p("M12.5 3.5H4.5v17h8"),
        ar = p("M9.5 12h11m-4.2-4.2L20.5 12l-4.2 4.2");
      if (t === 0) return dr + ar;
      const v = ramp(t, 0, 0.85);
      return dr + grp(move(ar, -5.2 * (1 - v) + 1.4 * pulse(t, 0.55, 0.78, 1), 0), "", clamp(v * 1.8));
    },
  ],
  [
    "Más opciones (⋯)",
    "Puntos caen desde arriba",
    (t) =>
      t === 0
        ? fill(ring(5.5, 12, 1.65) + ring(12, 12, 1.65) + ring(18.5, 12, 1.65))
        : [5.5, 12, 18.5]
            .map((x, i) => {
              const v = ramp(t, i * 0.18, i * 0.18 + 0.56);
              return v > 0
                ? grp(
                    fill(
                      ring(
                        x,
                        5.2 + 6.8 * v + 0.8 * pulse(t, i * 0.18 + 0.42, i * 0.18 + 0.56, Math.min(1, i * 0.18 + 0.72)),
                        1.65,
                      ),
                    ),
                    "",
                    v,
                  )
                : "";
            })
            .join(""),
  ],
  [
    "Confirmar (✓)",
    "Se dibuja el trazo del check",
    (t) => (t === 0 ? p("M4.5 12.5l5 5L19.5 7") : trace("M4.5 12.5l5 5L19.5 7", ramp(t, 0, 0.94))),
  ],
];
base.forEach(([name, , draw], i) => add(63 + i, name, draw));
add(103, "Bifurcación en Y", (t) => {
  const leftD = "M12 17.6V14.8C12 11.2 6 11.6 6 6.6";
  const rightD = "M12 17.6V14.8C12 11.2 18 11.6 18 6.6";
  if (t === 0) return ring(12, 19.8, 2.15) + p(leftD) + p(rightD) + ring(6, 4.4, 2.15) + ring(18, 4.4, 2.15);
  const n0 = ramp(t, 0, 0.22);
  const b = ramp(t, 0.14, 0.78);
  const nTop = ramp(t, 0.68, 0.96) + 0.12 * pulse(t, 0.78, 0.91, 1);
  return (
    grp(scale(ring(12, 19.8, 2.15), 0.3 + 0.7 * n0, 12, 19.8), "", n0) +
    trace(leftD, b) +
    trace(rightD, b) +
    (nTop > 0
      ? grp(scale(ring(6, 4.4, 2.15), nTop, 6, 4.4), "", clamp(nTop)) +
        grp(scale(ring(18, 4.4, 2.15), nTop, 18, 4.4), "", clamp(nTop))
      : "")
  );
});
add(104, "Commits + rama", (t) => {
  const seg1 = "M6.5 18.1V13.9";
  const seg2 = "M6.5 10.1V5.9";
  const side = "M6.5 18.1C6.5 14.4 17.2 15.8 17.2 11.8V9";
  if (t === 0)
    return ring(6.5, 20, 1.9) + ring(6.5, 12, 1.9) + ring(6.5, 4, 1.9) + ring(17.2, 7, 1.9) + p(seg1) + p(seg2) + p(side);
  const n0 = ramp(t, 0, 0.18);
  const b1 = ramp(t, 0.14, 0.46),
    n1 = ramp(t, 0.4, 0.64);
  const b2 = ramp(t, 0.5, 0.82),
    n2 = ramp(t, 0.74, 0.98);
  const bs = ramp(t, 0.18, 0.8),
    ns = ramp(t, 0.72, 1.0);
  return (
    grp(scale(ring(6.5, 20, 1.9), 0.3 + 0.7 * n0, 6.5, 20), "", n0) +
    trace(seg1, b1) +
    (n1 > 0 ? grp(scale(ring(6.5, 12, 1.9), n1, 6.5, 12), "", n1) : "") +
    trace(seg2, b2) +
    (n2 > 0 ? grp(scale(ring(6.5, 4, 1.9), n2, 6.5, 4), "", n2) : "") +
    trace(side, bs) +
    (ns > 0 ? grp(scale(ring(17.2, 7, 1.9), ns, 17.2, 7), "", ns) : "")
  );
});
add(1, "Close", (t) => {
  let a = 4.5 * pulse(t, 0, 0.42, 1);
  return p(
    "M" +
      (5 + a) +
      " " +
      (5 + a) +
      "L" +
      (19 - a) +
      " " +
      (19 - a) +
      "M" +
      (19 - a) +
      " " +
      (5 + a) +
      "L" +
      (5 + a) +
      " " +
      (19 - a),
  );
});
add(2, "Ethernet", (t) => {
  const a = 2.8 * pulse(t, 0, 0.28, 0.7);
  return (
    rect(2, 3, 14, 11, 1.5) +
    p("M9 14v4M5 18h8M16 8h2q2 0 2 2v2") +
    move(rect(17.5, 12, 5, 5, 1) + p("M20 17v4"), 0, a) +
    solid(ring(12.5, 10.5, 1.2), pulse(t, 0.55, 0.72, 1))
  );
});
add(3, "Sin conexión", (t) => {
  let a = "M15 15l6 6",
    b = "M21 15l-6 6";
  return (
    p("M19 11a8 8 0 1 0-8 8M3 11h15M11 3a12 12 0 0 0 0 16M11 3q3 3 3 8") +
    grp(p(a) + p(b), "", 1 - 0.65 * pulse(t, 0, 0.18, 0.95)) +
    lit(trace(a, ramp(t, 0, 0.5)) + trace(b, ramp(t, 0.38, 0.84)), 1 - ramp(t, 0.83, 1))
  );
});
add(4, "Procesador", (t) => {
  let a = pulse(t, 0.32, 0.6, 1),
    s = rect(6, 6, 12, 12, 2) + rect(9.5, 9.5, 5, 5, 1) + solid(rect(9.5, 9.5, 5, 5, 1), a);
  for (let i = 0; i < 4; i++) {
    let q = p("M9 3v3m3-3v3m3-3v3");
    s += rot(move(q, 0, -1.7 * pulse(t, 0, 0.2, 0.52)) + lit(q, pulse(t, 0, 0.33, 0.62)), 90 * i);
  }
  return s;
});
add(
  5,
  "Memoria",
  (t) =>
    rect(2, 7, 20, 10, 2) +
    p("M5 17v2m4-2v2m6-2v2m4-2v2") +
    [5, 10.5, 16]
      .map((x, i) => {
        let a = pulse(t, i * 0.17, 0.32 + i * 0.17, 0.66 + i * 0.17);
        return rect(x, 10, 3, 4, 0.5) + solid(rect(x, 14 - 4 * a, 3, 4 * a, 0.3), a);
      })
      .join(""),
);
add(
  6,
  "Sol",
  (t) =>
    ring(12, 12, 4) +
    Array.from({ length: 8 }, (_, i) =>
      rot(p("M12 5V" + (2.4 + 2.55 * pulse(t, 0, 0.2, 0.8) - 0.8 * pulse(t, 0.45, 0.8, 1))), 45 * i),
    ).join(""),
);
const moon = p("M19.5 14.8A8.5 8.5 0 0 1 9.2 4.5a8.5 8.5 0 1 0 10.3 10.3Z");
add(7, "Moon", (t) => {
  const a = ramp(t, 0, 0.9);
  return !t
    ? moon
    : '<svg viewBox="0 0 24 21" x="0" y="0" width="24" height="21" overflow="hidden" style="overflow:hidden">' +
        move(moon, -3 * (1 - a), 17 * (1 - a)) +
        "</svg>" +
        grp(p("M3 21H21"), "", 1 - ramp(t, 0.66, 1));
});
add(
  8,
  "Luz nocturna",
  (t) =>
    p("M19.5 14.8A8.5 8.5 0 0 1 9.2 4.5a8.5 8.5 0 1 0 10.3 10.3Z") +
    rot(scale(p("M17 3v5m-2.5-2.5h5"), 1 + 0.55 * pulse(t, 0, 0.46, 1), 17, 5.5), 90 * smooth(t), 17, 5.5),
);
add(9, "Cámara", (t) => {
  let a = pulse(t, 0, 0.41, 1);
  return (
    p("M2 7h5l2-3h6l2 3h5v13H2Z") +
    ring(12, 13, 4) +
    '<circle cx="12" cy="13" r="' +
    (3.9 - 1.6 * a) +
    '" stroke-width="' +
    3.2 * a +
    '"/>' +
    solid(ring(19, 10, 0.88), 1)
  );
});
const capsule = rect(9, 2, 6, 13, 3),
  stand = p("M5 10v1a7 7 0 0 0 14 0v-1M12 18v4m-4 0h8"),
  shield = p("M12 2q4 3 9 3v5q0 7-9 12Q3 17 3 10V5q5 0 9-3Z");
add(10, "Microphone", (t) => stand + move(capsule, 0, -2.6 * pulse(t, 0, 0.27, 0.68) + 1.2 * pulse(t, 0.43, 0.69, 1)));
add(11, "Ahorro", (t) => {
  let a = t ? ramp(t, 0, 0.88) : 1;
  return (
    p("M3 21L15 9") + p("M6 18Q" + (5 - 5 * a) + " " + (17 - 12 * a) + " 20 3Q" + (16 + 6 * a) + " " + (8 + 12 * a) + " 6 18Z")
  );
});
add(
  12,
  "Enviar pantalla",
  (t) =>
    p("M3 9V4h18v15h-6") +
    solid(ring(3, 20, 1.3), 1) +
    [5, 9]
      .map((r, i) => {
        let a = t ? ramp(t, 0.28 * i, 0.65 + 0.32 * i) : 1;
        return grp(scale(p("M3 " + (20 - r) + "a" + r + " " + r + " 0 0 1 " + r + " " + r), 0.45 + 0.55 * a, 3, 20), "", a);
      })
      .join(""),
);
add(13, "Accesibilidad", (t) => {
  let a = 5 * pulse(t, 0, 0.36, 1);
  return ring(12, 4, 2) + p("M3 " + (8 + a) + "L12 8L21 " + (8 + a) + "M12 8v6m-5 7 5-7 5 7");
});
add(14, "Ubicación", (t) => {
  let a = -3 * pulse(t, 0, 0.3, 0.66) - 0.85 * pulse(t, 0.66, 0.8, 1);
  return (
    move(p("M12 19Q5 13 5 9a7 7 0 1 1 14 0q0 4-7 10Z") + ring(12, 9, 2.4), 0, a) +
    scale(p("M8 22h8"), 1 + 0.6 * pulse(t, 0.46, 0.68, 1), 12, 22)
  );
});
add(15, "Shield", (t) => {
  let x = -6 + 36 * smooth(t),
    uid = 1;
  return (
    shield +
    '<svg x="0" y="0" width="24" height="24" viewBox="0 0 24 24" style="width:100%;height:100%"><defs><clipPath id="plate' +
    uid +
    '" >' +
    shield +
    '</clipPath></defs><g clip-path="url(#plate' +
    uid +
    ')">' +
    move(
      '<path stroke="currentColor" stroke-width="3" opacity=".8" d="M8 1L0 23"/><path stroke-width="1" d="M12 1L4 23"/>',
      x - 8,
      0,
    ) +
    "</g></svg>"
  );
});
add(16, "Clave", (t) => {
  let a = 1 - 2 * pulse(t, 0, 0.5, 1);
  return ring(7, 12, 4.5) + p("M11.5 12H21v" + 4 * a + "M17 12v" + 3 * a);
});
add(17, "Auriculares", (t) => {
  let a = 1.8 * pulse(t, 0, 0.4, 1);
  return (
    p("M" + (3 + a) + " 14V11C" + (3 + a) + " 0 " + (21 - a) + " 0 " + (21 - a) + " 11V14") +
    rot(rect(3 + a, 12, 4.6, 8, 2), -7 * a, 3 + a, 12) +
    rot(rect(16.4 - a, 12, 4.6, 8, 2), 7 * a, 21 - a, 12)
  );
});
add(18, "Altavoz", (t) => {
  let a = pulse(t, 0, 0.2, 0.44) + 0.75 * pulse(t, 0.44, 0.67, 1);
  return rect(5, 2, 14, 20, 2) + ring(12, 6.5, 1.1) + ring(12, 15, 3.5 + 1.4 * a) + ring(12, 15, 1 + a * 0.6);
});
add(19, "Reproducir", (t) => {
  let a = t ? ramp(t, 0, 0.92) : 1;
  if (a === 1) return p("M6 4L19 12 6 20Z");
  return (
    p("M6 4L" + (10 + a) + " " + (4 + 3 * a) + "V" + (20 - 3 * a) + "L6 20Z") +
    p(
      "M" +
        (14 - 3 * a) +
        " " +
        (4 + 3 * a) +
        "L" +
        (18 + a) +
        " " +
        (4 + 8 * a) +
        "V" +
        (20 - 8 * a) +
        "L" +
        (14 - 3 * a) +
        " " +
        (20 - 3 * a) +
        "Z",
    )
  );
});
const box = rect(5, 5, 14, 14, 1.7);
add(20, "Stop", (t) => {
  const a = t ? ramp(t, 0, 0.8) : 1;
  return a === 1 ? box : rect(5, 5, 4 + 3 * a, 14, 1.3) + rect(15 - 3 * a, 5, 4 + 3 * a, 14, 1.3);
});
add(21, "Account", (t) => {
  let a = t ? ramp(t, 0, 0.95) : 1;
  return (
    ring(12, 9, 3.1) + p("M5.5 19C6 12 18 12 18.5 19") + trace("M12 2A10 10 0 0 0 12 22", a) + trace("M12 2A10 10 0 0 1 12 22", a)
  );
});
add(22, "Buscar", (t) => {
  let a = 2 * Math.PI * t;
  return (
    solid(ring(10.5, 10.5, 1.2), pulse(t, 0.45, 0.77, 1)) +
    move(ring(10.5, 10.5, 6.4) + p("M15.2 15.2 20.5 20.5"), 2.65 * Math.sin(a), -1.45 * (1 - Math.cos(a)))
  );
});
add(24, "Añadir", (t) => {
  let a = t ? ramp(t, 0, 0.72) : 1,
    b = t ? ramp(t, 0.19, 1) : 1;
  return trace("M4 12H20", a) + trace("M12 4V20", b);
});
add(34, "Editar", (t) => {
  const a = ramp(t, 0, 0.72),
    b = pulse(t, 0.05, 0.38, 0.76);
  return (
    move(rot(p("M4 19l1-4L16 4l4 4L9 19ZM13 7l4 4"), -22 * b, 4, 19), 6 * pulse(t, 0, 0.71, 1), -2 * pulse(t, 0.71, 0.85, 1)) +
    grp(trace("M3 21h9", a), "", 1 - ramp(t, 0.74, 1))
  );
});
add(35, "Tema", (t) => {
  let a = ramp(t, 0, 0.7),
    b = pulse(t, 0, 0.7, 1);
  return (
    lit('<path d="M2 21Q6 19 ' + (3 + 8 * a) + ' 20" stroke-width="2.7"/>', pulse(t, 0, 0.64, 1)) +
    move(
      rot(p("M9 14.5 18.2 3.8a1.8 1.8 0 0 1 2.6 2.5L11.5 17ZM9 14.5c-3 0-3.5 2.8-5.5 4.8 4.2.5 7-.3 8-2.3"), -26 * b, 3.5, 19),
      7 * b,
      -3 * pulse(t, 0.68, 0.84, 1),
    )
  );
});
add(
  36,
  "Información",
  (t) =>
    ring(12, 12, 9) +
    p("M12 11v6") +
    fill(ring(12, 7.3 - 2 * pulse(t, 0, 0.22, 0.46) + 2.4 * pulse(t, 0.22, 0.5, 0.75) - 0.8 * pulse(t, 0.5, 0.74, 1), 1.2)),
);
add(37, "Aplicaciones", (t) =>
  [0, 1, 2, 3]
    .map((i) => {
      let x = 3.5 + 10 * (i % 2),
        y = 3.5 + 10 * Math.floor(i / 2),
        a = t ? ramp(t, 0.12 * i, 0.63 + 0.12 * i) : 1;
      return move(scale(rect(x, y, 7, 7, 1.5), 0.38 + 0.62 * a, x + 3.5, y + 3.5), (8.5 - x) * (1 - a), (8.5 - y) * (1 - a));
    })
    .join(""),
);
add(38, "Abrir ventana", (t) => {
  let a = t ? ramp(t, 0, 0.88) : 1,
    y = 12 - 8 * a,
    w = 8 + 10 * a;
  return rect(3, y, w, 20 - y, 1.7) + p("M3 " + (y + 3 + 2 * a) + "h" + w);
});
add(42, "Pegar", (t) => {
  let a = t ? 1 - ramp(t, 0, 0.84) : 0;
  return (
    p("M8 5H4V21H20V5H16") +
    move('<g fill="var(--sheet)">' + rect(7, 6, 10, 12, 1) + p("M9.5 10h5m-5 4h3") + "</g>", 5 * a, -4 * a) +
    '<g fill="var(--sheet)">' +
    rect(8, 2, 8, 5, 1.4) +
    "</g>"
  );
});
{
  const paper = (s) => '<g fill="var(--paper)">' + s + "</g>";
  const edge = (d) => '<path d="' + d + '" stroke="var(--paper)" stroke-width="4"/>' + p(d);
  const commands = [
    [
      25,
      "Desfijar",
      (t) => {
        const a = t ? ramp(t, 0.08, 0.92) : 1;
        const d = "M21 3L" + (21 - 18 * a) + " " + (3 + 18 * a);
        return p("M3 4Q3 3 4 3H12L22 13L13 22L3 12Z") + ring(7, 7, 1.3) + (a ? edge(d) : "");
      },
    ],
    ...[
      [26, "Atrás", -1, 0],
      [27, "Adelante", 1, 0],
      [28, "Subir", 0, -1],
      [29, "Bajar", 0, 1],
    ].map(([i, n, x, y]) => [
      i,
      n,
      (t) => {
        const a = 3 * pulse(t, 0, 0.49, 1);
        return move(
          [
            p("M10.5 5.5 4 12l6.5 6.5M4 12h16"),
            p("M13.5 5.5 20 12l-6.5 6.5M4 12h16"),
            p("M5.5 10.5 12 4l6.5 6.5M12 4v16"),
            p("M5.5 13.5 12 20l6.5-6.5M12 4v16"),
          ][i - 26],
          a * x,
          a * y,
        );
      },
    ]),
    [
      39,
      "Carpeta",
      (t) => {
        const k = ramp(t, 0, 0.3) - ramp(t, 0.72, 1);
        let s = p("M3 19V6Q3 4 5 4H9L12 7H19Q21 7 21 9V19");
        for (let j = 0; j < 2; j++) {
          let v = ramp(t, 0.14 + j * 0.16, 0.66 + j * 0.16),
            y = 1 + 11 * v;
          s += grp(
            rot(
              paper(rect(6 + j * 2, y, 10, 8, 1)) + p("M" + (8 + j * 2) + " " + (y + 2.6) + "h5"),
              (j ? 9 : -9) * (1 - v),
              12,
              10,
            ),
            "",
            ramp(t, 0.09 + j * 0.16, 0.23 + j * 0.16) * (1 - ramp(t, 0.74, 0.91)),
          );
        }
        let x = 3 + 2 * k,
          y = 8 + 4 * k;
        return s + paper(p("M3 19L" + x + " " + y + "H" + (21 + 2 * k) + "L21 19Q21 20 19 20H5Q3 20 3 19Z"));
      },
    ],
    [
      40,
      "Copiar",
      (t) => {
        let a = t ? ramp(t, 0.08, 0.92) : 1;
        const doc = paper(rect(6.5, 5.5, 11, 13, 1.6));
        return move(doc, -3 * a, -3 * a) + move(doc, 3 * a, 3 * a);
      },
    ],
    [
      41,
      "Cortar",
      (t) => {
        let k = pulse(t, 0.03, 0.46, 0.95);
        return (
          rot(ring(5, 5, 2.4) + p("M6.9 6.5L12 12L21 16.4"), -26 * k, 12, 12) +
          rot(ring(5, 19, 2.4) + p("M6.9 17.5L12 12L21 7.6"), 26 * k, 12, 12) +
          paper(ring(12, 12, 0.85))
        );
      },
    ],
  ];

  commands.forEach(([id, name, draw]) => add(id, name, draw));
}
[1, -1]
  .map((k) => [
    k === 1 ? "Derecha" : "Izquierda",
    "Avanza y vuelve",
    (t) => move(p(k === 1 ? "M9 5l7 7-7 7" : "M15 5l-7 7 7 7"), 3.5 * k * pulse(t, 0, 0.47, 1), 0),
  ])
  .forEach(([name, , draw], i) => add(30 + i, name, draw));
[1, -1]
  .map((k) => [
    k === 1 ? "Abajo" : "Arriba",
    k === 1 ? "Baja y vuelve" : "Sube y vuelve",
    (t) => move(p(k === 1 ? "M5 9l7 7 7-7" : "M5 15l7-7 7 7"), 0, 3.5 * k * pulse(t, 0, 0.47, 1)),
  ])
  .forEach(([name, , draw], i) => add(32 + i, name, draw));
{
  const P = p,
    C = ring,
    R = rect,
    G = grp,
    T = move,
    r = ramp;
  const globe = (t) => {
    const a = t === 0 ? 1 : Math.abs(Math.cos(Math.PI * 2 * t)),
      w = 5.1 * a;
    return (
      C(12, 12, 9) +
      P("M3 12h18M4.2 8.5Q12 11 19.8 8.5M4.2 15.5Q12 13 19.8 15.5") +
      P(`M12 3C${12 - w} 5 ${12 - w} 19 12 21M12 3C${12 + w} 5 ${12 + w} 19 12 21`)
    );
  };
  const items = [
    {
      n: "44",
      name: "Portapapeles",
      desc: "La hoja entra y el clip la sujeta",
      draw: (t) => {
        const a = t === 0 ? 1 : r(t, 0.06, 0.5),
          b = t === 0 ? 1 : r(t, 0.45, 0.82);
        return (
          R(5, 5.5, 14, 16, 1.5) +
          G(R(7, 8, 10, 11, 1) + P("M9 12h6m-6 3h6m-6 3h4"), `translate(0 ${3 * (1 - a)})`, a) +
          P(
            `M9 5.5V4.2a1.2 1.2 0 0 1 1.2-1.2h3.6A1.2 1.2 0 0 1 15 4.2v1.3M8 5.5h8M9 5.5v${1 + 2 * b}m6 ${-1 - 2 * b}v${1 + 2 * b}`,
          )
        );
      },
    },
    {
      n: "45",
      name: "Tareas / Procesos",
      desc: "Las tres tareas aparecen una tras otra",
      draw: (t) =>
        [6.5, 12, 17.5]
          .map((y, i) => {
            const v = t === 0 ? 1 : r(t, 0.02 + i * 0.24, 0.34 + i * 0.22);
            return G(R(3.2, y - 1.5, 3, 3, 0.6) + P(`M9 ${y}h${7 + 4 * v}`), `translate(${2.5 * (1 - v)} ${2 * (1 - v)})`, v);
          })
          .join(""),
    },
    {
      n: "48",
      name: "Ocultar",
      desc: "Primero aparece el ojo; después, la línea lo tacha",
      draw: (t) => {
        const eye = P("M2.8 12s3.2-6.2 9.2-6.2 9.2 6.2 9.2 6.2-3.2 6.2-9.2 6.2S2.8 12 2.8 12Z") + C(12, 12, 2.4),
          slash = "M4 4l16 16";
        return eye + (t === 0 ? P(slash) : trace(slash, r(t, 0.12, 0.82)));
      },
    },
    { n: "49", name: "Internet", desc: "Globo reconocible: meridianos y paralelos", draw: globe },
  ];
  items.forEach(({ n, name, draw }) => add(+n, name, draw));
}
{
  const P = p,
    C = ring,
    R = rect,
    G = grp,
    T = move,
    r = ramp;
  const person = (t) =>
    C(12, 6, 3.5) +
    P("M4 20a8 8 0 0 1 11-7.5") +
    T(P("M15.2 18.2l5.5-5.5 2 2-5.5 5.5-2.4.5Z") + P("m19.4 14 2 2"), 0, 1.3 * (t === 0 ? 0 : pulse(t, 0.05, 0.22, 0.52))) +
    trace("M15.2 21.3h5", t === 0 ? 1 : r(t, 0.3, 0.78));
  const text = (t) => {
    const lines = ["M12 6.5h8", "M12 10h8", "M12 13.5h8", "M4 17.5h16", "M4 20.5h16"];
    return (
      P("M3.5 3.5h5.5M6.25 3.5v10") + lines.map((d, i) => trace(d, t === 0 ? 1 : r(t, 0.03 + i * 0.17, 0.25 + i * 0.17))).join("")
    );
  };

  add(43, "Rename", person);
  add(47, "Text", text);
}
add(23, "Refresh", (t) => rot(p("M4 10a8.3 8.3 0 1 1 1 7M4 4v6h6"), 360 * smooth(t)));
add(46, "Link", (t) =>
  [0, 180]
    .map((a) => {
      let d = t ? 2.7 * (1 - ramp(t, 0.24, 1)) : 0;
      return rot(move(p("M10 13.5a4.65 4.65 0 0 0 7 .5l3-3a4.95 4.95 0 0 0-7-7l-1.6 1.6"), d, -d), a);
    })
    .join(""),
);
add(50, "Calculator", (t) => {
  let k = t ? 1 - ramp(t, 0.24, 1) : 0,
    f = t ? ramp(t, 0.37, 1) : 1;
  return (
    grp(rect(4, 1.5, 16, 21, 2.5), "", f) +
    trace("M7.5 6H16.5", t ? ramp(t, 0.68, 1) : 1) +
    [
      "M-1.6 0H1.6M0-1.6V1.6",
      "M-1.6 0H1.6",
      "M-1.45 1.55L1.45-1.55M-1.5-1.35h.01M1.5 1.35h.01",
      "M-1.25-1.25L1.25 1.25M-1.25 1.25L1.25-1.25",
    ]
      .map((d, i) =>
        move(scale(p(d), 1 + 0.9 * k, 0, 0), 12 + (i % 2 ? 1 : -1) * (3.45 + 2.2 * k), i < 2 ? 11.8 - 5.5 * k : 18 - 0.3 * k),
      )
      .join("")
  );
});
add(51, "Calendar", (t) => rect(3, 5, 18, 16) + p("M7 3v4M17 3v4M3 10h18") + trace("M8.5 15l2.5 2.5 5-5", t || 1));
add(52, "Lightning", (t) => {
  let edge = (a, b, c, d) => {
    let point = (v, w, k) => v.map((x, i) => lerp(x, w[i], k));
    return !t
      ? [a, b, c, d]
      : t < 0.4
        ? [a, point(a, b, t / 0.4)]
        : t < 0.6
          ? [a, b, point(b, c, (t - 0.4) / 0.2)]
          : [a, b, c, point(c, d, (t - 0.6) / 0.4)];
  };
  let a = [14.8, 2],
    b = [8.9, 22];
  return p(
    "M" +
      edge(a, [4.5, 13.3], [10.9, 13.3], b)
        .reverse()
        .concat(edge(a, [13, 10.5], [19.5, 10.5], b).slice(1))
        .join(" L"),
  );
});
const seq = (n, fn) => Array.from({ length: n }, (_, i) => fn(i)).join("");
add(
  53,
  "Keyboard",
  (t) =>
    rect(2, 5, 20, 14) +
    seq(3, (i) => move(p("M" + (6 + i * 5) + " 9h2m-2 3h2"), 0, 1.6 * pulse(t, 0.17 * i, 0.35 + 0.08 * i, 1))) +
    move(p("M8 15.5h8"), 0, pulse(t, 0, 0.45, 1)),
);
add(54, "Gamepad", (t) => {
  const a = Math.PI * 2 * clamp((t - 0.09) / 0.82) - Math.PI / 2,
    r = 2.25 * Math.sin((Math.min(1, t / 0.14, (1 - t) / 0.14) * Math.PI) / 2);
  return (
    '<g transform="scale(.6)" stroke-width="2.6">' +
    p(
      "M12 6.5C6 6.5 4 11 3 18L1.7 28C1 34 5.3 36.2 9.2 32L15 26.5H25L30.8 32C34.7 36.2 39 34 38.3 28L37 18C36 11 34 6.5 28 6.5Q20 8.2 12 6.5Z",
    ) +
    '<circle cx="13" cy="17" r="4.95" stroke-width="1.35"/>' +
    fill(
      ring(13 + r * Math.cos(a), 17 + r * Math.sin(a), 1.8) +
        ring(28.5, 12.4, 1.8) +
        ring(32.7, 16.6, 1.8) +
        ring(24.3, 16.6, 1.8) +
        ring(28.5, 20.8, 1.8),
    ) +
    "</g>"
  );
});
add(55, "Grid", (t) =>
  seq(4, (i) => {
    let x = 3 + (i % 2) * 10,
      y = 3 + Math.floor(i / 2) * 10;
    return scale(rect(x, y, 7.5, 7.5), t ? ramp(t, 0.17 * i, 1) : 1, x + 3.75, y + 3.75);
  }),
);
add(56, "List", (t) =>
  seq(3, (i) => {
    let y = 6 + i * 6,
      k = t ? clamp(3 * t - i) : 1;
    return k ? p("M4 " + y + "h1") + trace("M9 " + y + "h11", k) : "";
  }),
);
add(57, "Terminal", (t) => {
  let d = t ? 4 * (1 - smooth(t)) : 0;
  return move(p("M7 6l-5 6 5 6"), d, 0) + move(p("M17 6l5 6-5 6"), -d, 0) + trace("M14 4l-4 16", t ? ramp(t, 0.43, 1) : 1);
});
add(58, "Favorite", (t) => {
  let k = t ? ramp(t, 0, 0.7) + 0.09 * pulse(t, 0.4, 0.7, 1) : 1;
  return rot(scale(p("M12 2.5l3 6 6.6 1-4.8 4.7 1.2 6.6-6-3.1-6 3.1 1.2-6.6-4.8-4.7 6.6-1Z"), k), 35 * (k - 1));
});
add(
  59,
  "Network drive",
  (t) =>
    rect(3, 3, 18, 8) +
    p("M6 7h2") +
    trace("M12 11v6", t ? ramp(t, 0, 0.37) : 1) +
    [0, 180].map((a) => rot(trace("M12 17H3", t ? ramp(t, 0.37, 1) : 1), a, 12, 17)).join("") +
    fill(ring(12, 17, t ? 2 * ramp(t, 0.33, 0.9) : 2)),
);
add(60, "Mobile", (t) => rect(5.6, 1.5, 12.8, 21, 2.6) + p("M10.5 4h3") + move(p("M10 19.5h4"), 0, -6 * pulse(t, 0, 0.5, 1)));
add(61, "Split diff", (t) => {
  let d = t ? 5 * (1 - smooth(t)) : 0;
  return (
    rect(2, 4, 20, 16) +
    scale(p("M12 4v16"), t || 1) +
    move(p("M5 9h4M5 12h3M5 15h4"), d, 0) +
    move(p("M15 9h4M15 12h4M15 15h2"), -d, 0)
  );
});
add(62, "Ignore whitespace", (t) => p("M4 10v5h16v-5") + trace("M5 4l14 16", t || 1));

// Keep the level supplied by the device even during playback.
for (let i = 0; i < 4; i++)
  add(105 + i, "Volume " + i, (t) => {
    volume = i;
    return base[15][2](t);
  });
for (let i = 0; i < 5; i++)
  add(109 + i, "Signal " + i, (t) => {
    signal = i;
    return base[16][2](t);
  });
for (let i = 0; i <= 10; i++)
  add(114 + i, "Battery " + i, (t) => {
    charge = i;
    return base[21][2](t);
  });

add(125, "Thermometer", (t) => {
  // Keep the glass still. Light the graduations as the liquid passes them.
  const level = 12.8 - 7.6 * pulse(t, 0, 0.44, 1);
  const glass = p("M7 13.6V5.2a3.3 3.3 0 0 1 6.6 0v8.4a4.9 4.9 0 1 1-6.6 0Z");
  const liquid = fill(ring(10.3, 17.2, 2.25) + rect(9.25, level, 2.1, 17.2 - level, 1.05));
  const marks = [5.4, 9.1, 12.8].map((y, i) =>
    lit(p(`M17.2 ${y}h${i === 1 ? 1.5 : 3}`), 0.55 + 0.45 * smooth((y + 1 - level) / 2)),
  );
  return glass + liquid + marks.join("");
});

const out = new URL("../../crates/motion/src/", import.meta.url);
// Zero runs cover most of a mask. Alternate skips and nonzero spans.
// Store absolute offsets so a one-shot gesture never scans other icons.
function pack(data) {
  const bytes = [];
  for (let i = 0; i < data.length;) {
    const first = i;
    while (i < data.length && data[i] === 0 && i - first < 255) i++;
    bytes.push(i - first);
    const start = i;
    while (i < data.length && data[i] !== 0 && i - start < 255) i++;
    bytes.push(i - start, ...data.subarray(start, i));
  }
  return Buffer.from(bytes);
}
const frames = [],
  index = [],
  seen = new Map();
let offset = icons.size * 19 * 4;
if (icons.size !== 125) throw Error("Missing artwork");
for (let id = 1; id <= icons.size; id++) {
  const { name, draw } = icons.get(id);
  for (let f = 0; f <= 18; f++) {
    let art = draw(f / 18);
    if (typeof art !== "string" || /undefined|NaN/.test(art)) throw Error(name);
    let svg = wrapSvg(art)
      .replace("<svg ", '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40" ')
      .replaceAll("currentColor", "#fff")
      .replaceAll(/var\(--\w+\)/g, "#000")
      .replace(
        /d="([^"]+)" pathLength="1" stroke-dasharray="([\d.e+-]+) 2"/g,
        (_, d, v) => 'd="' + d + '" stroke-dasharray="' + new svgPathProperties(d).getTotalLength() * Number(v) + ' 1000"',
      );
    const pixels = new Resvg(svg, { font: { loadSystemFonts: false } }).render().pixels;
    const data = Buffer.alloc(800);
    for (let j = 0; j < 800; j++) data[j] = (pixels[j * 8] & 240) | (pixels[j * 8 + 4] >> 4);
    if (!f && !data.some(Boolean)) throw Error("Empty " + name);
    const key = data.toString("base64");
    if (!seen.has(key)) {
      const packed = pack(data);
      seen.set(key, offset);
      frames.push(packed);
      offset += packed.length;
    }
    index.push(seen.get(key));
  }
}
const offsets = Buffer.alloc(index.length * 4);
index.forEach((v, i) => offsets.writeUInt32LE(v, i * 4));
writeFileSync(new URL("icons.bin", out), Buffer.concat([offsets, ...frames]));
console.log(icons.size, frames.length);
