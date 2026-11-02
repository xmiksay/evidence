<script setup lang="ts">
import { computed } from 'vue'
import type { ApiError } from '../api'

const props = withDefaults(
  defineProps<{
    error: ApiError | null
    /** Also list the per-field errors (for forms that don't show them inline). */
    listFields?: boolean
    /** Field labels for the listed field errors. */
    labels?: Record<string, string>
  }>(),
  { listFields: false, labels: () => ({}) },
)

const fieldList = computed(() =>
  props.error && props.listFields
    ? Object.entries(props.error.fields).map(([k, v]) => ({ k, label: props.labels[k] ?? k, v }))
    : [],
)
</script>

<template>
  <div v-if="error" class="alert alert-error" role="alert">
    <div>{{ error.message }}</div>
    <ul v-if="fieldList.length">
      <li v-for="f in fieldList" :key="f.k">
        <strong>{{ f.label }}</strong>: {{ f.v }}
      </li>
    </ul>
  </div>
</template>
