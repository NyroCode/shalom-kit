import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { agenciasCercanas, buscarAgencias, catalogoDesdeFilas, normalizarTexto } from '../src/core/index.js';

const catalogo = catalogoDesdeFilas(JSON.parse(readFileSync(new URL('../datos/agencias.ejemplo.json', import.meta.url), 'utf8')));

describe('agencias', () => {
  it('normaliza texto del cliente', () => {
    expect(normalizarTexto('Shalom de ZAMÁCOLA, por favor')).toBe('zamacola');
  });

  it('encuentra la agencia por lo que escribió el cliente', () => {
    const r = buscarAgencias(catalogo, 'shalom zamacola');
    expect(r[0]?.agencia.id).toBe('EJ-002');
  });

  it('no sugiere agencias que no reciben envíos', () => {
    expect(buscarAgencias(catalogo, 'wanchaq cusco')).toEqual([]);
  });

  it('ordena por cercanía', () => {
    const r = agenciasCercanas(catalogo, -16.39, -71.546, 2);
    expect(r[0]?.agencia.id).toBe('EJ-003');
    expect(r).toHaveLength(2);
  });

  it('lee catálogos con encabezados distintos', () => {
    const c = catalogoDesdeFilas([{ TER_ID: '9', Agencia: 'X', Latitud: '-12', Longitud: '-77', 'Recibe envíos': 'No' }, { nombre: 'sin id' }]);
    expect(c).toEqual([expect.objectContaining({ id: '9', nombre: 'X', lat: -12, lng: -77 })]);
  });
});
