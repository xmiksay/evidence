<script setup lang="ts">
import { nextTick, onMounted, reactive, ref } from 'vue'
import { api, toApiError, type ApiError, type Counter, type CounterValue, type CustomerRef, type Id } from '../api'
import CustomerPicker from '../components/CustomerPicker.vue'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { isAdmin } from '../session'
import { confirmAction, fmtDate } from '../util'

const counters = ref<Counter[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)

type Resets = { reset_yearly: boolean; reset_per_customer: boolean }

function resetLabel(c: Resets): string {
  if (c.reset_yearly && c.reset_per_customer) return 'Každý zákazník zvlášť, každý rok od 1'
  if (c.reset_yearly) return 'Každý rok od 1'
  if (c.reset_per_customer) return 'Každý zákazník zvlášť'
  return 'Průběžně, bez nulování'
}

async function load() {
  try {
    counters.value = await api.counters.list()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}
onMounted(load)

const form = reactive({
  open: false,
  id: null as Id | null,
  name: '',
  resetYearly: false,
  resetPerCustomer: false,
  /** Counter without resets: its single value, editable right in the form. */
  hadResets: false,
  value: 0,
  origValue: 0,
  busy: false,
  err: null as ApiError | null,
})

const formEl = ref<HTMLElement | null>(null)
const valueFormEl = ref<HTMLElement | null>(null)

/** Forms open at the top of the page – bring them into view (the row may be far below). */
function reveal(el: typeof formEl) {
  void nextTick(() => {
    window.scrollTo({ top: 0, behavior: 'smooth' })
    el.value?.querySelector<HTMLElement>('input:not([disabled])')?.focus({ preventScroll: true })
  })
}

/** The single value of a counter without resets (0 = nothing issued yet). */
function singleValue(c: Counter): number {
  return c.values.find((v) => v.year === 0 && !v.customer)?.value ?? 0
}

function newCounter() {
  valueForm.open = false
  Object.assign(form, {
    open: true,
    id: null,
    name: '',
    resetYearly: false,
    resetPerCustomer: false,
    hadResets: false,
    value: 0,
    origValue: 0,
    err: null,
  })
  reveal(formEl)
}

function editCounter(c: Counter) {
  valueForm.open = false
  Object.assign(form, {
    open: true,
    id: c.id,
    name: c.name,
    resetYearly: c.reset_yearly,
    resetPerCustomer: c.reset_per_customer,
    hadResets: c.reset_yearly || c.reset_per_customer,
    value: singleValue(c),
    origValue: singleValue(c),
    err: null,
  })
  reveal(formEl)
}

async function save() {
  form.busy = true
  form.err = null
  try {
    const body = { name: form.name.trim(), reset_yearly: form.resetYearly, reset_per_customer: form.resetPerCustomer }
    const c = form.id === null ? await api.counters.create(body) : await api.counters.update(form.id, body)
    const value = Number(form.value) || 0
    // the single value only makes sense while the counter stays without resets
    if (!form.hadResets && !c.reset_yearly && !c.reset_per_customer && value !== form.origValue)
      await api.counters.setValue(c.id, { year: 0, customer_id: null, value })
    form.open = false
    await load()
  } catch (e) {
    form.err = toApiError(e)
  } finally {
    form.busy = false
  }
}

async function remove(c: Counter) {
  if (!confirmAction(`Smazat počítadlo ${c.name}?`)) return
  err.value = null
  try {
    await api.counters.remove(c.id)
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

/** Override / reset of one counter value (the last issued number of a period). */
const valueForm = reactive({
  open: false,
  counter: null as Counter | null,
  /** Editing an existing period (year and customer fixed). */
  existing: false,
  year: new Date().getFullYear(),
  customer: null as CustomerRef | null,
  value: 0,
  busy: false,
  err: null as ApiError | null,
})

function newValue(c: Counter) {
  form.open = false
  Object.assign(valueForm, {
    open: true,
    counter: c,
    existing: false,
    year: new Date().getFullYear(),
    customer: null,
    value: 0,
    err: null,
  })
  reveal(valueFormEl)
}

function editValue(c: Counter, v: CounterValue) {
  form.open = false
  Object.assign(valueForm, {
    open: true,
    counter: c,
    existing: true,
    year: v.year,
    customer: v.customer,
    value: v.value,
    err: null,
  })
  reveal(valueFormEl)
}

async function saveValue() {
  const c = valueForm.counter
  if (!c) return
  valueForm.busy = true
  valueForm.err = null
  try {
    await api.counters.setValue(c.id, {
      year: Number(valueForm.year) || 0,
      customer_id: valueForm.customer?.id ?? null,
      value: Number(valueForm.value) || 0,
    })
    valueForm.open = false
    await load()
  } catch (e) {
    valueForm.err = toApiError(e)
  } finally {
    valueForm.busy = false
  }
}

function periodLabel(c: Counter, v: CounterValue): string {
  const parts = []
  if (c.reset_yearly) parts.push(String(v.year))
  if (c.reset_per_customer && v.customer) parts.push(v.customer.name)
  return parts.length ? ` (${parts.join(', ')})` : ''
}

async function resetValue(c: Counter, v: CounterValue) {
  if (!confirmAction(`Vynulovat počítadlo ${c.name}${periodLabel(c, v)}? Další zařízení dostane pořadové číslo 1.`))
    return
  err.value = null
  try {
    await api.counters.setValue(c.id, { year: v.year, customer_id: v.customer?.id ?? null, value: 0 })
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

/** Without resets a counter has a single period; it can be added only while it is missing. */
function canAddValue(c: Counter): boolean {
  return c.reset_yearly || c.reset_per_customer || !c.values.length
}

function sortedValues(c: Counter) {
  return [...c.values].sort(
    (a, b) => b.year - a.year || (a.customer?.code ?? '').localeCompare(b.customer?.code ?? ''),
  )
}
</script>

<template>
  <div class="page-head">
    <h1>Počítadla</h1>
    <span class="spacer" />
    <button v-if="isAdmin" type="button" class="btn btn-primary" @click="newCounter">+ Nové počítadlo</button>
  </div>
  <p class="muted intro">
    Počítadlo dodává pořadové číslo <code v-pre>{seq}</code> do vzoru čísla typu zařízení. Typy, které sdílí jedno
    počítadlo, dostávají čísla z jedné řady bez opakování (např. <span class="mono">A001</span>,
    <span class="mono">B002</span>, <span class="mono">A003</span>). Vzor a počítadlo se nastavují u typu zařízení.
  </p>
  <ErrorBox :error="err" />

  <form v-if="form.open" ref="formEl" class="card form" @submit.prevent="save">
    <h2>{{ form.id === null ? 'Nové počítadlo' : `Úprava počítadla ${form.name}` }}</h2>
    <ErrorBox :error="form.err" />
    <div class="field narrow">
      <label for="c-name">Název<span class="req">*</span></label>
      <input
        id="c-name"
        v-model="form.name"
        type="text"
        required
        title="Jedinečný název počítadla, např. „výroba“ nebo „zakázky“ – vybírá se podle něj u typu zařízení"
      />
      <FieldError :error="form.err" field="name" />
    </div>
    <div class="field">
      <span class="label">Kdy začít znovu od 1</span>
      <label
        class="check"
        title="1. ledna začne počítadlo znovu od 1. Vzor čísla musí obsahovat rok {YYYY} nebo {YY}, jinak by se čísla opakovala."
      >
        <input v-model="form.resetYearly" type="checkbox" />
        každý rok <span class="muted small">(vzor musí obsahovat <code v-pre>{YYYY}</code> nebo <code v-pre>{YY}</code>)</span>
      </label>
      <label
        class="check"
        title="Každý zákazník má vlastní řadu od 1. Zařízení pak musí mít zákazníka a vzor musí obsahovat jeho kód {CUST}."
      >
        <input v-model="form.resetPerCustomer" type="checkbox" />
        pro každého zákazníka zvlášť
        <span class="muted small">(zařízení musí mít zákazníka, vzor musí obsahovat <code v-pre>{CUST}</code>)</span>
      </label>
      <span class="hint">Bez zaškrtnutí počítá průběžně a nikdy se nenuluje.</span>
      <FieldError :error="form.err" field="reset_yearly" />
      <FieldError :error="form.err" field="reset_per_customer" />
    </div>
    <div v-if="!form.hadResets && !form.resetYearly && !form.resetPerCustomer" class="field narrow">
      <label for="c-value">Poslední vydané číslo</label>
      <input
        id="c-value"
        v-model.number="form.value"
        type="number"
        min="0"
        step="1"
        title="Pořadové číslo naposledy vydané z tohoto počítadla; další zařízení dostane o 1 vyšší. 0 = začít znovu od 1."
      />
      <span class="hint">
        Další zařízení dostane pořadové číslo <span class="mono">{{ (Number(form.value) || 0) + 1 }}</span>; 0 = začít
        znovu od 1. Nižší hodnota může vést ke kolizi s již vydanými čísly.
      </span>
      <FieldError :error="form.err" field="value" />
    </div>
    <p v-else-if="form.id !== null" class="hint">
      Hodnoty jednotlivých let / zákazníků se upravují a nulují v tabulce ve sloupci „Poslední vydaná čísla“.
    </p>
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="form.busy">Uložit</button>
      <button type="button" class="btn" @click="form.open = false">Zrušit</button>
    </div>
  </form>

  <form v-if="valueForm.open && valueForm.counter" ref="valueFormEl" class="card form" @submit.prevent="saveValue">
    <h2>
      {{ valueForm.existing ? 'Úprava hodnoty' : 'Nová hodnota' }} počítadla {{ valueForm.counter.name }}
    </h2>
    <ErrorBox :error="valueForm.err" />
    <div v-if="valueForm.counter.reset_yearly" class="field narrow">
      <label for="v-year">Rok<span class="req">*</span></label>
      <input
        id="v-year"
        v-model.number="valueForm.year"
        type="number"
        min="1"
        max="9999"
        required
        :disabled="valueForm.existing"
        title="Rok, jehož řadu nastavujete"
      />
      <FieldError :error="valueForm.err" field="year" />
    </div>
    <div v-if="valueForm.counter.reset_per_customer" class="field narrow">
      <span class="label">Zákazník<span class="req">*</span></span>
      <CustomerPicker
        v-model="valueForm.customer"
        :disabled="valueForm.existing"
        :clearable="false"
        :invalid="!!valueForm.err?.fields.customer_id"
      />
      <FieldError :error="valueForm.err" field="customer_id" />
    </div>
    <div class="field narrow">
      <label for="v-value">Poslední vydané číslo<span class="req">*</span></label>
      <input
        id="v-value"
        v-model.number="valueForm.value"
        type="number"
        min="0"
        step="1"
        required
        title="Pořadové číslo naposledy vydané v této řadě; další zařízení dostane o 1 vyšší. 0 = začít znovu od 1."
      />
      <span class="hint">
        Další zařízení dostane pořadové číslo <span class="mono">{{ (Number(valueForm.value) || 0) + 1 }}</span>;
        0 = začít znovu od 1. Pozor, nižší hodnota může vést ke kolizi s již vydanými čísly.
      </span>
      <FieldError :error="valueForm.err" field="value" />
    </div>
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="valueForm.busy">Uložit</button>
      <button type="button" class="btn" @click="valueForm.open = false">Zrušit</button>
    </div>
  </form>

  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Název</th>
            <th>Číslování</th>
            <th>Používají typy</th>
            <th>Poslední vydaná čísla</th>
            <th>Vytvořeno</th>
            <th v-if="isAdmin" />
          </tr>
        </thead>
        <tbody>
          <tr v-for="c in counters" :key="c.id">
            <td>{{ c.name }}</td>
            <td>{{ resetLabel(c) }}</td>
            <td>
              <RouterLink
                v-for="t in c.device_types"
                :key="t.id"
                :to="{ name: 'type', params: { id: t.id } }"
                class="badge"
                :title="t.name"
              >
                {{ t.code }}
              </RouterLink>
              <span v-if="!c.device_types.length" class="muted">–</span>
            </td>
            <td>
              <span v-if="!c.values.length" class="muted">– </span>
              <table v-else class="values">
                <tr v-if="c.reset_yearly || c.reset_per_customer">
                  <th v-if="c.reset_yearly">Rok</th>
                  <th v-if="c.reset_per_customer">Zákazník</th>
                  <th>Číslo</th>
                  <th v-if="isAdmin" />
                </tr>
                <tr v-for="v in sortedValues(c)" :key="`${v.year}-${v.customer?.id ?? 0}`">
                  <td v-if="c.reset_yearly">{{ v.year || '–' }}</td>
                  <td v-if="c.reset_per_customer">
                    <span v-if="v.customer" :title="v.customer.name">{{ v.customer.name }}</span>
                    <span v-else class="muted">–</span>
                  </td>
                  <td class="mono">{{ v.value }}</td>
                  <td v-if="isAdmin" class="value-actions">
                    <button type="button" class="btn btn-link btn-sm" title="Přepsat poslední vydané číslo" @click="editValue(c, v)">
                      upravit
                    </button>
                    <button
                      type="button"
                      class="btn btn-link btn-sm"
                      title="Začít znovu od 1"
                      :disabled="v.value === 0"
                      @click="resetValue(c, v)"
                    >
                      vynulovat
                    </button>
                  </td>
                </tr>
              </table>
              <button
                v-if="isAdmin && canAddValue(c)"
                type="button"
                class="btn btn-link btn-sm"
                :title="c.values.length ? 'Nastavit hodnotu pro další rok / zákazníka' : 'Nastavit poslední vydané číslo'"
                @click="newValue(c)"
              >
                + nastavit hodnotu
              </button>
            </td>
            <td class="muted small">{{ fmtDate(c.created_at) }}</td>
            <td v-if="isAdmin" class="actions">
              <button type="button" class="btn btn-sm" @click="editCounter(c)">Upravit</button>
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="!!c.device_types.length"
                :title="c.device_types.length ? 'Počítadlo používá typ zařízení' : ''"
                @click="remove(c)"
              >
                Smazat
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!counters.length" class="empty">Zatím žádná počítadla – vznikají i při založení typu zařízení.</div>
  </div>
</template>

<style scoped>
.intro {
  max-width: 820px;
  margin: 0 0 16px;
}
.table-card {
  padding: 0;
  overflow: hidden;
}
.narrow {
  max-width: 360px;
}
.badge + .badge {
  margin-left: 4px;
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
.value-actions {
  white-space: nowrap;
}
table.values th {
  color: var(--muted);
  font-weight: 600;
}
</style>
