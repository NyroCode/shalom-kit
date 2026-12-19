import type { Pedido, Problema, TipoDocumento } from './tipos.js';

/** Deja solo dígitos. "987 654 321" → "987654321", "+51987654321" → "51987654321". */
export function soloDigitos(texto: string): string {
  return (texto ?? '').replace(/\D/g, '');
}

/** Normaliza un celular peruano a 9 dígitos (quita +51, espacios y guiones). */
export function normalizarCelular(texto: string): string {
  const d = soloDigitos(texto);
  return d.length === 11 && d.startsWith('51') ? d.slice(2) : d;
}

export function celularValido(texto: string): boolean {
  return /^9\d{8}$/.test(normalizarCelular(texto));
}

export function documentoValido(tipo: TipoDocumento, documento: string): boolean {
  const d = (documento ?? '').trim();
  switch (tipo) {
    case 'DNI':
      return /^\d{8}$/.test(d);
    case 'RUC':
      return /^(10|15|17|20)\d{9}$/.test(d) && rucDigitoOk(d);
    case 'CE':
      return /^[A-Za-z0-9]{8,12}$/.test(d);
  }
}

/** Dígito verificador del RUC (módulo 11). */
function rucDigitoOk(ruc: string): boolean {
  const pesos = [5, 4, 3, 2, 7, 6, 5, 4, 3, 2];
  const suma = pesos.reduce((acc, p, i) => acc + p * Number(ruc[i]), 0);
  const dv = 11 - (suma % 11);
  const esperado = dv === 10 ? 0 : dv === 11 ? 1 : dv;
  return esperado === Number(ruc[10]);
}

/**
 * Shalom rechaza claves de 4 dígitos consecutivas ("1234", "4321").
 * También rechazamos las repetidas ("1111") porque son fáciles de adivinar.
 */
export function problemaClave(clave: string | undefined): string | null {
  if (!clave) return 'Falta la clave de recojo de 4 dígitos.';
  if (!/^\d{4}$/.test(clave)) return 'La clave debe tener exactamente 4 dígitos.';
  const n = clave.split('').map(Number);
  const asc = n.every((x, i) => i === 0 || x === (n[i - 1] ?? 0) + 1);
  const desc = n.every((x, i) => i === 0 || x === (n[i - 1] ?? 0) - 1);
  if (asc || desc) return 'Shalom no acepta claves consecutivas (como 1234 o 4321).';
  if (new Set(n).size === 1) return 'Evita claves repetidas como 1111: son fáciles de adivinar.';
  return null;
}

/** Propone una clave válida a partir del documento (últimos 4 dígitos) o al azar. */
export function sugerirClave(documento: string, azar: () => number = Math.random): string {
  const ult = soloDigitos(documento).slice(-4);
  if (ult.length === 4 && !problemaClave(ult)) return ult;
  for (let i = 0; i < 100; i += 1) {
    const c = String(Math.floor(azar() * 10000)).padStart(4, '0');
    if (!problemaClave(c)) return c;
  }
  return '2580';
}

export function validarNumeroGuia(numero: string, codigo: string): Problema[] {
  const p: Problema[] = [];
  if (!/^\d{8,12}$/.test(numero ?? '')) p.push({ campo: 'guia.numero', mensaje: 'El número de orden tiene de 8 a 12 dígitos.' });
  if (!/^[A-Za-z0-9]{4}$/.test(codigo ?? '')) p.push({ campo: 'guia.codigo', mensaje: 'El código del ticket tiene 4 caracteres.' });
  return p;
}

/**
 * Revisa que un pedido tenga lo que Shalom Pro exige antes de cargarlo.
 * Devuelve una lista vacía si está listo.
 */
export function validarPedido(pedido: Pedido): Problema[] {
  const p: Problema[] = [];
  const d = pedido.destinatario;
  if (!documentoValido(d.tipoDocumento, d.documento)) {
    p.push({ campo: 'destinatario.documento', mensaje: `${d.tipoDocumento} inválido: "${d.documento}".` });
  }
  if (d.tipoDocumento !== 'DNI' && !d.nombre?.trim()) {
    // Shalom solo autocompleta el nombre cuando reconoce un DNI en RENIEC.
    p.push({ campo: 'destinatario.nombre', mensaje: 'Con CE o RUC Shalom no autocompleta el nombre: escríbelo.' });
  }
  if (!celularValido(d.celular)) {
    p.push({ campo: 'destinatario.celular', mensaje: `Celular inválido: "${d.celular}" (deben ser 9 dígitos y empezar en 9).` });
  }
  if (!pedido.agenciaDestinoId) {
    p.push({ campo: 'agenciaDestinoId', mensaje: 'Falta elegir la agencia de destino.' });
  }
  const errClave = problemaClave(pedido.clave);
  if (errClave) p.push({ campo: 'clave', mensaje: errClave });
  if (!(pedido.total >= 0)) p.push({ campo: 'total', mensaje: 'El total debe ser un número mayor o igual a 0.' });
  if (pedido.guia) p.push(...validarNumeroGuia(pedido.guia.numero, pedido.guia.codigo));
  return p;
}
