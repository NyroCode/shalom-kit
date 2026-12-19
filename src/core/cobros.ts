import { saldoPendiente } from './plazos.js';
import type { Pedido } from './tipos.js';

/** Un movimiento recibido (por ejemplo, exportado de Yape o del banco). */
export interface Movimiento {
  id: string;
  monto: number;
  fecha: string;
  /** Nombre que muestra Yape/Plin o el banco. */
  de?: string;
  /** Mensaje o glosa; si el cliente puso el código del pedido, se usa. */
  nota?: string;
}

export interface Cruce {
  movimientoId: string;
  pedidoId: string;
  codigo: string;
  monto: number;
  /** Por qué se cruzó: así la persona puede revisarlo. */
  motivo: 'codigo_en_nota' | 'monto_unico';
}

export interface ResultadoConciliacion {
  cruzados: Cruce[];
  /** Movimientos que calzan con más de un pedido: los revisa una persona. */
  dudosos: { movimientoId: string; codigos: string[] }[];
  sinPedido: string[];
  pedidosSinPago: string[];
}

/**
 * Cruza pagos recibidos con pedidos que tienen saldo. Primero por código en la
 * nota; después por monto exacto solo si hay un único pedido con ese saldo.
 * Nunca adivina: lo ambiguo va a `dudosos`.
 */
export function conciliar(pedidos: Pedido[], movimientos: Movimiento[]): ResultadoConciliacion {
  // Solo pedidos que esperan un pago de la tienda: los marcados como 'pagado' o con Cobro Seguro no se cruzan.
  const conSaldo = pedidos.filter((p) => p.estado !== 'anulado' && (p.metodoCobro === 'adelanto_y_saldo' || p.metodoCobro === 'contraentrega_tienda') && saldoPendiente(p) > 0);
  const usados = new Set<string>();
  const cruzados: Cruce[] = [];
  const dudosos: ResultadoConciliacion['dudosos'] = [];
  const sinPedido: string[] = [];

  for (const m of movimientos) {
    const nota = (m.nota ?? '').toUpperCase();
    const porCodigo = conSaldo.filter((p) => !usados.has(p.id) && new RegExp(`\\b${escapar(p.codigo.toUpperCase())}\\b`).test(nota));
    if (porCodigo.length === 1) {
      const p = porCodigo[0]!;
      usados.add(p.id);
      cruzados.push({ movimientoId: m.id, pedidoId: p.id, codigo: p.codigo, monto: m.monto, motivo: 'codigo_en_nota' });
      continue;
    }
    const porMonto = conSaldo.filter((p) => !usados.has(p.id) && Math.abs(saldoPendiente(p) - m.monto) < 0.005);
    if (porMonto.length === 1) {
      const p = porMonto[0]!;
      usados.add(p.id);
      cruzados.push({ movimientoId: m.id, pedidoId: p.id, codigo: p.codigo, monto: m.monto, motivo: 'monto_unico' });
    } else if (porMonto.length > 1 || porCodigo.length > 1) {
      dudosos.push({ movimientoId: m.id, codigos: [...new Set([...porCodigo, ...porMonto].map((p) => p.codigo))] });
    } else {
      sinPedido.push(m.id);
    }
  }
  const pedidosSinPago = conSaldo.filter((p) => !usados.has(p.id)).map((p) => p.codigo);
  return { cruzados, dudosos, sinPedido, pedidosSinPago };
}

function escapar(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}
