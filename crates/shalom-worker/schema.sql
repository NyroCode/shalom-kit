-- Esquema D1 de shalom-kit. Cada pedido se guarda como JSON (campo datos)
-- más unas columnas para filtrar rápido. Cambiar el modelo = cambiar
-- crates/shalom-core/src/tipos.rs; aquí solo hay que tocar algo si quieres filtrar por un campo nuevo.
CREATE TABLE IF NOT EXISTS pedidos (
  codigo TEXT PRIMARY KEY,
  estado TEXT NOT NULL,
  documento TEXT,
  numero_guia TEXT,
  actualizado_en TEXT NOT NULL,
  datos TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS pedidos_estado ON pedidos(estado);
CREATE INDEX IF NOT EXISTS pedidos_guia ON pedidos(numero_guia);

CREATE TABLE IF NOT EXISTS agencias (
  id TEXT PRIMARY KEY,
  datos TEXT NOT NULL
);

-- Ajustes de la tienda: webhook (url y secreto) y tabla de tarifas, como JSON.
CREATE TABLE IF NOT EXISTS ajustes (
  clave TEXT PRIMARY KEY,
  valor TEXT NOT NULL
);

-- Registro de cada aviso enviado al webhook (se guardan los últimos).
CREATE TABLE IF NOT EXISTS entregas_webhook (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  id_evento TEXT NOT NULL,
  fecha TEXT NOT NULL,
  url TEXT NOT NULL,
  estado_http INTEGER,
  error TEXT
);
CREATE INDEX IF NOT EXISTS entregas_fecha ON entregas_webhook(fecha);
