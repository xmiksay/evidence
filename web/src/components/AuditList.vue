<script setup lang="ts">
import type { AuditEntry } from '../api'
import { fmtDateTime } from '../util'

defineProps<{ entries: AuditEntry[]; showEntity?: boolean }>()

type Row = { key: string; before: string; after: string; kind: 'add' | 'del' | 'chg' }

function flatten(v: unknown, prefix = '', out: Record<string, string> = {}): Record<string, string> {
  if (v === null || v === undefined) {
    if (prefix) out[prefix] = v === null ? 'null' : ''
    return out
  }
  if (typeof v === 'object' && !Array.isArray(v)) {
    const entries = Object.entries(v as Record<string, unknown>)
    if (!entries.length && prefix) out[prefix] = '{}'
    for (const [k, x] of entries) flatten(x, prefix ? `${prefix}.${k}` : k, out)
    return out
  }
  out[prefix || '(hodnota)'] = typeof v === 'string' ? v : JSON.stringify(v)
  return out
}

function diff(e: AuditEntry): Row[] {
  const b = flatten(e.before)
  const a = flatten(e.after)
  const keys = Array.from(new Set([...Object.keys(b), ...Object.keys(a)]))
  const rows: Row[] = []
  for (const k of keys) {
    const inB = k in b
    const inA = k in a
    if (inB && inA && b[k] === a[k]) continue
    rows.push({ key: k, before: inB ? b[k]! : '', after: inA ? a[k]! : '', kind: !inB ? 'add' : !inA ? 'del' : 'chg' })
  }
  return rows.filter((r) => !['updated_at', 'updated_by'].includes(r.key) || e.action !== 'update')
}

const ACTIONS = { create: 'Vytvoření', update: 'Úprava', delete: 'Smazání', backup: 'Záloha', restore: 'Obnova' } as const
const BADGE = {
  create: 'badge-success',
  update: 'badge-primary',
  delete: 'badge-danger',
  backup: 'badge-primary',
  restore: 'badge-warning',
} as const
</script>

<template>
  <div v-if="!entries.length" class="empty">Žádné záznamy</div>
  <div v-for="e in entries" :key="e.id" class="entry">
    <div class="row head">
      <span class="badge" :class="BADGE[e.action]">{{ ACTIONS[e.action] ?? e.action }}</span>
      <span v-if="showEntity" class="mono">{{ e.entity }} #{{ e.entity_id }}</span>
      <strong>{{ e.actor }}</strong>
      <span class="spacer" />
      <span class="muted small">{{ fmtDateTime(e.at) }}</span>
    </div>
    <details :open="e.action === 'update'">
      <summary class="muted small">Změny ({{ diff(e).length }})</summary>
      <div class="table-wrap">
        <table class="table diff">
          <thead>
            <tr>
              <th>Pole</th>
              <th>Před</th>
              <th>Po</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in diff(e)" :key="r.key">
              <td class="mono">{{ r.key }}</td>
              <td :class="{ del: r.kind !== 'add' }">{{ r.before }}</td>
              <td :class="{ add: r.kind !== 'del' }">{{ r.after }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </details>
  </div>
</template>

<style scoped>
.entry {
  border-bottom: 1px solid var(--border);
  padding: 8px 0;
}
.entry:last-child {
  border-bottom: 0;
}
.head {
  margin-bottom: 4px;
}
.diff td {
  font-size: 0.9em;
  overflow-wrap: anywhere;
  vertical-align: top;
}
td.del {
  background: var(--diff-del);
}
td.add {
  background: var(--diff-add);
}
summary {
  cursor: pointer;
}
</style>
