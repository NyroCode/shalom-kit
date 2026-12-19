import { reglas as armarReglas, type ReglasShalom } from './config.js';
import type { EstadoEnvio, Evento, Pedido } from './tipos.js';

const HORA = 3_600_000;
const DIA = 24 * HORA;

/** Transiciones permitidas. Cualquier otra se rechaza para no ensuciar el historial. */
const SIGUIENTES: Record<EstadoEnvio, EstadoEnvio[]> = {
  borrador: ['listo', 'anulado'],
  listo: ['borrador', 'guia_creada', 'anulado'],
  guia_creada: ['en_origen', 'en_transito', 'en_destino', 'entregado', 'anulado'],
  en_origen: ['en_transito', 'en_destino', 'entregado', 'retorno'],
  en_transito: ['en_destino', 'entregado', 'retorno'],
  en_destino: ['entregado', 'retorno'],
  entregado: ['retorno'], // un "entregado" puede resultar ser un retorno (ver sospechaRetorno)
  retorno: [],
  anulado: [],
};

export function puedePasar(de: EstadoEnvio, a: EstadoEnvio): boolean {
  return de === a || SIGUIENTES[de].includes(a);
}

/**
 * Registra un nuevo estado. Devuelve un pedido nuevo (no muta el original).
 * Si el estado es el mismo que el actual, no agrega un evento duplicado.
 */
export function registrarEstado(pedido: Pedido, evento: Evento): Pedido {
  if (!puedePasar(pedido.estado, evento.estado)) {
    throw new Error(`No se puede pasar de "${pedido.estado}" a "${evento.estado}" (pedido ${pedido.codigo}).`);
  }
  if (pedido.estado === evento.estado) return pedido;
  return { ...pedido, estado: evento.estado, eventos: [...pedido.eventos, evento] };
}

function fechaDe(pedido: Pedido, estado: EstadoEnvio): Date | null {
  const ev = [...pedido.eventos].reverse().find((e) => e.estado === estado);
  return ev ? new Date(ev.fecha) : null;
}

export type TipoAlerta =
  | 'dejar_en_agencia' // guía creada y el paquete aún no entra a Shalom
  | 'avisar_llegada' // llegó a destino: mandar clave y plazo
  | 'vence_almacen_gratis' // se acaban las horas gratis
  | 'cobra_almacen' // ya corre el cobro de almacén
  | 'riesgo_abandono' // cerca de los días de abandono
  | 'sospecha_retorno' // "Entregado" después de muchos días en destino
  | 'saldo_pendiente'; // llegó y aún no paga el saldo

export interface Alerta {
  tipo: TipoAlerta;
  pedidoId: string;
  codigo: string;
  /** Qué hacer, en una frase. */
  mensaje: string;
  urgencia: 'alta' | 'media' | 'baja';
}

export function saldoPendiente(pedido: Pedido): number {
  const pagado = pedido.pagos.reduce((s, p) => s + p.monto, 0);
  return Math.max(0, Math.round((pedido.total - pagado) * 100) / 100);
}

/**
 * Calcula qué hay que hacer hoy con un pedido. Es pura: misma entrada, misma salida.
 * `ahora` se pasa como parámetro para poder probarla.
 */
export function alertasDe(pedido: Pedido, ahora: Date, r: ReglasShalom = armarReglas()): Alerta[] {
  const out: Alerta[] = [];
  const base = { pedidoId: pedido.id, codigo: pedido.codigo };

  if (pedido.estado === 'guia_creada') {
    const creada = fechaDe(pedido, 'guia_creada');
    if (creada) {
      const horas = (ahora.getTime() - creada.getTime()) / HORA;
      if (horas >= r.horasParaDejarEnAgencia * 0.75) {
        out.push({ ...base, tipo: 'dejar_en_agencia', urgencia: horas >= r.horasParaDejarEnAgencia ? 'alta' : 'media',
          mensaje: `Lleva ${Math.floor(horas)} h con guía creada: déjalo en la agencia (Shalom da ${r.horasParaDejarEnAgencia} h).` });
      }
    }
  }

  if (pedido.estado === 'en_destino') {
    const llego = fechaDe(pedido, 'en_destino');
    if (llego) {
      const horas = (ahora.getTime() - llego.getTime()) / HORA;
      const dias = horas / 24;
      const avisado = pedido.eventos.some((e) => e.fuente === 'sistema' && e.detalle === 'aviso_llegada_enviado');
      if (!avisado) out.push({ ...base, tipo: 'avisar_llegada', urgencia: 'alta', mensaje: 'Llegó a la agencia: avisa al cliente con su clave y el plazo de recojo.' });
      if (horas >= r.horasGratisEnAgencia) {
        out.push({ ...base, tipo: 'cobra_almacen', urgencia: 'alta', mensaje: `Lleva ${Math.floor(dias)} días en agencia: ya puede correr el cobro de almacén. Llama al cliente.` });
      } else if (horas >= r.horasGratisEnAgencia - 12) {
        out.push({ ...base, tipo: 'vence_almacen_gratis', urgencia: 'media', mensaje: `Quedan ${Math.ceil(r.horasGratisEnAgencia - horas)} h de almacén gratis. Recuérdale al cliente.` });
      }
      if (dias >= r.diasAbandono - 7) {
        out.push({ ...base, tipo: 'riesgo_abandono', urgencia: 'alta', mensaje: `Lleva ${Math.floor(dias)} días: a los ${r.diasAbandono} Shalom puede darlo por abandonado. Decide si lo recoges.` });
      }
      if (pedido.metodoCobro === 'adelanto_y_saldo' && saldoPendiente(pedido) > 0) {
        out.push({ ...base, tipo: 'saldo_pendiente', urgencia: 'media', mensaje: `Falta cobrar S/ ${saldoPendiente(pedido).toFixed(2)} antes de pasar la clave.` });
      }
    }
  }

  const sospecha = sospechaRetorno(pedido, r);
  if (sospecha) out.push({ ...base, tipo: 'sospecha_retorno', urgencia: 'media', mensaje: sospecha });

  return out;
}

/**
 * Shalom a veces cierra los retornos como "Entregado". Si un paquete pasó
 * muchos días en destino antes de "entregarse", lo marcamos para revisar a mano.
 * Devuelve el motivo, o null si no hay sospecha.
 */
export function sospechaRetorno(pedido: Pedido, r: ReglasShalom = armarReglas()): string | null {
  if (pedido.estado !== 'entregado') return null;
  if (pedido.eventos.some((e) => e.fuente === 'manual' && e.detalle === 'recojo_confirmado')) return null;
  const llego = fechaDe(pedido, 'en_destino');
  const entregado = fechaDe(pedido, 'entregado');
  if (!llego || !entregado) return null;
  const dias = (entregado.getTime() - llego.getTime()) / DIA;
  if (dias < r.diasSospechaRetorno) return null;
  return `Figura entregado tras ${Math.floor(dias)} días en agencia: puede ser un retorno. Confirma con el cliente o con la agencia.`;
}

/** Todas las alertas de una lista, las urgentes primero. */
export function alertasDelDia(pedidos: Pedido[], ahora: Date, r: ReglasShalom = armarReglas()): Alerta[] {
  const orden = { alta: 0, media: 1, baja: 2 } as const;
  return pedidos.flatMap((p) => alertasDe(p, ahora, r)).sort((a, b) => orden[a.urgencia] - orden[b.urgencia]);
}
