<script setup lang="ts">
import { computed, ref } from 'vue'
import type { TagRef } from '../api'
import TagChip from './TagChip.vue'

const props = withDefaults(defineProps<{ modelValue: number[]; tags: TagRef[]; disabled?: boolean; title?: string }>(), {
  disabled: false,
  title: 'Začněte psát název tagu a vyberte ho ze seznamu (Enter přidá první nabídku); nové tagy se zakládají v sekci Tagy',
})
const emit = defineEmits<{ 'update:modelValue': [number[]] }>()

const q = ref('')
const open = ref(false)

const selected = computed(() =>
  props.modelValue.map((id) => props.tags.find((t) => t.id === id) ?? { id, name: `#${id}`, color: '#888888' }),
)
const options = computed(() => {
  const s = q.value.trim().toLowerCase()
  return props.tags.filter((t) => !props.modelValue.includes(t.id) && (!s || t.name.toLowerCase().includes(s)))
})

function add(t: TagRef) {
  emit('update:modelValue', [...props.modelValue, t.id])
  q.value = ''
}
function remove(id: number) {
  emit(
    'update:modelValue',
    props.modelValue.filter((x) => x !== id),
  )
}
function onEnter() {
  const first = options.value[0]
  if (first) add(first)
}
function onBlur() {
  setTimeout(() => (open.value = false), 150)
}
</script>

<template>
  <div class="tagpicker" :class="{ disabled }">
    <TagChip v-for="t in selected" :key="t.id" :tag="t" :removable="!disabled" @remove="remove(t.id)" />
    <span v-if="disabled && !selected.length" class="muted">–</span>
    <div v-if="!disabled" class="search">
      <input
        v-model="q"
        type="text"
        :placeholder="tags.length ? 'Přidat tag…' : 'Nejsou definovány žádné tagy'"
        :disabled="!tags.length"
        :title="title"
        @focus="open = true"
        @input="open = true"
        @blur="onBlur"
        @keydown.enter.prevent="onEnter"
        @keydown.esc="open = false"
      />
      <div v-if="open && options.length" class="dropdown">
        <button v-for="t in options" :key="t.id" type="button" class="opt" @mousedown.prevent="add(t)">
          <TagChip :tag="t" />
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.tagpicker {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 2px;
  padding: 4px 6px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--surface);
  min-height: 34px;
}
.tagpicker.disabled {
  background: var(--surface-2);
}
.search {
  position: relative;
  flex: 1 1 120px;
}
.search input {
  border: 0;
  width: 100%;
  padding: 2px 4px;
  box-shadow: none;
  background: transparent;
}
.dropdown {
  position: absolute;
  z-index: 20;
  top: calc(100% + 4px);
  left: 0;
  min-width: 200px;
  max-height: 240px;
  overflow-y: auto;
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: 0 6px 18px rgba(0, 0, 0, 0.15);
  padding: 4px;
}
.opt {
  display: block;
  width: 100%;
  text-align: left;
  border: 0;
  background: transparent;
  padding: 3px 4px;
  cursor: pointer;
  border-radius: 4px;
}
.opt:hover {
  background: var(--primary-soft);
}
</style>
