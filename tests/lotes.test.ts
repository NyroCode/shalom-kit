import { describe, expect, it } from 'vitest';
import { armarLote } from '../src/core/index.js';
import { pedido } from './ayuda.js';

describe('lotes', () => {
  it('parte en archivos de máximo 50', () => {
    const pedidos = Array.from({ length: 120 }, (_, i) =>
      pedido({ id: `P${i}`, codigo: `P${i}`, destinatario: { tipoDocumento: 'DNI', documento: String(40000000 + i), celular: '987654321' }, detalle: `item ${i}` }));
    const l = armarLote(pedidos);
    expect(l.archivos.map((a) => a.length)).toEqual([50, 50, 20]);
  });

  it('no pone más de 10 encomiendas del mismo destinatario en un archivo', () => {
    const pedidos = Array.from({ length: 12 }, (_, i) => pedido({ id: `P${i}`, codigo: `P${i}`, detalle: `item ${i}` }));
    const l = armarLote(pedidos);
    expect(l.archivos.map((a) => a.length)).toEqual([10, 2]);
  });

  it('aparta los incompletos con su motivo y salta los que ya tienen guía', () => {
    const l = armarLote([pedido({ codigo: 'MAL', clave: '1234' }), pedido({ codigo: 'YA', guia: { numero: '123456789', codigo: 'AB12' } })]);
    expect(l.apartados.map((a) => a.pedido.codigo)).toEqual(['MAL']);
    expect(l.archivos.flat()).toEqual([]);
  });

  it('señala duplicados sin quitarlos', () => {
    const l = armarLote([pedido({ id: '1', codigo: 'A', detalle: 'polo' }), pedido({ id: '2', codigo: 'B', detalle: 'polo' }), pedido({ id: '3', codigo: 'C', detalle: 'gorra', total: 30 })]);
    expect(l.archivos.flat()).toHaveLength(3);
    expect(l.duplicados.map((d) => d.codigos)).toEqual([['A', 'B'], ['A', 'B', 'C']]);
  });
});
