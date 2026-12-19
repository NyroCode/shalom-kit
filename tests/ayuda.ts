import type { Pedido } from '../src/core/index.js';

/** Pedido válido de base; cada prueba cambia solo lo que le importa. */
export function pedido(cambios: Partial<Pedido> = {}): Pedido {
  return {
    id: cambios.codigo ?? 'A1B2',
    codigo: 'A1B2',
    destinatario: { tipoDocumento: 'DNI', documento: '45678912', nombre: 'Rosa Quispe', celular: '987654321' },
    agenciaDestinoId: 'EJ-001',
    paquete: 'PAQUETE S',
    declaracion: 'Ropa',
    clave: '9812',
    total: 100,
    metodoCobro: 'pagado',
    pagos: [{ monto: 100, fecha: '2026-12-01T10:00:00-05:00', medio: 'yape' }],
    estado: 'listo',
    eventos: [],
    creadoEn: '2026-12-01T10:00:00-05:00',
    ...cambios,
  };
}
