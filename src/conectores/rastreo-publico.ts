/**
 * Conector que lee la página pública de rastreo de Shalom con un navegador real.
 *
 * Adaptado de `rastrear-envio/scripts/rastrear-shalom.js` de
 * https://github.com/lucasBecrod/skills-finangher
 * Copyright (c) 2026 Finangher, licencia MIT (ver NOTICE).
 *
 * Cómo funciona: abre https://shalom.com.pe/rastrea, llena N° de orden y código,
 * pulsa Buscar y lee el título del estado. No inicia sesión ni usa contraseñas.
 *
 * Límites honestos:
 * - Corre en Node con Playwright (no en Cloudflare Workers).
 * - Si Shalom pide login o muestra un captcha, devuelve `bloqueado`. NO lo resuelve.
 * - Si Shalom cambia su página, devuelve `sin_respuesta`. Ajusta los selectores de
 *   SELECTORES y corre `npm test` + una prueba real con una guía tuya.
 * - Consulta cuando alguien pregunta; no lo uses para barrer cientos de guías.
 */
import type { Guia } from '../core/tipos.js';
import { validarNumeroGuia } from '../core/validar.js';
import { estadoDesdeShalom, type Conector, type ResultadoRastreo } from './tipos.js';

export const URL_RASTREO = 'https://shalom.com.pe/rastrea';

/** Todo lo que depende del HTML de Shalom, junto, para cambiarlo rápido. */
export const SELECTORES = {
  campoOrden: 'N° de Orden',
  campoCodigo: 'Código de Orden',
  botonBuscar: 'Buscar',
  textoEncontrada: /N° DE ORDEN:/,
  textoNoEncontrada: /No se encontró la orden/i,
  // Ojo: no buscar "captcha" a secas; la página siempre muestra el sello "protected by reCAPTCHA".
  textoBloqueo: /inicia(r)? sesi[oó]n para|token de seguridad requerido|verifica que eres humano/i,
  titulo: '.text-4xl',
  detalle: 'p.text-silver-title',
};

export interface OpcionesRastreoPublico {
  conVentana?: boolean;
  timeoutMs?: number;
  /** Incluir nombre/DNI de quien recogió. Solo si la tienda lo pide en privado. */
  conDestinatario?: boolean;
}

export class ConectorRastreoPublico implements Conector {
  nombre = 'rastreo_publico';
  constructor(private opciones: OpcionesRastreoPublico = {}) {}

  async rastrear(guia: Guia): Promise<ResultadoRastreo> {
    const consultadoEn = new Date().toISOString();
    if (validarNumeroGuia(guia.numero, guia.codigo).length) {
      return { ok: false, error: 'uso', mensaje: 'Número (8 a 12 dígitos) o código (4 caracteres) mal formados.', consultadoEn };
    }
    let playwright: typeof import('playwright');
    try {
      playwright = await import('playwright');
    } catch {
      return { ok: false, error: 'sin_respuesta', mensaje: 'Falta Playwright: corre `npm i playwright && npx playwright install chromium`.', consultadoEn };
    }
    const timeout = this.opciones.timeoutMs ?? 30_000;
    const navegador = await playwright.chromium.launch({ headless: !this.opciones.conVentana });
    try {
      const pagina = await navegador.newPage();
      await pagina.goto(URL_RASTREO, { waitUntil: 'networkidle', timeout: timeout + 15_000 });
      await pagina.getByRole('textbox', { name: SELECTORES.campoOrden }).fill(guia.numero);
      await pagina.getByRole('textbox', { name: SELECTORES.campoCodigo }).fill(guia.codigo.toUpperCase());
      await pagina.getByRole('button', { name: SELECTORES.botonBuscar }).click();

      const encontrada = pagina.getByText(SELECTORES.textoEncontrada).first();
      const noEncontrada = pagina.getByText(SELECTORES.textoNoEncontrada).first();
      const bloqueo = pagina.getByText(SELECTORES.textoBloqueo).first();
      await Promise.race([
        encontrada.waitFor({ timeout }),
        noEncontrada.waitFor({ timeout }),
        bloqueo.waitFor({ timeout }),
      ]).catch(() => undefined);

      if (await bloqueo.count()) {
        return { ok: false, error: 'bloqueado', mensaje: 'Shalom pidió login o captcha. No se resuelve: consulta a mano o usa el conector manual.', consultadoEn };
      }
      if (!(await encontrada.count())) {
        if (await noEncontrada.count()) return { ok: false, error: 'no_encontrada', mensaje: 'Shalom no encontró la orden: revisa número y código del ticket.', consultadoEn };
        return { ok: false, error: 'sin_respuesta', mensaje: 'La página de Shalom no respondió como se esperaba.', consultadoEn };
      }

      // Shalom pinta primero la tarjeta vacía y el estado llega en otra respuesta.
      const tarjeta = encontrada.locator('xpath=ancestor::*[4]');
      const conEstado = await tarjeta.locator(SELECTORES.titulo).filter({ hasText: /\S/ }).first()
        .waitFor({ timeout }).then(() => true, () => false);
      if (!conEstado) return { ok: false, error: 'sin_respuesta', mensaje: 'Shalom encontró la orden pero no mostró su estado.', consultadoEn };

      const leido = await encontrada.evaluate((nodo, sel) => {
        let t: Element = nodo;
        for (let i = 0; i < 4 && t.parentElement; i += 1) t = t.parentElement;
        const texto = (el: Element | null) => (el ? (el as HTMLElement).innerText.replace(/\s+/g, ' ').trim() : '');
        return { titulo: texto(t.querySelector(sel.titulo)), detalle: texto(t.querySelector(sel.detalle)), desde: texto(nodo.nextElementSibling) };
      }, { titulo: SELECTORES.titulo, detalle: SELECTORES.detalle });

      const estado = estadoDesdeShalom(leido.titulo);
      const fecha = leido.desde.match(/(\d{2}\/\d{2}\/\d{2}) a las (\d{2}:\d{2})/);
      // El detalle puede traer nombre y DNI de quien recogió: no se devuelve salvo pedido.
      const nombraPersona = /\bDNI\b|\b\d{8,12}\b/i.test(leido.detalle);
      return {
        ok: true,
        estado,
        estadoShalom: leido.titulo,
        desde: estado && fecha ? `${fecha[1]} ${fecha[2]}` : undefined,
        aviso: estado ? undefined : (nombraPersona && !this.opciones.conDestinatario ? undefined : leido.detalle || undefined),
        consultadoEn,
      };
    } catch (e) {
      return { ok: false, error: 'sin_respuesta', mensaje: String((e as Error).message ?? e).split('\n')[0], consultadoEn };
    } finally {
      await navegador.close().catch(() => undefined);
    }
  }
}
