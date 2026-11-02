<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { api, toApiError, type ApiError, type Counter, type CustomerRef, type Series } from '../api'
import CustomerPicker from '../components/CustomerPicker.vue'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { isAdmin } from '../session'
import { confirmAction, fmtDate } from '../util'

const series = ref<Series[]>([])
const counters = ref<Counter[]>([])
const previews = reactive<Record<number, string>>({})
const previewCustomer = ref<CustomerRef | null>(null)
const loading = ref(true)
const err = ref<ApiError | null>(null)

function resetLabel(c: { reset_yearly: boolean; reset_per_customer: boolean }): string {
  if (c.reset_yearly && c.reset_per_customer) return 'Pro zákazníka a rok'
  if (c.reset_yearly) return 'Každý rok'
  if (c.reset_per_customer) return 'Pro každého zákazníka'
  return 'Nikdy'
}

const usage = computed(() => {
  const m = new Map<number, Series[]>()
  for (const s of series.value) m.set(s.counter_id, [...(m.get(s.counter_id) ?? []), s])
  return m
})

async function load() {
  try {
    ;[series.value, counters.value] = await Promise.all([api.series.list(), api.counters.list()])
    void loadPreviews()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}

async function loadPreviews() {
  const cid = previewCustomer.value?.id ?? null
  await Promise.all(
    series.value.map(async (s) => {
      try {
        previews[s.id] = (await api.series.preview(s.id, cid)).next
      } catch (e) {
        previews[s.id] = '⚠ ' + toApiError(e).message
      }
    }),
  )
}

watch(previewCustomer, () => void loadPreviews())
onMounted(load)

/** Client-side example of a pattern (for the form hint). */
function examplePattern(p: string, seq = 1): string {
  const d = new Date()
  const pad = (n: number, w: number) => String(n).padStart(w, '0')
  return p
    .replace(/\{seq:(\d+)\}/g, (_, n: string) => pad(seq, Number(n)))
    .replace(/\{seq\}/g, String(seq))
    .replace(/\{YYYY\}/g, String(d.getFullYear()))
    .replace(/\{YY\}/g, pad(d.getFullYear() % 100, 2))
    .replace(/\{MM\}/g, pad(d.getMonth() + 1, 2))
    .replace(/\{DD\}/g, pad(d.getDate(), 2))
    .replace(/\{CUST\}/g, 'ACME')
}

// ---------- series form ----------

const sForm = reactive({
  open: false,
  id: null as number | null,
  code: '',
  name: '',
  pattern: '',
  mode: 'private' as 'private' | 'shared',
  resetYearly: false,
  resetPerCustomer: false,
  counterId: null as number | null,
  busy: false,
  err: null as ApiError | null,
})

/** Warnings mirroring the backend rule (yearly needs {YYYY}/{YY}, per-customer needs {CUST}). */
const patternWarnings = computed(() => {
  const w: string[] = []
  let yearly = sForm.resetYearly
  let perCust = sForm.resetPerCustomer
  if (sForm.mode === 'shared' || sForm.id !== null) {
    const c = counters.value.find((x) => x.id === sForm.counterId)
    yearly = !!c?.reset_yearly
    perCust = !!c?.reset_per_customer
  }
  if (yearly && !/\{YYYY\}|\{YY\}/.test(sForm.pattern)) w.push('Roční počítadlo vyžaduje ve vzoru {YYYY} nebo {YY}.')
  if (perCust && !sForm.pattern.includes('{CUST}')) w.push('Počítadlo po zákaznících vyžaduje ve vzoru {CUST}.')
  return w
})

function newSeries() {
  Object.assign(sForm, {
    open: true,
    id: null,
    code: '',
    name: '',
    pattern: '{YYYY}{seq:04}',
    mode: 'private',
    resetYearly: false,
    resetPerCustomer: false,
    counterId: null,
    err: null,
  })
}

function editSeries(s: Series) {
  Object.assign(sForm, {
    open: true,
    id: s.id,
    code: s.code,
    name: s.name,
    pattern: s.pattern,
    mode: 'shared',
    resetYearly: s.counter.reset_yearly,
    resetPerCustomer: s.counter.reset_per_customer,
    counterId: s.counter_id,
    err: null,
  })
}

async function saveSeries() {
  sForm.busy = true
  sForm.err = null
  try {
    if (sForm.id === null) {
      await api.series.create({
        code: sForm.code.trim(),
        name: sForm.name.trim(),
        pattern: sForm.pattern.trim(),
        ...(sForm.mode === 'shared'
          ? { counter_id: sForm.counterId }
          : { counter_reset_yearly: sForm.resetYearly, counter_reset_per_customer: sForm.resetPerCustomer }),
      })
    } else {
      await api.series.update(sForm.id, {
        code: sForm.code.trim(),
        name: sForm.name.trim(),
        pattern: sForm.pattern.trim(),
        counter_id: sForm.counterId as number,
      })
    }
    sForm.open = false
    await load()
  } catch (e) {
    sForm.err = toApiError(e)
  } finally {
    sForm.busy = false
  }
}

async function deleteSeries(s: Series) {
  if (!confirmAction(`Smazat číselnou řadu ${s.code}?`)) return
  err.value = null
  try {
    await api.series.remove(s.id)
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

// ---------- counter form ----------

const cForm = reactive({
  open: false,
  id: null as number | null,
  name: '',
  resetYearly: false,
  resetPerCustomer: false,
  busy: false,
  err: null as ApiError | null,
})

function newCounter() {
  Object.assign(cForm, { open: true, id: null, name: '', resetYearly: false, resetPerCustomer: false, err: null })
}

function editCounter(c: Counter) {
  Object.assign(cForm, {
    open: true,
    id: c.id,
    name: c.name,
    resetYearly: c.reset_yearly,
    resetPerCustomer: c.reset_per_customer,
    err: null,
  })
}

async function saveCounter() {
  cForm.busy = true
  cForm.err = null
  try {
    const body = { name: cForm.name.trim(), reset_yearly: cForm.resetYearly, reset_per_customer: cForm.resetPerCustomer }
    if (cForm.id === null) await api.counters.create(body)
    else await api.counters.update(cForm.id, body)
    cForm.open = false
    await load()
  } catch (e) {
    cForm.err = toApiError(e)
  } finally {
    cForm.busy = false
  }
}

async function deleteCounter(c: Counter) {
  if (!confirmAction(`Smazat počítadlo ${c.name}?`)) return
  err.value = null
  try {
    await api.counters.remove(c.id)
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

function sortedValues(c: Counter) {
  return [...c.values].sort(
    (a, b) => b.year - a.year || (a.customer?.code ?? '').localeCompare(b.customer?.code ?? ''),
  )
}
</script>

<template>
  <div class="page-head">
    <h1>Číselné řady</h1>
    <button v-if="isAdmin" type="button" class="btn btn-primary" @click="newSeries">+ Nová řada</button>
  </div>
  <ErrorBox :error="err" />

  <form v-if="sForm.open" class="card form" @submit.prevent="saveSeries">
    <h2>{{ sForm.id === null ? 'Nová číselná řada' : `Úprava řady ${sForm.code}` }}</h2>
    <ErrorBox :error="sForm.err" />
    <div class="form-grid">
      <div class="field">
        <label for="s-code">Kód<span class="req">*</span></label>
        <input id="s-code" v-model="sForm.code" type="text" required />
        <FieldError :error="sForm.err" field="code" />
      </div>
      <div class="field">
        <label for="s-name">Název<span class="req">*</span></label>
        <input id="s-name" v-model="sForm.name" type="text" required />
        <FieldError :error="sForm.err" field="name" />
      </div>
      <div class="field">
        <label for="s-pattern">Vzor<span class="req">*</span></label>
        <input id="s-pattern" v-model="sForm.pattern" type="text" class="mono" required />
        <span class="hint">
          <code>{seq}</code>, <code>{seq:N}</code>, <code>{YYYY}</code>, <code>{YY}</code>, <code>{MM}</code>,
          <code>{DD}</code>, <code>{CUST}</code> (kód zákazníka) · např.
          <strong class="mono">{{ examplePattern(sForm.pattern) }}</strong>
        </span>
        <span v-for="w in patternWarnings" :key="w" class="field-error">{{ w }}</span>
        <FieldError :error="sForm.err" field="pattern" />
      </div>
    </div>

    <div class="field">
      <span class="label">Počítadlo</span>
      <template v-if="sForm.id === null">
        <label class="check"><input v-model="sForm.mode" type="radio" value="private" /> Vlastní (nové) počítadlo</label>
        <label class="check">
          <input v-model="sForm.mode" type="radio" value="shared" /> Sdílené s jinou řadou (existující počítadlo)
        </label>
      </template>
      <div v-if="sForm.id === null && sForm.mode === 'private'" class="row resets">
        <span class="small muted">Číslovat od 1:</span>
        <label class="check"><input v-model="sForm.resetYearly" type="checkbox" /> každý rok</label>
        <label class="check"><input v-model="sForm.resetPerCustomer" type="checkbox" /> pro každého zákazníka</label>
      </div>
      <select v-else v-model="sForm.counterId" required>
        <option :value="null" disabled>— vyberte počítadlo —</option>
        <option v-for="c in counters" :key="c.id" :value="c.id">
          {{ c.name }} ({{ resetLabel(c) }}, používá {{ usage.get(c.id)?.length ?? 0 }})
        </option>
      </select>
      <span v-if="sForm.id !== null" class="hint">Změnou počítadla začne řada číslovat podle jiného počítadla.</span>
      <FieldError :error="sForm.err" field="counter_id" />
      <FieldError :error="sForm.err" field="counter_reset_yearly" />
      <FieldError :error="sForm.err" field="counter_reset_per_customer" />
    </div>

    <div class="form-actions">
      <button class="btn btn-primary" :disabled="sForm.busy">Uložit</button>
      <button type="button" class="btn" @click="sForm.open = false">Zrušit</button>
    </div>
  </form>

  <div class="card preview-bar">
    <span class="small muted">Náhled dalšího čísla pro zákazníka:</span>
    <div class="cust"><CustomerPicker v-model="previewCustomer" /></div>
  </div>

  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Kód</th>
            <th>Název</th>
            <th>Vzor</th>
            <th>Počítadlo</th>
            <th>Další číslo</th>
            <th v-if="isAdmin" />
          </tr>
        </thead>
        <tbody>
          <tr v-for="s in series" :key="s.id">
            <td class="mono">{{ s.code }}</td>
            <td>
              {{ s.name }}
              <span v-if="s.requires_customer" class="badge badge-primary" title="Zařízení musí mít zákazníka">
                vyžaduje zákazníka
              </span>
            </td>
            <td class="mono">{{ s.pattern }}</td>
            <td>
              {{ s.counter.name }}
              <span v-if="s.shared_counter" class="badge badge-warning" title="Počítadlo sdílí více řad">sdílené</span>
              <span v-else class="badge">vlastní</span>
              <span v-if="s.counter.reset_yearly" class="badge">roční</span>
              <span v-if="s.counter.reset_per_customer" class="badge">po zákaznících</span>
            </td>
            <td class="mono">{{ previews[s.id] ?? '…' }}</td>
            <td v-if="isAdmin" class="actions">
              <button type="button" class="btn btn-sm" @click="editSeries(s)">Upravit</button>
              <button type="button" class="btn btn-sm btn-danger" @click="deleteSeries(s)">Smazat</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!series.length" class="empty">Zatím žádné řady</div>
  </div>

  <div class="page-head counters-head">
    <h2>Počítadla</h2>
    <span class="spacer" />
    <button v-if="isAdmin" type="button" class="btn" @click="newCounter">+ Nové počítadlo</button>
  </div>

  <form v-if="cForm.open" class="card form" @submit.prevent="saveCounter">
    <h3>{{ cForm.id === null ? 'Nové počítadlo' : 'Úprava počítadla' }}</h3>
    <ErrorBox :error="cForm.err" />
    <div class="field narrow">
      <label for="c-name">Název<span class="req">*</span></label>
      <input id="c-name" v-model="cForm.name" type="text" required />
      <FieldError :error="cForm.err" field="name" />
    </div>
    <div class="row resets">
      <span class="small muted">Číslovat od 1:</span>
      <label class="check"><input v-model="cForm.resetYearly" type="checkbox" /> každý rok</label>
      <label class="check"><input v-model="cForm.resetPerCustomer" type="checkbox" /> pro každého zákazníka</label>
    </div>
    <FieldError :error="cForm.err" field="reset_yearly" />
    <FieldError :error="cForm.err" field="reset_per_customer" />
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="cForm.busy">Uložit</button>
      <button type="button" class="btn" @click="cForm.open = false">Zrušit</button>
    </div>
  </form>

  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Název</th>
            <th>Nulování</th>
            <th>Poslední vydaná čísla</th>
            <th>Používají řady</th>
            <th>Vytvořeno</th>
            <th v-if="isAdmin" />
          </tr>
        </thead>
        <tbody>
          <tr v-for="c in counters" :key="c.id">
            <td>{{ c.name }}</td>
            <td>{{ resetLabel(c) }}</td>
            <td>
              <span v-if="!c.values.length" class="muted">–</span>
              <table v-else class="values">
                <tr v-if="c.reset_yearly || c.reset_per_customer">
                  <th v-if="c.reset_yearly">Rok</th>
                  <th v-if="c.reset_per_customer">Zákazník</th>
                  <th>Číslo</th>
                </tr>
                <tr v-for="v in sortedValues(c)" :key="`${v.year}-${v.customer?.id ?? 0}`">
                  <td v-if="c.reset_yearly">{{ v.year || '–' }}</td>
                  <td v-if="c.reset_per_customer">
                    <span v-if="v.customer" :title="v.customer.name" class="mono">{{ v.customer.code }}</span>
                    <span v-else class="muted">–</span>
                  </td>
                  <td class="mono">{{ v.value }}</td>
                </tr>
              </table>
            </td>
            <td>
              <span v-for="s in usage.get(c.id) ?? []" :key="s.id" class="badge">{{ s.code }}</span>
              <span v-if="!usage.get(c.id)?.length" class="muted">–</span>
            </td>
            <td class="muted small">{{ fmtDate(c.created_at) }}</td>
            <td v-if="isAdmin" class="actions">
              <button type="button" class="btn btn-sm" @click="editCounter(c)">Upravit</button>
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="!!usage.get(c.id)?.length"
                :title="usage.get(c.id)?.length ? 'Počítadlo používá řada' : ''"
                @click="deleteCounter(c)"
              >
                Smazat
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="!loading && !counters.length" class="empty">Zatím žádná počítadla</div>
  </div>
</template>

<style scoped>
.table-card {
  padding: 0;
  overflow: hidden;
}
.counters-head {
  margin-top: 24px;
}
.counters-head h2 {
  margin: 0;
}
.badge + .badge {
  margin-left: 4px;
}
.resets {
  gap: 16px;
}
.narrow {
  max-width: 360px;
}
.preview-bar {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  padding: 10px 12px;
}
.preview-bar .cust {
  flex: 0 1 380px;
}
table.values {
  border-collapse: collapse;
  font-size: 0.88em;
}
table.values th,
table.values td {
  padding: 1px 10px 1px 0;
  border: 0;
  background: none;
  text-align: left;
}
table.values th {
  color: var(--muted);
  font-weight: 600;
}
</style>
