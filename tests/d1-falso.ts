import { DatabaseSync } from 'node:sqlite';

/** D1 de mentira sobre SQLite en memoria, suficiente para probar el Worker. */
export function d1Falso(esquema: string): D1Database {
  const db = new DatabaseSync(':memory:');
  db.exec(esquema);
  const preparar = (sql: string, args: unknown[] = []) => ({
    bind: (...a: unknown[]) => preparar(sql, a),
    first: async () => (db.prepare(sql).get(...(args as never[])) ?? null),
    all: async () => ({ results: db.prepare(sql).all(...(args as never[])) }),
    run: async () => { db.prepare(sql).run(...(args as never[])); return { success: true }; },
  });
  return {
    prepare: (sql: string) => preparar(sql),
    batch: async (stmts: { run: () => Promise<unknown> }[]) => { for (const s of stmts) await s.run(); return []; },
  } as unknown as D1Database;
}
