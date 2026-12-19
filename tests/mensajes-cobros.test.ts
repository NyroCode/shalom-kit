import { describe, expect, it } from 'vitest';
import { armarMensaje, conciliar, mensajeParaEstado } from '../src/core/index.js';
import { pedido } from './ayuda.js';

describe('mensajes', () => {
  it('arma el aviso de llegada con clave y enlace wa.me', () => {
    const p = pedido({ estado: 'en_destino' });
    const m = armarMensaje(p, mensajeParaEstado(p)!, { id: 'EJ-001', nombre: 'Cerro Colorado', departamento: '', provincia: '', distrito: '' });
    expect(m.texto).toContain('clave 9812');
    expect(m.texto).toContain('48 h');
    expect(m.enlace.startsWith('https://wa.me/51987654321?text=')).toBe(true);
    expect(m.faltan).toEqual([]);
  });

  it('no pasa la clave si falta el saldo', () => {
    const p = pedido({ estado: 'en_destino', metodoCobro: 'adelanto_y_saldo', total: 90, pagos: [{ monto: 30, fecha: 'x', medio: 'yape' }] });
    const m = armarMensaje(p, mensajeParaEstado(p)!);
    expect(m.tipo).toBe('en_destino_con_saldo');
    expect(m.texto).toContain('S/ 60.00');
    expect(m.texto).not.toContain('9812');
  });

  it('avisa qué datos faltan en vez de mandar un mensaje roto', () => {
    expect(armarMensaje(pedido({ estado: 'guia_creada' }), 'guia_creada').faltan).toEqual(['numero', 'codigo_guia', 'agencia']);
  });
});

describe('cobros', () => {
  const conSaldo = (codigo: string, saldo: number) => pedido({ id: codigo, codigo, metodoCobro: 'adelanto_y_saldo', total: 30 + saldo, pagos: [{ monto: 30, fecha: 'x', medio: 'yape' }] });

  it('cruza por código en la nota y por monto único', () => {
    const r = conciliar([conSaldo('A1B2', 59.9), conSaldo('C3D4', 20)], [
      { id: 'Y1', monto: 59.9, fecha: '', nota: 'saldo a1b2' },
      { id: 'Y2', monto: 20, fecha: '' },
    ]);
    expect(r.cruzados.map((c) => [c.movimientoId, c.codigo, c.motivo])).toEqual([['Y1', 'A1B2', 'codigo_en_nota'], ['Y2', 'C3D4', 'monto_unico']]);
    expect(r.pedidosSinPago).toEqual([]);
  });

  it('no adivina cuando dos pedidos deben lo mismo', () => {
    const r = conciliar([conSaldo('A', 20), conSaldo('B', 20)], [{ id: 'Y', monto: 20, fecha: '' }]);
    expect(r.cruzados).toEqual([]);
    expect(r.dudosos).toEqual([{ movimientoId: 'Y', codigos: ['A', 'B'] }]);
  });
});
