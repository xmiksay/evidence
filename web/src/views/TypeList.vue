<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { api, toApiError, type ApiError, type DeviceType, type Series, type Template } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import { isAdmin } from '../session'
const types = ref<DeviceType[]>([])
const series = ref<Series[]>([])
const templates = ref<Template[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)

const typeById = computed(() => new Map(types.value.map((t) => [t.id, t])))
const seriesById = computed(() => new Map(series.value.map((s) => [s.id, s])))
const tplById = computed(() => new Map(templates.value.map((t) => [t.id, t])))

onMounted(async () => {
  try {
    const [t, tp] = await Promise.all([api.types.list(), api.templates.list()])
    types.value = t
    templates.value = tp
    try {
      series.value = await api.series.list()
    } catch {
      /* series may be admin-only to read */
    }
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
})
</script>

<template>
  <div class="page-head">
    <h1>Typy zařízení</h1>
    <RouterLink v-if="isAdmin" :to="{ name: 'type', params: { id: 'new' } }" class="btn btn-primary">+ Nový typ</RouterLink>
  </div>
  <ErrorBox :error="err" />
  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Kód</th>
            <th>Název</th>
            <th>Číselná řada</th>
            <th>Parametry</th>
            <th>Nadřazené typy</th>
            <th>Šablony</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="t in types" :key="t.id">
            <td>
              <RouterLink :to="{ name: 'type', params: { id: t.id } }" class="mono">{{ t.code }}</RouterLink>
            </td>
            <td>
              {{ t.name }}
              <span v-if="t.requires_customer" class="badge badge-primary">vyžaduje zákazníka</span>
            </td>
            <td>
              <template v-if="seriesById.get(t.series_id)">
                {{ seriesById.get(t.series_id)!.code }}
                <span class="muted mono small">{{ seriesById.get(t.series_id)!.pattern }}</span>
              </template>
              <span v-else class="muted">#{{ t.series_id }}</span>
            </td>
            <td>{{ t.params.length }}</td>
            <td>
              <span v-if="!t.allowed_parent_type_ids.length" class="muted">kořenový</span>
              <span v-for="pid in t.allowed_parent_type_ids" :key="pid" class="badge">
                {{ typeById.get(pid)?.code ?? `#${pid}` }}
              </span>
            </td>
            <td>
              <span
                v-for="tid in t.template_ids"
                :key="tid"
                class="badge"
                :class="{ 'badge-primary': tid === t.default_template_id }"
                :title="tid === t.default_template_id ? 'Výchozí' : ''"
              >
                {{ tplById.get(tid)?.name ?? `#${tid}` }}
              </span>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!types.length" class="empty">Zatím žádné typy</div>
  </div>
</template>

<style scoped>
.table-card {
  padding: 0;
  overflow: hidden;
}
.badge + .badge {
  margin-left: 4px;
}
</style>
