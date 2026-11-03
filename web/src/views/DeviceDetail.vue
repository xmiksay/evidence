<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  api,
  toApiError,
  type CustomerRef,
  type Tag,
  type ApiError,
  type Attachment,
  type AuditEntry,
  type Comment,
  type Device,
  type DeviceRef,
  type DeviceType,
  type ParamValue,
  type Template,
  type Id,
} from '../api'
import AttachmentList from '../components/AttachmentList.vue'
import AuditList from '../components/AuditList.vue'
import DeviceComments from '../components/DeviceComments.vue'
import CustomerPicker from '../components/CustomerPicker.vue'
import TagPicker from '../components/TagPicker.vue'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import ParamInput from '../components/ParamInput.vue'
import RefPicker from '../components/RefPicker.vue'
import { isEditor } from '../session'
import { confirmAction, fillWindow, fmtDateTime, prepareWindow } from '../util'

const route = useRoute()
const router = useRouter()

const id = computed(() => (route.params.id ? String(route.params.id) : null))
const isNew = computed(() => id.value === null)

const types = ref<DeviceType[]>([])
const templates = ref<Template[]>([])
const tags = ref<Tag[]>([])
const device = ref<Device | null>(null)
const audit = ref<AuditEntry[]>([])
const comments = ref<Comment[]>([])
const attachments = ref<Attachment[]>([])
const filesErr = ref<ApiError | null>(null)
const uploading = ref(false)

const typeId = ref<Id | null>(null)
const description = ref('')
const number = ref('')
const params = ref<Record<string, ParamValue>>({})
const parent = ref<DeviceRef | null>(null)
const customer = ref<CustomerRef | null>(null)
const tagIds = ref<Id[]>([])

const loading = ref(true)
const loadErr = ref<ApiError | null>(null)
const err = ref<ApiError | null>(null)
const saving = ref(false)
const saved = ref(false)
const version = ref(0) // cache-buster for label / graph images

const labelTemplate = ref<Id | null>(null)
const graphScope = ref<'subtree' | 'tree'>('subtree')

const type = computed(() => types.value.find((t) => t.id === typeId.value) ?? null)
const readonly = computed(() => !isEditor.value)
/** Customer is part of the number → required on create, fixed afterwards. */
const requiresCustomer = computed(() => !!type.value?.requires_customer)
const customerLocked = computed(() => !isNew.value && requiresCustomer.value)

/** Number a new device would get (preview, nothing is consumed). */
const nextNumber = ref('')
let nextSeq = 0
watch([typeId, customer], async () => {
  const my = ++nextSeq
  if (!isNew.value || !typeId.value) {
    nextNumber.value = ''
    return
  }
  try {
    const r = await api.types.nextNumber(typeId.value, customer.value?.id ?? null)
    if (my === nextSeq) nextNumber.value = r.next
  } catch {
    if (my === nextSeq) nextNumber.value = ''
  }
})
const isRootType = computed(() => !!type.value && type.value.allowed_parent_type_ids.length === 0)
const allowedParentTypes = computed(() =>
  type.value ? types.value.filter((t) => type.value!.allowed_parent_type_ids.includes(t.id)) : [],
)
const extraParams = computed(() => {
  const known = new Set(type.value?.params.map((p) => p.key) ?? [])
  return Object.entries(params.value).filter(([k]) => !known.has(k))
})

const typeTemplates = computed(() => {
  const t = type.value
  if (!t || !t.template_ids.length) return templates.value
  return templates.value.filter((x) => t.template_ids.includes(x.id))
})
const effectiveTemplate = computed(
  () =>
    templates.value.find((t) => t.id === labelTemplate.value) ??
    templates.value.find((t) => t.id === type.value?.default_template_id) ??
    typeTemplates.value[0] ??
    null,
)
const labelUrl = computed(() =>
  device.value && effectiveTemplate.value
    ? `${api.devices.labelUrl(device.value.id, effectiveTemplate.value.id)}&v=${version.value}`
    : '',
)
const graphUrl = computed(() =>
  device.value ? `${api.devices.graphSvgUrl(device.value.id, graphScope.value)}&v=${version.value}` : '',
)

function initParams(t: DeviceType, existing: Record<string, ParamValue> = {}) {
  const p: Record<string, ParamValue> = { ...existing }
  for (const def of t.params) {
    if (!(def.key in p)) p[def.key] = def.default ?? (def.type === 'bool' ? false : null)
  }
  params.value = p
}

function fillFromDevice(d: Device) {
  device.value = d
  number.value = d.number
  typeId.value = d.device_type.id
  description.value = d.description
  parent.value = d.parent
  customer.value = d.customer
  tagIds.value = d.tags.map((t) => t.id)
  const t = types.value.find((x) => x.id === d.device_type.id)
  if (t) initParams(t, d.params)
  else params.value = { ...d.params }
}

async function loadAudit() {
  if (!id.value) return
  try {
    audit.value = await api.devices.audit(id.value)
  } catch {
    audit.value = []
  }
}

/** Comments (with their files) and all files of the device. */
async function loadDiscussion() {
  if (!id.value) return
  try {
    ;[comments.value, attachments.value] = await Promise.all([
      api.devices.comments(id.value),
      api.devices.attachments(id.value),
    ])
  } catch (e) {
    filesErr.value = toApiError(e)
  }
}

async function uploadFiles(e: Event) {
  const input = e.target as HTMLInputElement
  const picked = Array.from(input.files ?? [])
  if (!picked.length || !id.value) return
  uploading.value = true
  filesErr.value = null
  try {
    await api.devices.upload(id.value, picked)
    await loadDiscussion()
  } catch (x) {
    filesErr.value = toApiError(x)
  } finally {
    uploading.value = false
    input.value = ''
  }
}

async function removeAttachment(a: Attachment) {
  if (!confirmAction(`Smazat přílohu ${a.file_name}?`)) return
  filesErr.value = null
  try {
    await api.attachments.remove(a.id)
    await loadDiscussion()
  } catch (e) {
    filesErr.value = toApiError(e)
  }
}

onMounted(async () => {
  loading.value = true
  try {
    ;[types.value, templates.value, tags.value] = await Promise.all([
      api.types.list(),
      api.templates.list(),
      api.tags.list(),
    ])
    if (id.value) {
      fillFromDevice(await api.devices.get(id.value))
      void loadAudit()
      void loadDiscussion()
    } else {
      const qt = typeof route.query.type_id === 'string' ? route.query.type_id : ''
      if (qt && types.value.some((t) => t.id === qt)) typeId.value = qt
      const qp = typeof route.query.parent_id === 'string' ? route.query.parent_id : ''
      if (qp) {
        try {
          const p = await api.devices.get(qp)
          parent.value = { id: p.id, number: p.number, description: p.description, device_type: p.device_type }
          customer.value = p.customer
        } catch {
          /* ignore */
        }
      }
    }
  } catch (e) {
    loadErr.value = toApiError(e)
  } finally {
    loading.value = false
  }
})

watch(typeId, (nv, ov) => {
  if (!isNew.value || nv === ov) return
  const t = type.value
  if (t) initParams(t)
  else params.value = {}
  if (parent.value && t && !t.allowed_parent_type_ids.includes(parent.value.device_type.id)) parent.value = null
})

// New device: prefill the customer from the chosen parent (still changeable).
watch(parent, async (nv, ov) => {
  if (!isNew.value || loading.value || !nv || nv.id === ov?.id) return
  try {
    const p = await api.devices.get(nv.id)
    if (parent.value?.id === nv.id) customer.value = p.customer
  } catch {
    /* ignore */
  }
})

function searchParents(q: string) {
  return api.devices.parentCandidates(typeId.value!, id.value, q)
}

function cleanParams(): Record<string, ParamValue> {
  const out: Record<string, ParamValue> = {}
  for (const [k, v] of Object.entries(params.value)) {
    out[k] = typeof v === 'string' && v.trim() === '' ? null : v
  }
  return out
}

async function save() {
  saving.value = true
  saved.value = false
  err.value = null
  try {
    if (isNew.value) {
      if (!typeId.value) throw new Error('Vyberte typ zařízení')
      const d = await api.devices.create({
        device_type_id: typeId.value,
        parent_id: parent.value?.id ?? null,
        // always explicit: the form already prefilled the parent's customer
        customer_id: customer.value?.id ?? null,
        tag_ids: tagIds.value,
        description: description.value,
        params: cleanParams(),
      })
      void router.replace({ name: 'device', params: { id: d.id } })
    } else {
      const d = await api.devices.update(id.value!, {
        number: number.value.trim(),
        parent_id: parent.value?.id ?? null,
        customer_id: customer.value?.id ?? null,
        tag_ids: tagIds.value,
        description: description.value,
        params: cleanParams(),
      })
      // the PUT result may lack ancestors/children – reload detail
      fillFromDevice(d.ancestors && d.children ? d : await api.devices.get(id.value!))
      version.value++
      saved.value = true
      void loadAudit()
    }
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    saving.value = false
  }
}

async function remove() {
  if (!device.value || !confirmAction(`Opravdu smazat zařízení ${device.value.number}?`)) return
  err.value = null
  try {
    await api.devices.remove(device.value.id)
    void router.push({ name: 'devices' })
  } catch (e) {
    err.value = toApiError(e)
  }
}

async function printLabel() {
  if (!device.value) return
  const w = prepareWindow()
  try {
    fillWindow(w, await api.labels({ device_ids: [device.value.id] }, effectiveTemplate.value?.id ?? null))
  } catch (e) {
    w?.close()
    err.value = toApiError(e)
  }
}

function paramError(key: string): string | undefined {
  return err.value?.fields[`params.${key}`]
}
</script>

<template>
  <div v-if="loading" class="loading">Načítání…</div>
  <ErrorBox v-else-if="loadErr" :error="loadErr" />

  <template v-else>
    <!-- header -->
    <div v-if="device?.ancestors?.length" class="breadcrumb">
      <template v-for="a in device.ancestors" :key="a.id">
        <RouterLink :to="{ name: 'device', params: { id: a.id } }" :title="a.description">
          <span class="mono">{{ a.number }}</span> <span class="small">({{ a.device_type.code }})</span>
        </RouterLink>
        <span class="sep">›</span>
      </template>
      <span class="mono">{{ device.number }}</span>
    </div>
    <div class="page-head">
      <h1 v-if="device">
        <span class="mono">{{ device.number }}</span>
        <span class="badge type-badge" :title="device.device_type.name">{{ device.device_type.code }}</span>
      </h1>
      <h1 v-else>Nové zařízení</h1>
      <RouterLink
        v-if="device && isEditor"
        :to="{ name: 'device-new', query: { parent_id: device.id } }"
        class="btn"
      >
        + Podřízené zařízení
      </RouterLink>
      <button v-if="device && isEditor" type="button" class="btn btn-danger" @click="remove">Smazat</button>
    </div>

    <div class="grid-2">
      <!-- form -->
      <div>
        <form class="card form" @submit.prevent="save">
          <h2>Údaje</h2>
          <ErrorBox :error="err" />
          <div v-if="saved" class="alert alert-success">Uloženo.</div>

          <div class="field">
            <label for="type">Typ zařízení<span v-if="isNew" class="req">*</span></label>
            <select
              v-if="isNew"
              id="type"
              v-model="typeId"
              required
              :aria-invalid="err?.fields.device_type_id ? 'true' : undefined"
              title="Typ zařízení určuje jeho parametry, povolená nadřazená zařízení a šablonu štítku; po vytvoření ho nelze změnit"
            >
              <option :value="null" disabled>— vyberte typ —</option>
              <option v-for="t in types" :key="t.id" :value="t.id">{{ t.code }} – {{ t.name }}</option>
            </select>
            <div v-else>{{ device?.device_type.code }} – {{ device?.device_type.name }}</div>
            <span v-if="type?.description" class="hint">{{ type.description }}</span>
            <FieldError :error="err" field="device_type_id" />
          </div>

          <div v-if="device" class="field">
            <label for="number">Číslo<span v-if="!readonly" class="req">*</span></label>
            <input
              v-if="!readonly"
              id="number"
              v-model="number"
              type="text"
              class="mono"
              required
              :aria-invalid="err?.fields.number ? 'true' : undefined"
              title="Číslo přidělené z počítadla; lze ho ručně přepsat, musí ale zůstat jedinečné. Počítadlo se tím nemění."
            />
            <div v-else class="mono">{{ device.number }}</div>
            <span v-if="!readonly && number.trim() !== device.number" class="hint">
              Číslo se změní z <span class="mono">{{ device.number }}</span>; počítadlo zůstane beze změny.
            </span>
            <FieldError :error="err" field="number" />
          </div>
          <div v-else class="field">
            <span class="label">Číslo</span>
            <div><span class="mono">{{ nextNumber || '–' }}</span> <span class="muted small">(přidělí se při uložení)</span></div>
          </div>

          <div class="field">
            <label for="desc">Popis</label>
            <textarea
              id="desc"
              v-model="description"
              rows="2"
              :disabled="readonly"
              :aria-invalid="err?.fields.description ? 'true' : undefined"
              title="Volný popis zařízení, např. umístění nebo účel (Rozvaděč R2, 2. patro) – nepovinné"
            />
            <FieldError :error="err" field="description" />
          </div>

          <template v-if="type">
            <div class="field">
              <span class="label">Nadřazené zařízení</span>
              <p v-if="isRootType" class="muted small">Zařízení tohoto typu je vždy kořenové.</p>
              <template v-else>
                <RefPicker
                  v-model="parent"
                  :search="searchParents"
                  :disabled="readonly"
                  :reload-key="typeId"
                  :invalid="!!err?.fields.parent_id"
                  :title="`Zařízení, do kterého toto patří (sestava); hledejte podle čísla nebo popisu. Povolené typy: ${allowedParentTypes.map((t) => t.code).join(', ') || '–'}`"
                />
                <span class="hint">Povolené typy: {{ allowedParentTypes.map((t) => t.code).join(', ') || '–' }}</span>
              </template>
              <FieldError :error="err" field="parent_id" />
            </div>

            <div class="field">
              <span class="label">Zákazník<span v-if="requiresCustomer && isNew" class="req">*</span></span>
              <CustomerPicker
                v-model="customer"
                :disabled="readonly || customerLocked"
                :clearable="!requiresCustomer"
                :invalid="!!err?.fields.customer_id"
                title="Zákazník, kterému zařízení patří; hledejte podle kódu, názvu nebo IČO (nabízí se jen aktivní zákazníci)"
              />
              <span v-if="customerLocked" class="hint">Zákazník je součástí čísla zařízení a nelze jej změnit.</span>
              <span v-else-if="requiresCustomer" class="hint">Typ čísluje podle zákazníka – zákazník je povinný.</span>
              <span v-else-if="isNew && parent" class="hint">Předvyplněno podle nadřazeného zařízení.</span>
              <FieldError :error="err" field="customer_id" />
            </div>

            <div class="field">
              <span class="label">Tagy</span>
              <TagPicker
                v-model="tagIds"
                :tags="tags"
                :disabled="readonly"
                title="Štítky pro třídění a filtrování; začněte psát název tagu a vyberte ho (Enter přidá první nabídku)"
              />
              <FieldError :error="err" field="tag_ids" />
            </div>

            <h3 v-if="type.params.length" class="params-title">Parametry</h3>
            <div v-if="type.params.length" class="form-grid">
              <ParamInput
                v-for="def in type.params"
                :key="def.key"
                v-model="params[def.key]"
                :def="def"
                :error="paramError(def.key)"
                :disabled="readonly"
              />
            </div>
            <div v-if="extraParams.length" class="extra">
              <span class="label small muted">Parametry mimo schéma typu</span>
              <dl class="props">
                <template v-for="[k, v] in extraParams" :key="k">
                  <dt class="mono">{{ k }}</dt>
                  <dd>{{ v }}</dd>
                </template>
              </dl>
            </div>
            <FieldError :error="err" field="params" />
          </template>

          <div v-if="!readonly" class="form-actions">
            <button class="btn btn-primary" :disabled="saving || !typeId || (isNew && requiresCustomer && !customer)">
              {{ saving ? 'Ukládám…' : isNew ? 'Vytvořit' : 'Uložit' }}
            </button>
            <RouterLink :to="{ name: 'devices' }" class="btn">Zpět na seznam</RouterLink>
          </div>
        </form>

        <div v-if="device" class="card">
          <h2>Podřízená zařízení <span class="muted small">({{ device.children?.length ?? 0 }})</span></h2>
          <div v-if="!device.children?.length" class="muted">Žádná</div>
          <table v-else class="table">
            <tbody>
              <tr v-for="c in device.children" :key="c.id">
                <td class="nowrap">
                  <RouterLink :to="{ name: 'device', params: { id: c.id } }" class="mono">{{ c.number }}</RouterLink>
                </td>
                <td><span class="badge" :title="c.device_type.name">{{ c.device_type.code }}</span></td>
                <td>{{ c.description }}</td>
              </tr>
            </tbody>
          </table>
        </div>

        <div v-if="device" class="card">
          <h2>Informace</h2>
          <dl class="props">
            <dt>Vytvořeno</dt>
            <dd>{{ fmtDateTime(device.created_at) }} · {{ device.created_by }}</dd>
            <dt>Změněno</dt>
            <dd>{{ fmtDateTime(device.updated_at) }} · {{ device.updated_by }}</dd>
          </dl>
        </div>
      </div>

      <!-- side: label + graph -->
      <div v-if="device">
        <div class="card">
          <div class="row section-head">
            <h2>Štítek</h2>
            <span class="spacer" />
            <select
              v-model="labelTemplate"
              aria-label="Šablona štítku"
              title="Šablona pro náhled a tisk štítku; Výchozí = výchozí šablona typu zařízení (jinak první přiřazená)"
            >
              <option :value="null">Výchozí{{ type?.default_template_id ? '' : ' (první)' }}</option>
              <option v-for="t in typeTemplates" :key="t.id" :value="t.id">{{ t.name }} ({{ t.format }})</option>
            </select>
            <button type="button" class="btn btn-sm" :disabled="!effectiveTemplate" @click="printLabel">Tisk</button>
          </div>
          <div v-if="!effectiveTemplate" class="muted">Pro tento typ není k dispozici žádná šablona.</div>
          <div v-else class="preview-box">
            <img v-if="effectiveTemplate.format === 'svg'" :src="labelUrl" :alt="`Štítek ${device.number}`" />
            <iframe v-else :src="labelUrl" title="Náhled štítku" sandbox="allow-same-origin" />
          </div>
          <p v-if="effectiveTemplate" class="small muted">
            {{ effectiveTemplate.name }} · {{ effectiveTemplate.width_mm }} × {{ effectiveTemplate.height_mm }} mm ·
            <a :href="labelUrl" target="_blank" rel="noopener">otevřít</a>
          </p>
        </div>

        <div class="card">
          <div class="row section-head">
            <h2>Graf zařízení</h2>
            <span class="spacer" />
            <div class="tabs">
              <button type="button" :class="{ active: graphScope === 'subtree' }" @click="graphScope = 'subtree'">
                Podstrom
              </button>
              <button type="button" :class="{ active: graphScope === 'tree' }" @click="graphScope = 'tree'">
                Celý strom
              </button>
            </div>
          </div>
          <div class="preview-box graph">
            <img :src="graphUrl" alt="Graf zařízení" />
          </div>
          <p class="small muted">
            <a :href="graphUrl" target="_blank" rel="noopener">SVG</a> ·
            <a :href="api.devices.graphMmdUrl(device.id, graphScope)" target="_blank" rel="noopener">Mermaid zdroj</a>
          </p>
        </div>
      </div>
    </div>

    <div v-if="device" class="card">
      <h2>Komentáře <span class="muted small">({{ comments.length }})</span></h2>
      <DeviceComments :device-id="device.id" :comments="comments" @changed="loadDiscussion" />
    </div>

    <div v-if="device" class="card">
      <div class="row section-head">
        <h2>Přílohy <span class="muted small">({{ attachments.length }})</span></h2>
        <span class="spacer" />
        <label class="btn btn-sm file-btn" :class="{ disabled: uploading }" title="Nahrát soubory k zařízení">
          {{ uploading ? 'Nahrávám…' : '+ Nahrát' }}
          <input type="file" multiple :disabled="uploading" @change="uploadFiles" />
        </label>
      </div>
      <ErrorBox :error="filesErr" />
      <div v-if="!attachments.length" class="muted">Žádné přílohy.</div>
      <AttachmentList v-else :attachments="attachments" show-origin @remove="removeAttachment" />
    </div>

    <div v-if="device" class="card">
      <h2>Historie změn</h2>
      <AuditList :entries="audit" />
    </div>
  </template>
</template>

<style scoped>
.type-badge {
  font-size: 0.55em;
  vertical-align: middle;
  margin-left: 6px;
}
.params-title {
  margin: 8px 0 0;
}
.section-head {
  margin-bottom: 10px;
}
.section-head h2 {
  margin: 0;
}
.graph img {
  max-height: 520px;
}
.file-btn {
  position: relative;
  overflow: hidden;
}
.file-btn input {
  position: absolute;
  inset: 0;
  opacity: 0;
  cursor: pointer;
}
.file-btn.disabled {
  opacity: 0.6;
  pointer-events: none;
}
.extra {
  display: grid;
  gap: 4px;
}
</style>
