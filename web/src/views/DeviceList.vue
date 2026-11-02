<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, toApiError, type ApiError, type Customer, type Device, type DeviceType, type Download, type LabelTarget, type Tag, type Template } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import TagChip from '../components/TagChip.vue'
import { isEditor } from '../session'
import { fillWindow, fmtDateTime, prepareWindow, saveFile, useDebounce } from '../util'

const PER_PAGE = 50
const route = useRoute()
const router = useRouter()

const types = ref<DeviceType[]>([])
const templates = ref<Template[]>([])
const customers = ref<Customer[]>([])
const tags = ref<Tag[]>([])
const items = ref<Device[]>([])
const total = ref(0)
const loading = ref(false)
const err = ref<ApiError | null>(null)

const q = ref(String(route.query.q ?? ''))
const typeId = ref<number | null>(route.query.type_id ? Number(route.query.type_id) : null)
const customerId = ref<number | null>(route.query.customer_id ? Number(route.query.customer_id) : null)
const tagId = ref<number | null>(route.query.tag_id ? Number(route.query.tag_id) : null)
const rootOnly = ref(route.query.root === 'true')
const page = ref(Math.max(1, Number(route.query.page ?? 1) || 1))

const selected = ref<Map<number, Device>>(new Map())
const printTemplate = ref<number | null>(null)
const printing = ref(false)
const exporting = ref<string | null>(null)

const pages = computed(() => Math.max(1, Math.ceil(total.value / PER_PAGE)))
const allOnPageSelected = computed(() => items.value.length > 0 && items.value.every((d) => selected.value.has(d.id)))

function filters() {
  return {
    q: q.value.trim() || undefined,
    type_id: typeId.value,
    customer_id: customerId.value,
    tag_id: tagId.value,
    root: rootOnly.value || undefined,
  }
}

async function load() {
  loading.value = true
  err.value = null
  try {
    const r = await api.devices.list({ ...filters(), page: page.value, per_page: PER_PAGE })
    items.value = r.items
    total.value = r.total
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}

function syncQuery() {
  void router.replace({
    query: {
      ...(q.value.trim() ? { q: q.value.trim() } : {}),
      ...(typeId.value ? { type_id: String(typeId.value) } : {}),
      ...(customerId.value ? { customer_id: String(customerId.value) } : {}),
      ...(tagId.value ? { tag_id: String(tagId.value) } : {}),
      ...(rootOnly.value ? { root: 'true' } : {}),
      ...(page.value > 1 ? { page: String(page.value) } : {}),
    },
  })
}

const debouncedSearch = useDebounce(() => {
  page.value = 1
  syncQuery()
  void load()
}, 300)

watch(q, () => debouncedSearch())
watch([typeId, customerId, tagId, rootOnly], () => {
  page.value = 1
  syncQuery()
  void load()
})

function goPage(p: number) {
  page.value = Math.min(Math.max(1, p), pages.value)
  syncQuery()
  void load()
}

function toggle(d: Device) {
  const m = new Map(selected.value)
  if (m.has(d.id)) m.delete(d.id)
  else m.set(d.id, d)
  selected.value = m
}

function toggleAll() {
  const m = new Map(selected.value)
  if (allOnPageSelected.value) items.value.forEach((d) => m.delete(d.id))
  else items.value.forEach((d) => m.set(d.id, d))
  selected.value = m
}

/** Labels go to the selected devices, or to every device matching the filters. */
function labelTarget(): LabelTarget {
  return selected.value.size ? { device_ids: Array.from(selected.value.keys()) } : { filter: filters() }
}
const MAX_LABELS = 1000
const labelCount = computed(() => selected.value.size || total.value)

async function printLabels() {
  if (!labelCount.value) return
  const w = prepareWindow()
  printing.value = true
  err.value = null
  try {
    const html = await api.labels(labelTarget(), printTemplate.value)
    fillWindow(w, html)
  } catch (e) {
    w?.close()
    err.value = toApiError(e)
  } finally {
    printing.value = false
  }
}

/** Runs a download, `what` marks the busy button. */
async function runExport(what: string, fn: () => Promise<Download>) {
  exporting.value = what
  err.value = null
  try {
    saveFile(await fn())
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    exporting.value = null
  }
}

const exportCsv = (excel: boolean) => runExport(excel ? 'xls' : 'csv', () => api.devices.exportCsv(filters(), excel))
const exportPdf = (layout: 'sheet' | 'labels') =>
  runExport(layout, () => api.labelsPdf(labelTarget(), printTemplate.value, layout))
const exportZip = () => runExport('zip', () => api.labelsZip(labelTarget(), printTemplate.value))

onMounted(async () => {
  void load()
  try {
    ;[types.value, templates.value, customers.value, tags.value] = await Promise.all([
      api.types.list(),
      api.templates.list(),
      api.customers.list(),
      api.tags.list(),
    ])
  } catch (e) {
    err.value = toApiError(e)
  }
})
</script>

<template>
  <div class="page-head">
    <h1>Zařízení</h1>
    <RouterLink v-if="isEditor" :to="{ name: 'device-new' }" class="btn btn-primary">
      + Nové zařízení
    </RouterLink>
  </div>

  <div class="card filters">
    <input
      v-model="q"
      type="search"
      placeholder="Hledat číslo nebo popis…"
      class="search"
      title="Filtr seznamu: část čísla zařízení nebo popisu, např. SN-0042"
    />
    <select v-model="typeId" title="Zobrazit jen zařízení vybraného typu">
      <option :value="null">Všechny typy</option>
      <option v-for="t in types" :key="t.id" :value="t.id">{{ t.code }} – {{ t.name }}</option>
    </select>
    <select v-model="customerId" aria-label="Zákazník" title="Zobrazit jen zařízení přiřazená vybranému zákazníkovi">
      <option :value="null">Všichni zákazníci</option>
      <option v-for="c in customers" :key="c.id" :value="c.id">{{ c.code }} – {{ c.name }}{{ c.active ? '' : ' (neaktivní)' }}</option>
    </select>
    <select v-model="tagId" aria-label="Tag" title="Zobrazit jen zařízení označená vybraným tagem">
      <option :value="null">Všechny tagy</option>
      <option v-for="t in tags" :key="t.id" :value="t.id">{{ t.name }}</option>
    </select>
    <label class="check" title="Zobrazit jen zařízení bez nadřazeného zařízení (vrchol stromu sestavy)">
      <input v-model="rootOnly" type="checkbox" /> Jen kořenová
    </label>
    <span class="spacer" />
    <span class="muted small">Celkem {{ total }}</span>
    <button
      type="button"
      class="btn btn-sm"
      :disabled="!!exporting || !total"
      title="Stáhnout všechna zařízení odpovídající filtru jako CSV (UTF-8, oddělovač čárka) – pro skripty a import jinam"
      @click="exportCsv(false)"
    >
      {{ exporting === 'csv' ? 'Exportuji…' : 'CSV' }}
    </button>
    <button
      type="button"
      class="btn btn-sm"
      :disabled="!!exporting || !total"
      title="Stáhnout všechna zařízení odpovídající filtru jako CSV pro Excel (středník, BOM) – otevře se rovnou ve sloupcích; hodí se i pro hromadný tisk v aplikaci Niimbot"
      @click="exportCsv(true)"
    >
      {{ exporting === 'xls' ? 'Exportuji…' : 'CSV pro Excel' }}
    </button>
  </div>

  <div class="card selbar" :class="{ active: selected.size }">
    <template v-if="selected.size">
      <strong>Štítky pro vybraná: {{ selected.size }}</strong>
      <button type="button" class="btn btn-sm btn-link" @click="selected = new Map()">Zrušit výběr</button>
    </template>
    <span v-else title="Bez výběru se štítky vytvoří pro všechna zařízení odpovídající filtru; zaškrtnutím řádků vyberete jen některá">
      Štítky pro všechna podle filtru: <strong>{{ total }}</strong>
      <span v-if="total > MAX_LABELS" class="field-error small">(najednou max. {{ MAX_LABELS }}, zužte filtr)</span>
    </span>
    <span class="spacer" />
    <label class="small muted" for="tpl">Šablona</label>
    <select id="tpl" v-model="printTemplate" title="Šablona štítku pro tisk vybraných zařízení; výchozí = šablona nastavená u typu každého zařízení">
      <option :value="null">Výchozí podle typu</option>
      <option v-for="t in templates" :key="t.id" :value="t.id">{{ t.name }} ({{ t.format }})</option>
    </select>
    <button type="button" class="btn btn-primary" :disabled="printing || !labelCount || labelCount > MAX_LABELS" title="Otevřít štítky v novém okně a vytisknout je z prohlížeče" @click="printLabels">
      {{ printing ? 'Generuji…' : 'Tisknout štítky' }}
    </button>
    <button
      type="button"
      class="btn"
      :disabled="!!exporting || !labelCount || labelCount > MAX_LABELS"
      title="PDF na A4: štítky jako rámečky vedle sebe s ořezovými čarami (jen SVG šablony)"
      @click="exportPdf('sheet')"
    >
      {{ exporting === 'sheet' ? 'Generuji…' : 'PDF A4' }}
    </button>
    <button
      type="button"
      class="btn"
      :disabled="!!exporting || !labelCount || labelCount > MAX_LABELS"
      title="PDF s jedním štítkem na stránku o velikosti štítku – pro tiskárny štítků s ovladačem (Niimbot B1/B21, Brother QL, Zebra, Dymo); tiskněte v měřítku 100 %"
      @click="exportPdf('labels')"
    >
      {{ exporting === 'labels' ? 'Generuji…' : 'PDF na štítkovač' }}
    </button>
    <button
      type="button"
      class="btn"
      :disabled="!!exporting || !labelCount || labelCount > MAX_LABELS"
      title="ZIP se štítky jako SVG/HTML a černobílými PNG v rozlišení 203 dpi (8 bodů/mm) – pro import do aplikace Niimbot, NiimBlue apod."
      @click="exportZip"
    >
      {{ exporting === 'zip' ? 'Generuji…' : 'ZIP (SVG + PNG)' }}
    </button>
  </div>

  <ErrorBox :error="err" />

  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th class="col-check">
              <input type="checkbox" :checked="allOnPageSelected" title="Vybrat / zrušit výběr všech zařízení na této stránce (pro tisk a export štítků)" @change="toggleAll" />
            </th>
            <th>Číslo</th>
            <th>Typ</th>
            <th>Popis</th>
            <th>Zákazník</th>
            <th>Tagy</th>
            <th>Nadřazené</th>
            <th>Změněno</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="d in items" :key="d.id" :class="{ selected: selected.has(d.id) }">
            <td class="col-check">
              <input type="checkbox" :checked="selected.has(d.id)" title="Vybrat zařízení pro tisk a export štítků" @change="toggle(d)" />
            </td>
            <td class="nowrap">
              <RouterLink :to="{ name: 'device', params: { id: d.id } }" class="mono">{{ d.number }}</RouterLink>
            </td>
            <td><span class="badge" :title="d.device_type.name">{{ d.device_type.code }}</span> {{ d.device_type.name }}</td>
            <td class="desc">{{ d.description }}</td>
            <td class="nowrap">
              <span v-if="d.customer" class="mono" :title="d.customer.name">{{ d.customer.code }}</span>
              <span v-else class="muted">–</span>
            </td>
            <td class="tags"><TagChip v-for="t in d.tags" :key="t.id" :tag="t" /></td>
            <td class="nowrap">
              <RouterLink v-if="d.parent" :to="{ name: 'device', params: { id: d.parent.id } }" class="mono">
                {{ d.parent.number }}
              </RouterLink>
              <span v-else class="muted">–</span>
            </td>
            <td class="nowrap muted small">{{ fmtDateTime(d.updated_at) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!items.length" class="empty">Žádná zařízení</div>
  </div>

  <div v-if="pages > 1" class="row pager">
    <button type="button" class="btn btn-sm" :disabled="page <= 1" @click="goPage(1)">«</button>
    <button type="button" class="btn btn-sm" :disabled="page <= 1" @click="goPage(page - 1)">‹ Předchozí</button>
    <span class="muted">Strana {{ page }} / {{ pages }}</span>
    <button type="button" class="btn btn-sm" :disabled="page >= pages" @click="goPage(page + 1)">Další ›</button>
    <button type="button" class="btn btn-sm" :disabled="page >= pages" @click="goPage(pages)">»</button>
  </div>
</template>

<style scoped>
.filters,
.selbar {
  display: flex;
  gap: 10px;
  align-items: center;
  flex-wrap: wrap;
  padding: 10px 12px;
}
.selbar.active {
  background: var(--primary-soft);
  border-color: var(--primary);
}
.search {
  flex: 1 1 260px;
}
.table-card {
  padding: 0;
  overflow: hidden;
}
.desc {
  max-width: 420px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.pager {
  justify-content: center;
}
</style>
