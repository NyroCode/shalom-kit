/**
 * Worker de Cloudflare: API y panel para llevar los envíos de una tienda.
 * Sin frameworks: un enrutador de 30 líneas para que sea fácil de leer y cambiar.
 *
 * Seguridad: todo /api/* pide `Authorization: Bearer <API_TOKEN>`. Los pedidos
 * tienen datos personales (DNI, celular): no quites esa revisión.
 */
import {
  agenciasCercanas, alertasDelDia, armarLote, armarMensaje, buscarAgencias, catalogoDesdeFilas, conciliar,
  leerCsv, mensajeParaEstado, pedidosDesdeFilas, registrarEstado, validarNumeroGuia, validarPedido,
  type Agencia, type EstadoEnvio, type Movimiento, type Pago, type Pedido, type TipoMensaje,
} from '../core/index.js';
import { PANEL_HTML } from './panel.js';

export interface Env {
  DB: D1Database;
  API_TOKEN: string;
  WEBHOOK_ALERTAS?: string;
}

type Manejador = (req: Request, env: Env, params: Record<string, string>) => Promise<Response>;

const json = (datos: unknown, status = 200) => new Response(JSON.stringify(datos), { status, headers: { 'content-type': 'application/json; charset=utf-8' } });
const error = (mensaje: string, status = 400) => json({ error: mensaje }, status);

// ---------- acceso a datos ----------

async function leerPedido(env: Env, codigo: string): Promise<Pedido | null> {
  const fila = await env.DB.prepare('SELECT datos FROM pedidos WHERE codigo = ?').bind(codigo).first<{ datos: string }>();
  return fila ? (JSON.parse(fila.datos) as Pedido) : null;
}

async function guardarPedido(env: Env, p: Pedido): Promise<void> {
  await env.DB.prepare(
    `INSERT INTO pedidos (codigo, estado, documento, numero_guia, actualizado_en, datos) VALUES (?, ?, ?, ?, ?, ?)
     ON CONFLICT(codigo) DO UPDATE SET estado = excluded.estado, documento = excluded.documento,
       numero_guia = excluded.numero_guia, actualizado_en = excluded.actualizado_en, datos = excluded.datos`,
  ).bind(p.codigo, p.estado, p.destinatario.documento, p.guia?.numero ?? null, new Date().toISOString(), JSON.stringify(p)).run();
}

async function listarPedidos(env: Env, estado?: string): Promise<Pedido[]> {
  const q = estado
    ? env.DB.prepare('SELECT datos FROM pedidos WHERE estado = ? ORDER BY actualizado_en DESC LIMIT 1000').bind(estado)
    : env.DB.prepare("SELECT datos FROM pedidos WHERE estado NOT IN ('anulado') ORDER BY actualizado_en DESC LIMIT 1000");
  const { results } = await q.all<{ datos: string }>();
  return results.map((r) => JSON.parse(r.datos) as Pedido);
}

async function catalogo(env: Env): Promise<Agencia[]> {
  const { results } = await env.DB.prepare('SELECT datos FROM agencias').all<{ datos: string }>();
  return results.map((r) => JSON.parse(r.datos) as Agencia);
}

/** Pasa a "listo" si ya no le falta nada; a "borrador" si le falta algo. */
function recalcularListo(p: Pedido): Pedido {
  if (p.estado !== 'borrador' && p.estado !== 'listo') return p;
  const destino: EstadoEnvio = validarPedido(p).length ? 'borrador' : 'listo';
  return destino === p.estado ? p : { ...p, estado: destino, eventos: [...p.eventos, { estado: destino, fecha: new Date().toISOString(), fuente: 'sistema' }] };
}

// ---------- rutas ----------

const rutas: [string, string, Manejador][] = [
  ['GET', '/api/salud', async () => json({ ok: true })],

  ['GET', '/api/pedidos', async (req, env) => json(await listarPedidos(env, new URL(req.url).searchParams.get('estado') ?? undefined))],

  ['POST', '/api/pedidos', async (req, env) => {
    const cuerpo = (await req.json()) as Pedido | Pedido[];
    const lista = Array.isArray(cuerpo) ? cuerpo : [cuerpo];
    for (const p of lista) {
      if (!p?.codigo || !p.destinatario) return error('Cada pedido necesita al menos codigo y destinatario.');
      await guardarPedido(env, recalcularListo({ ...p, id: p.id ?? p.codigo, pagos: p.pagos ?? [], eventos: p.eventos ?? [], estado: p.estado ?? 'borrador', creadoEn: p.creadoEn ?? new Date().toISOString() }));
    }
    return json({ guardados: lista.length }, 201);
  }],

  ['POST', '/api/importar', async (req, env) => {
    const { pedidos, errores } = pedidosDesdeFilas(leerCsv(await req.text()));
    for (const p of pedidos) {
      const existente = await leerPedido(env, p.codigo);
      if (existente) { errores.push({ fila: 0, campo: 'codigo', mensaje: `${p.codigo} ya existe: no se sobrescribe.` }); continue; }
      await guardarPedido(env, recalcularListo(p));
    }
    return json({ importados: pedidos.length - errores.filter((e) => e.fila === 0).length, errores });
  }],

  ['GET', '/api/pedidos/:codigo', async (_r, env, { codigo }) => {
    const p = await leerPedido(env, codigo!);
    return p ? json({ ...p, problemas: validarPedido(p) }) : error('No existe ese pedido.', 404);
  }],

  ['POST', '/api/pedidos/:codigo/estado', async (req, env, { codigo }) => {
    const p = await leerPedido(env, codigo!);
    if (!p) return error('No existe ese pedido.', 404);
    const { estado, detalle, fecha } = (await req.json()) as { estado: EstadoEnvio; detalle?: string; fecha?: string };
    try {
      const nuevo = registrarEstado(p, { estado, detalle, fecha: fecha ?? new Date().toISOString(), fuente: 'manual' });
      await guardarPedido(env, nuevo);
      return json(nuevo);
    } catch (e) {
      return error((e as Error).message, 409);
    }
  }],

  ['POST', '/api/pedidos/:codigo/guia', async (req, env, { codigo }) => {
    const p = await leerPedido(env, codigo!);
    if (!p) return error('No existe ese pedido.', 404);
    const { numero, codigo: cod } = (await req.json()) as { numero: string; codigo: string };
    const problemas = validarNumeroGuia(numero, cod);
    if (problemas.length) return json({ problemas }, 400);
    try {
      const nuevo = registrarEstado({ ...p, guia: { numero, codigo: cod.toUpperCase() } }, { estado: 'guia_creada', fecha: new Date().toISOString(), fuente: 'manual' });
      await guardarPedido(env, nuevo);
      return json(nuevo);
    } catch (e) {
      return error((e as Error).message, 409);
    }
  }],

  ['POST', '/api/pedidos/:codigo/pago', async (req, env, { codigo }) => {
    const p = await leerPedido(env, codigo!);
    if (!p) return error('No existe ese pedido.', 404);
    const pago = (await req.json()) as Pago;
    if (!(pago.monto > 0)) return error('El monto debe ser mayor que 0.');
    const nuevo = { ...p, pagos: [...p.pagos, { ...pago, fecha: pago.fecha ?? new Date().toISOString() }] };
    await guardarPedido(env, nuevo);
    return json(nuevo);
  }],

  ['GET', '/api/pedidos/:codigo/mensaje', async (req, env, { codigo }) => {
    const p = await leerPedido(env, codigo!);
    if (!p) return error('No existe ese pedido.', 404);
    const tipo = (new URL(req.url).searchParams.get('tipo') ?? mensajeParaEstado(p)) as TipoMensaje | null;
    if (!tipo) return error('No hay mensaje para este estado.', 404);
    const agencias = await catalogo(env);
    return json(armarMensaje(p, tipo, agencias.find((a) => a.id === p.agenciaDestinoId)));
  }],

  ['POST', '/api/pedidos/:codigo/avisado', async (_r, env, { codigo }) => {
    const p = await leerPedido(env, codigo!);
    if (!p) return error('No existe ese pedido.', 404);
    const nuevo = { ...p, eventos: [...p.eventos, { estado: p.estado, fecha: new Date().toISOString(), fuente: 'sistema' as const, detalle: 'aviso_llegada_enviado' }] };
    await guardarPedido(env, nuevo);
    return json(nuevo);
  }],

  ['GET', '/api/alertas', async (_r, env) => json(alertasDelDia(await listarPedidos(env), new Date()))],

  ['GET', '/api/lote', async (_r, env) => {
    const lote = armarLote(await listarPedidos(env));
    return json({
      archivos: lote.archivos.map((a) => a.map((p) => p.codigo)),
      apartados: lote.apartados.map((a) => ({ codigo: a.pedido.codigo, problemas: a.problemas })),
      duplicados: lote.duplicados,
    });
  }],

  ['PUT', '/api/agencias', async (req, env) => {
    const filas = (await req.json()) as Record<string, unknown>[];
    const agencias = catalogoDesdeFilas(filas);
    await env.DB.batch([env.DB.prepare('DELETE FROM agencias'), ...agencias.map((a) => env.DB.prepare('INSERT INTO agencias (id, datos) VALUES (?, ?)').bind(a.id, JSON.stringify(a)))]);
    return json({ agencias: agencias.length });
  }],

  ['GET', '/api/agencias', async (req, env) => {
    const u = new URL(req.url).searchParams;
    const agencias = await catalogo(env);
    const lat = Number(u.get('lat'));
    const lng = Number(u.get('lng'));
    if (u.get('lat') && Number.isFinite(lat) && Number.isFinite(lng)) return json(agenciasCercanas(agencias, lat, lng, 5));
    return json(u.get('q') ? buscarAgencias(agencias, u.get('q')!) : agencias);
  }],

  ['POST', '/api/conciliar', async (req, env) => {
    const { movimientos } = (await req.json()) as { movimientos: Movimiento[] };
    return json(conciliar(await listarPedidos(env), movimientos ?? []));
  }],
];

function enrutar(metodo: string, ruta: string): { fn: Manejador; params: Record<string, string> } | null {
  for (const [m, patron, fn] of rutas) {
    if (m !== metodo) continue;
    const a = patron.split('/');
    const b = ruta.split('/');
    if (a.length !== b.length) continue;
    const params: Record<string, string> = {};
    if (a.every((seg, i) => (seg.startsWith(':') ? ((params[seg.slice(1)] = decodeURIComponent(b[i]!)), true) : seg === b[i]))) return { fn, params };
  }
  return null;
}

/** Compara en tiempo constante para no filtrar el token por tiempos de respuesta. */
function tokenOk(req: Request, env: Env): boolean {
  const dado = (req.headers.get('authorization') ?? '').replace(/^Bearer\s+/i, '');
  const esperado = env.API_TOKEN ?? '';
  if (!esperado || dado.length !== esperado.length) return false;
  let dif = 0;
  for (let i = 0; i < dado.length; i += 1) dif |= dado.charCodeAt(i) ^ esperado.charCodeAt(i);
  return dif === 0;
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    if (req.method === 'GET' && (url.pathname === '/' || url.pathname === '/panel')) {
      return new Response(PANEL_HTML, { headers: { 'content-type': 'text/html; charset=utf-8' } });
    }
    if (!url.pathname.startsWith('/api/')) return error('No encontrado.', 404);
    if (url.pathname !== '/api/salud' && !tokenOk(req, env)) return error('Falta el token o no es válido.', 401);
    const r = enrutar(req.method, url.pathname);
    if (!r) return error('Ruta no encontrada.', 404);
    try {
      return await r.fn(req, env, r.params);
    } catch (e) {
      return error(`Error interno: ${(e as Error).message}`, 500);
    }
  },

  /** Cron diario: calcula las alertas y, si hay webhook, las manda. */
  async scheduled(_evento: ScheduledController, env: Env): Promise<void> {
    const alertas = alertasDelDia(await listarPedidos(env), new Date());
    if (!env.WEBHOOK_ALERTAS || !alertas.length) return;
    await fetch(env.WEBHOOK_ALERTAS, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ alertas }) });
  },
};
