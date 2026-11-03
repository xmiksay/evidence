<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { api, toApiError, type ApiError, type Tag, type Id } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import TagChip from '../components/TagChip.vue'
import { isEditor } from '../session'
import { confirmAction } from '../util'

const PALETTE = ['#e11d48', '#ea580c', '#ca8a04', '#16a34a', '#0d9488', '#0284c7', '#4f46e5', '#9333ea', '#db2777', '#64748b']

const tags = ref<Tag[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)

const form = reactive({
  open: false,
  id: null as Id | null,
  name: '',
  color: PALETTE[5]!,
  busy: false,
  err: null as ApiError | null,
})

async function load() {
  try {
    tags.value = (await api.tags.list()).sort((a, b) => a.name.localeCompare(b.name, 'cs'))
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}
onMounted(load)

function newTag() {
  Object.assign(form, { open: true, id: null, name: '', color: PALETTE[tags.value.length % PALETTE.length], err: null })
}

function editTag(t: Tag) {
  Object.assign(form, { open: true, id: t.id, name: t.name, color: t.color, err: null })
}

async function save() {
  form.busy = true
  form.err = null
  const body = { name: form.name.trim(), color: form.color.toLowerCase() }
  try {
    if (form.id === null) await api.tags.create(body)
    else await api.tags.update(form.id, body)
    form.open = false
    await load()
  } catch (e) {
    form.err = toApiError(e)
  } finally {
    form.busy = false
  }
}

async function remove(t: Tag) {
  const msg = t.device_count
    ? `Smazat tag „${t.name}“? Bude odebrán z ${t.device_count} zařízení.`
    : `Smazat tag „${t.name}“?`
  if (!confirmAction(msg)) return
  err.value = null
  try {
    await api.tags.remove(t.id)
    if (form.id === t.id) form.open = false
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div class="page-head">
    <h1>Tagy</h1>
    <button v-if="isEditor" type="button" class="btn btn-primary" @click="newTag">+ Nový tag</button>
  </div>
  <ErrorBox :error="err" />

  <form v-if="form.open" class="card form" @submit.prevent="save">
    <h2>{{ form.id === null ? 'Nový tag' : 'Úprava tagu' }}</h2>
    <ErrorBox :error="form.err" />
    <div class="row edit-row">
      <div class="field">
        <label for="t-name">Název<span class="req">*</span></label>
        <input
          id="t-name"
          v-model="form.name"
          type="text"
          required
          maxlength="64"
          title="Krátký název tagu, jedinečný v rámci evidence, např. servis nebo zapůjčeno (max. 64 znaků)"
        />
        <FieldError :error="form.err" field="name" />
      </div>
      <div class="field">
        <label for="t-color">Barva</label>
        <div class="row">
          <input
            id="t-color"
            v-model="form.color"
            type="color"
            class="color"
            title="Barva štítku tagu – vyberte vlastní, nebo klikněte na některou z nabízených vpravo"
          />
          <button
            v-for="c in PALETTE"
            :key="c"
            type="button"
            class="swatch"
            :class="{ active: form.color.toLowerCase() === c }"
            :style="{ background: c }"
            :title="c"
            @click="form.color = c"
          />
        </div>
        <FieldError :error="form.err" field="color" />
      </div>
      <div class="field">
        <span class="label">Náhled</span>
        <div><TagChip :tag="{ id: '', name: form.name || 'tag', color: form.color }" /></div>
      </div>
    </div>
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="form.busy">Uložit</button>
      <button type="button" class="btn" @click="form.open = false">Zrušit</button>
    </div>
  </form>

  <div class="card table-card">
    <table class="table">
      <thead>
        <tr>
          <th>Tag</th>
          <th>Barva</th>
          <th>Zařízení</th>
          <th v-if="isEditor" />
        </tr>
      </thead>
      <tbody>
        <tr v-for="t in tags" :key="t.id">
          <td><TagChip :tag="t" /></td>
          <td class="mono small muted">{{ t.color }}</td>
          <td>
            <RouterLink :to="{ name: 'devices', query: { tag_id: t.id } }">{{ t.device_count }}</RouterLink>
          </td>
          <td v-if="isEditor" class="actions">
            <button type="button" class="btn btn-sm" @click="editTag(t)">Upravit</button>
            <button type="button" class="btn btn-sm btn-danger" @click="remove(t)">Smazat</button>
          </td>
        </tr>
      </tbody>
    </table>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!tags.length" class="empty">Zatím žádné tagy</div>
  </div>
</template>

<style scoped>
.table-card {
  padding: 0;
  overflow: hidden;
}
.edit-row {
  align-items: flex-start;
  gap: 24px;
}
.color {
  width: 44px;
  height: 32px;
  padding: 2px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--surface);
  cursor: pointer;
}
.swatch {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  border: 2px solid transparent;
  cursor: pointer;
  padding: 0;
}
.swatch.active {
  border-color: var(--text);
}
</style>
