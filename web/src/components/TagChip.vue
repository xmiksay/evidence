<script setup lang="ts">
import { computed } from 'vue'
import type { TagRef } from '../api'

const props = defineProps<{ tag: TagRef; removable?: boolean }>()
defineEmits<{ remove: [] }>()

/** Black or white text depending on the background's relative luminance (WCAG). */
function textColor(hex: string): string {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim())
  if (!m) return '#000'
  const n = parseInt(m[1]!, 16)
  const ch = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((c) => {
    const v = c / 255
    return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
  })
  const l = 0.2126 * ch[0]! + 0.7152 * ch[1]! + 0.0722 * ch[2]!
  // contrast vs white = 1.05/(l+0.05), vs black = (l+0.05)/0.05
  return 1.05 / (l + 0.05) >= (l + 0.05) / 0.05 ? '#fff' : '#000'
}

const style = computed(() => ({ background: props.tag.color, color: textColor(props.tag.color) }))
</script>

<template>
  <span class="chip" :style="style">
    {{ tag.name }}
    <button v-if="removable" type="button" class="x" :style="{ color: style.color }" title="Odebrat" @click="$emit('remove')">
      ×
    </button>
  </span>
</template>

<style scoped>
.chip {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 1px 8px;
  border-radius: 999px;
  font-size: 0.8em;
  font-weight: 600;
  white-space: nowrap;
  line-height: 1.5;
  margin: 1px 4px 1px 0;
}
.x {
  border: 0;
  background: transparent;
  font: inherit;
  cursor: pointer;
  padding: 0 0 0 2px;
  line-height: 1;
  opacity: 0.8;
}
.x:hover {
  opacity: 1;
}
</style>
