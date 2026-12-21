// Asistente web de shalom-kit.
// La lógica vive en Rust (crates/shalom-web, compilado a WebAssembly en ./pkg).
// Este archivo solo pinta la interfaz y guarda los datos en el navegador (localStorage).
// Para cambiar textos o pasos, busca la función del paso: pintarAgencias, pintarPedidos...

import init, * as kit from './pkg/shalom_web.js';

// ---------- estado (se guarda en este navegador) ----------
const CLAVE = 'shalomkit:v1';
let estado = { catalogo: [], pedidos: [], sugerencias: {}, origen: '', plantilla: null, plantillaNombre: '', tarifas: null };

function guardar() {
  try { localStorage.setItem(CLAVE, JSON.stringify(estado)); } catch (e) { avisar('No pude guardar en este navegador: ' + e.message); }
}
function cargar() {
  try { estado = { ...estado, ...JSON.parse(localStorage.getItem(CLAVE) || '{}') }; } catch { /* datos dañados: empezamos de cero */ }
}

// ---------- utilidades ----------
const $ = (s) => document.querySelector(s);
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const json = (t) => { const v = JSON.parse(t); if (v && v.error) throw new Error(v.error); return v; };

/** Hora actual en ISO con la zona del equipo (p. ej. 2026-12-19T08:00:00-05:00). */
function ahora() {
  const d = new Date();
  const off = -d.getTimezoneOffset();
  const pad = (n) => String(Math.floor(Math.abs(n))).padStart(2, '0');
  const local = new Date(d.getTime() + off * 60000).toISOString().slice(0, 19);
  return `${local}${off >= 0 ? '+' : '-'}${pad(off / 60)}:${pad(off % 60)}`;
}

let toastTimer;
function avisar(texto) {
  const t = $('#toast');
  t.textContent = texto;
  t.classList.add('visible');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove('visible'), 3500);
}

function descargar(nombre, bytes, tipo) {
  const url = URL.createObjectURL(new Blob([bytes], { type: tipo }));
  const a = Object.assign(document.createElement('a'), { href: url, download: nombre });
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10000);
}

const leerArchivo = (archivo) => archivo.arrayBuffer().then((b) => new Uint8Array(b));
const aBase64 = (bytes) => { let s = ''; bytes.forEach((b) => { s += String.fromCharCode(b); }); return btoa(s); };
const deBase64 = (t) => Uint8Array.from(atob(t), (c) => c.charCodeAt(0));

const nombreAgencia = (id) => estado.catalogo.find((a) => a.id === id)?.nombre ?? '';
const ESTADOS = {
  borrador: 'Faltan datos', listo: 'Listo para Shalom', guia_creada: 'Guía creada', en_origen: 'En origen',
  en_transito: 'En tránsito', en_destino: 'En la agencia', entregado: 'Entregado', retorno: 'Retorno', anulado: 'Anulado',
};

// ---------- navegación: inicio y guía paso a paso ----------
const PASOS = ['agencias', 'pedidos', 'archivo', 'seguimiento', 'cobros'];
const NOMBRES = { agencias: 'Tus agencias', pedidos: 'Tus pedidos', archivo: 'El Excel para Shalom', seguimiento: 'Tus envíos', cobros: 'Tus cobros' };
function irA(paso) {
  if (paso !== 'inicio' && !PASOS.includes(paso)) paso = 'inicio';
  document.querySelectorAll('.paso').forEach((s) => s.classList.toggle('activo', s.id === `paso-${paso}`));
  document.querySelectorAll('#pasos button').forEach((b) => b.classList.toggle('activo', b.dataset.paso === paso));
  const n = PASOS.indexOf(paso) + 1;
  $('#guia-pasos').hidden = paso === 'inicio';
  if (n) {
    $('#progreso-texto').textContent = `Paso ${n} de ${PASOS.length} · ${NOMBRES[paso]}`;
    $('#progreso-barra').style.width = `${(n / PASOS.length) * 100}%`;
  }
  ({ agencias: pintarAgencias, pedidos: pintarPedidos, archivo: pintarArchivo, seguimiento: pintarSeguimiento, cobros: () => {} })[paso]?.();
  history.replaceState(null, '', `#${paso}`);
  window.scrollTo(0, 0);
}

// ---------- 1. agencias ----------
function pintarAgencias() {
  const n = estado.catalogo.length;
  $('#estado-agencias').textContent = n ? `Tienes ${n} agencias cargadas.` : 'Aún no cargas agencias.';
  pintarLugares();
  $('#lista-agencias').innerHTML = estado.catalogo.map((a) => `<option value="${esc(a.nombre)}">${esc([a.distrito, a.provincia].filter(Boolean).join(', '))}</option>`).join('');
}

// Departamento → provincia → distrito, con las agencias que reciben envíos ahí.
function pintarLugares() {
  const u = estado.catalogo.length ? json(kit.ubigeo(JSON.stringify(estado.catalogo))) : {};
  $('#por-lugar').hidden = !Object.keys(u).length;
  const opciones = (lista, elegido) => ['<option value="">Todos</option>', ...lista.map((x) => `<option${x === elegido ? ' selected' : ''}>${esc(x)}</option>`)].join('');
  const d = $('#lugar-departamento').value;
  $('#lugar-departamento').innerHTML = opciones(Object.keys(u), d);
  const provs = u[d] || {};
  const p = $('#lugar-provincia').value;
  $('#lugar-provincia').innerHTML = opciones(Object.keys(provs), p);
  const di = $('#lugar-distrito').value;
  $('#lugar-distrito').innerHTML = opciones(provs[p] || [], di);
  const lista = json(kit.agencias_en(JSON.stringify(estado.catalogo), $('#lugar-departamento').value, $('#lugar-provincia').value, $('#lugar-distrito').value));
  $('#agencias-lugar').innerHTML = d ? lista.map((a) => `<li><b>${esc(a.nombre)}</b> · ${esc(a.distrito)}${a.direccion ? ` · ${esc(a.direccion)}` : ''}</li>`).join('') || '<li>No hay agencias que reciban envíos ahí.</li>' : '';
  const ag = estado.catalogo.filter((a) => a.recibe !== false).map((a) => `<option value="${esc(a.id)}">${esc(a.nombre)}</option>`).join('');
  for (const id of ['#cot-origen', '#cot-destino']) { const v = $(id).value; $(id).innerHTML = ag; if (v) $(id).value = v; }
  cotizar();
}

function cotizar() {
  if (!estado.tarifas) { $('#cot-resultado').textContent = 'Carga tus precios o usa los de ejemplo.'; return; }
  const r = json(kit.cotizar(JSON.stringify(estado.tarifas), JSON.stringify(estado.catalogo), $('#cot-paquete').value, $('#cot-origen').value, $('#cot-destino').value));
  $('#cot-resultado').textContent = r.error ? r.error : `${r.precio != null ? `S/ ${r.precio.toFixed(2)}` : 'Sin precio'}. ${r.nota}`;
}

function usarCatalogo(texto) {
  estado.catalogo = json(kit.leer_catalogo(texto));
  guardar();
  pintarAgencias();
  avisar(`Listo: ${estado.catalogo.length} agencias.`);
}

// ---------- 2. pedidos ----------
function revalidar() {
  const problemas = json(kit.validar_pedidos(JSON.stringify(estado.pedidos), JSON.stringify(estado.catalogo)));
  for (const p of estado.pedidos) {
    if (p.estado === 'borrador' || p.estado === 'listo') p.estado = problemas[p.codigo] ? 'borrador' : 'listo';
  }
  return problemas;
}

function pintarPedidos() {
  const problemas = revalidar();
  const listos = estado.pedidos.filter((p) => p.estado === 'listo').length;
  const conProblemas = Object.keys(problemas).filter((c) => estado.pedidos.find((p) => p.codigo === c && !p.guia)).length;
  $('#resumen-pedidos').innerHTML = estado.pedidos.length
    ? `<span class="ok">${listos} listos</span> · <span class="${conProblemas ? 'mal' : ''}">${conProblemas} por corregir</span> · ${estado.pedidos.length} en total`
    : '';
  $('#acciones-pedidos').hidden = !estado.pedidos.length;
  $('#ayuda-tabla').hidden = !conProblemas;
  if (!estado.pedidos.length) { $('#tabla-pedidos').innerHTML = ''; return; }
  $('#tabla-pedidos').innerHTML = `<thead><tr><th>Pedido</th><th>Cliente</th><th>Documento</th><th>Celular</th><th>Agencia de destino</th><th>Clave</th><th>Estado</th></tr></thead>` +
    estado.pedidos.map((p) => {
      const pr = problemas[p.codigo] || [];
      const bloqueado = !!p.guia;
      const sug = (estado.sugerencias[p.codigo] || []).map((s) => s.agencia.nombre);
      return `<tr data-codigo="${esc(p.codigo)}">
        <td><b>${esc(p.codigo)}</b><br><span class="nota">S/ ${Number(p.total).toFixed(2)}</span></td>
        <td data-e="Cliente"><input data-campo="nombre" value="${esc(p.destinatario.nombre)}" ${bloqueado ? 'disabled' : ''}></td>
        <td data-e="Documento"><input data-campo="documento" value="${esc(p.destinatario.documento)}" ${bloqueado ? 'disabled' : ''}></td>
        <td data-e="Celular"><input data-campo="celular" inputmode="tel" value="${esc(p.destinatario.celular)}" ${bloqueado ? 'disabled' : ''}></td>
        <td data-e="Agencia de destino"><input data-campo="agencia" list="lista-agencias" value="${esc(nombreAgencia(p.agencia_destino_id))}" placeholder="${esc(p.agencia_destino_texto || 'Elige agencia')}" ${bloqueado ? 'disabled' : ''}>
            ${!p.agencia_destino_id && sug.length ? `<div class="nota">¿Quisiste decir: ${sug.map((n) => `<a href="#" data-sugerencia="${esc(n)}">${esc(n)}</a>`).join(', ')}?</div>` : ''}</td>
        <td data-e="Clave"><input data-campo="clave" value="${esc(p.clave)}" maxlength="4" inputmode="numeric" ${bloqueado ? 'disabled' : ''}></td>
        <td data-e="Estado" class="${pr.length ? 'mal' : 'ok'}">${esc(ESTADOS[p.estado] || p.estado)}${pr.length ? `<ul class="problemas">${pr.map((x) => `<li>${esc(x.mensaje)}</li>`).join('')}</ul>` : ''}</td>
      </tr>`;
    }).join('');
  guardar();
}

function editarPedido(codigo, campo, valor) {
  const p = estado.pedidos.find((x) => x.codigo === codigo);
  if (!p) return;
  if (campo === 'agencia') {
    const a = estado.catalogo.find((x) => x.nombre === valor);
    p.agencia_destino_id = a ? a.id : null;
    if (!a && valor) avisar('Esa agencia no está en tu lista: elígela de las sugerencias.');
  } else if (campo === 'clave') {
    p.clave = valor.trim() || null;
  } else {
    p.destinatario[campo] = campo === 'nombre' ? (valor.trim() || null) : valor.trim();
  }
  pintarPedidos();
}

async function importarPedidos(bytes, nombre) {
  const r = json(kit.importar_pedidos(bytes, nombre, JSON.stringify(estado.catalogo), ahora()));
  const existentes = new Set(estado.pedidos.map((p) => p.codigo));
  const nuevos = r.pedidos.filter((p) => !existentes.has(p.codigo));
  const repetidos = r.pedidos.length - nuevos.length;
  estado.pedidos.push(...nuevos);
  Object.assign(estado.sugerencias, r.sugerencias);
  const avisos = [...r.avisos, ...r.errores.map((e) => `Fila ${e.fila}: ${e.mensaje}`)];
  if (repetidos) avisos.push(`${repetidos} pedidos ya estaban cargados y no se tocaron.`);
  $('#avisos-pedidos').innerHTML = avisos.length ? `<div class="caja aviso">${avisos.map(esc).join('<br>')}</div>` : '';
  pintarPedidos();
  avisar(`Cargué ${nuevos.length} pedidos.`);
}

function formatoPedidos() {
  const csv = 'codigo;documento;tipo_documento;nombre;celular;agencia;paquete;clave;total;adelanto;detalle\n' +
    'A1B2;45678912;DNI;Rosa Quispe;987654321;Cerro Colorado;PAQUETE S;9812;89.90;30;polo negro M x2\n';
  descargar('formato-pedidos.csv', new TextEncoder().encode('\uFEFF' + csv), 'text/csv');
}

// ---------- 3. archivo para Shalom ----------
function pintarArchivo() {
  $('#origen').value = estado.origen || '';
  $('#estado-plantilla').textContent = estado.plantilla ? `Formato cargado: ${estado.plantillaNombre}.` : 'Aún no subes el formato oficial.';
}

function armarArchivos() {
  if (!estado.plantilla) return avisar('Primero sube el formato oficial que descargas de Shalom Pro.');
  const lote = json(kit.armar_lote(JSON.stringify(estado.pedidos), '{}'));
  const porCodigo = new Map(estado.pedidos.map((p) => [p.codigo, p]));
  const plantilla = deBase64(estado.plantilla);
  const partes = [];
  lote.archivos.forEach((codigos, i) => {
    if (!codigos.length) return;
    const pedidos = codigos.map((c) => porCodigo.get(c));
    const bytes = kit.rellenar_plantilla(plantilla, JSON.stringify(pedidos), JSON.stringify(estado.catalogo), estado.origen || '');
    const res = json(kit.ultimo_resultado());
    if (!bytes.length) throw new Error(res.error || 'No pude llenar el formato.');
    const nombre = `carga-masiva-${i + 1}.xlsx`;
    partes.push({ nombre, bytes, codigos, advertencias: res.advertencias });
  });
  const cont = $('#resultado-archivos');
  cont.innerHTML = partes.length
    ? `<div class="caja"><b>${partes.length} archivo(s) listos.</b> Súbelos uno por uno en Shalom Pro → Registro masivo.<ul>${partes.map((p, i) => `<li><a href="#" data-descarga="${i}">${esc(p.nombre)}</a> · ${p.codigos.length} envíos (${p.codigos.map(esc).join(', ')})${p.advertencias.map((a) => `<br><span class="aviso">${esc(a)}</span>`).join('')}</li>`).join('')}</ul></div>`
    : '<div class="caja">No hay pedidos listos para cargar.</div>';
  if (lote.apartados.length) cont.innerHTML += `<div class="caja mal"><b>Quedaron fuera ${lote.apartados.length} pedidos por datos incompletos:</b> ${lote.apartados.map((a) => esc(a.codigo)).join(', ')}. Corrígelos en el paso 2.</div>`;
  if (lote.duplicados.length) cont.innerHTML += `<div class="caja aviso"><b>Revisa estos pedidos parecidos:</b><ul>${lote.duplicados.map((d) => `<li>${d.codigos.map(esc).join(', ')}: ${esc(d.motivo)}</li>`).join('')}</ul></div>`;
  cont.onclick = (e) => {
    const i = e.target.dataset?.descarga;
    if (i === undefined) return;
    e.preventDefault();
    descargar(partes[i].nombre, partes[i].bytes, 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet');
  };
}

// ---------- 4. seguimiento ----------
function pintarSeguimiento() {
  const alertas = json(kit.alertas(JSON.stringify(estado.pedidos), ahora(), '{}'));
  $('#alertas').innerHTML = alertas.length
    ? alertas.map((a) => `<li class="${esc(a.urgencia)}"><span><b>${esc(a.codigo)}</b> · ${esc(a.mensaje)}</span>${a.tipo === 'avisar_llegada' ? `<button data-whatsapp="${esc(a.codigo)}" data-avisado="1">WhatsApp</button>` : ''}</li>`).join('')
    : '<li>Nada pendiente por hoy.</li>';
  const enCurso = estado.pedidos.filter((p) => !['borrador', 'anulado'].includes(p.estado));
  $('#tabla-seguimiento').innerHTML = enCurso.length
    ? `<thead><tr><th>Pedido</th><th>Agencia</th><th>Guía (N° de orden y código)</th><th>Estado</th><th>Cliente</th></tr></thead>` +
      enCurso.map((p) => {
        const siguientes = json(kit.siguientes_estados(p.estado));
        const saldo = kit.saldo(JSON.stringify(p));
        return `<tr data-codigo="${esc(p.codigo)}">
          <td><b>${esc(p.codigo)}</b><br><span class="nota">${esc(p.destinatario.nombre || p.destinatario.documento)}</span>${saldo > 0 ? `<br><span class="aviso">Saldo S/ ${saldo.toFixed(2)}</span>` : ''}</td>
          <td data-e="Agencia">${esc(nombreAgencia(p.agencia_destino_id))}</td>
          <td data-e="Guía (N° de orden y código)">${p.guia ? `${esc(p.guia.numero)} · ${esc(p.guia.codigo)}` : `<input data-guia="numero" placeholder="N° de orden" inputmode="numeric"> <input data-guia="codigo" placeholder="Código" maxlength="4"> <button data-guardar-guia>Guardar</button>`}</td>
          <td data-e="Estado">${esc(ESTADOS[p.estado])}${siguientes.length && p.guia ? `<br><select data-estado><option value="">Cambiar a…</option>${siguientes.filter((s) => !['borrador', 'listo', 'guia_creada'].includes(s)).map((s) => `<option value="${s}">${esc(ESTADOS[s])}</option>`).join('')}</select>` : ''}</td>
          <td><button class="secundario" data-whatsapp="${esc(p.codigo)}">WhatsApp</button> <button class="secundario" data-rotulo="${esc(p.codigo)}">Rótulo</button></td>
        </tr>`;
      }).join('')
    : '<tr><td class="nota">Cuando tengas pedidos listos aparecerán aquí.</td></tr>';
}

function actualizarPedido(nuevo) {
  const i = estado.pedidos.findIndex((p) => p.codigo === nuevo.codigo);
  if (i >= 0) estado.pedidos[i] = nuevo;
  guardar();
  pintarSeguimiento();
}

function abrirWhatsApp(codigo, marcarAvisado) {
  const p = estado.pedidos.find((x) => x.codigo === codigo);
  const m = json(kit.armar_mensaje(JSON.stringify(p), '', JSON.stringify(estado.catalogo), '{}'));
  if (m.faltan.length) return avisar(`Faltan datos para el mensaje: ${m.faltan.join(', ')}.`);
  window.open(m.enlace, '_blank', 'noopener');
  if (marcarAvisado) {
    p.eventos.push({ estado: p.estado, fecha: ahora(), fuente: 'sistema', detalle: 'aviso_llegada_enviado' });
    guardar();
    pintarSeguimiento();
  }
}

// ---------- 5. cobros ----------
async function conciliar(archivo) {
  const r = json(kit.conciliar(JSON.stringify(estado.pedidos), await leerArchivo(archivo), archivo.name));
  const cont = $('#resultado-cobros');
  cont.innerHTML = `
    <div class="caja"><b class="ok">${r.cruzados.length} pagos cruzados</b><ul>${r.cruzados.map((c) => `<li>${esc(c.movimiento_id)} → ${esc(c.codigo)} · S/ ${c.monto.toFixed(2)} (${c.motivo === 'codigo_en_nota' ? 'código en la nota' : 'único saldo con ese monto'})</li>`).join('')}</ul>
      ${r.cruzados.length ? '<button id="aplicar-cobros">Registrar estos pagos</button>' : ''}</div>
    ${r.dudosos.length ? `<div class="caja aviso"><b>Revisa a mano:</b><ul>${r.dudosos.map((d) => `<li>${esc(d.movimiento_id)} puede ser de ${d.codigos.map(esc).join(' o ')}</li>`).join('')}</ul></div>` : ''}
    ${r.sin_pedido.length ? `<div class="caja">No calzan con ningún saldo: ${r.sin_pedido.map(esc).join(', ')}</div>` : ''}
    ${r.pedidos_sin_pago.length ? `<div class="caja">Siguen con saldo: ${r.pedidos_sin_pago.map(esc).join(', ')}</div>` : ''}`;
  const boton = $('#aplicar-cobros');
  if (boton) boton.onclick = () => {
    for (const c of r.cruzados) {
      const p = estado.pedidos.find((x) => x.codigo === c.codigo);
      p?.pagos.push({ monto: c.monto, fecha: ahora(), medio: 'otro', referencia: `movimiento ${c.movimiento_id}` });
    }
    guardar();
    boton.disabled = true;
    avisar('Pagos registrados.');
  };
}

// ---------- eventos ----------
function conectar() {
  $('#pasos').onclick = (e) => { const b = e.target.closest('[data-paso]'); if (b) irA(b.dataset.paso); };
  document.addEventListener('click', (e) => { const b = e.target.closest('[data-ir]'); if (b) { e.preventDefault(); irA(b.dataset.ir); } });

  $('#archivo-agencias').onchange = async (e) => { const f = e.target.files[0]; if (f) await seguro(async () => usarCatalogo(await f.text())); e.target.value = ''; };
  $('#usar-ejemplo-agencias').onclick = () => seguro(async () => usarCatalogo(await (await fetch('datos/agencias.ejemplo.json')).text()));

  for (const id of ['#lugar-departamento', '#lugar-provincia', '#lugar-distrito']) $(id).onchange = pintarLugares;
  for (const id of ['#cot-paquete', '#cot-origen', '#cot-destino']) $(id).onchange = cotizar;
  $('#archivo-tarifas').onchange = async (e) => { const f = e.target.files[0]; if (f) await seguro(async () => { estado.tarifas = JSON.parse(await f.text()); guardar(); cotizar(); avisar('Precios cargados.'); }); e.target.value = ''; };
  $('#usar-ejemplo-tarifas').onclick = () => seguro(async () => { estado.tarifas = await (await fetch('datos/tarifas.ejemplo.json')).json(); guardar(); cotizar(); });

  $('#archivo-pedidos').onchange = async (e) => { const f = e.target.files[0]; if (f) await seguro(async () => importarPedidos(await leerArchivo(f), f.name)); e.target.value = ''; };
  $('#usar-ejemplo-pedidos').onclick = () => seguro(async () => {
    if (!estado.catalogo.length) usarCatalogo(await (await fetch('datos/agencias.ejemplo.json')).text());
    const bytes = new Uint8Array(await (await fetch('datos/pedidos.ejemplo.csv')).arrayBuffer());
    await importarPedidos(bytes, 'pedidos.ejemplo.csv');
  });
  $('#descargar-formato').onclick = formatoPedidos;
  $('#tabla-pedidos').onchange = (e) => { const fila = e.target.closest('tr'); if (fila && e.target.dataset.campo) editarPedido(fila.dataset.codigo, e.target.dataset.campo, e.target.value); };
  $('#tabla-pedidos').onclick = (e) => {
    const n = e.target.dataset?.sugerencia;
    if (!n) return;
    e.preventDefault();
    editarPedido(e.target.closest('tr').dataset.codigo, 'agencia', n);
  };
  $('#sugerir-claves').onclick = () => {
    let n = 0;
    for (const p of estado.pedidos) if (!p.guia && (!p.clave || json(kit.validar_pedidos(JSON.stringify([p]), JSON.stringify(estado.catalogo)))[p.codigo]?.some((x) => x.campo === 'clave'))) { p.clave = kit.sugerir_clave(p.destinatario.documento); n += 1; }
    pintarPedidos();
    avisar(n ? `Puse clave a ${n} pedidos. Pásasela a cada cliente.` : 'Todos ya tenían una clave válida.');
  };
  $('#borrar-pedidos').onclick = () => {
    if (!confirm('¿Borrar todos los pedidos de este navegador? Guarda una copia antes si los necesitas.')) return;
    estado.pedidos = []; estado.sugerencias = {}; guardar(); pintarPedidos();
  };

  $('#archivo-plantilla').onchange = async (e) => {
    const f = e.target.files[0];
    if (!f) return;
    estado.plantilla = aBase64(await leerArchivo(f));
    estado.plantillaNombre = f.name;
    guardar(); pintarArchivo(); e.target.value = '';
  };
  // Se guarda con cada tecla: así, si el formato termina de cargar mientras escribes, no se borra lo escrito.
  $('#origen').oninput = $('#origen').onchange = (e) => { estado.origen = e.target.value; guardar(); };
  $('#armar-archivos').onclick = () => seguro(armarArchivos);

  $('#tabla-seguimiento').onclick = (e) => {
    const fila = e.target.closest('tr');
    if (!fila) return;
    const p = estado.pedidos.find((x) => x.codigo === fila.dataset.codigo);
    if (e.target.dataset.whatsapp !== undefined) abrirWhatsApp(p.codigo, false);
    if (e.target.dataset.rotulo !== undefined) {
      const pdf = kit.rotulo_pdf(JSON.stringify(p), JSON.stringify(estado.catalogo), estado.origen || '');
      if (pdf.length) descargar(`rotulo-${p.codigo}.pdf`, pdf, 'application/pdf');
    }
    if (e.target.dataset.guardarGuia !== undefined) seguro(() => {
      const numero = fila.querySelector('[data-guia=numero]').value;
      const codigo = fila.querySelector('[data-guia=codigo]').value;
      actualizarPedido(json(kit.registrar_guia(JSON.stringify(p), numero, codigo, ahora())));
      avisar('Guía guardada.');
    });
  };
  $('#tabla-seguimiento').onchange = (e) => {
    if (e.target.dataset.estado === undefined || !e.target.value) return;
    const fila = e.target.closest('tr');
    const p = estado.pedidos.find((x) => x.codigo === fila.dataset.codigo);
    seguro(() => actualizarPedido(json(kit.registrar_estado(JSON.stringify(p), e.target.value, ahora(), ''))));
  };
  $('#alertas').onclick = (e) => { if (e.target.dataset.whatsapp) abrirWhatsApp(e.target.dataset.whatsapp, !!e.target.dataset.avisado); };

  $('#archivo-movimientos').onchange = async (e) => { const f = e.target.files[0]; if (f) await seguro(() => conciliar(f)); e.target.value = ''; };

  $('#exportar').onclick = () => descargar(`shalom-kit-copia-${ahora().slice(0, 10)}.json`, new TextEncoder().encode(JSON.stringify(estado, null, 2)), 'application/json');
  $('#importar').onchange = async (e) => {
    const f = e.target.files[0];
    if (!f) return;
    await seguro(async () => { estado = { ...estado, ...JSON.parse(await f.text()) }; guardar(); irA('pedidos'); avisar('Copia cargada.'); });
    e.target.value = '';
  };
}

/** Ejecuta una acción y muestra el error en pantalla en vez de romper la página. */
async function seguro(fn) {
  try { await fn(); } catch (e) { console.error(e); avisar(e.message || String(e)); }
}

await init();
cargar();
$('#version').textContent = kit.version();
conectar();
irA(location.hash.slice(1) || (estado.pedidos.length ? 'seguimiento' : estado.catalogo.length ? 'pedidos' : 'inicio'));
