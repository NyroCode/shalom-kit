import { describe, expect, it } from 'vitest';
import { alertasDe, alertasDelDia, registrarEstado, saldoPendiente, sospechaRetorno } from '../src/core/index.js';
import { pedido } from './ayuda.js';

const enDestinoDesde = (iso: string, cambios = {}) =>
  pedido({ estado: 'en_destino', eventos: [{ estado: 'en_destino', fecha: iso, fuente: 'rastreo_publico' }], ...cambios });

describe('plazos', () => {
  it('rechaza transiciones imposibles', () => {
    expect(() => registrarEstado(pedido({ estado: 'listo' }), { estado: 'entregado', fecha: 'x', fuente: 'manual' })).toThrow(/No se puede pasar/);
  });

  it('no duplica eventos del mismo estado', () => {
    const p = pedido({ estado: 'en_transito' });
    expect(registrarEstado(p, { estado: 'en_transito', fecha: 'x', fuente: 'manual' })).toBe(p);
  });

  it('pide avisar al llegar y avisa antes de que acabe el almacén gratis', () => {
    const tipos = alertasDe(enDestinoDesde('2026-12-01T08:00:00Z'), new Date('2026-12-02T22:00:00Z')).map((a) => a.tipo);
    expect(tipos).toEqual(['avisar_llegada', 'vence_almacen_gratis']);
  });

  it('marca cobro de almacén pasadas las 48 h y riesgo de abandono', () => {
    const tipos = alertasDe(enDestinoDesde('2026-12-01T08:00:00Z'), new Date('2026-12-25T08:00:00Z')).map((a) => a.tipo);
    expect(tipos).toEqual(expect.arrayContaining(['cobra_almacen', 'riesgo_abandono']));
  });

  it('no repite el aviso de llegada si ya se mandó', () => {
    const p = enDestinoDesde('2026-12-01T08:00:00Z');
    p.eventos.push({ estado: 'en_destino', fecha: '2026-12-01T09:00:00Z', fuente: 'sistema', detalle: 'aviso_llegada_enviado' });
    expect(alertasDe(p, new Date('2026-12-01T10:00:00Z'))).toEqual([]);
  });

  it('recuerda el saldo pendiente', () => {
    const p = enDestinoDesde('2026-12-01T08:00:00Z', { metodoCobro: 'adelanto_y_saldo', total: 90, pagos: [{ monto: 30, fecha: 'x', medio: 'yape' }] });
    expect(saldoPendiente(p)).toBe(60);
    expect(alertasDe(p, new Date('2026-12-01T09:00:00Z')).map((a) => a.tipo)).toContain('saldo_pendiente');
  });

  it('avisa si la guía lleva casi 24 h sin dejarse en agencia', () => {
    const p = pedido({ estado: 'guia_creada', eventos: [{ estado: 'guia_creada', fecha: '2026-12-01T08:00:00Z', fuente: 'manual' }] });
    expect(alertasDe(p, new Date('2026-12-02T09:00:00Z'))[0]).toMatchObject({ tipo: 'dejar_en_agencia', urgencia: 'alta' });
  });

  it('sospecha retorno si se "entregó" tras muchos días en agencia', () => {
    const p = pedido({ estado: 'entregado', eventos: [
      { estado: 'en_destino', fecha: '2026-11-01T08:00:00Z', fuente: 'rastreo_publico' },
      { estado: 'entregado', fecha: '2026-11-25T08:00:00Z', fuente: 'rastreo_publico' },
    ] });
    expect(sospechaRetorno(p)).toMatch(/24 días/);
    p.eventos.push({ estado: 'entregado', fecha: '2026-11-26T08:00:00Z', fuente: 'manual', detalle: 'recojo_confirmado' });
    expect(sospechaRetorno(p)).toBeNull();
  });

  it('ordena las alertas por urgencia', () => {
    const a = alertasDelDia([enDestinoDesde('2026-12-01T08:00:00Z'), enDestinoDesde('2026-12-01T08:00:00Z', { id: 'Z', codigo: 'Z' })], new Date('2026-12-02T22:00:00Z'));
    expect(a[0]?.urgencia).toBe('alta');
    expect(a.at(-1)?.urgencia).toBe('media');
  });
});
