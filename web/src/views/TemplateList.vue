<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { api, toApiError, type ApiError, type Template } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import { isAdmin } from '../session'
import { fmtDateTime } from '../util'
const templates = ref<Template[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)

onMounted(async () => {
  try {
    templates.value = await api.templates.list()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="page-head">
    <h1>Šablony štítků</h1>
    <RouterLink v-if="isAdmin" :to="{ name: 'template', params: { id: 'new' } }" class="btn btn-primary">
      + Nová šablona
    </RouterLink>
  </div>
  <ErrorBox :error="err" />
  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Název</th>
            <th>Formát</th>
            <th>Rozměr</th>
            <th>Změněno</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="t in templates" :key="t.id">
            <td>
              <RouterLink :to="{ name: 'template', params: { id: t.id } }">{{ t.name }}</RouterLink>
            </td>
            <td><span class="badge">{{ t.format.toUpperCase() }}</span></td>
            <td>{{ t.width_mm }} × {{ t.height_mm }} mm</td>
            <td class="muted small">{{ fmtDateTime(t.updated_at) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!templates.length" class="empty">Zatím žádné šablony</div>
  </div>
</template>

<style scoped>
.table-card {
  padding: 0;
  overflow: hidden;
}
</style>
