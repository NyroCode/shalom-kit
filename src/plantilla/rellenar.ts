/**
 * Rellena la plantilla OFICIAL de carga masiva de Shalom Pro con tus pedidos.
 *
 * Por qué así: el formato oficial (13 columnas, listas de validación y fórmulas
 * que calculan medidas según MERCADERIA) lo controla Shalom y cambia. En vez de
 * inventar un Excel parecido, descargas la plantilla desde tu cuenta de Shalom Pro
 * (Registro masivo → Descargar formato) y este módulo la llena reconociendo los
 * encabezados. Si Shalom cambia un encabezado, se ajusta SINONIMOS y listo.
 *
 * Importante:
 * - La plantilla oficial trae una fila de EJEMPLO real. Se sobrescribe o se
 *   borra: si la subes tal cual, Shalom crea un envío de verdad.
 * - Shalom Pro acepta como máximo 50 envíos por archivo (ver config.ts).
 * - Este módulo NO sube nada a Shalom. El archivo lo subes tú y revisas el precio
 *   en la pantalla de revisión antes de pulsar "Registrar envíos".
 */
import ExcelJS from 'exceljs';
import type { Agencia, Pedido } from '../core/tipos.js';
import { normalizarCelular } from '../core/validar.js';

export type CampoPlantilla = 'documento' | 'tipo_documento' | 'nombre' | 'celular' | 'origen' | 'destino' | 'mercaderia' | 'clave' | 'declaracion' | 'cantidad' | 'referencia';

/** Encabezados conocidos por campo (sin tildes, en minúsculas, sin espacios). Ajusta aquí si Shalom cambia. */
export const SINONIMOS: Record<CampoPlantilla, string[]> = {
  documento: ['documento', 'nrodocumento', 'numerodocumento', 'dni', 'nrodoc', 'documentodestinatario'],
  tipo_documento: ['tipodocumento', 'tipodoc'],
  nombre: ['nombre', 'nombres', 'destinatario', 'nombredestinatario'],
  celular: ['celular', 'telefono', 'cel', 'celulardestinatario'],
  origen: ['origen', 'agenciaorigen', 'sedeorigen'],
  destino: ['destino', 'agenciadestino', 'sededestino'],
  mercaderia: ['mercaderia', 'tipopaquete', 'paquete', 'producto'],
  clave: ['clave', 'clavedeseguridad', 'claveseguridad'],
  declaracion: ['declaracion', 'declaracionjurada', 'contenido'],
  cantidad: ['cantidad', 'nrobultos', 'bultos'],
  referencia: ['referencia', 'serie', 'guia', 'observacion', 'nota'],
};

const REQUERIDOS: CampoPlantilla[] = ['documento', 'destino', 'mercaderia'];

const norm = (s: unknown) => String(s ?? '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]/g, '');

export interface Mapeo {
  filaEncabezado: number;
  columnas: Partial<Record<CampoPlantilla, number>>;
  /** Encabezados de la plantilla que no se reconocieron (se dejan como están). */
  sinReconocer: string[];
}

/** Encuentra la fila de encabezados y a qué columna va cada campo. */
export function mapearHoja(hoja: ExcelJS.Worksheet): Mapeo {
  for (let f = 1; f <= Math.min(10, hoja.rowCount); f += 1) {
    const fila = hoja.getRow(f);
    const textos: { col: number; texto: string }[] = [];
    fila.eachCell((celda, col) => { if (String(celda.value ?? '').trim()) textos.push({ col, texto: String(celda.value) }); });
    if (textos.length < 5) continue;
    const columnas: Mapeo['columnas'] = {};
    const sinReconocer: string[] = [];
    for (const { col, texto } of textos) {
      const campo = (Object.keys(SINONIMOS) as CampoPlantilla[]).find((c) => SINONIMOS[c].includes(norm(texto)) && columnas[c] === undefined);
      if (campo) columnas[campo] = col;
      else sinReconocer.push(texto);
    }
    return { filaEncabezado: f, columnas, sinReconocer };
  }
  throw new Error('No encontré la fila de encabezados en las primeras 10 filas. ¿Es la plantilla oficial de Shalom Pro?');
}

export interface OpcionesRelleno {
  /** Cómo escribir la agencia de origen (texto o id), igual que en la lista de la plantilla. */
  origen?: string;
  /** Catálogo para escribir el nombre de la agencia de destino en vez del id. */
  catalogo?: Agencia[];
  /** Usar el nombre de la agencia (por defecto) o su id. */
  destinoComo?: 'nombre' | 'id';
}

export interface ResultadoRelleno {
  filas: number;
  mapeo: Mapeo;
  advertencias: string[];
}

/**
 * Lee la plantilla oficial desde `plantilla` (bytes), la llena con `pedidos` y
 * devuelve los bytes del archivo nuevo. No toca el archivo original.
 */
export async function rellenarPlantilla(plantilla: ArrayBuffer | Buffer, pedidos: Pedido[], opciones: OpcionesRelleno = {}): Promise<{ archivo: Buffer; resultado: ResultadoRelleno }> {
  const libro = new ExcelJS.Workbook();
  await libro.xlsx.load(plantilla as ArrayBuffer);
  const hoja = libro.worksheets[0];
  if (!hoja) throw new Error('La plantilla no tiene hojas.');
  const mapeo = mapearHoja(hoja);
  const faltan = REQUERIDOS.filter((c) => mapeo.columnas[c] === undefined);
  if (faltan.length) {
    throw new Error(`La plantilla no tiene columnas para: ${faltan.join(', ')}. Encabezados no reconocidos: ${mapeo.sinReconocer.join(' | ')}. Agrega el encabezado a SINONIMOS en src/plantilla/rellenar.ts.`);
  }
  const advertencias: string[] = [];
  if (mapeo.columnas.origen !== undefined && !opciones.origen) advertencias.push('La plantilla pide agencia de origen y no pasaste --origen: esa columna queda vacía.');

  const primera = mapeo.filaEncabezado + 1;
  // Fórmulas de la fila de ejemplo (p. ej. medidas según MERCADERIA) para copiarlas a cada fila.
  const formulas = new Map<number, string>();
  hoja.getRow(primera).eachCell((celda, col) => {
    const v = celda.value as { formula?: string } | null;
    if (v && typeof v === 'object' && v.formula) formulas.set(col, v.formula);
  });
  const camposCol = new Set(Object.values(mapeo.columnas));

  // Borrar la fila de ejemplo y cualquier dato previo en las columnas que llenamos.
  for (let f = primera; f <= Math.max(hoja.rowCount, primera); f += 1) {
    for (const col of camposCol) hoja.getRow(f).getCell(col).value = null;
  }

  const porId = new Map((opciones.catalogo ?? []).map((a) => [a.id, a]));
  pedidos.forEach((p, i) => {
    const fila = hoja.getRow(primera + i);
    const poner = (campo: CampoPlantilla, valor: string | number | undefined) => {
      const col = mapeo.columnas[campo];
      if (col !== undefined && valor !== undefined) fila.getCell(col).value = valor;
    };
    const agencia = p.agenciaDestinoId ? porId.get(p.agenciaDestinoId) : undefined;
    if (opciones.destinoComo !== 'id' && p.agenciaDestinoId && !agencia) advertencias.push(`Pedido ${p.codigo}: la agencia ${p.agenciaDestinoId} no está en el catálogo; se escribe el id.`);
    poner('documento', p.destinatario.documento);
    poner('tipo_documento', p.destinatario.tipoDocumento);
    poner('nombre', p.destinatario.nombre);
    poner('celular', normalizarCelular(p.destinatario.celular));
    poner('origen', opciones.origen);
    poner('destino', opciones.destinoComo === 'id' ? p.agenciaDestinoId : agencia?.nombre ?? p.agenciaDestinoId);
    poner('mercaderia', p.paquete);
    poner('clave', p.clave);
    poner('declaracion', p.declaracion);
    poner('cantidad', 1);
    poner('referencia', p.codigo);
    for (const [col, f] of formulas) {
      if (!camposCol.has(col)) fila.getCell(col).value = { formula: f.replace(new RegExp(`([A-Z]+\\$?)${primera}(?!\\d)`, 'g'), `$1${primera + i}`) };
    }
    fila.commit();
  });

  const archivo = Buffer.from(await libro.xlsx.writeBuffer());
  return { archivo, resultado: { filas: pedidos.length, mapeo, advertencias } };
}
