<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue'
import { api, toApiError, type Customer, type CustomerRef } from '../api'

const props = withDefaults(
  defineProps<{
    modelValue: CustomerRef | null
    disabled?: boolean
    invalid?: boolean
    clearable?: boolean
    title?: string
  }>(),
  {
    disabled: false,
    invalid: false,
    clearable: true,
    title: 'Začněte psát kód, název nebo IČO zákazníka a vyberte ho ze seznamu (jen aktivní zákazníci)',
  },
)
const emit = defineEmits<{ 'update:modelValue': [CustomerRef | null] }>()
const q = ref('')
const open = ref(false)
const items = ref<Customer[]>([])
const loading = ref(false)
const error = ref('')
let timer: ReturnType<typeof setTimeout> | undefined
let seq = 0

async function run() {
  const my = ++seq
  loading.value = true
  error.value = ''
  try {
    const r = await api.customers.list({ q: q.value.trim() || undefined, active: true })
    if (my === seq) items.value = r.slice(0, 50)
  } catch (e) {
    if (my === seq) error.value = toApiError(e).message
  } finally {
    if (my === seq) loading.value = false
  }
}

function onInput() {
  open.value = true
  clearTimeout(timer)
  timer = setTimeout(run, 250)
}
function onFocus() {
  open.value = true
  void run()
}
function onBlur() {
  setTimeout(() => (open.value = false), 150)
}
function pick(c: Customer) {
  emit('update:modelValue', { id: c.id, code: c.code, name: c.name })
  q.value = ''
  open.value = false
}
onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <div class="picker">
    <div v-if="modelValue" class="selected">
      <span class="mono">{{ modelValue.code }}</span>
      <span class="name">{{ modelValue.name }}</span>
      <button
        v-if="!disabled && props.clearable"
        type="button"
        class="btn btn-sm btn-link"
        title="Bez zákazníka"
        @click="emit('update:modelValue', null)"
      >
        ✕
      </button>
    </div>
    <div v-else-if="disabled" class="muted">–</div>
    <div v-if="!disabled" class="search">
      <input
        v-model="q"
        type="search"
        :placeholder="modelValue ? 'Změnit zákazníka…' : 'Hledat zákazníka (kód, název, IČO)…'"
        :aria-invalid="invalid ? 'true' : undefined"
        :title="title"
        @input="onInput"
        @focus="onFocus"
        @blur="onBlur"
        @keydown.esc="open = false"
      />
      <div v-if="open" class="dropdown">
        <div v-if="loading" class="muted item">Hledám…</div>
        <div v-else-if="error" class="field-error item">{{ error }}</div>
        <div v-else-if="!items.length" class="muted item">Nic nenalezeno</div>
        <button v-for="c in items" :key="c.id" type="button" class="item option" @mousedown.prevent="pick(c)">
          <span class="mono">{{ c.code }}</span>
          <span class="name">{{ c.name }}</span>
          <span v-if="c.ico" class="muted small">IČO {{ c.ico }}</span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.picker {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.selected {
  display: flex;
  gap: 8px;
  align-items: center;
  padding: 4px 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--surface-2);
  min-width: 0;
}
.name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1 1 auto;
  min-width: 0;
}
.search {
  position: relative;
}
.search input {
  width: 100%;
}
.dropdown {
  position: absolute;
  z-index: 20;
  top: calc(100% + 2px);
  left: 0;
  right: 0;
  max-height: 280px;
  overflow-y: auto;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.15);
}
.item {
  display: flex;
  gap: 8px;
  align-items: center;
  width: 100%;
  padding: 6px 10px;
  text-align: left;
  font: inherit;
  color: var(--text);
  background: transparent;
  border: 0;
}
.option {
  cursor: pointer;
}
.option:hover {
  background: var(--primary-soft);
}
</style>
