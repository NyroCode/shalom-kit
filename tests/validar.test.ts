import { describe, expect, it } from 'vitest';
import { celularValido, documentoValido, normalizarCelular, problemaClave, sugerirClave, validarPedido } from '../src/core/index.js';
import { pedido } from './ayuda.js';

describe('validar', () => {
  it('normaliza celulares peruanos', () => {
    expect(normalizarCelular('+51 987 654 321')).toBe('987654321');
    expect(celularValido('987-654-321')).toBe(true);
    expect(celularValido('98765432')).toBe(false);
    expect(celularValido('087654321')).toBe(false);
  });

  it('valida DNI, RUC (con dígito verificador) y CE', () => {
    expect(documentoValido('DNI', '45678912')).toBe(true);
    expect(documentoValido('DNI', '4567891')).toBe(false);
    expect(documentoValido('RUC', '20512528458')).toBe(true); // RUC de Shalom Empresarial
    expect(documentoValido('RUC', '20512528459')).toBe(false);
    expect(documentoValido('CE', '001234567')).toBe(true);
  });

  it('rechaza claves consecutivas y repetidas como Shalom', () => {
    expect(problemaClave('1234')).toMatch(/consecutivas/);
    expect(problemaClave('9876')).toMatch(/consecutivas/);
    expect(problemaClave('1111')).toMatch(/repetidas/);
    expect(problemaClave('12a4')).toMatch(/4 dígitos/);
    expect(problemaClave('9812')).toBeNull();
  });

  it('sugiere una clave válida', () => {
    expect(sugerirClave('45679872')).toBe('9872');
    const c = sugerirClave('40001234');
    expect(problemaClave(c)).toBeNull();
  });

  it('un pedido completo no tiene problemas', () => {
    expect(validarPedido(pedido())).toEqual([]);
  });

  it('explica cada problema de un pedido incompleto', () => {
    const p = pedido({ destinatario: { tipoDocumento: 'CE', documento: '00123456', celular: '12345' }, agenciaDestinoId: undefined, clave: '1234' });
    const campos = validarPedido(p).map((x) => x.campo);
    expect(campos).toEqual(expect.arrayContaining(['destinatario.nombre', 'destinatario.celular', 'agenciaDestinoId', 'clave']));
  });
});
