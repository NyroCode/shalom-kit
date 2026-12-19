import type { EstadoEnvio, Guia } from '../core/tipos.js';

/**
 * Un conector sabe preguntarle a Shalom en qué va un envío.
 *
 * Shalom no tiene API oficial y cambia su web seguido (dominios, cifrado,
 * captcha, login). Por eso el resto del kit no depende de ningún conector:
 * si uno se rompe, el kit sigue funcionando con el conector manual.
 *
 * Reglas para cualquier conector nuevo (ver AGENTS.md):
 * - Solo lectura. Nunca crear guías ni pagar.
 * - Nunca resolver ni saltarse un captcha o un login de Shalom.
 * - Si no puede leer el estado, devolver `ok: false` con el motivo. Nunca inventar.
 * - No devolver nombre ni DNI de quien recogió salvo que se pida explícitamente.
 */
export interface ResultadoRastreo {
  ok: boolean;
  estado?: EstadoEnvio;
  /** Texto tal cual lo publica Shalom ("En destino", "Demora de envíos"...). */
  estadoShalom?: string;
  /** Fecha desde la que rige el estado, tal como la publica Shalom. */
  desde?: string;
  /** Aviso extra de Shalom fuera de las etapas normales. */
  aviso?: string;
  error?: 'no_encontrada' | 'sin_respuesta' | 'bloqueado' | 'uso';
  mensaje?: string;
  consultadoEn: string;
}

export interface Conector {
  nombre: string;
  rastrear(guia: Guia): Promise<ResultadoRastreo>;
}

/** Traduce las etapas públicas de Shalom a los estados del kit. */
export function estadoDesdeShalom(texto: string | undefined): EstadoEnvio | undefined {
  const t = (texto ?? '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().trim();
  if (t === 'en origen') return 'en_origen';
  if (t === 'en transito') return 'en_transito';
  if (t === 'en destino') return 'en_destino';
  if (t === 'entregado') return 'entregado';
  return undefined; // avisos como "Demora de envíos": no cambian el estado
}
