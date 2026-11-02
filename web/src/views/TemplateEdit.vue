<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { api, toApiError, type ApiError, type DeviceRef, type Template, type TemplateFormat } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import RefPicker from '../components/RefPicker.vue'
import { isAdmin } from '../session'
import { confirmAction, useDebounce } from '../util'

const SAMPLE_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="30mm" viewBox="0 0 50 30">
  <rect width="50" height="30" fill="white"/>
  <text x="2" y="6" font-size="4" font-family="sans-serif" font-weight="bold">{{ device.number }}</text>
  <text x="2" y="11" font-size="3" font-family="sans-serif">{{ device.device_type.name }}</text>
  {{ device.number | qr(size=18, x=30, y=10) }}
</svg>
`

const SAMPLE_HTML = `<div style="font-family: sans-serif; padding: 2mm">
  <strong>{{ device.number }}</strong><br>
  {{ device.device_type.name }}<br>
  {% for k, v in device.params | items %}{{ k }}: {{ v }}<br>{% endfor %}
  {{ device.number | qr(size='18mm') }}
</div>
`
const route = useRoute()
const router = useRouter()

const isNew = computed(() => route.params.id === 'new')
const id = computed(() => (isNew.value ? null : Number(route.params.id)))

const current = ref<Template | null>(null)
const name = ref('')
const format = ref<TemplateFormat>('svg')
const body = ref(SAMPLE_SVG)
const widthMm = ref<number>(50)
const heightMm = ref<number>(30)

const loading = ref(true)
const loadErr = ref<ApiError | null>(null)
const err = ref<ApiError | null>(null)
const saving = ref(false)
const saved = ref(false)

const dirty = computed(() => {
  const c = current.value
  if (!c) return true
  return (
    c.name !== name.value ||
    c.format !== format.value ||
    c.body !== body.value ||
    c.width_mm !== Number(widthMm.value) ||
    c.height_mm !== Number(heightMm.value)
  )
})

const previewDevice = ref<DeviceRef | null>(null)
const previewHtml = ref('')
const previewSvgUrl = ref('')
const previewErr = ref('')
const previewing = ref(false)
let previewSeq = 0

function fill(t: Template) {
  current.value = t
  name.value = t.name
  format.value = t.format
  body.value = t.body
  widthMm.value = t.width_mm
  heightMm.value = t.height_mm
}

async function searchDevices(q: string): Promise<DeviceRef[]> {
  const r = await api.devices.list({ q: q || undefined, per_page: 20 })
  return r.items.map((d) => ({ id: d.id, number: d.number, description: d.description, device_type: d.device_type }))
}

onMounted(async () => {
  try {
    if (id.value) fill(await api.templates.get(id.value))
    const stored = (() => {
      try {
        return Number(localStorage.getItem('evidence.previewDevice')) || null
      } catch {
        return null
      }
    })()
    if (stored) {
      try {
        const d = await api.devices.get(stored)
        previewDevice.value = { id: d.id, number: d.number, description: d.description, device_type: d.device_type }
      } catch {
        /* gone */
      }
    }
    if (!previewDevice.value) previewDevice.value = (await searchDevices(''))[0] ?? null
  } catch (e) {
    loadErr.value = toApiError(e)
  } finally {
    loading.value = false
  }
  void runPreview()
})

function clearSvgUrl() {
  if (previewSvgUrl.value) URL.revokeObjectURL(previewSvgUrl.value)
  previewSvgUrl.value = ''
}

async function runPreview() {
  const my = ++previewSeq
  previewing.value = true
  try {
    const out = await api.templates.preview({
      format: format.value,
      body: body.value,
      device_id: previewDevice.value?.id ?? null,
      width_mm: Number(widthMm.value) || null,
      height_mm: Number(heightMm.value) || null,
    })
    if (my !== previewSeq) return
    previewErr.value = ''
    if (format.value === 'svg') {
      clearSvgUrl()
      previewSvgUrl.value = URL.createObjectURL(new Blob([out], { type: 'image/svg+xml' }))
      previewHtml.value = ''
    } else {
      clearSvgUrl()
      previewHtml.value = out
    }
  } catch (e) {
    if (my === previewSeq) previewErr.value = toApiError(e).message
  } finally {
    if (my === previewSeq) previewing.value = false
  }
}

const debouncedPreview = useDebounce(runPreview, 500)

watch([body, format, widthMm, heightMm], () => debouncedPreview())
watch(previewDevice, (d) => {
  if (loading.value) return
  if (d) {
    try {
      localStorage.setItem('evidence.previewDevice', String(d.id))
    } catch {
      /* ignore */
    }
  }
  void runPreview()
})

onBeforeUnmount(clearSvgUrl)

function onKeydown(e: KeyboardEvent) {
  const ta = e.target as HTMLTextAreaElement
  if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey && !e.altKey) {
    e.preventDefault()
    const { selectionStart: s, selectionEnd: en, value } = ta
    if (e.shiftKey) {
      const lineStart = value.lastIndexOf('\n', s - 1) + 1
      if (value.startsWith('  ', lineStart)) {
        body.value = value.slice(0, lineStart) + value.slice(lineStart + 2)
        requestAnimationFrame(() => ta.setSelectionRange(Math.max(lineStart, s - 2), Math.max(lineStart, en - 2)))
      }
      return
    }
    body.value = value.slice(0, s) + '  ' + value.slice(en)
    requestAnimationFrame(() => ta.setSelectionRange(s + 2, s + 2))
  } else if ((e.ctrlKey || e.metaKey) && e.key === 's') {
    e.preventDefault()
    if (isAdmin.value) void save()
  }
}

function insertSample() {
  if (body.value.trim() && !confirmAction('Nahradit obsah ukázkovou šablonou?')) return
  body.value = format.value === 'svg' ? SAMPLE_SVG : SAMPLE_HTML
}

async function save() {
  saving.value = true
  saved.value = false
  err.value = null
  const payload = {
    name: name.value.trim(),
    format: format.value,
    body: body.value,
    width_mm: Number(widthMm.value),
    height_mm: Number(heightMm.value),
  }
  try {
    if (isNew.value) {
      const t = await api.templates.create(payload)
      void router.replace({ name: 'template', params: { id: t.id } })
    } else {
      fill(await api.templates.update(id.value!, payload))
      saved.value = true
    }
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    saving.value = false
  }
}

async function remove() {
  if (!current.value || !confirmAction(`Smazat šablonu ${current.value.name}?`)) return
  try {
    await api.templates.remove(current.value.id)
    void router.push({ name: 'templates' })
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
      <h1>{{ isNew ? 'Nová šablona' : current?.name }} <span v-if="dirty && isAdmin" class="muted small">• neuloženo</span></h1>
      <button v-if="current && isAdmin" type="button" class="btn btn-danger" @click="remove">Smazat</button>
    </div>

    <form @submit.prevent="save">
      <fieldset :disabled="!isAdmin" class="plain">
        <ErrorBox :error="err" />
        <div v-if="saved && !dirty" class="alert alert-success">Uloženo.</div>
        <div class="card">
          <div class="form-grid">
            <div class="field">
              <label for="t-name">Název<span class="req">*</span></label>
              <input id="t-name" v-model="name" type="text" required title="Jedinečný název šablony, např. Štítek 50×30 – vybírá se podle něj u typu zařízení a při tisku" />
              <FieldError :error="err" field="name" />
            </div>
            <div class="field">
              <label for="t-format">Formát</label>
              <select id="t-format" v-model="format" title="SVG: přesný vektorový štítek (doporučeno pro tisk). HTML: volné rozvržení jako webová stránka.">
                <option value="svg">SVG</option>
                <option value="html">HTML</option>
              </select>
              <FieldError :error="err" field="format" />
            </div>
            <div class="field">
              <label for="t-w">Šířka [mm]<span class="req">*</span></label>
              <input id="t-w" v-model.number="widthMm" type="number" min="1" step="any" required title="Šířka štítku v milimetrech, např. 50 – použije se při tisku a v náhledu" />
              <FieldError :error="err" field="width_mm" />
            </div>
            <div class="field">
              <label for="t-h">Výška [mm]<span class="req">*</span></label>
              <input id="t-h" v-model.number="heightMm" type="number" min="1" step="any" required title="Výška štítku v milimetrech, např. 30 – použije se při tisku a v náhledu" />
              <FieldError :error="err" field="height_mm" />
            </div>
          </div>
        </div>
      </fieldset>

      <div class="editor-grid">
        <div class="card editor-card">
          <div class="row section-head">
            <h2>Šablona (MiniJinja)</h2>
            <span class="spacer" />
            <button v-if="isAdmin" type="button" class="btn btn-sm" @click="insertSample">Vložit ukázku</button>
          </div>
          <textarea
            v-model="body"
            class="code"
            spellcheck="false"
            autocapitalize="off"
            autocomplete="off"
            :readonly="!isAdmin"
            title="Šablona MiniJinja: SVG nebo HTML s proměnnými jako {{ device.number }}; náhled vpravo se překresluje při psaní"
            :aria-invalid="err?.fields.body ? 'true' : undefined"
            @keydown="onKeydown"
          />
          <FieldError :error="err" field="body" />
          <details class="help small">
            <summary>Nápověda</summary>
            <ul v-pre>
              <li><code>device</code> – číslo, <code>params</code>, <code>device_type</code>, <code>parent</code>, <code>customer</code>, <code>tags</code>, <code>ancestors</code>, <code>children</code>, <code>description</code></li>
              <li><code>customer</code> (celý zákazník nebo null), <code>namespace</code>, <code>now</code></li>
              <li><code>{{ device.number | qr }}</code> – QR kód jako inline SVG</li>
              <li><code>{{ src | mermaid }}</code> – mermaid diagram jako inline SVG</li>
              <li><code>{{ device_graph() | mermaid }}</code> – strom zařízení</li>
              <li>Tab odsadí, Shift+Tab zruší odsazení, Ctrl+S uloží.</li>
            </ul>
          </details>
        </div>

        <div class="card">
          <div class="row section-head">
            <h2>Náhled</h2>
            <span v-if="previewing" class="muted small">vykresluji…</span>
          </div>
          <div class="field preview-device">
            <span class="label">Zařízení pro náhled</span>
            <RefPicker
              v-model="previewDevice"
              :search="searchDevices"
              title="Zařízení, jehož data se dosadí do náhledu (nic se neukládá); bez výběru se použijí ukázková data"
            />
            <span v-if="!previewDevice" class="hint">Bez zařízení se náhled vykreslí s ukázkovými daty.</span>
          </div>
          <pre v-if="previewErr" class="preview-error">{{ previewErr }}</pre>
          <div class="preview-box" :class="{ stale: !!previewErr }">
            <img v-if="format === 'svg' && previewSvgUrl" :src="previewSvgUrl" alt="Náhled štítku" />
            <iframe v-else-if="format === 'html' && previewHtml" :srcdoc="previewHtml" title="Náhled štítku" sandbox="" />
          </div>
        </div>
      </div>

      <div v-if="isAdmin" class="form-actions">
        <button class="btn btn-primary" :disabled="saving">{{ saving ? 'Ukládám…' : isNew ? 'Vytvořit' : 'Uložit' }}</button>
        <RouterLink :to="{ name: 'templates' }" class="btn">Zpět</RouterLink>
      </div>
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
.editor-grid {
  display: grid;
  grid-template-columns: minmax(0, 3fr) minmax(0, 2fr);
  gap: 16px;
}
@media (max-width: 1000px) {
  .editor-grid {
    grid-template-columns: minmax(0, 1fr);
  }
}
.section-head {
  margin-bottom: 8px;
}
.section-head h2 {
  margin: 0;
}
.code {
  width: 100%;
  min-height: 460px;
  font-family: var(--mono);
  font-size: 13px;
  line-height: 1.5;
  tab-size: 2;
  white-space: pre;
  overflow: auto;
  background: var(--surface-2);
}
.help ul {
  margin: 6px 0 0;
  padding-left: 18px;
}
.help summary {
  cursor: pointer;
  color: var(--muted);
  margin-top: 6px;
}
.preview-device {
  margin-bottom: 10px;
}
.preview-error {
  background: var(--danger-soft);
  color: var(--danger);
  padding: 8px 10px;
  border-radius: var(--radius);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  margin: 0 0 10px;
}
.stale {
  opacity: 0.45;
}
</style>
