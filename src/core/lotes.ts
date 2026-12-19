import { reglas as armarReglas, type ReglasShalom } from './config.js';
import type { Pedido, Problema } from './tipos.js';
import { validarPedido } from './validar.js';

export interface PedidoApartado {
  pedido: Pedido;
  problemas: Problema[];
}

export interface PosibleDuplicado {
  /** Códigos de los pedidos que se parecen. */
  codigos: string[];
  motivo: string;
}

export interface Lote {
  /** Archivos de carga masiva, cada uno con como máximo `maxEnviosPorArchivo` pedidos. */
  archivos: Pedido[][];
  /** Pedidos que no entran porque les falta algo. Nunca se descartan en silencio. */
  apartados: PedidoApartado[];
  /** Pedidos que se parecen demasiado. No se quitan: la tienda decide. */
  duplicados: PosibleDuplicado[];
}

function claveDuplicado(p: Pedido): string {
  return [p.destinatario.documento, p.agenciaDestinoId ?? '', (p.detalle ?? '').toLowerCase().trim(), p.total.toFixed(2)].join('|');
}

/**
 * Prepara la tanda del día: valida, aparta lo incompleto, señala posibles
 * duplicados y parte en archivos que respeten los límites de Shalom Pro.
 */
export function armarLote(pedidos: Pedido[], r: ReglasShalom = armarReglas()): Lote {
  const apartados: PedidoApartado[] = [];
  const validos: Pedido[] = [];
  for (const pedido of pedidos) {
    if (pedido.estado === 'anulado' || pedido.guia) continue; // ya tiene guía o se anuló: no va en la carga
    const problemas = validarPedido(pedido);
    if (problemas.length) apartados.push({ pedido, problemas });
    else validos.push(pedido);
  }

  // Duplicados exactos y mismo destinatario con distinto contenido.
  const duplicados: PosibleDuplicado[] = [];
  const porClave = new Map<string, Pedido[]>();
  const porDoc = new Map<string, Pedido[]>();
  for (const p of validos) {
    const k = claveDuplicado(p);
    porClave.set(k, [...(porClave.get(k) ?? []), p]);
    const d = `${p.destinatario.documento}|${p.agenciaDestinoId}`;
    porDoc.set(d, [...(porDoc.get(d) ?? []), p]);
  }
  for (const grupo of porClave.values()) {
    if (grupo.length > 1) duplicados.push({ codigos: grupo.map((p) => p.codigo), motivo: 'Mismo documento, agencia, detalle y total: ¿se cargó dos veces?' });
  }
  for (const grupo of porDoc.values()) {
    const distintos = new Set(grupo.map(claveDuplicado));
    if (grupo.length > 1 && distintos.size > 1) duplicados.push({ codigos: grupo.map((p) => p.codigo), motivo: 'Mismo destinatario y agencia con contenido distinto: ¿van juntos en un paquete?' });
  }

  // Límite por destinatario: los que exceden pasan al siguiente archivo.
  const archivos: Pedido[][] = [];
  const pendientes = [...validos];
  while (pendientes.length) {
    const archivo: Pedido[] = [];
    const cuenta = new Map<string, number>();
    for (let i = 0; i < pendientes.length && archivo.length < r.maxEnviosPorArchivo; ) {
      const p = pendientes[i]!;
      const doc = p.destinatario.documento;
      const n = cuenta.get(doc) ?? 0;
      if (n < r.maxEncomiendasPorDestinatario) {
        archivo.push(p);
        cuenta.set(doc, n + 1);
        pendientes.splice(i, 1);
      } else {
        i += 1;
      }
    }
    archivos.push(archivo);
  }

  return { archivos, apartados, duplicados };
}
