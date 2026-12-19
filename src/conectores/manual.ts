import type { EstadoEnvio, Guia } from '../core/tipos.js';
import type { Conector, ResultadoRastreo } from './tipos.js';

/**
 * Conector de respaldo: el estado lo dice una persona (que lo vio en la web,
 * en la app de Shalom o se lo dijo la agencia). Siempre funciona.
 * Útil también en pruebas.
 */
export class ConectorManual implements Conector {
  nombre = 'manual';
  private estados = new Map<string, EstadoEnvio>();

  fijar(numero: string, estado: EstadoEnvio): void {
    this.estados.set(numero, estado);
  }

  async rastrear(guia: Guia): Promise<ResultadoRastreo> {
    const estado = this.estados.get(guia.numero);
    const consultadoEn = new Date().toISOString();
    return estado
      ? { ok: true, estado, consultadoEn }
      : { ok: false, error: 'sin_respuesta', mensaje: 'Nadie registró el estado de esta guía todavía.', consultadoEn };
  }
}
