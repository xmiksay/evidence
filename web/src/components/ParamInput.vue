<script setup lang="ts">
import { computed } from 'vue'
import type { ParamDef, ParamValue } from '../api'

const props = withDefaults(
  defineProps<{
    def: ParamDef
    modelValue: ParamValue | undefined
    error?: string
    disabled?: boolean
    /** Hover hint; by default built from the definition (description, type, unit). */
    title?: string
  }>(),
  { error: undefined, disabled: false, title: undefined },
)
const emit = defineEmits<{ 'update:modelValue': [ParamValue] }>()

const id = computed(() => `param-${props.def.key}`)
const invalid = computed(() => (props.error ? 'true' : undefined))

const TYPE_HINT: Record<string, string> = {
  text: 'text',
  number: 'číslo, desetinná místa s tečkou (např. 12.5)',
  integer: 'celé číslo (např. 42)',
  date: 'datum, vyberte v kalendáři nebo zapište',
  enum: 'vyberte jednu z povolených hodnot',
  bool: 'zaškrtněte = ano, nezaškrtnuté = ne',
}
const hint = computed(() => {
  if (props.title) return props.title
  const d = props.def
  const parts: string[] = []
  parts.push(d.description?.trim() || d.label || d.key)
  const t = [TYPE_HINT[d.type] ?? d.type]
  if (d.unit) t.push(`v jednotkách ${d.unit}`)
  parts.push(t.join(', '))
  if (d.required) parts.push('povinné')
  return parts.join(' – ')
})

const textValue = computed(() => {
  const v = props.modelValue
  return v === null || v === undefined ? '' : String(v)
})

function onNumber(e: Event) {
  const s = (e.target as HTMLInputElement).value
  if (s === '') return emit('update:modelValue', null)
  const n = props.def.type === 'integer' ? parseInt(s, 10) : parseFloat(s)
  emit('update:modelValue', Number.isNaN(n) ? null : n)
}

function onText(e: Event) {
  const s = (e.target as HTMLInputElement | HTMLSelectElement).value
  emit('update:modelValue', s === '' ? null : s)
}

function onBool(e: Event) {
  emit('update:modelValue', (e.target as HTMLInputElement).checked)
}
</script>

<template>
  <div class="field">
    <label v-if="def.type !== 'bool'" :for="id">
      {{ def.label || def.key }}<span v-if="def.required" class="req" title="Povinné">*</span>
      <span v-if="def.unit" class="muted unit">[{{ def.unit }}]</span>
    </label>
    <label v-else class="check" :title="hint">
      <input :id="id" type="checkbox" :checked="modelValue === true" :disabled="disabled" @change="onBool" />
      <span>
        <strong>{{ def.label || def.key }}</strong><span v-if="def.required" class="req" title="Povinné">*</span>
      </span>
    </label>

    <div v-if="def.type === 'number' || def.type === 'integer'" class="with-unit">
      <input
        :id="id"
        type="number"
        :step="def.type === 'integer' ? 1 : 'any'"
        :value="textValue"
        :required="def.required"
        :disabled="disabled"
        :aria-invalid="invalid"
        :title="hint"
        @input="onNumber"
      />
      <span v-if="def.unit" class="muted">{{ def.unit }}</span>
    </div>
    <input
      v-else-if="def.type === 'date'"
      :id="id"
      type="date"
      :value="textValue"
      :required="def.required"
      :disabled="disabled"
      :aria-invalid="invalid"
      :title="hint"
      @input="onText"
    />
    <select
      v-else-if="def.type === 'enum'"
      :id="id"
      :value="textValue"
      :required="def.required"
      :disabled="disabled"
      :aria-invalid="invalid"
      :title="hint"
      @change="onText"
    >
      <option value="">{{ def.required ? '— vyberte —' : '— nevyplněno —' }}</option>
      <option v-for="o in def.options ?? []" :key="o" :value="o">{{ o }}</option>
    </select>
    <div v-else-if="def.type === 'text'" class="with-unit">
      <input
        :id="id"
        type="text"
        :value="textValue"
        :required="def.required"
        :disabled="disabled"
        :aria-invalid="invalid"
        :title="hint"
        @input="onText"
      />
      <span v-if="def.unit" class="muted">{{ def.unit }}</span>
    </div>

    <span v-if="def.description" class="hint">{{ def.description }}</span>
    <span v-if="error" class="field-error">{{ error }}</span>
  </div>
</template>

<style scoped>
.with-unit {
  display: flex;
  gap: 6px;
  align-items: center;
}
.with-unit input {
  flex: 1 1 auto;
}
.unit {
  font-weight: normal;
}
</style>
