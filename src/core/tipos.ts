/**
 * Tipos del dominio. Si agregas un campo, agrégalo también en
 * src/worker/schema.sql y en las pruebas (ver AGENTS.md).
 */

export type TipoDocumento = 'DNI' | 'CE' | 'RUC';

/** Tipos de paquete que ofrece Shalom Pro en la carga masiva (columna MERCADERIA). */
export type TipoPaquete = 'SOBRE' | 'PAQUETE XXS' | 'PAQUETE XS' | 'PAQUETE S' | 'PAQUETE M' | 'PAQUETE L' | 'OTRO';

/** Declaración jurada obligatoria en Shalom Pro. */
export type Declaracion = 'Articulos de uso personal' | 'Documentos' | 'Ropa' | 'Electrodomesticos';

/**
 * Estados del envío desde el punto de vista de la tienda.
 * Las cuatro etapas públicas de Shalom son en_origen, en_transito, en_destino y entregado.
 */
export type EstadoEnvio =
  | 'borrador' // faltan datos
  | 'listo' // validado, listo para cargar a Shalom Pro
  | 'guia_creada' // ya tiene número de orden y código
  | 'en_origen'
  | 'en_transito'
  | 'en_destino'
  | 'entregado'
  | 'retorno' // vuelve a la tienda (no lo recogieron, abandono, rechazo)
  | 'anulado';

export type FuenteEvento = 'manual' | 'rastreo_publico' | 'importado' | 'sistema';

export interface Evento {
  estado: EstadoEnvio;
  /** ISO 8601. */
  fecha: string;
  fuente: FuenteEvento;
  detalle?: string;
}

export interface Destinatario {
  tipoDocumento: TipoDocumento;
  documento: string;
  nombre?: string;
  /** Celular peruano de 9 dígitos, sin +51. */
  celular: string;
}

export interface Guia {
  /** Número de orden que imprime Shalom en el ticket. */
  numero: string;
  /** Código de 4 caracteres del ticket. */
  codigo: string;
}

export type MetodoCobro = 'pagado' | 'adelanto_y_saldo' | 'cobro_seguro' | 'contraentrega_tienda';

export interface Pago {
  monto: number;
  fecha: string;
  medio: 'yape' | 'plin' | 'transferencia' | 'efectivo' | 'cobro_seguro' | 'otro';
  referencia?: string;
}

export interface Pedido {
  id: string;
  /** Código corto que la tienda usa con el cliente, p. ej. "A1B2". */
  codigo: string;
  destinatario: Destinatario;
  /** Id de agencia del catálogo (ver agencias.ts). */
  agenciaDestinoId?: string;
  /** Lo que escribió el cliente, p. ej. "shalom de cerro colorado". */
  agenciaDestinoTexto?: string;
  paquete: TipoPaquete;
  declaracion: Declaracion;
  /** Clave de recojo de 4 dígitos que el cliente dirá en la agencia. */
  clave?: string;
  /** Total del pedido en soles. */
  total: number;
  metodoCobro: MetodoCobro;
  pagos: Pago[];
  guia?: Guia;
  estado: EstadoEnvio;
  eventos: Evento[];
  creadoEn: string;
  /** Detalle de productos para detectar duplicados, p. ej. "polo negro M x2". */
  detalle?: string;
}

export interface Agencia {
  id: string;
  nombre: string;
  departamento: string;
  provincia: string;
  distrito: string;
  direccion?: string;
  lat?: number;
  lng?: number;
  /** false si la agencia no recibe envíos. */
  recibe?: boolean;
}

/** Resultado de validar algo: nunca lanza, siempre explica. */
export interface Problema {
  campo: string;
  mensaje: string;
}
