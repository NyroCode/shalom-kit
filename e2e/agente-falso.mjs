// Agente falso para probar la cola de trabajos sin Chrome ni Shalom (lo usa e2e/prueba-api.sh).
// Pregunta como el agente de verdad (GET /api/agente/trabajo) y responde con datos inventados.
//
// Uso (BASE y TOKEN en el entorno):
//   node e2e/agente-falso.mjs una [--estado en_destino] [--fallar]   toma un trabajo, responde y lo imprime
//   node e2e/agente-falso.mjs servir <segundos> [--estado entregado] responde todo lo que llegue ese tiempo
//
// Nada de esto toca Shalom. Los números de orden y precios son inventados.
import { readFileSync } from "node:fs";

const BASE = process.env.BASE ?? "http://127.0.0.1:8787";
const TOKEN = process.env.TOKEN;
if (!TOKEN) {
  console.error("Falta TOKEN");
  process.exit(2);
}
const args = process.argv.slice(2);
const opcion = (nombre, porDefecto) => {
  const i = args.indexOf(nombre);
  return i >= 0 ? args[i + 1] : porDefecto;
};
const estado = opcion("--estado", "en_destino");
const fallar = args.includes("--fallar");
const cabeceras = { authorization: `Bearer ${TOKEN}`, "content-type": "application/json" };
const ahora = () => new Date().toISOString();

async function pedido(codigo) {
  const r = await fetch(`${BASE}/api/pedidos/${encodeURIComponent(codigo)}`, { headers: cabeceras });
  return r.ok ? r.json() : null;
}

const rastreo = () => ({ ok: true, estado, estado_shalom: "Prueba", desde: null, consultado_en: ahora() });

async function resultado(tipo, datos) {
  switch (tipo) {
    case "rastrear":
      return rastreo();
    case "rastrear_lote":
      return { guias: datos.guias.map((g) => ({ ...g, resultado: rastreo() })) };
    case "cotizar_shalom":
      return {
        origen: datos.origen,
        destino: datos.destino,
        origen_elegido: `PRUEBA ${datos.origen}`,
        destino_elegido: `PRUEBA ${datos.destino}`,
        servicio: datos.aereo ? "aereo" : "terrestre",
        tiempo: "1 día",
        precios: [{ paquete: "PAQUETE S", precio: 1.5, precio_kilo: null, precio_volumen: null, medidas: "inventado" }],
        consultado_en: ahora(),
      };
    case "agencias_oficiales": {
      // El catálogo de ejemplo del repo (agencias inventadas), para no cambiar el de la prueba.
      const agencias = JSON.parse(readFileSync(new URL("../datos/agencias.ejemplo.json", import.meta.url), "utf8"));
      return { agencias, total: agencias.length, consultado_en: ahora() };
    }
    case "pro_rotulo":
      return { orden: datos.orden, pdf_base64: Buffer.from("%PDF-1.4 rotulo de prueba").toString("base64") };
    case "pro_subir_lote": {
      // Responde en orden inverso para comprobar que la API cruza por documento.
      const ordenes = [];
      for (const [i, codigo] of datos.codigos.entries()) {
        const p = await pedido(codigo);
        ordenes.push({ orden: String(900000100 + i), codigo: `PR${i}X`.slice(0, 4), documento: p?.destinatario?.documento ?? "" });
      }
      ordenes.reverse();
      return { envios: [], total: 0, registrado: datos.registrar === true, ordenes };
    }
    case "pro_cambiar_clave":
      return { orden: datos.orden, ok: true };
    default:
      return { filas: [] };
  }
}

async function una() {
  const r = await fetch(`${BASE}/api/agente/trabajo?version=prueba-e2e&pro=1&registrar=1`, { headers: cabeceras });
  if (r.status === 204) return null;
  const t = await r.json();
  const cuerpo = fallar
    ? { ok: false, error: "Sesión de prueba cerrada.", codigo: "sin_sesion" }
    : { ok: true, resultado: await resultado(t.tipo, t.datos) };
  const resp = await fetch(`${BASE}/api/agente/trabajo/${t.id}`, { method: "POST", headers: cabeceras, body: JSON.stringify(cuerpo) });
  return { ...t, respuesta: resp.status };
}

if (args[0] === "una") {
  console.log(JSON.stringify(await una()));
} else if (args[0] === "servir") {
  const hasta = Date.now() + Number(args[1] ?? 30) * 1000;
  while (Date.now() < hasta) {
    const t = await una();
    if (!t) await new Promise((ok) => setTimeout(ok, 500));
  }
} else {
  console.error("Uso: node e2e/agente-falso.mjs una|servir <segundos>");
  process.exit(2);
}
