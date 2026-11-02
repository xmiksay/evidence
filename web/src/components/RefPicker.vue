<script setup lang="ts">
import { onBeforeUnmount, ref, watch } from 'vue'
import { toApiError, type DeviceRef } from '../api'

const props = withDefaults(
  defineProps<{
    modelValue: DeviceRef | null
    search: (q: string) => Promise<DeviceRef[]>
    disabled?: boolean
    placeholder?: string
    /** Bump to force re-running the search (e.g. when the type changes). */
    reloadKey?: unknown
    invalid?: boolean
    /** Hover hint on the search input. */
    title?: string
  }>(),
  {
    disabled: false,
    placeholder: 'Hledat podle čísla nebo popisu…',
    invalid: false,
    title: 'Začněte psát číslo nebo popis zařízení a vyberte ho ze seznamu',
  },
)
const emit = defineEmits<{ 'update:modelValue': [DeviceRef | null] }>()

const q = ref('')
const open = ref(false)
const items = ref<DeviceRef[]>([])
const loading = ref(false)
const error = ref('')
let timer: ReturnType<typeof setTimeout> | undefined
let seq = 0

async function run() {
  const my = ++seq
  loading.value = true
  error.value = ''
  try {
    const r = await props.search(q.value.trim())
    if (my === seq) items.value = r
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
  // delay so clicks on items register
  setTimeout(() => (open.value = false), 150)
}

function pick(d: DeviceRef) {
  emit('update:modelValue', d)
  q.value = ''
  open.value = false
}

watch(
  () => props.reloadKey,
  () => {
    items.value = []
  },
)

onBeforeUnmount(() => clearTimeout(timer))
</script>

<template>
  <div class="picker">
    <div v-if="modelValue" class="selected">
      <span class="mono">{{ modelValue.number }}</span>
      <span class="badge">{{ modelValue.device_type.code }}</span>
      <span class="muted desc">{{ modelValue.description }}</span>
      <button
        v-if="!disabled"
        type="button"
        class="btn btn-sm btn-link"
        title="Zrušit výběr"
        @click="emit('update:modelValue', null)"
      >
        ✕
      </button>
    </div>
    <div v-if="!disabled" class="search">
      <input
        v-model="q"
        type="search"
        :placeholder="modelValue ? 'Změnit…' : placeholder"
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
        <button
          v-for="d in items"
          :key="d.id"
          type="button"
          class="item option"
          @mousedown.prevent="pick(d)"
        >
          <span class="mono">{{ d.number }}</span>
          <span class="badge">{{ d.device_type.code }}</span>
          <span class="muted desc">{{ d.description }}</span>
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
.desc {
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
