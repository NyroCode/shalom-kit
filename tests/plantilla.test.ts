import ExcelJS from 'exceljs';
import { describe, expect, it } from 'vitest';
import { rellenarPlantilla } from '../src/plantilla/rellenar.js';
import { pedido } from './ayuda.js';

/** Plantilla falsa con la forma de la oficial: encabezados, fila de ejemplo real y fórmulas. */
async function plantillaFalsa(): Promise<Buffer> {
  const libro = new ExcelJS.Workbook();
  const h = libro.addWorksheet('Formato');
  h.addRow(['DOCUMENTO', 'CELULAR', 'ORIGEN', 'DESTINO', 'MERCADERIA', 'CLAVE', 'DECLARACION JURADA', 'ALTO', 'PESO']);
  h.addRow(['11111111', '900000000', 'AREQUIPA ZAMACOLA', 'JAEN', 'PAQUETE L', '2580', 'Ropa', { formula: 'IF(E2="PAQUETE L",40,10)' }, { formula: 'IF(E2="PAQUETE L",5,1)' }]);
  return Buffer.from(await libro.xlsx.writeBuffer());
}

describe('plantilla', () => {
  it('rellena por encabezado, borra el ejemplo y copia las fórmulas', async () => {
    const pedidos = [pedido({ codigo: 'A', paquete: 'PAQUETE S' }), pedido({ codigo: 'B', destinatario: { tipoDocumento: 'DNI', documento: '41234567', celular: '912345678' }, agenciaDestinoId: 'EJ-004' })];
    const catalogo = [{ id: 'EJ-001', nombre: 'Cerro Colorado', departamento: '', provincia: '', distrito: '' }];
    const { archivo, resultado } = await rellenarPlantilla(await plantillaFalsa(), pedidos, { origen: 'AREQUIPA ZAMACOLA', catalogo });

    const libro = new ExcelJS.Workbook();
    await libro.xlsx.load(archivo as unknown as ArrayBuffer);
    const h = libro.worksheets[0]!;
    expect(h.getRow(2).getCell(1).value).toBe('45678912'); // ya no está el DNI del ejemplo
    expect(h.getRow(2).getCell(4).value).toBe('Cerro Colorado');
    expect(h.getRow(3).getCell(4).value).toBe('EJ-004'); // sin catálogo cae al id y avisa
    expect((h.getRow(3).getCell(8).value as { formula: string }).formula).toBe('IF(E3="PAQUETE L",40,10)');
    expect(resultado.filas).toBe(2);
    expect(resultado.advertencias.join(' ')).toMatch(/EJ-004/);
  });

  it('explica qué columna falta si Shalom cambia la plantilla', async () => {
    const libro = new ExcelJS.Workbook();
    libro.addWorksheet('x').addRow(['A', 'B', 'C', 'D', 'E']);
    const bytes = Buffer.from(await libro.xlsx.writeBuffer());
    await expect(rellenarPlantilla(bytes, [pedido()])).rejects.toThrow(/documento, destino, mercaderia/);
  });
});
