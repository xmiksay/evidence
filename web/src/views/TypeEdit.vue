<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api,
  toApiError,
  type ApiError,
  type DeviceType,
  type DeviceTypeWrite,
  type ParamDef,
  type ParamType,
  type ParamValue,
  type Series,
  type Template,
} from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { isAdmin } from '../session'
import { confirmAction } from '../util'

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
const series = ref<Series[]>([])
const templates = ref<Template[]>([])
const current = ref<DeviceType | null>(null)

const code = ref('')
const name = ref('')
const description = ref('')
const seriesId = ref<number | null>(null)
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
  seriesId.value = t.series_id
  rows.value = t.params.map(toRow)
  parentIds.value = [...t.allowed_parent_type_ids]
  templateIds.value = [...t.template_ids]
  defaultTemplateId.value = t.default_template_id
}

onMounted(async () => {
  try {
    const [ty, tp] = await Promise.all([api.types.list(), api.templates.list()])
    types.value = ty
    templates.value = tp
    try {
      series.value = await api.series.list()
    } catch {
      /* not readable for non-admins */
    }
    if (id.value) fill(await api.types.get(id.value))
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
    series_id: seriesId.value as number,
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
              <input id="code" v-model="code" type="text" required :aria-invalid="err?.fields.code ? 'true' : undefined" />
              <FieldError :error="err" field="code" />
            </div>
            <div class="field">
              <label for="name">Název<span class="req">*</span></label>
              <input id="name" v-model="name" type="text" required :aria-invalid="err?.fields.name ? 'true' : undefined" />
              <FieldError :error="err" field="name" />
            </div>
            <div class="field">
              <label for="series">Číselná řada<span class="req">*</span></label>
              <select id="series" v-model="seriesId" required :aria-invalid="err?.fields.series_id ? 'true' : undefined">
                <option :value="null" disabled>— vyberte —</option>
                <option v-for="s in series" :key="s.id" :value="s.id">{{ s.code }} – {{ s.name }} ({{ s.pattern }})</option>
                <option v-if="seriesId && !series.some((s) => s.id === seriesId)" :value="seriesId">#{{ seriesId }}</option>
              </select>
              <span v-if="current?.requires_customer && current.series_id === seriesId" class="hint">
                Řada vyžaduje zákazníka – zařízení tohoto typu musí mít zákazníka.
              </span>
              <FieldError :error="err" field="series_id" />
            </div>
          </div>
          <div class="field desc">
            <label for="description">Popis</label>
            <textarea id="description" v-model="description" rows="2" />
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
                <input v-model="r.key" type="text" required pattern="[A-Za-z_][A-Za-z0-9_]*" class="mono" placeholder="voltage" :aria-invalid="rowErr(i, 'key') ? 'true' : undefined" />
                <span v-if="rowErr(i, 'key')" class="field-error">{{ rowErr(i, 'key') }}</span>
              </div>
              <div class="field">
                <label>Popisek<span class="req">*</span></label>
                <input v-model="r.label" type="text" required placeholder="Napětí" />
                <span v-if="rowErr(i, 'label')" class="field-error">{{ rowErr(i, 'label') }}</span>
              </div>
              <div class="field">
                <label>Typ</label>
                <select v-model="r.type" @change="onTypeChange(r)">
                  <option v-for="pt in PARAM_TYPES" :key="pt.value" :value="pt.value">{{ pt.label }}</option>
                </select>
              </div>
              <div class="field">
                <label>Výchozí hodnota</label>
                <select v-if="r.type === 'bool'" :value="r.default === null ? '' : String(r.default)" @change="setDefault(r, $event)">
                  <option value="">—</option>
                  <option value="true">Ano</option>
                  <option value="false">Ne</option>
                </select>
                <select v-else-if="r.type === 'enum'" :value="r.default ?? ''" @change="setDefault(r, $event)">
                  <option value="">—</option>
                  <option v-for="o in parseOptions(r.optionsText)" :key="o" :value="o">{{ o }}</option>
                </select>
                <input
                  v-else
                  :type="r.type === 'number' || r.type === 'integer' ? 'number' : r.type === 'date' ? 'date' : 'text'"
                  :step="r.type === 'integer' ? 1 : 'any'"
                  :value="r.default ?? ''"
                  @input="setDefault(r, $event)"
                />
                <span v-if="rowErr(i, 'default')" class="field-error">{{ rowErr(i, 'default') }}</span>
              </div>
              <div class="field">
                <label>Jednotka</label>
                <input v-model="r.unit" type="text" placeholder="V" />
              </div>
              <div class="field check-field">
                <label class="check"><input v-model="r.required" type="checkbox" /> Povinný</label>
              </div>
              <div v-if="r.type === 'enum'" class="field wide">
                <label>Možnosti (oddělené čárkou)<span class="req">*</span></label>
                <input v-model="r.optionsText" type="text" placeholder="červená, zelená, modrá" />
                <span v-if="rowErr(i, 'options')" class="field-error">{{ rowErr(i, 'options') }}</span>
              </div>
              <div class="field wide">
                <label>Nápověda</label>
                <input v-model="r.description" type="text" />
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
              <label v-if="current" class="check">
                <input v-model="parentIds" type="checkbox" :value="current.id" />
                <span><span class="mono">{{ current.code }}</span> – {{ current.name }} <span class="muted">(sám sebe)</span></span>
              </label>
              <label v-for="t in otherTypes" :key="t.id" class="check">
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
.checklist {
  display: grid;
  gap: 6px;
  max-height: 320px;
  overflow-y: auto;
}
</style>
