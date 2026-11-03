<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { api, toApiError, type ApiError, type AuditEntry } from '../api'
import AuditList from '../components/AuditList.vue'
import ErrorBox from '../components/ErrorBox.vue'

const ENTITIES = [
  { value: '', label: 'Vše' },
  { value: 'device', label: 'Zařízení' },
  { value: 'device_type', label: 'Typy zařízení' },
  { value: 'counter', label: 'Počítadla' },
  { value: 'customer', label: 'Zákazníci' },
  { value: 'tag', label: 'Tagy' },
  { value: 'template', label: 'Šablony' },
  { value: 'user', label: 'Uživatelé' },
  { value: 'idp', label: 'Poskytovatelé identity' },
  { value: 'namespace', label: 'Nastavení, zálohy' },
]
const entity = ref('')
const entityId = ref('')
const limit = ref(100)
const entries = ref<AuditEntry[]>([])
const loading = ref(false)
const err = ref<ApiError | null>(null)

async function load() {
  loading.value = true
  err.value = null
  try {
    entries.value = await api.audit({
      entity: entity.value || undefined,
      entity_id: entityId.value || null,
      limit: limit.value,
    })
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}
onMounted(load)
</script>

<template>
  <div class="page-head">
    <h1>Audit</h1>
  </div>
  <form class="card filters" @submit.prevent="load">
    <label class="small muted" for="a-entity">Entita</label>
    <select id="a-entity" v-model="entity" title="Zobrazit jen změny vybraného druhu záznamu (Vše = bez omezení)">
      <option v-for="e in ENTITIES" :key="e.value" :value="e.value">{{ e.label }}</option>
    </select>
    <label class="small muted" for="a-id">ID</label>
    <input
      id="a-id"
      v-model.trim="entityId"
      type="text"
      class="id-input"
      title="ID (UUID) jednoho záznamu vybrané entity; prázdné = všechny záznamy"
    />
    <label class="small muted" for="a-limit">Počet</label>
    <select id="a-limit" v-model.number="limit" title="Kolik nejnovějších záznamů auditu zobrazit">
      <option :value="50">50</option>
      <option :value="100">100</option>
      <option :value="500">500</option>
    </select>
    <button class="btn btn-primary" :disabled="loading">Zobrazit</button>
  </form>
  <ErrorBox :error="err" />
  <div class="card">
    <div v-if="loading" class="loading">Načítání…</div>
    <AuditList v-else :entries="entries" show-entity />
  </div>
</template>

<style scoped>
.filters {
  display: flex;
  gap: 8px;
  align-items: center;
  flex-wrap: wrap;
  padding: 10px 12px;
}
.id-input {
  width: 22em;
}
</style>
