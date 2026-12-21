// Prueba de punta a punta del asistente web: abre la página en Chromium y hace
// lo que haría una tienda: cargar agencias, subir pedidos en Excel, corregir,
// armar el archivo para Shalom Pro, registrar guías, avisar por WhatsApp y cuadrar cobros.
//
// Uso:  cd e2e && npm install && CHROMIUM=/ruta/a/chrome npm test
// (sin CHROMIUM usa el Chrome/Chromium que tenga instalado Playwright).
// Opcional: BASE=https://shalom.tudominio.com prueba una copia ya publicada en vez de web/,
// y VISTA=celular la abre como un teléfono (Pixel 7, pantalla táctil).
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import ExcelJS from 'exceljs';
import { chromium, devices } from 'playwright-core';

const raiz = join(dirname(fileURLToPath(import.meta.url)), '..');
const tmp = mkdtempSync(join(tmpdir(), 'shalomkit-e2e-'));
const PUERTO = Number(process.env.PUERTO) || 8765;
const BASE = (process.env.BASE || `http://127.0.0.1:${PUERTO}`).replace(/\/$/, '');
const CELULAR = process.env.VISTA === 'celular';
console.log(`Probando ${BASE} en ${CELULAR ? 'celular (Pixel 7)' : 'computadora'}`);
let fallas = 0;
const ok = (cond, que) => { console.log(`${cond ? '✓' : '✗'} ${que}`); if (!cond) fallas += 1; };

// ---------- archivos de prueba (datos inventados) ----------
async function excelPedidos(ruta, filas) {
  const libro = new ExcelJS.Workbook();
  const h = libro.addWorksheet('Pedidos');
  h.addRow(['Pedidos de prueba']); // un título arriba, como hace mucha gente
  h.addRow(['Código', 'DNI', 'Nombre', 'Celular', 'Agencia', 'Paquete', 'Clave', 'Total', 'Adelanto', 'Detalle']);
  for (const f of filas) h.addRow(f);
  await libro.xlsx.writeFile(ruta);
}
async function plantillaOficialFalsa(ruta) {
  // Misma forma que la oficial: encabezados, fila de ejemplo y fórmulas que dependen de MERCADERIA.
  const libro = new ExcelJS.Workbook();
  const h = libro.addWorksheet('Formato');
  h.addRow(['DOCUMENTO', 'CELULAR', 'ORIGEN', 'DESTINO', 'MERCADERIA', 'CLAVE', 'DECLARACION JURADA', 'ALTO', 'PESO']);
  h.addRow(['11111111', '900000000', 'EJEMPLO', 'EJEMPLO', 'PAQUETE L', '2580', 'Ropa', { formula: 'IF(E2="PAQUETE L",40,10)' }, { formula: 'IF(E2="PAQUETE L",5,1)' }]);
  await libro.xlsx.writeFile(ruta);
}

const rutaPedidos = join(tmp, 'pedidos.xlsx');
await excelPedidos(rutaPedidos, [
  ['A1B2', 45678912, 'Rosa Quispe', 987654321, 'zamacola', 'S', '9812', 89.9, 30, 'polo negro M x2'],
  ['C3D4', 41234567, 'Luis Mamani', '+51 912 345 678', 'EJEMPLO Lima Los Olivos', 'SOBRE', '5831', 45, 45, 'funda'],
  ['E5F6', 1234567, 'Ana Torres', 98765432, 'arequipa', 'M', '1234', 120, 0, 'zapatillas 38'],
]);
const rutaPlantilla = join(tmp, 'Formato-Pro-Masivo.xlsx');
await plantillaOficialFalsa(rutaPlantilla);
const rutaMovs = join(tmp, 'movimientos.csv');
writeFileSync(rutaMovs, 'id;monto;fecha;de;nota\nY1;59,90;2026-12-18;Rosa Q.;saldo A1B2\nY2;20;2026-12-18;Pedro;\n');
const muchos = join(tmp, 'muchos.csv');
writeFileSync(muchos, 'codigo;documento;celular;agencia_id;paquete;clave;total;detalle\n' +
  Array.from({ length: 120 }, (_, i) => `M${i};${40000000 + (i === 1 ? 0 : i)};987654321;EJ-001;PAQUETE S;9812;50;item ${i === 1 ? 0 : i}`).join('\n')); // M0 y M1: el mismo pedido dos veces

// ---------- servidor estático ----------
const servidor = process.env.BASE ? null : spawn('python3', ['-m', 'http.server', String(PUERTO), '--bind', '127.0.0.1'], { cwd: join(raiz, 'web'), stdio: 'ignore' });
if (servidor) await new Promise((r) => setTimeout(r, 800));

const navegador = await chromium.launch({ executablePath: process.env.CHROMIUM || undefined, args: ['--no-sandbox'] });
const contexto = await navegador.newContext({ ...(CELULAR ? devices['Pixel 7'] : {}), acceptDownloads: true });
// En celular la página no debe moverse de lado: lo ancho (tablas) se desliza dentro de su caja.
const sinDesborde = async (donde) => {
  const d = await pagina.evaluate(() => ({ ancho: document.documentElement.scrollWidth, pantalla: window.innerWidth }));
  ok(d.ancho <= d.pantalla + 1, `${donde}: la página cabe a lo ancho (${d.ancho}px de ${d.pantalla}px)`);
};
// WhatsApp no se abre de verdad: solo comprobamos el enlace que arma la página.
await contexto.route('https://wa.me/**', (r) => r.fulfill({ status: 200, contentType: 'text/plain', body: 'whatsapp' }));
const pagina = await contexto.newPage();
const errores = [];
pagina.on('pageerror', (e) => errores.push(e.message));
pagina.on('console', (m) => { if (m.type() === 'error') errores.push(m.text()); });

async function descargarCon(accion) {
  const [d] = await Promise.all([pagina.waitForEvent('download'), accion()]);
  const ruta = join(tmp, d.suggestedFilename());
  await d.saveAs(ruta);
  return ruta;
}

try {
  const t0 = Date.now();
  await pagina.goto(`${BASE}/`);
  await pagina.waitForSelector('#version:not(:empty)');
  ok(Date.now() - t0 < 5000, `la página y el WebAssembly cargan en ${Date.now() - t0} ms`);

  // 0. Inicio: letras grandes, poco texto, un solo botón para empezar.
  const inicio = await pagina.evaluate(() => ({
    visible: document.querySelector('#paso-inicio').classList.contains('activo'),
    letra: parseFloat(getComputedStyle(document.body).fontSize),
    titulo: parseFloat(getComputedStyle(document.querySelector('h1')).fontSize),
    boton: document.querySelector('#empezar').getBoundingClientRect().height,
    palabras: document.querySelector('#paso-inicio').innerText.split(/\s+/).length,
    ia: document.querySelector('#con-ia').innerText,
  }));
  ok(inicio.visible, 'quien entra por primera vez ve la página de inicio');
  ok(inicio.letra >= 19 && inicio.titulo >= 36, `letras grandes (texto ${inicio.letra}px, título ${inicio.titulo}px)`);
  ok(inicio.boton >= 56, `botón de empezar grande (${inicio.boton}px de alto)`);
  ok(inicio.palabras <= 120, `poco texto en el inicio (${inicio.palabras} palabras)`);
  ok(inicio.ia.includes('Claude') && inicio.ia.includes('ChatGPT'), 'explica que se puede usar con Claude o ChatGPT');
  await pagina.screenshot({ path: join(tmp, 'inicio.png'), fullPage: true });
  await sinDesborde('inicio');
  await pagina.click('#empezar');
  ok((await pagina.textContent('#progreso-texto')).startsWith('Paso 1 de 5'), 'la guía muestra "Paso 1 de 5"');

  // 1. Agencias
  await pagina.click('#usar-ejemplo-agencias');
  await pagina.waitForFunction(() => document.querySelector('#estado-agencias').textContent.includes('5 agencias'));
  ok(true, 'carga 5 agencias de ejemplo');

  // Buscar agencia por lugar y precio de referencia.
  await pagina.selectOption('#lugar-departamento', 'Arequipa');
  await pagina.selectOption('#lugar-provincia', 'Arequipa');
  await pagina.selectOption('#lugar-distrito', 'Cerro Colorado');
  const lugar = await pagina.textContent('#agencias-lugar');
  ok(lugar.includes('Zamácola') && lugar.includes('Cerro Colorado') && !lugar.includes('Cayma'), 'filtra agencias por departamento, provincia y distrito');
  ok(!(await pagina.innerHTML('#lugar-departamento')).includes('Cusco'), 'no ofrece lugares donde ninguna agencia recibe envíos');
  await pagina.click('#cotizador summary');
  await pagina.click('#usar-ejemplo-tarifas');
  await pagina.selectOption('#cot-origen', 'EJ-003');
  await pagina.selectOption('#cot-destino', 'EJ-004');
  await pagina.waitForFunction(() => document.querySelector('#cot-resultado').textContent.includes('S/'));
  const cot = await pagina.textContent('#cot-resultado');
  ok(cot.includes('S/ 22.00') && cot.includes('EJEMPLO'), `precio de referencia con aviso de ejemplo: "${cot}"`);

  // 2. Pedidos desde Excel: se llega con el botón Siguiente de la guía.
  await pagina.click('#paso-agencias [data-ir=pedidos]');
  ok((await pagina.textContent('#progreso-texto')).startsWith('Paso 2 de 5'), 'Siguiente lleva al paso 2 de 5');
  console.log(`Capturas: ${tmp}`);
  await pagina.setInputFiles('#archivo-pedidos', rutaPedidos);
  await pagina.waitForSelector('#tabla-pedidos tr[data-codigo=E5F6]');
  await pagina.screenshot({ path: join(tmp, 'pedidos.png'), fullPage: true });
  await sinDesborde('pedidos');
  const resumen = await pagina.textContent('#resumen-pedidos');
  ok(resumen.includes('2 listos') && resumen.includes('1 por corregir'), `revisa los pedidos: "${resumen}"`);
  ok((await pagina.textContent('#avisos-pedidos')).includes('7 dígitos'), 'avisa que el DNI de 7 dígitos perdió su 0 en Excel');
  const valA = await pagina.inputValue('tr[data-codigo=A1B2] [data-campo=agencia]');
  ok(valA === 'EJEMPLO Arequipa Zamácola', `elige sola la agencia cuando el texto es claro ("zamacola" → "${valA}")`);
  const problemasE = await pagina.textContent('tr[data-codigo=E5F6]');
  ok(problemasE.includes('Celular inválido') && problemasE.includes('consecutivas'), 'explica qué falta en E5F6');

  // Corregir E5F6 como lo haría una persona.
  await pagina.fill('tr[data-codigo=E5F6] [data-campo=celular]', '987654322');
  await pagina.press('tr[data-codigo=E5F6] [data-campo=celular]', 'Tab');
  ok((await pagina.textContent('tr[data-codigo=E5F6]')).includes('¿Quisiste decir'), 'si el texto calza con varias agencias, sugiere y deja elegir');
  await pagina.click('tr[data-codigo=E5F6] [data-sugerencia]');
  await pagina.click('#sugerir-claves');
  await pagina.waitForFunction(() => document.querySelector('#resumen-pedidos').textContent.includes('3 listos'));
  ok(true, 'tras corregir celular, agencia y clave, los 3 quedan listos');

  // 3. Archivo para Shalom
  await pagina.click('[data-paso=archivo]');
  await pagina.setInputFiles('#archivo-plantilla', rutaPlantilla);
  // Como una persona apurada: escribe la agencia de origen mientras el formato aún carga.
  // El formato, al terminar, repinta el paso; lo escrito no debe borrarse.
  await pagina.fill('#origen', 'EJEMPLO Arequipa Cayma');
  await pagina.waitForFunction(() => document.querySelector('#estado-plantilla').textContent.includes('Formato cargado'));
  ok((await pagina.inputValue('#origen')) === 'EJEMPLO Arequipa Cayma', 'no borra la agencia de origen si la escribes mientras carga el formato');
  await pagina.click('#armar-archivos');
  await pagina.waitForSelector('[data-descarga="0"]');
  await sinDesborde('archivo para Shalom');
  const rutaCarga = await descargarCon(() => pagina.click('[data-descarga="0"]'));
  const libro = new ExcelJS.Workbook();
  await libro.xlsx.readFile(rutaCarga);
  const h = libro.worksheets[0];
  const fila = (n) => h.getRow(n).values.slice(1).map((v) => (v && typeof v === 'object' ? v.formula ?? v.result : v));
  ok(fila(2)[0] === '45678912' && fila(2)[3] === 'EJEMPLO Arequipa Zamácola', `el archivo trae el pedido A1B2 en la fila 2: ${JSON.stringify(fila(2))}`);
  ok(fila(4)[0] === '01234567', 'conserva el 0 inicial del DNI de E5F6');
  ok(fila(3)[7] === 'IF(E3="PAQUETE L",40,10)', 'copia las fórmulas de medidas a cada fila');
  ok(!JSON.stringify([fila(2), fila(3), fila(4)]).includes('11111111'), 'borra la fila de ejemplo de la plantilla');
  ok(fila(2)[2] === 'EJEMPLO Arequipa Cayma', 'escribe la agencia de origen');

  // 4. Seguimiento
  await pagina.click('[data-paso=seguimiento]');
  await pagina.fill('#tabla-seguimiento tr[data-codigo=A1B2] [data-guia=numero]', '104167642');
  await pagina.fill('#tabla-seguimiento tr[data-codigo=A1B2] [data-guia=codigo]', '9dpk');
  await pagina.click('#tabla-seguimiento tr[data-codigo=A1B2] [data-guardar-guia]');
  await pagina.waitForFunction(() => document.querySelector('#tabla-seguimiento tr[data-codigo=A1B2]').textContent.includes('104167642 · 9DPK'));
  ok(true, 'guarda el número de orden y el código de la guía');
  const rutaRotulo = await descargarCon(() => pagina.click('#tabla-seguimiento tr[data-codigo=A1B2] [data-rotulo]'));
  const rotulo = readFileSync(rutaRotulo, 'latin1');
  ok(rotulo.startsWith('%PDF') && rotulo.includes('104167642') && !rotulo.includes('9812'), 'baja el rótulo en PDF con la guía y sin la clave');
  await sinDesborde('seguimiento');
  await pagina.selectOption('#tabla-seguimiento tr[data-codigo=A1B2] [data-estado]', 'en_destino');
  await pagina.waitForFunction(() => document.querySelector('#alertas').textContent.includes('avisa al cliente'));
  ok((await pagina.textContent('#alertas')).includes('Falta cobrar S/ 59.90'), 'avisa de la llegada y del saldo pendiente');
  const [popup] = await Promise.all([contexto.waitForEvent('page'), pagina.click('#alertas [data-whatsapp=A1B2]')]);
  await popup.waitForLoadState();
  const url = popup.url();
  ok(url.includes('51987654321') && decodeURIComponent(url).includes('Falta el saldo de S/ 59.90'), 'el WhatsApp de llegada pide el saldo y no revela la clave');
  await popup.close();
  await pagina.waitForFunction(() => !document.querySelector('#alertas').textContent.includes('avisa al cliente'));
  ok(true, 'después de avisar, la alerta de llegada desaparece');

  // 5. Cobros
  await pagina.click('[data-paso=cobros]');
  await pagina.setInputFiles('#archivo-movimientos', rutaMovs);
  await pagina.waitForSelector('#aplicar-cobros');
  await sinDesborde('cobros');
  ok((await pagina.textContent('#resultado-cobros')).includes('Y1 → A1B2'), 'cruza el yapeo con el pedido por el código en la nota');
  await pagina.click('#aplicar-cobros');
  await pagina.click('[data-paso=seguimiento]');
  ok(!(await pagina.textContent('#tabla-seguimiento tr[data-codigo=A1B2]')).includes('Saldo'), 'con el pago registrado ya no hay saldo');
  const [popup2] = await Promise.all([contexto.waitForEvent('page'), pagina.click('#tabla-seguimiento tr[data-codigo=A1B2] [data-whatsapp]')]);
  await popup2.waitForLoadState();
  ok(decodeURIComponent(popup2.url()).includes('clave 9812'), 'con el saldo pagado, el WhatsApp ya incluye la clave');
  await popup2.close();

  // 6. Persistencia y copia
  await pagina.reload();
  await pagina.waitForSelector('#version:not(:empty)');
  await pagina.click('[data-paso=seguimiento]');
  ok((await pagina.textContent('#tabla-seguimiento')).includes('104167642'), 'los datos siguen tras recargar la página');
  const rutaCopia = await descargarCon(() => pagina.click('#exportar'));
  ok(JSON.parse(readFileSync(rutaCopia, 'utf8')).pedidos.length === 3, 'la copia de seguridad trae los 3 pedidos');

  // 7. Muchos pedidos: archivos de 50
  await pagina.click('[data-paso=pedidos]');
  await pagina.setInputFiles('#archivo-pedidos', muchos);
  await pagina.waitForFunction(() => document.querySelectorAll('#tabla-pedidos tr').length > 100);
  const t1 = Date.now();
  await pagina.click('[data-paso=archivo]');
  await pagina.click('#armar-archivos');
  await pagina.waitForSelector('[data-descarga="2"]');
  ok(true, `120 pedidos se parten en 3 archivos (${Date.now() - t1} ms)`);
  ok((await pagina.textContent('#resultado-archivos')).includes('Revisa estos pedidos parecidos'), 'señala pedidos parecidos del mismo destinatario');

  ok(errores.length === 0, `sin errores en la consola${errores.length ? ': ' + errores.join(' | ') : ''}`);
  await pagina.screenshot({ path: join(tmp, 'pantalla.png'), fullPage: true });
  console.log(`Captura: ${join(tmp, 'pantalla.png')}`);
} catch (e) {
  fallas += 1;
  console.error('✗ La prueba se detuvo:', e.message);
  await pagina.screenshot({ path: join(tmp, 'error.png'), fullPage: true }).catch(() => {});
  console.error(`Captura del error: ${join(tmp, 'error.png')}`);
} finally {
  await navegador.close();
  servidor?.kill();
}
console.log(fallas ? `\n${fallas} comprobación(es) fallaron.` : '\nTodo pasó.');
process.exit(fallas ? 1 : 0);
