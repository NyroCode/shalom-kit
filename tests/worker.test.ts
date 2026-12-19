import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it } from 'vitest';
import worker, { type Env } from '../src/worker/index.js';
import { d1Falso } from './d1-falso.js';

const esquema = readFileSync(new URL('../src/worker/schema.sql', import.meta.url), 'utf8');
let env: Env;
const llamar = (ruta: string, op: RequestInit = {}, token = 'secreto') =>
  worker.fetch(new Request(`https://kit.test${ruta}`, { ...op, headers: { authorization: `Bearer ${token}`, 'content-type': 'application/json', ...(op.headers ?? {}) } }), env);

beforeEach(() => { env = { DB: d1Falso(esquema), API_TOKEN: 'secreto' }; });

describe('worker', () => {
  it('exige token en la API', async () => {
    expect((await llamar('/api/pedidos', {}, 'otro')).status).toBe(401);
    expect((await llamar('/api/salud', {}, '')).status).toBe(200);
  });

  it('importa CSV, lleva el ciclo del pedido y da el mensaje de WhatsApp', async () => {
    await llamar('/api/agencias', { method: 'PUT', body: readFileSync(new URL('../datos/agencias.ejemplo.json', import.meta.url), 'utf8') });
    const imp = await (await llamar('/api/importar', { method: 'POST', body: readFileSync(new URL('../datos/pedidos.ejemplo.csv', import.meta.url), 'utf8'), headers: { 'content-type': 'text/csv' } })).json() as { importados: number };
    expect(imp.importados).toBe(3);

    const lote = await (await llamar('/api/lote')).json() as { archivos: string[][]; apartados: { codigo: string }[] };
    expect(lote.archivos.flat().sort()).toEqual(['A1B2', 'C3D4']);
    expect(lote.apartados.map((a) => a.codigo)).toEqual(['E5F6']);

    expect((await llamar('/api/pedidos/A1B2/guia', { method: 'POST', body: JSON.stringify({ numero: '104167642', codigo: '9dpk' }) })).status).toBe(200);
    expect((await llamar('/api/pedidos/A1B2/estado', { method: 'POST', body: JSON.stringify({ estado: 'en_destino' }) })).status).toBe(200);
    const m = await (await llamar('/api/pedidos/A1B2/mensaje')).json() as { tipo: string; texto: string };
    expect(m.tipo).toBe('en_destino_con_saldo');
    expect(m.texto).toContain('EJEMPLO Arequipa Cerro Colorado');

    const alertas = await (await llamar('/api/alertas')).json() as { tipo: string }[];
    expect(alertas.map((a) => a.tipo)).toEqual(expect.arrayContaining(['avisar_llegada', 'saldo_pendiente']));

    const c = await (await llamar('/api/conciliar', { method: 'POST', body: JSON.stringify({ movimientos: [{ id: 'Y1', monto: 59.9, fecha: '', nota: 'A1B2' }] }) })).json() as { cruzados: unknown[] };
    expect(c.cruzados).toHaveLength(1);
  });

  it('rechaza saltos de estado imposibles con 409', async () => {
    await llamar('/api/pedidos', { method: 'POST', body: JSON.stringify({ codigo: 'Z', destinatario: { tipoDocumento: 'DNI', documento: '1', celular: '1' }, total: 1 }) });
    expect((await llamar('/api/pedidos/Z/estado', { method: 'POST', body: JSON.stringify({ estado: 'entregado' }) })).status).toBe(409);
  });

  it('no sobrescribe pedidos al reimportar', async () => {
    const csv = 'codigo;documento\nQ1;45678912\n';
    await llamar('/api/importar', { method: 'POST', body: csv });
    const r = await (await llamar('/api/importar', { method: 'POST', body: csv })).json() as { importados: number; errores: { mensaje: string }[] };
    expect(r.importados).toBe(0);
    expect(r.errores[0]?.mensaje).toMatch(/ya existe/);
  });
});
