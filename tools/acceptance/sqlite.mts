import { DatabaseSync } from 'node:sqlite'
import { join } from 'node:path'
import { sqliteAdapter } from '../../packages/expo-evidence-kit/example/sqliteAdapter.ts'

// Exercise the same SQL as the Expo app without mocking FTS or transactions.
export function desktopSQLite(directory: string) {
  return sqliteAdapter(async (file) => {
    const db = new DatabaseSync(join(directory, file))
    return {
      async execAsync(sql) {
        db.exec(sql)
      },
      async runAsync(sql, params) {
        return db.prepare(sql).run(...params)
      },
      async getAllAsync<T>(sql: string, params: (number | string | null)[]) {
        return db.prepare(sql).all(...params) as T[]
      },
      async closeAsync() {
        db.close()
      },
    }
  })
}
