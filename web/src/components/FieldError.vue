<script setup lang="ts">
import type { ApiError } from '../api'

defineProps<{ error: ApiError | null; field: string }>()
</script>

<template>
  <span v-if="error && error.fields[field]" class="field-error">{{ error.fields[field] }}</span>
</template>
