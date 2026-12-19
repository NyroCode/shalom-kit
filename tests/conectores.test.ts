import { describe, expect, it } from 'vitest';
import { ConectorManual } from '../src/conectores/manual.js';
import { ConectorRastreoPublico } from '../src/conectores/rastreo-publico.js';
import { estadoDesdeShalom } from '../src/conectores/tipos.js';

describe('conectores', () => {
  it('traduce las etapas públicas de Shalom', () => {
    expect(estadoDesdeShalom('EN TRÁNSITO')).toBe('en_transito');
    expect(estadoDesdeShalom('Demora de envíos')).toBeUndefined();
  });

  it('el conector manual devuelve lo que se registró y no inventa', async () => {
    const c = new ConectorManual();
    expect((await c.rastrear({ numero: '123456789', codigo: 'AB12' })).ok).toBe(false);
    c.fijar('123456789', 'en_destino');
    expect(await c.rastrear({ numero: '123456789', codigo: 'AB12' })).toMatchObject({ ok: true, estado: 'en_destino' });
  });

  it('el rastreo público valida antes de abrir el navegador', async () => {
    const r = await new ConectorRastreoPublico().rastrear({ numero: '12', codigo: 'X' });
    expect(r).toMatchObject({ ok: false, error: 'uso' });
  });
});
