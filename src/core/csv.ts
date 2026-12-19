import type { Declaracion, MetodoCobro, Pedido, Problema, TipoDocumento, TipoPaquete } from './tipos.js';
import { normalizarCelular } from './validar.js';

/**
 * Lector de CSV sin dependencias. Soporta comillas, comas o punto y coma
 * (Excel en español exporta con ";") y saltos de línea dentro de comillas.
 */
export function leerCsv(texto: string): Record<string, string>[] {
  const limpio = texto.replace(/^\uFEFF/, '');
  const primera = limpio.split(/\r?\n/, 1)[0] ?? '';
  const sep = (primera.match(/;/g)?.length ?? 0) > (primera.match(/,/g)?.length ?? 0) ? ';' : ',';
  const filas: string[][] = [];
  let fila: string[] = [];
  let celda = '';
  let comillas = false;
  for (let i = 0; i < limpio.length; i += 1) {
    const c = limpio[i]!;
    if (comillas) {
      if (c === '"' && limpio[i + 1] === '"') { celda += '"'; i += 1; }
      else if (c === '"') comillas = false;
      else celda += c;
    } else if (c === '"') comillas = true;
    else if (c === sep) { fila.push(celda); celda = ''; }
    else if (c === '\n' || c === '\r') {
      if (c === '\r' && limpio[i + 1] === '\n') i += 1;
      fila.push(celda); filas.push(fila); fila = []; celda = '';
    } else celda += c;
  }
  if (celda !== '' || fila.length) { fila.push(celda); filas.push(fila); }
  const [encabezado, ...resto] = filas.filter((f) => f.some((x) => x.trim() !== ''));
  if (!encabezado) return [];
  const claves = encabezado.map((h) => h.trim());
  return resto.map((f) => Object.fromEntries(claves.map((k, i) => [k, (f[i] ?? '').trim()])));
}

const k = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]/g, '');

function tomar(fila: Record<string, string>, ...nombres: string[]): string {
  const buscados = nombres.map(k);
  for (const [clave, valor] of Object.entries(fila)) if (buscados.includes(k(clave))) return valor;
  return '';
}

const PAQUETES: TipoPaquete[] = ['SOBRE', 'PAQUETE XXS', 'PAQUETE XS', 'PAQUETE S', 'PAQUETE M', 'PAQUETE L', 'OTRO'];

/**
 * Convierte filas de una hoja de pedidos (Google Sheets, Excel, la exportación
 * de tu tienda) en pedidos. Los encabezados se reconocen sin importar tildes ni
 * mayúsculas. Columnas: codigo, documento, tipo_documento, nombre, celular,
 * agencia_id, agencia, paquete, declaracion, clave, total, adelanto, detalle.
 */
export function pedidosDesdeFilas(filas: Record<string, string>[], ahora = new Date()): { pedidos: Pedido[]; errores: (Problema & { fila: number })[] } {
  const pedidos: Pedido[] = [];
  const errores: (Problema & { fila: number })[] = [];
  filas.forEach((f, i) => {
    const numFila = i + 2; // +1 por el encabezado, +1 porque las hojas cuentan desde 1
    const codigo = tomar(f, 'codigo', 'pedido', 'cod');
    if (!codigo) { errores.push({ fila: numFila, campo: 'codigo', mensaje: 'Fila sin código de pedido: se omite.' }); return; }
    const total = numero(tomar(f, 'total', 'monto', 'precio'));
    const adelanto = numero(tomar(f, 'adelanto', 'pagado', 'abono'));
    const paqueteTxt = tomar(f, 'paquete', 'mercaderia', 'tamano').toUpperCase();
    const paquete = (PAQUETES.find((p) => p === paqueteTxt || p === `PAQUETE ${paqueteTxt}`) ?? 'OTRO') as TipoPaquete;
    const metodo = (tomar(f, 'metodo_cobro', 'cobro') || (adelanto > 0 && adelanto < total ? 'adelanto_y_saldo' : 'pagado')) as MetodoCobro;
    pedidos.push({
      id: codigo,
      codigo,
      destinatario: {
        tipoDocumento: ((tomar(f, 'tipo_documento', 'tipodoc') || 'DNI').toUpperCase() as TipoDocumento),
        documento: tomar(f, 'documento', 'dni', 'nrodoc'),
        nombre: tomar(f, 'nombre', 'cliente', 'destinatario') || undefined,
        celular: normalizarCelular(tomar(f, 'celular', 'telefono', 'cel', 'whatsapp')),
      },
      agenciaDestinoId: tomar(f, 'agencia_id', 'idagencia') || undefined,
      agenciaDestinoTexto: tomar(f, 'agencia', 'agencia_destino', 'destino') || undefined,
      paquete,
      declaracion: (tomar(f, 'declaracion') || 'Articulos de uso personal') as Declaracion,
      clave: tomar(f, 'clave') || undefined,
      total,
      metodoCobro: metodo,
      pagos: adelanto > 0 ? [{ monto: adelanto, fecha: ahora.toISOString(), medio: 'otro', referencia: 'adelanto importado' }] : [],
      estado: 'borrador',
      eventos: [{ estado: 'borrador', fecha: ahora.toISOString(), fuente: 'importado' }],
      creadoEn: ahora.toISOString(),
      detalle: tomar(f, 'detalle', 'productos') || undefined,
    });
  });
  return { pedidos, errores };
}

function numero(t: string): number {
  if (!t) return 0;
  // "1.234,50" (es-PE) o "1234.50"
  const n = /,\d{1,2}$/.test(t) ? t.replace(/\./g, '').replace(',', '.') : t.replace(/,/g, '');
  const v = Number(n.replace(/[^\d.-]/g, ''));
  return Number.isFinite(v) ? v : 0;
}
