<script setup lang="ts">
import DOMPurify from 'dompurify'
import { marked } from 'marked'
import { computed } from 'vue'

const props = defineProps<{ source: string }>()

// links leave the app in a new tab
DOMPurify.addHook('afterSanitizeAttributes', (node) => {
  if (node.tagName === 'A' && node.getAttribute('href')) {
    node.setAttribute('target', '_blank')
    node.setAttribute('rel', 'noopener noreferrer')
  }
})

const html = computed(() =>
  DOMPurify.sanitize(marked.parse(props.source, { gfm: true, breaks: true, async: false }), {
    FORBID_TAGS: ['style', 'form', 'input', 'button'],
  }),
)
</script>

<template>
  <!-- eslint-disable-next-line vue/no-v-html -- sanitised by DOMPurify -->
  <div class="markdown" v-html="html" />
</template>

<style scoped>
.markdown {
  overflow-wrap: anywhere;
}
.markdown :deep(> :first-child) {
  margin-top: 0;
}
.markdown :deep(> :last-child) {
  margin-bottom: 0;
}
.markdown :deep(p),
.markdown :deep(ul),
.markdown :deep(ol),
.markdown :deep(pre),
.markdown :deep(blockquote),
.markdown :deep(table) {
  margin: 0 0 0.6em;
}
.markdown :deep(code) {
  font-family: var(--mono);
  font-size: 0.92em;
  background: var(--surface-2);
  padding: 1px 4px;
  border-radius: 4px;
}
.markdown :deep(pre) {
  background: var(--surface-2);
  padding: 8px 10px;
  border-radius: var(--radius);
  overflow-x: auto;
}
.markdown :deep(pre code) {
  background: none;
  padding: 0;
}
.markdown :deep(blockquote) {
  border-left: 3px solid var(--border);
  padding-left: 10px;
  color: var(--muted);
}
.markdown :deep(table) {
  border-collapse: collapse;
}
.markdown :deep(th),
.markdown :deep(td) {
  border: 1px solid var(--border);
  padding: 3px 8px;
}
.markdown :deep(img) {
  max-width: 100%;
}
</style>
