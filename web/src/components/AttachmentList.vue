<script setup lang="ts">
import type { Attachment } from '../api'
import { canModify } from '../session'
import { fmtDateTime, fmtSize } from '../util'

defineProps<{
  attachments: Attachment[]
  /** Mark files that belong to a comment (device-wide list). */
  showOrigin?: boolean
}>()
const emit = defineEmits<{ remove: [a: Attachment] }>()

const isImage = (a: Attachment) => /^image\/(png|jpeg|gif|webp|avif)$/.test(a.content_type)
</script>

<template>
  <ul class="attachments">
    <li v-for="a in attachments" :key="a.id">
      <a :href="a.url" target="_blank" rel="noopener" class="thumb" :title="a.file_name">
        <img v-if="isImage(a)" :src="a.url" :alt="a.file_name" loading="lazy" />
        <span v-else class="ext">{{ a.file_name.split('.').pop()?.slice(0, 4) || '?' }}</span>
      </a>
      <div class="meta">
        <a :href="a.url" target="_blank" rel="noopener" class="name">{{ a.file_name }}</a>
        <span class="small muted">
          {{ fmtSize(a.size) }} · {{ a.author }} · {{ fmtDateTime(a.created_at) }}
          <template v-if="showOrigin && a.comment_id"> · <a :href="`#comment-${a.comment_id}`">u komentáře</a></template>
        </span>
      </div>
      <a :href="`${a.url}?download=1`" class="btn btn-sm" title="Stáhnout">⤓</a>
      <button
        v-if="canModify(a.user_id)"
        type="button"
        class="btn btn-sm btn-danger"
        title="Smazat přílohu"
        @click="emit('remove', a)"
      >
        ✕
      </button>
    </li>
  </ul>
</template>

<style scoped>
.attachments {
  list-style: none;
  margin: 0;
  padding: 0;
  display: grid;
  gap: 6px;
}
.attachments li {
  display: flex;
  align-items: center;
  gap: 10px;
}
.thumb {
  flex: 0 0 40px;
  height: 40px;
  display: grid;
  place-items: center;
  border: 1px solid var(--border);
  border-radius: 4px;
  background: var(--surface-2);
  overflow: hidden;
  text-decoration: none;
}
.thumb img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.ext {
  font-size: 0.7em;
  text-transform: uppercase;
  color: var(--muted);
}
.meta {
  flex: 1 1 auto;
  min-width: 0;
  display: flex;
  flex-direction: column;
}
.name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
