/**
 * Panel mínimo en una sola página (HTML + JS sin dependencias).
 * Pide el API_TOKEN una vez y lo guarda en este navegador (localStorage).
 * Muestra alertas del día y pedidos, con botón de WhatsApp por pedido.
 * Todo el texto que viene de la base se escapa antes de pintarlo.
 */
export const PANEL_HTML = `<!doctype html>
<html lang="es"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>shalom-kit</title>
<style>
  :root{font-family:system-ui,sans-serif;color-scheme:light dark}
  body{max-width:960px;margin:0 auto;padding:16px}
  h1{font-size:20px} h2{font-size:16px;margin-top:24px}
  table{width:100%;border-collapse:collapse;font-size:14px}
  td,th{padding:6px;border-bottom:1px solid #8884;text-align:left;vertical-align:top}
  .alta{color:#c0392b} .media{color:#b9770e}
  button,a.btn{font:inherit;padding:4px 8px;border:1px solid #8888;border-radius:6px;background:none;color:inherit;cursor:pointer;text-decoration:none}
  #token{display:none} .vacio{opacity:.6}
</style></head><body>
<h1>Envíos por Shalom</h1>
<form id="token"><label>Token de acceso <input type="password" name="t" required></label> <button>Entrar</button></form>
<section id="app" hidden>
  <h2>Qué hacer hoy</h2><table id="alertas"></table>
  <h2>Pedidos</h2><table id="pedidos"></table>
</section>
<script>
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
let token = localStorage.getItem('shalomkit_token');
const api = async (ruta, op = {}) => {
  const r = await fetch('/api' + ruta, { ...op, headers: { ...(op.headers || {}), authorization: 'Bearer ' + token, 'content-type': 'application/json' } });
  if (r.status === 401) { localStorage.removeItem('shalomkit_token'); location.reload(); }
  return r.json();
};
async function cargar() {
  document.getElementById('app').hidden = false;
  const [alertas, pedidos] = await Promise.all([api('/alertas'), api('/pedidos')]);
  document.getElementById('alertas').innerHTML = alertas.length
    ? alertas.map((a) => '<tr><td class="' + esc(a.urgencia) + '">' + esc(a.codigo) + '</td><td>' + esc(a.mensaje) + '</td><td><button data-msg="' + esc(a.codigo) + '">WhatsApp</button></td></tr>').join('')
    : '<tr><td class="vacio">Nada pendiente.</td></tr>';
  document.getElementById('pedidos').innerHTML = '<tr><th>Pedido</th><th>Estado</th><th>Guía</th><th>Total</th><th></th></tr>' +
    pedidos.map((p) => '<tr><td>' + esc(p.codigo) + '</td><td>' + esc(p.estado) + '</td><td>' + esc(p.guia ? p.guia.numero : '') + '</td><td>S/ ' + Number(p.total).toFixed(2) + '</td><td><button data-msg="' + esc(p.codigo) + '">WhatsApp</button></td></tr>').join('');
}
document.addEventListener('click', async (e) => {
  const cod = e.target.dataset && e.target.dataset.msg;
  if (!cod) return;
  const m = await api('/pedidos/' + encodeURIComponent(cod) + '/mensaje');
  if (m.error) return alert(m.error);
  if (m.faltan && m.faltan.length) return alert('Faltan datos para este mensaje: ' + m.faltan.join(', '));
  window.open(m.enlace, '_blank', 'noopener');
});
document.getElementById('token').addEventListener('submit', (e) => {
  e.preventDefault(); token = new FormData(e.target).get('t'); localStorage.setItem('shalomkit_token', token); location.reload();
});
if (token) cargar(); else document.getElementById('token').style.display = 'block';
</script></body></html>`;
