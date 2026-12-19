/**
 * Reglas de negocio de Shalom en un solo lugar.
 *
 * Todo lo que Shalom puede cambiar vive aquí, para que una persona (o una IA)
 * lo ajuste sin tocar la lógica. Los valores por defecto salen de la
 * investigación (ver investigacion.md) y de los términos de Shalom citados por
 * terceros: CONFÍRMALOS con los términos vigentes en https://shalom.com.pe/faq/tyc
 * antes de prometérselos a un cliente.
 */
export interface ReglasShalom {
  /** Horas que el paquete puede esperar en la agencia de destino sin cobro de almacén. */
  horasGratisEnAgencia: number;
  /** Días en agencia tras los que Shalom puede dar el paquete por abandonado. */
  diasAbandono: number;
  /** Horas que da Shalom Pro para dejar el paquete en la agencia tras crear la guía. */
  horasParaDejarEnAgencia: number;
  /** Días en destino a partir de los cuales un "Entregado" huele a retorno. */
  diasSospechaRetorno: number;
  /** Máximo de envíos por archivo de carga masiva en Shalom Pro. */
  maxEnviosPorArchivo: number;
  /** Máximo de encomiendas para un mismo destinatario en una carga. */
  maxEncomiendasPorDestinatario: number;
  /** Minutos para anular una guía mal creada. */
  minutosParaAnular: number;
}

export const REGLAS_POR_DEFECTO: Readonly<ReglasShalom> = Object.freeze({
  horasGratisEnAgencia: 48,
  diasAbandono: 30,
  horasParaDejarEnAgencia: 24,
  diasSospechaRetorno: 10,
  maxEnviosPorArchivo: 50,
  maxEncomiendasPorDestinatario: 10,
  minutosParaAnular: 30,
});

export function reglas(parciales: Partial<ReglasShalom> = {}): ReglasShalom {
  return { ...REGLAS_POR_DEFECTO, ...parciales };
}
