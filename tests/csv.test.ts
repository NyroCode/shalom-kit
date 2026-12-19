import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { leerCsv, pedidosDesdeFilas } from '../src/core/index.js';

describe('csv', () => {
  it('lee CSV con punto y coma, comillas y saltos de línea', () => {
    const f = leerCsv('codigo;detalle\n"A1";"polo; ""negro""\nM"\n');
    expect(f).toEqual([{ codigo: 'A1', detalle: 'polo; "negro"\nM' }]);
  });

  it('convierte la hoja de ejemplo en pedidos', () => {
    const { pedidos, errores } = pedidosDesdeFilas(leerCsv(readFileSync(new URL('../datos/pedidos.ejemplo.csv', import.meta.url), 'utf8')));
    expect(errores).toEqual([]);
    expect(pedidos).toHaveLength(3);
    expect(pedidos[0]).toMatchObject({ codigo: 'A1B2', total: 89.9, metodoCobro: 'adelanto_y_saldo', paquete: 'PAQUETE S' });
    expect(pedidos[1]?.destinatario.celular).toBe('912345678');
  });

  it('entiende montos en formato peruano', () => {
    const { pedidos } = pedidosDesdeFilas([{ codigo: 'X', total: '1.234,50' }]);
    expect(pedidos[0]?.total).toBe(1234.5);
  });
});
