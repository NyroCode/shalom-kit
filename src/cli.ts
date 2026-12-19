#!/usr/bin/env node
/**
 * CLI de shalom-kit. Cada comando es una función corta que usa el núcleo.
 * Para agregar uno: escribe la función, regístrala en COMANDOS y agrega una
 * línea en AYUDA y en el README.
 */
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import {
  agenciasCercanas, armarLote, armarMensaje, buscarAgencias, catalogoDesdeFilas, conciliar, leerCsv,
  mensajeParaEstado, PLANTILLAS, pedidosDesdeFilas, sugerirClave, validarPedido,
  type Agencia, type Movimiento, type TipoMensaje,
} from './core/index.js';

const AYUDA = `shalom-kit — herramientas para tiendas que envían por Shalom

Uso: shalom-kit <comando> [opciones]

  validar <pedidos.csv> [--agencias a.json]       Revisa pedidos y sugiere agencia si falta
  lote <pedidos.csv> --plantilla oficial.xlsx --agencias a.json [--origen "..."] [--salida dir]
                                                   Arma los Excel de carga masiva (máx. 50 por archivo)
  agencia <texto...> [--agencias a.json]          Busca la agencia por lo que escribió el cliente
  agencia --cerca <lat,lng> [--agencias a.json]   Agencias más cercanas a un punto
  mensaje <pedidos.csv> <codigo> [tipo]           Texto y enlace de WhatsApp para un pedido
  conciliar <pedidos.csv> <movimientos.csv>       Cruza yapeos/transferencias con saldos
  rastrear <numero> <codigo>                      Estado en la web pública de Shalom (necesita Playwright)
  clave <documento>                               Sugiere una clave de recojo válida

Por defecto el catálogo de agencias es datos/agencias.json (ver docs/agencias.md).`;

type Args = { pos: string[]; op: Record<string, string> };

function parsear(argv: string[]): Args {
  const pos: string[] = [];
  const op: Record<string, string> = {};
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i]!;
    if (a.startsWith('--')) {
      const sig = argv[i + 1];
      if (sig !== undefined && !sig.startsWith('--')) { op[a.slice(2)] = sig; i += 1; } else op[a.slice(2)] = 'true';
    } else pos.push(a);
  }
  return { pos, op };
}

async function cargarAgencias(ruta = 'datos/agencias.json'): Promise<Agencia[]> {
  try {
    const texto = await readFile(ruta, 'utf8');
    const filas = ruta.endsWith('.csv') ? leerCsv(texto) : JSON.parse(texto);
    return catalogoDesdeFilas(filas);
  } catch {
    throw new Error(`No pude leer el catálogo de agencias en "${ruta}". Usa --agencias o mira docs/agencias.md.`);
  }
}

async function cargarPedidos(ruta: string) {
  const { pedidos, errores } = pedidosDesdeFilas(leerCsv(await readFile(ruta, 'utf8')));
  for (const e of errores) console.error(`fila ${e.fila}: ${e.mensaje}`);
  return pedidos;
}

const COMANDOS: Record<string, (a: Args) => Promise<void>> = {
  async validar({ pos, op }) {
    const pedidos = await cargarPedidos(pos[0] ?? fallar('Falta el archivo de pedidos.'));
    const catalogo = op.agencias || pedidos.some((p) => !p.agenciaDestinoId) ? await cargarAgencias(op.agencias).catch(() => []) : [];
    let conProblemas = 0;
    for (const p of pedidos) {
      const problemas = validarPedido(p);
      if (!problemas.length) { console.log(`✓ ${p.codigo}`); continue; }
      conProblemas += 1;
      console.log(`✗ ${p.codigo}`);
      for (const pr of problemas) console.log(`    - ${pr.mensaje}`);
      if (!p.agenciaDestinoId && p.agenciaDestinoTexto && catalogo.length) {
        const opciones = buscarAgencias(catalogo, p.agenciaDestinoTexto, 3);
        if (opciones.length) console.log(`    agencia sugerida para "${p.agenciaDestinoTexto}": ${opciones.map((o) => `${o.agencia.nombre} [${o.agencia.id}]`).join(' · ')}`);
      }
      if (problemas.some((x) => x.campo === 'clave')) console.log(`    clave sugerida: ${sugerirClave(p.destinatario.documento)}`);
    }
    console.log(`\n${pedidos.length - conProblemas} listos, ${conProblemas} con problemas.`);
    if (conProblemas) process.exitCode = 1;
  },

  async lote({ pos, op }) {
    const { rellenarPlantilla } = await import('./plantilla/rellenar.js');
    const pedidos = await cargarPedidos(pos[0] ?? fallar('Falta el archivo de pedidos.'));
    const plantilla = await readFile(op.plantilla ?? fallar('Falta --plantilla (descárgala de tu Shalom Pro: Registro masivo).'));
    const catalogo = await cargarAgencias(op.agencias);
    const lote = armarLote(pedidos);
    const salida = op.salida ?? 'salida';
    await mkdir(salida, { recursive: true });
    for (const [i, archivo] of lote.archivos.entries()) {
      if (!archivo.length) continue;
      const { archivo: bytes, resultado } = await rellenarPlantilla(plantilla, archivo, { catalogo, origen: op.origen });
      const ruta = join(salida, `carga-masiva-${i + 1}.xlsx`);
      await writeFile(ruta, bytes);
      console.log(`${ruta}: ${resultado.filas} envíos (${archivo.map((p) => p.codigo).join(', ')})`);
      for (const a of resultado.advertencias) console.log(`  ! ${a}`);
    }
    for (const a of lote.apartados) console.log(`apartado ${a.pedido.codigo}: ${a.problemas.map((x) => x.mensaje).join(' ')}`);
    for (const d of lote.duplicados) console.log(`revisar ${d.codigos.join(' y ')}: ${d.motivo}`);
    console.log('\nSube cada archivo en Shalom Pro y revisa el precio en la pantalla de revisión antes de "Registrar envíos".');
  },

  async agencia({ pos, op }) {
    const catalogo = await cargarAgencias(op.agencias);
    if (op.cerca) {
      const [lat, lng] = op.cerca.split(',').map(Number);
      if (!Number.isFinite(lat) || !Number.isFinite(lng)) fallar('Usa --cerca lat,lng, por ejemplo --cerca -16.39,-71.53');
      for (const c of agenciasCercanas(catalogo, lat!, lng!, 5)) console.log(`${c.km} km  ${c.agencia.nombre} [${c.agencia.id}]`);
      return;
    }
    const res = buscarAgencias(catalogo, pos.join(' '));
    if (!res.length) console.log('Ninguna agencia coincide. Prueba con el distrito o la provincia.');
    for (const r of res) console.log(`${r.puntaje.toFixed(2)}  ${r.agencia.nombre} — ${r.agencia.distrito}, ${r.agencia.provincia} [${r.agencia.id}]`);
  },

  async mensaje({ pos, op }) {
    const pedidos = await cargarPedidos(pos[0] ?? fallar('Falta el archivo de pedidos.'));
    const p = pedidos.find((x) => x.codigo === pos[1]) ?? fallar(`No encontré el pedido ${pos[1]}.`);
    const tipo = (pos[2] ?? mensajeParaEstado(p) ?? 'en_destino') as TipoMensaje;
    if (!(tipo in PLANTILLAS)) fallar(`Tipo desconocido. Usa uno de: ${Object.keys(PLANTILLAS).join(', ')}`);
    const catalogo = await cargarAgencias(op.agencias).catch(() => []);
    const m = armarMensaje(p, tipo, catalogo.find((a) => a.id === p.agenciaDestinoId));
    console.log(m.texto);
    if (m.faltan.length) console.log(`\n! Faltan datos: ${m.faltan.join(', ')}. No lo mandes así.`);
    console.log(`\n${m.enlace}`);
  },

  async conciliar({ pos }) {
    const pedidos = await cargarPedidos(pos[0] ?? fallar('Falta el archivo de pedidos.'));
    const movs: Movimiento[] = leerCsv(await readFile(pos[1] ?? fallar('Falta el archivo de movimientos.'), 'utf8'))
      .map((f, i) => ({ id: f.id || `M${i + 1}`, monto: Number(String(f.monto).replace(',', '.')), fecha: f.fecha ?? '', de: f.de, nota: f.nota }));
    const r = conciliar(pedidos, movs);
    for (const c of r.cruzados) console.log(`✓ ${c.movimientoId} → ${c.codigo} (S/ ${c.monto.toFixed(2)}, ${c.motivo === 'codigo_en_nota' ? 'código en la nota' : 'único saldo con ese monto'})`);
    for (const d of r.dudosos) console.log(`? ${d.movimientoId} puede ser de: ${d.codigos.join(', ')}`);
    for (const m of r.sinPedido) console.log(`· ${m} no calza con ningún saldo`);
    if (r.pedidosSinPago.length) console.log(`Siguen con saldo: ${r.pedidosSinPago.join(', ')}`);
  },

  async rastrear({ pos, op }) {
    const { ConectorRastreoPublico } = await import('./conectores/rastreo-publico.js');
    const r = await new ConectorRastreoPublico({ conVentana: op['con-ventana'] === 'true' }).rastrear({ numero: pos[0] ?? '', codigo: pos[1] ?? '' });
    console.log(JSON.stringify(r, null, 2));
    if (!r.ok) process.exitCode = r.error === 'no_encontrada' ? 3 : r.error === 'uso' ? 2 : 4;
  },

  async clave({ pos }) {
    console.log(sugerirClave(pos[0] ?? ''));
  },
};

function fallar(mensaje: string): never {
  throw new Error(mensaje);
}

const [comando, ...resto] = process.argv.slice(2);
const fn = comando ? COMANDOS[comando] : undefined;
if (!fn) {
  console.log(AYUDA);
  process.exitCode = comando && comando !== 'ayuda' ? 2 : 0;
} else {
  fn(parsear(resto)).catch((e: Error) => { console.error(`Error: ${e.message}`); process.exitCode = 2; });
}
