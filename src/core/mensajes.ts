import { reglas as armarReglas, type ReglasShalom } from './config.js';
import { saldoPendiente } from './plazos.js';
import type { Agencia, Pedido } from './tipos.js';
import { normalizarCelular } from './validar.js';

/**
 * Plantillas de WhatsApp. Son texto plano con {variables}: cámbialas a tu gusto.
 * Cortas a propósito: en WhatsApp nadie lee párrafos.
 */
export const PLANTILLAS = {
  guia_creada: 'Hola {nombre}, tu pedido {codigo} ya salió por Shalom. N° de orden {numero}, código {codigo_guia}. Te aviso cuando llegue a {agencia}.',
  en_transito: 'Tu pedido {codigo} va en camino a {agencia}.',
  en_destino: 'Tu pedido {codigo} ya está en Shalom {agencia}. Para recogerlo lleva tu DNI y di la clave {clave}. Tienes {horas_gratis} h sin costo de almacén.',
  en_destino_con_saldo: 'Tu pedido {codigo} ya está en Shalom {agencia}. Falta el saldo de S/ {saldo}; apenas lo yapees te paso la clave para recogerlo.',
  recordatorio_almacen: 'Tu pedido {codigo} sigue en Shalom {agencia}. Recógelo hoy para que no te cobren almacén. Clave: {clave}.',
  entregado: 'Gracias por tu compra, {nombre}. Si algo no llegó bien, escríbeme por aquí.',
} as const;

export type TipoMensaje = keyof typeof PLANTILLAS;

export function rellenar(plantilla: string, valores: Record<string, string | number | undefined>): string {
  return plantilla.replace(/\{(\w+)\}/g, (_, k: string) => {
    const v = valores[k];
    return v === undefined || v === '' ? `{${k}}` : String(v);
  });
}

/** Elige el mensaje que corresponde al estado actual del pedido. */
export function mensajeParaEstado(pedido: Pedido): TipoMensaje | null {
  switch (pedido.estado) {
    case 'guia_creada':
      return 'guia_creada';
    case 'en_origen':
    case 'en_transito':
      return 'en_transito';
    case 'en_destino':
      return pedido.metodoCobro === 'adelanto_y_saldo' && saldoPendiente(pedido) > 0 ? 'en_destino_con_saldo' : 'en_destino';
    case 'entregado':
      return 'entregado';
    default:
      return null;
  }
}

export interface MensajeListo {
  tipo: TipoMensaje;
  texto: string;
  /** Enlace wa.me: la persona lo abre y toca Enviar. No usa API de pago ni envía nada solo. */
  enlace: string;
  /** Variables que quedaron sin valor; si hay alguna, no mandes el mensaje así. */
  faltan: string[];
}

export function armarMensaje(
  pedido: Pedido,
  tipo: TipoMensaje,
  agencia?: Agencia,
  r: ReglasShalom = armarReglas(),
  plantillas: Record<TipoMensaje, string> = PLANTILLAS,
): MensajeListo {
  const nombre = pedido.destinatario.nombre?.split(' ')[0];
  const texto = rellenar(plantillas[tipo], {
    nombre: nombre ?? 'hola',
    codigo: pedido.codigo,
    numero: pedido.guia?.numero,
    codigo_guia: pedido.guia?.codigo,
    agencia: agencia?.nombre ?? pedido.agenciaDestinoTexto,
    clave: pedido.clave,
    horas_gratis: r.horasGratisEnAgencia,
    saldo: saldoPendiente(pedido).toFixed(2),
  });
  const faltan = [...texto.matchAll(/\{(\w+)\}/g)].map((m) => m[1]!);
  const cel = normalizarCelular(pedido.destinatario.celular);
  return { tipo, texto, faltan, enlace: `https://wa.me/51${cel}?text=${encodeURIComponent(texto)}` };
}
