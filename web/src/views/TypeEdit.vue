<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api,
  toApiError,
  type ApiError,
  type Counter,
  type CustomerRef,
  type DeviceType,
  type DeviceTypeWrite,
  type ParamDef,
  type ParamType,
  type ParamValue,
  type Template,
} from '../api'
import CustomerPicker from '../components/CustomerPicker.vue'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { isAdmin } from '../session'
import { confirmAction, useDebounce } from '../util'

interface Row {
  uid: number
  key: string
  label: string
  type: ParamType
  required: boolean
  default: ParamValue
  optionsText: string
  unit: string
  description: string
}

const PARAM_TYPES: { value: ParamType; label: string }[] = [
  { value: 'text', label: 'Text' },
  { value: 'number', label: 'Číslo' },
  { value: 'integer', label: 'Celé číslo' },
  { value: 'bool', label: 'Ano/Ne' },
  { value: 'date', label: 'Datum' },
  { value: 'enum', label: 'Výběr' },
]
const route = useRoute()
const router = useRouter()

const isNew = computed(() => route.params.id === 'new')
const id = computed(() => (isNew.value ? null : Number(route.params.id)))

const types = ref<DeviceType[]>([])
const counters = ref<Counter[]>([])
const templates = ref<Template[]>([])
const current = ref<DeviceType | null>(null)

const code = ref('')
const name = ref('')
const description = ref('')
const pattern = ref('')
/** 'new' = a new counter named after the type. */
const counterSel = ref<number | 'new'>('new')
const newResetYearly = ref(false)
const newResetPerCustomer = ref(false)
const previewCustomer = ref<CustomerRef | null>(null)
const nextNumber = ref('')
const nextErr = ref('')
const rows = ref<Row[]>([])
const parentIds = ref<number[]>([])
const templateIds = ref<number[]>([])
const defaultTemplateId = ref<number | null>(null)

const loading = ref(true)
const loadErr = ref<ApiError | null>(null)
const err = ref<ApiError | null>(null)
const saving = ref(false)
const saved = ref(false)
let uidSeq = 0

const otherTypes = computed(() => types.value.filter((t) => t.id !== id.value))
const selectedCounter = computed(() =>
  counterSel.value === 'new' ? null : (counters.value.find((c) => c.id === counterSel.value) ?? null),
)
const resets = computed(() =>
  selectedCounter.value
    ? { yearly: selectedCounter.value.reset_yearly, perCustomer: selectedCounter.value.reset_per_customer }
    : { yearly: newResetYearly.value, perCustomer: newResetPerCustomer.value },
)
const requiresCustomer = computed(() => resets.value.perCustomer || pattern.value.includes('{CUST}'))

/** Client-side mirror of the backend pattern rules. */
const patternWarnings = computed(() => {
  const w: string[] = []
  const p = pattern.value
  if (p && !/\{seq(:\d+)?\}/.test(p)) w.push('Vzor musí obsahovat pořadové číslo {seq} nebo {seq:N}.')
  if (resets.value.yearly && !/\{YYYY\}|\{YY\}/.test(p)) w.push('Počítadlo začíná každý rok od 1 – vzor musí obsahovat {YYYY} nebo {YY}.')
  if (resets.value.perCustomer && !p.includes('{CUST}')) w.push('Počítadlo čísluje každého zákazníka zvlášť – vzor musí obsahovat {CUST}.')
  return w
})

function resetLabel(c: { reset_yearly: boolean; reset_per_customer: boolean }): string {
  if (c.reset_yearly && c.reset_per_customer) return 'zákazník zvlášť, každý rok od 1'
  if (c.reset_yearly) return 'každý rok od 1'
  if (c.reset_per_customer) return 'zákazník zvlášť'
  return 'průběžně'
}

function counterUsers(c: Counter): string {
  const others = c.device_types.filter((t) => t.id !== id.value).map((t) => t.code)
  return others.length ? `, sdílí ${others.join(', ')}` : ''
}

/** Example number computed in the browser (a new counter has no state on the server yet). */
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
    .replace(/\{CUST\}/g, previewCustomer.value?.code ?? '{CUST}')
}

let previewSeq = 0
async function runPreview() {
  const my = ++previewSeq
  const p = pattern.value.trim()
  if (!p) {
    nextNumber.value = ''
    nextErr.value = ''
    return
  }
  if (counterSel.value === 'new') {
    nextNumber.value = examplePattern(p)
    nextErr.value = patternWarnings.value[0] ?? ''
    return
  }
  try {
    const r = await api.counters.preview(counterSel.value, p, previewCustomer.value?.id ?? null)
    if (my !== previewSeq) return
    nextNumber.value = r.next
    nextErr.value = ''
  } catch (e) {
    if (my !== previewSeq) return
    nextErr.value = toApiError(e).message
  }
}
const debouncedPreview = useDebounce(runPreview, 300)
watch([pattern, counterSel, newResetYearly, newResetPerCustomer, previewCustomer], () => debouncedPreview())

const selectedTemplates = computed(() => templates.value.filter((t) => templateIds.value.includes(t.id)))

function toRow(p: ParamDef): Row {
  return {
    uid: ++uidSeq,
    key: p.key,
    label: p.label,
    type: p.type,
    required: p.required,
    default: p.default,
    optionsText: (p.options ?? []).join(', '),
    unit: p.unit ?? '',
    description: p.description ?? '',
  }
}

function parseOptions(s: string): string[] {
  return s
    .split(/[,\n]/)
    .map((x) => x.trim())
    .filter(Boolean)
}

function toDef(r: Row): ParamDef {
  let def: ParamValue = r.default
  if (def === '' || def === undefined) def = null
  if (r.type === 'bool' && def === null) def = null
  return {
    key: r.key.trim(),
    label: r.label.trim(),
    type: r.type,
    required: r.required,
    default: def,
    options: r.type === 'enum' ? parseOptions(r.optionsText) : null,
    unit: r.unit.trim(),
    description: r.description.trim(),
  }
}

function fill(t: DeviceType) {
  current.value = t
  code.value = t.code
  name.value = t.name
  description.value = t.description
  pattern.value = t.number_pattern
  counterSel.value = t.counter_id
  rows.value = t.params.map(toRow)
  parentIds.value = [...t.allowed_parent_type_ids]
  templateIds.value = [...t.template_ids]
  defaultTemplateId.value = t.default_template_id
}

onMounted(async () => {
  try {
    const [ty, tp, co] = await Promise.all([api.types.list(), api.templates.list(), api.counters.list()])
    types.value = ty
    templates.value = tp
    counters.value = co
    if (id.value) fill(await api.types.get(id.value))
    void runPreview()
  } catch (e) {
    loadErr.value = toApiError(e)
  } finally {
    loading.value = false
  }
})

function addRow() {
  rows.value.push({
    uid: ++uidSeq,
    key: '',
    label: '',
    type: 'text',
    required: false,
    default: null,
    optionsText: '',
    unit: '',
    description: '',
  })
}

function move(i: number, d: -1 | 1) {
  const j = i + d
  if (j < 0 || j >= rows.value.length) return
  const arr = [...rows.value]
  ;[arr[i], arr[j]] = [arr[j]!, arr[i]!]
  rows.value = arr
}

function removeRow(i: number) {
  rows.value.splice(i, 1)
}

function onTypeChange(r: Row) {
  r.default = null
}

function setDefault(r: Row, e: Event) {
  const el = e.target as HTMLInputElement | HTMLSelectElement
  if (r.type === 'bool') {
    const v = el.value
    r.default = v === '' ? null : v === 'true'
  } else if (r.type === 'number' || r.type === 'integer') {
    const n = r.type === 'integer' ? parseInt(el.value, 10) : parseFloat(el.value)
    r.default = el.value === '' || Number.isNaN(n) ? null : n
  } else {
    r.default = el.value === '' ? null : el.value
  }
}

function rowErr(i: number, f: string): string | undefined {
  const e = err.value
  if (!e) return undefined
  return e.fields[`params.${i}.${f}`] ?? e.fields[`params[${i}].${f}`]
}

function toggleTemplate(tid: number, on: boolean) {
  if (on) {
    if (!templateIds.value.includes(tid)) templateIds.value.push(tid)
    if (defaultTemplateId.value === null) defaultTemplateId.value = tid
  } else {
    templateIds.value = templateIds.value.filter((x) => x !== tid)
    if (defaultTemplateId.value === tid) defaultTemplateId.value = templateIds.value[0] ?? null
  }
}

async function save() {
  saving.value = true
  saved.value = false
  err.value = null
  const body: DeviceTypeWrite = {
    code: code.value.trim(),
    name: name.value.trim(),
    description: description.value,
    number_pattern: pattern.value.trim(),
    counter_id: counterSel.value === 'new' ? null : counterSel.value,
    counter_reset_yearly: newResetYearly.value,
    counter_reset_per_customer: newResetPerCustomer.value,
    params: rows.value.map(toDef),
    allowed_parent_type_ids: parentIds.value,
    template_ids: templateIds.value,
    default_template_id: defaultTemplateId.value,
  }
  try {
    if (isNew.value) {
      const t = await api.types.create(body)
      void router.replace({ name: 'type', params: { id: t.id } })
    } else {
      fill(await api.types.update(id.value!, body))
      saved.value = true
    }
    counters.value = await api.counters.list()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    saving.value = false
  }
}

async function remove() {
  if (!current.value || !confirmAction(`Smazat typ ${current.value.code}?`)) return
  try {
    await api.types.remove(current.value.id)
    void router.push({ name: 'types' })
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div v-if="loading" class="loading">Načítání…</div>
  <ErrorBox v-else-if="loadErr" :error="loadErr" />
  <template v-else>
    <div class="page-head">
      <h1>{{ isNew ? 'Nový typ zařízení' : `Typ ${current?.code}` }}</h1>
      <RouterLink
        v-if="current"
        :to="{ name: 'devices', query: { type_id: current.id } }"
        class="btn"
      >
        Zařízení tohoto typu
      </RouterLink>
      <button v-if="current && isAdmin" type="button" class="btn btn-danger" @click="remove">Smazat</button>
    </div>

    <form @submit.prevent="save">
      <fieldset :disabled="!isAdmin" class="plain">
        <ErrorBox :error="err" list-fields />
        <div v-if="saved" class="alert alert-success">Uloženo.</div>

        <div class="card">
          <h2>Základní údaje</h2>
          <div class="form-grid">
            <div class="field">
              <label for="code">Kód<span class="req">*</span></label>
              <input id="code" v-model="code" type="text" required title="Krátký jedinečný kód typu, např. PLC – podle něj se typ hledá a pojmenuje se jeho nové počítadlo" :aria-invalid="err?.fields.code ? 'true' : undefined" />
              <FieldError :error="err" field="code" />
            </div>
            <div class="field">
              <label for="name">Název<span class="req">*</span></label>
              <input id="name" v-model="name" type="text" required title="Srozumitelný název typu, např. Řídicí jednotka" :aria-invalid="err?.fields.name ? 'true' : undefined" />
              <FieldError :error="err" field="name" />
            </div>
          </div>
          <div class="field desc">
            <label for="description">Popis</label>
            <textarea
              id="description"
              v-model="description"
              rows="2"
              title="Volitelný popis typu pro ostatní uživatele, např. k čemu zařízení slouží"
            />
          </div>
        </div>

        <div class="card">
          <h2>Číslování zařízení</h2>
          <div class="form-grid">
            <div class="field">
              <label for="pattern">Vzor čísla<span class="req">*</span></label>
              <input
                id="pattern"
                v-model="pattern"
                type="text"
                class="mono"
                required
                placeholder="A{YYYY}-{seq:04}"
                title="Z čeho se skládá číslo zařízení: text + zástupné symboly. {seq} pořadové číslo z počítadla ({seq:4} = doplnit nulami na 4 číslice), {YYYY}/{YY} rok, {MM} měsíc, {DD} den, {CUST} kód zákazníka zařízení. Např. A{YYYY}-{seq:04} → A2026-0001"
                :aria-invalid="err?.fields.number_pattern ? 'true' : undefined"
              />
              <span class="hint" v-pre>
                <code>{seq}</code> pořadí, <code>{seq:4}</code> pořadí na 4 číslice, <code>{YYYY}</code>/<code>{YY}</code> rok,
                <code>{MM}</code> měsíc, <code>{DD}</code> den, <code>{CUST}</code> kód zákazníka
              </span>
              <span v-for="w in patternWarnings" :key="w" class="field-error">{{ w }}</span>
              <FieldError :error="err" field="number_pattern" />
            </div>
            <div class="field">
              <label for="counter">Počítadlo<span class="req">*</span></label>
              <select
                id="counter"
                v-model="counterSel"
                title="Odkud se bere pořadové číslo {seq}. Typy se společným počítadlem mají čísla z jedné řady bez opakování; nové počítadlo patří jen tomuto typu."
                :aria-invalid="err?.fields.counter_id ? 'true' : undefined"
              >
                <option value="new">+ Nové počítadlo „{{ code.trim() || 'kód typu' }}“</option>
                <option v-for="c in counters" :key="c.id" :value="c.id">
                  {{ c.name }} ({{ resetLabel(c) }}{{ counterUsers(c) }})
                </option>
              </select>
              <template v-if="counterSel === 'new'">
                <label
                  class="check"
                  title="1. ledna začne počítadlo znovu od 1. Vzor pak musí obsahovat rok {YYYY} nebo {YY}."
                >
                  <input v-model="newResetYearly" type="checkbox" /> každý rok začít znovu od 1
                </label>
                <label
                  class="check"
                  title="Každý zákazník má vlastní řadu od 1. Zařízení pak musí mít zákazníka a vzor musí obsahovat {CUST}."
                >
                  <input v-model="newResetPerCustomer" type="checkbox" /> číslovat každého zákazníka zvlášť
                </label>
              </template>
              <span v-else class="hint">
                Nastavení počítadla se mění v
                <RouterLink :to="{ name: 'counters' }">Počítadlech</RouterLink>.
              </span>
              <FieldError :error="err" field="counter_id" />
            </div>
            <div class="field">
              <span class="label">Další číslo</span>
              <div class="next">
                <strong class="mono">{{ nextNumber || '–' }}</strong>
                <span v-if="counterSel === 'new' && nextNumber" class="muted small">(nové počítadlo začne od 1)</span>
              </div>
              <span v-if="nextErr" class="field-error">{{ nextErr }}</span>
              <template v-if="requiresCustomer">
                <span class="hint">Zařízení tohoto typu musí mít zákazníka. Náhled pro zákazníka:</span>
                <CustomerPicker
                  v-model="previewCustomer"
                  title="Zákazník jen pro náhled dalšího čísla – nic se neukládá"
                />
              </template>
            </div>
          </div>
        </div>

        <div class="card">
          <div class="row head">
            <h2>Parametry</h2>
            <span class="spacer" />
            <button type="button" class="btn btn-sm" @click="addRow">+ Přidat parametr</button>
          </div>
          <div v-if="!rows.length" class="muted">Typ nemá žádné parametry.</div>
          <div v-for="(r, i) in rows" :key="r.uid" class="param-row">
            <div class="order">
              <button type="button" class="btn btn-sm" title="Nahoru" :disabled="i === 0" @click="move(i, -1)">↑</button>
              <button type="button" class="btn btn-sm" title="Dolů" :disabled="i === rows.length - 1" @click="move(i, 1)">↓</button>
            </div>
            <div class="param-fields">
              <div class="field">
                <label>Klíč<span class="req">*</span></label>
                <input v-model="r.key" type="text" required pattern="[A-Za-z_][A-Za-z0-9_]*" class="mono" placeholder="voltage" title="Technický název parametru: písmena bez diakritiky, číslice a _, nezačíná číslicí. V šabloně štítku jako device.params.voltage" :aria-invalid="rowErr(i, 'key') ? 'true' : undefined" />
                <span v-if="rowErr(i, 'key')" class="field-error">{{ rowErr(i, 'key') }}</span>
              </div>
              <div class="field">
                <label>Popisek<span class="req">*</span></label>
                <input v-model="r.label" type="text" required placeholder="Napětí" title="Popisek parametru zobrazený ve formuláři zařízení, např. Napětí" />
                <span v-if="rowErr(i, 'label')" class="field-error">{{ rowErr(i, 'label') }}</span>
              </div>
              <div class="field">
                <label>Typ</label>
                <select v-model="r.type" title="Jaký druh hodnoty parametr drží – podle toho se kontroluje a zobrazí vstup" @change="onTypeChange(r)">
                  <option v-for="pt in PARAM_TYPES" :key="pt.value" :value="pt.value">{{ pt.label }}</option>
                </select>
              </div>
              <div class="field">
                <label>Výchozí hodnota</label>
                <select v-if="r.type === 'bool'" title="Hodnota předvyplněná u nového zařízení (— = nic)" :value="r.default === null ? '' : String(r.default)" @change="setDefault(r, $event)">
                  <option value="">—</option>
                  <option value="true">Ano</option>
                  <option value="false">Ne</option>
                </select>
                <select v-else-if="r.type === 'enum'" title="Možnost předvyplněná u nového zařízení (— = nic)" :value="r.default ?? ''" @change="setDefault(r, $event)">
                  <option value="">—</option>
                  <option v-for="o in parseOptions(r.optionsText)" :key="o" :value="o">{{ o }}</option>
                </select>
                <input
                  v-else
                  :type="r.type === 'number' || r.type === 'integer' ? 'number' : r.type === 'date' ? 'date' : 'text'"
                  :step="r.type === 'integer' ? 1 : 'any'"
                  :value="r.default ?? ''"
                  title="Hodnota předvyplněná u nového zařízení; prázdné = nic"
                  @input="setDefault(r, $event)"
                />
                <span v-if="rowErr(i, 'default')" class="field-error">{{ rowErr(i, 'default') }}</span>
              </div>
              <div class="field">
                <label>Jednotka</label>
                <input v-model="r.unit" type="text" placeholder="V" title="Jednotka zobrazená za hodnotou, např. V, mm, kg (nepovinné)" />
              </div>
              <div class="field check-field">
                <label class="check" title="Zařízení nelze uložit bez vyplnění tohoto parametru"><input v-model="r.required" type="checkbox" /> Povinný</label>
              </div>
              <div v-if="r.type === 'enum'" class="field wide">
                <label>Možnosti (oddělené čárkou)<span class="req">*</span></label>
                <input v-model="r.optionsText" type="text" placeholder="červená, zelená, modrá" title="Povolené hodnoty výběru oddělené čárkou, např. červená, zelená, modrá" />
                <span v-if="rowErr(i, 'options')" class="field-error">{{ rowErr(i, 'options') }}</span>
              </div>
              <div class="field wide">
                <label>Nápověda</label>
                <input v-model="r.description" type="text" title="Text, který se ukáže po najetí myší na parametr ve formuláři zařízení (co vyplnit)" />
              </div>
            </div>
            <div class="remove">
              <button type="button" class="btn btn-sm btn-danger" title="Odebrat" @click="removeRow(i)">✕</button>
            </div>
          </div>
        </div>

        <div class="grid-2">
          <div class="card">
            <h2>Povolené nadřazené typy</h2>
            <p class="muted small">Bez výběru jsou zařízení tohoto typu vždy kořenová.</p>
            <div class="checklist">
              <label v-if="current" class="check" title="Zařízení tohoto typu může být vnořené do jiného zařízení stejného typu">
                <input v-model="parentIds" type="checkbox" :value="current.id" />
                <span><span class="mono">{{ current.code }}</span> – {{ current.name }} <span class="muted">(sám sebe)</span></span>
              </label>
              <label v-for="t in otherTypes" :key="t.id" class="check" :title="`Zařízení tohoto typu může být vnořené do zařízení typu ${t.code}`">
                <input v-model="parentIds" type="checkbox" :value="t.id" />
                <span><span class="mono">{{ t.code }}</span> – {{ t.name }}</span>
              </label>
            </div>
            <FieldError :error="err" field="allowed_parent_type_ids" />
          </div>

          <div class="card">
            <h2>Šablony štítků</h2>
            <div v-if="!templates.length" class="muted">Nejsou definovány žádné šablony.</div>
            <table v-else class="table">
              <thead>
                <tr>
                  <th>Použít</th>
                  <th>Šablona</th>
                  <th>Výchozí</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="t in templates" :key="t.id">
                  <td>
                    <input
                      type="checkbox"
                      title="Šablonu lze použít pro tisk štítků zařízení tohoto typu"
                      :checked="templateIds.includes(t.id)"
                      @change="toggleTemplate(t.id, ($event.target as HTMLInputElement).checked)"
                    />
                  </td>
                  <td>{{ t.name }} <span class="muted small">({{ t.format }}, {{ t.width_mm }}×{{ t.height_mm }} mm)</span></td>
                  <td>
                    <input
                      v-model="defaultTemplateId"
                      type="radio"
                      name="default-tpl"
                      title="Šablona použitá při tisku, když se žádná nevybere"
                      :value="t.id"
                      :disabled="!templateIds.includes(t.id)"
                    />
                  </td>
                </tr>
              </tbody>
            </table>
            <p v-if="selectedTemplates.length && !defaultTemplateId" class="field-error">Zvolte výchozí šablonu.</p>
            <FieldError :error="err" field="template_ids" />
            <FieldError :error="err" field="default_template_id" />
          </div>
        </div>

        <div v-if="isAdmin" class="form-actions">
          <button class="btn btn-primary" :disabled="saving">{{ saving ? 'Ukládám…' : isNew ? 'Vytvořit' : 'Uložit' }}</button>
          <RouterLink :to="{ name: 'types' }" class="btn">Zpět</RouterLink>
        </div>
      </fieldset>
    </form>
  </template>
</template>

<style scoped>
fieldset.plain {
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
}
.head {
  margin-bottom: 8px;
}
.head h2 {
  margin: 0;
}
.desc {
  margin-top: 12px;
}
.param-row {
  display: grid;
  grid-template-columns: auto 1fr auto;
  gap: 12px;
  padding: 12px 0;
  border-top: 1px solid var(--border);
  align-items: start;
}
.order {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding-top: 20px;
}
.remove {
  padding-top: 20px;
}
.param-fields {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
  gap: 8px 12px;
}
.param-fields .wide {
  grid-column: 1 / -1;
}
.check-field {
  justify-content: flex-end;
  padding-bottom: 6px;
}
.next {
  display: flex;
  gap: 8px;
  align-items: baseline;
  min-height: 34px;
  font-size: 1.1em;
}
.checklist {
  display: grid;
  gap: 6px;
  max-height: 320px;
  overflow-y: auto;
}
</style>
