import type { Agencia } from './tipos.js';

/** Minúsculas, sin tildes, sin signos y sin palabras de relleno. */
export function normalizarTexto(texto: string): string {
  return (texto ?? '')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9ñ ]/g, ' ')
    .replace(/\b(shalom|agencia|agencias|sede|de|del|la|el|en|av|avenida|jr|calle|por|favor)\b/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

function tokens(texto: string): string[] {
  return normalizarTexto(texto).split(' ').filter(Boolean);
}

export interface Coincidencia {
  agencia: Agencia;
  /** 0 a 1: qué tanto se parece el texto a la agencia. */
  puntaje: number;
}

/**
 * Busca agencias por lo que escribió el cliente ("shalom cerro colorado aqp").
 * Devuelve las mejores primero. Nunca elige sola: si hay empate, la tienda decide.
 */
export function buscarAgencias(catalogo: Agencia[], texto: string, max = 5): Coincidencia[] {
  const buscados = tokens(texto);
  if (buscados.length === 0) return [];
  const resultados: Coincidencia[] = [];
  for (const agencia of catalogo) {
    if (agencia.recibe === false) continue;
    const nombre = new Set(tokens(agencia.nombre));
    const lugar = new Set([...tokens(agencia.distrito), ...tokens(agencia.provincia), ...tokens(agencia.departamento)]);
    const direccion = new Set(tokens(agencia.direccion ?? ''));
    let puntos = 0;
    for (const t of buscados) {
      if (nombre.has(t)) puntos += 1;
      else if (lugar.has(t)) puntos += 0.8;
      else if (direccion.has(t)) puntos += 0.5;
      else if ([...nombre, ...lugar].some((x) => x.length > 3 && t.length > 3 && (x.startsWith(t) || t.startsWith(x)))) puntos += 0.4;
    }
    const puntaje = puntos / buscados.length;
    if (puntaje > 0) resultados.push({ agencia, puntaje: Math.round(puntaje * 100) / 100 });
  }
  return resultados.sort((a, b) => b.puntaje - a.puntaje || a.agencia.nombre.localeCompare(b.agencia.nombre)).slice(0, max);
}

/** Distancia en km entre dos puntos (fórmula de haversine). */
export function distanciaKm(lat1: number, lng1: number, lat2: number, lng2: number): number {
  const rad = (g: number) => (g * Math.PI) / 180;
  const dLat = rad(lat2 - lat1);
  const dLng = rad(lng2 - lng1);
  const a = Math.sin(dLat / 2) ** 2 + Math.cos(rad(lat1)) * Math.cos(rad(lat2)) * Math.sin(dLng / 2) ** 2;
  return 6371 * 2 * Math.asin(Math.sqrt(a));
}

export interface Cercana {
  agencia: Agencia;
  km: number;
}

/** Agencias que reciben envíos, ordenadas de la más cercana a la más lejana. */
export function agenciasCercanas(catalogo: Agencia[], lat: number, lng: number, max = 3): Cercana[] {
  return catalogo
    .filter((a) => a.recibe !== false && typeof a.lat === 'number' && typeof a.lng === 'number')
    .map((agencia) => ({ agencia, km: Math.round(distanciaKm(lat, lng, agencia.lat!, agencia.lng!) * 10) / 10 }))
    .sort((a, b) => a.km - b.km)
    .slice(0, max);
}

/**
 * Lee un catálogo desde filas sueltas (CSV o JSON exportado). Acepta encabezados
 * con o sin tildes y en mayúsculas. Descarta filas sin id o sin nombre.
 */
export function catalogoDesdeFilas(filas: Record<string, unknown>[]): Agencia[] {
  const campo = (fila: Record<string, unknown>, ...nombres: string[]) => {
    for (const [k, v] of Object.entries(fila)) {
      if (nombres.includes(normalizarClave(k)) && v !== undefined && v !== null && String(v).trim() !== '') return String(v).trim();
    }
    return undefined;
  };
  const agencias: Agencia[] = [];
  for (const f of filas) {
    const id = campo(f, 'id', 'ter_id', 'codigo');
    const nombre = campo(f, 'nombre', 'agencia', 'name');
    if (!id || !nombre) continue;
    const lat = Number(campo(f, 'lat', 'latitud'));
    const lng = Number(campo(f, 'lng', 'lon', 'longitud'));
    const recibe = campo(f, 'recibe', 'recibe_envios');
    agencias.push({
      id,
      nombre,
      departamento: campo(f, 'departamento') ?? '',
      provincia: campo(f, 'provincia') ?? '',
      distrito: campo(f, 'distrito') ?? '',
      direccion: campo(f, 'direccion'),
      lat: Number.isFinite(lat) ? lat : undefined,
      lng: Number.isFinite(lng) ? lng : undefined,
      recibe: recibe === undefined ? undefined : !/^(no|false|0)$/i.test(recibe),
    });
  }
  return agencias;
}

function normalizarClave(k: string): string {
  return k.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().trim().replace(/\s+/g, '_');
}
