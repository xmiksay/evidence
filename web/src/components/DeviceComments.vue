<script setup lang="ts">
import { ref } from 'vue'
import { api, toApiError, type ApiError, type Attachment, type Comment, type Id } from '../api'
import { canModify } from '../session'
import { confirmAction, fmtDateTime } from '../util'
import AttachmentList from './AttachmentList.vue'
import ErrorBox from './ErrorBox.vue'
import FieldError from './FieldError.vue'
import MarkdownView from './MarkdownView.vue'

const props = defineProps<{ deviceId: Id; comments: Comment[] }>()
/** Comments or their attachments changed – the parent reloads. */
const emit = defineEmits<{ changed: [] }>()

const body = ref('')
const preview = ref(false)
const files = ref<File[]>([])
const fileInput = ref<HTMLInputElement | null>(null)
const saving = ref(false)
const err = ref<ApiError | null>(null)

const editing = ref<Id | null>(null)
const editBody = ref('')
const editPreview = ref(false)
const editErr = ref<ApiError | null>(null)

function pickFiles(e: Event) {
  files.value = Array.from((e.target as HTMLInputElement).files ?? [])
}

function clearFiles() {
  files.value = []
  if (fileInput.value) fileInput.value.value = ''
}

function resetForm() {
  body.value = ''
  preview.value = false
  clearFiles()
}

async function submit() {
  saving.value = true
  err.value = null
  try {
    const c = await api.devices.addComment(props.deviceId, body.value)
    if (files.value.length) {
      try {
        await api.devices.upload(props.deviceId, files.value, c.id)
      } catch (e) {
        // the comment is saved; files can be added again via Upravit → + Přílohy
        err.value = toApiError(e)
      }
    }
    resetForm()
    emit('changed')
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    saving.value = false
  }
}

function startEdit(c: Comment) {
  editing.value = c.id
  editBody.value = c.body
  editPreview.value = false
  editErr.value = null
}

async function saveEdit(c: Comment) {
  editErr.value = null
  try {
    await api.comments.update(c.id, editBody.value)
    editing.value = null
    emit('changed')
  } catch (e) {
    editErr.value = toApiError(e)
  }
}

async function addFiles(c: Comment, e: Event) {
  const input = e.target as HTMLInputElement
  const picked = Array.from(input.files ?? [])
  if (!picked.length) return
  editErr.value = null
  try {
    await api.devices.upload(props.deviceId, picked, c.id)
    emit('changed')
  } catch (x) {
    editErr.value = toApiError(x)
  } finally {
    input.value = ''
  }
}

async function remove(c: Comment) {
  const n = c.attachments.length
  if (!confirmAction(n ? `Smazat komentář včetně ${n} příloh?` : 'Smazat komentář?')) return
  err.value = null
  try {
    await api.comments.remove(c.id)
    emit('changed')
  } catch (e) {
    err.value = toApiError(e)
  }
}

async function removeAttachment(a: Attachment) {
  if (!confirmAction(`Smazat přílohu ${a.file_name}?`)) return
  err.value = null
  try {
    await api.attachments.remove(a.id)
    emit('changed')
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div>
    <ErrorBox :error="err" />
    <div v-if="!comments.length" class="muted">Zatím žádné komentáře.</div>
    <article v-for="c in comments" :id="`comment-${c.id}`" :key="c.id" class="comment">
      <header class="row">
        <strong>{{ c.author }}</strong>
        <span class="small muted" :title="c.updated_at !== c.created_at ? `upraveno ${fmtDateTime(c.updated_at)}` : ''">
          {{ fmtDateTime(c.created_at) }}<template v-if="c.updated_at !== c.created_at"> · upraveno</template>
        </span>
        <span class="spacer" />
        <template v-if="canModify(c.user_id) && editing !== c.id">
          <button type="button" class="btn btn-sm" @click="startEdit(c)">Upravit</button>
          <button type="button" class="btn btn-sm btn-danger" @click="remove(c)">Smazat</button>
        </template>
      </header>

      <form v-if="editing === c.id" class="form" @submit.prevent="saveEdit(c)">
        <ErrorBox :error="editErr" />
        <div class="tabs">
          <button type="button" :class="{ active: !editPreview }" @click="editPreview = false">Text</button>
          <button type="button" :class="{ active: editPreview }" @click="editPreview = true">Náhled</button>
        </div>
        <MarkdownView v-if="editPreview" :source="editBody" class="preview" />
        <textarea v-else v-model="editBody" rows="5" aria-label="Text komentáře" />
        <FieldError :error="editErr" field="body" />
        <div class="row">
          <button class="btn btn-primary btn-sm" :disabled="!editBody.trim()">Uložit</button>
          <button type="button" class="btn btn-sm" @click="editing = null">Zrušit</button>
          <label class="btn btn-sm file-btn">
            + Přílohy
            <input type="file" multiple @change="addFiles(c, $event)" />
          </label>
        </div>
      </form>
      <MarkdownView v-else :source="c.body" />

      <AttachmentList
        v-if="c.attachments.length"
        :attachments="c.attachments"
        class="comment-files"
        @remove="removeAttachment"
      />
    </article>

    <form class="form new" @submit.prevent="submit">
      <div class="row">
        <div class="tabs">
          <button type="button" :class="{ active: !preview }" @click="preview = false">Text</button>
          <button type="button" :class="{ active: preview }" @click="preview = true">Náhled</button>
        </div>
        <span class="small muted">Markdown: **tučně**, _kurzíva_, `kód`, - seznam, [odkaz](https://…)</span>
      </div>
      <div v-if="preview" class="preview">
        <MarkdownView v-if="body.trim()" :source="body" />
        <span v-else class="muted">Nic k náhledu.</span>
      </div>
      <textarea
        v-else
        v-model="body"
        rows="4"
        placeholder="Nový komentář…"
        aria-label="Nový komentář"
        @keydown.ctrl.enter="body.trim() && submit()"
      />
      <FieldError :error="err" field="body" />
      <div class="row">
        <button class="btn btn-primary" :disabled="saving || !body.trim()">
          {{ saving ? 'Ukládám…' : 'Přidat komentář' }}
        </button>
        <label class="btn file-btn" title="Soubory se připojí ke komentáři">
          Přiložit soubory
          <input ref="fileInput" type="file" multiple @change="pickFiles" />
        </label>
        <span v-if="files.length" class="small muted">
          {{ files.map((f) => f.name).join(', ') }}
          <button type="button" class="btn-link small" @click="clearFiles">zrušit</button>
        </span>
      </div>
    </form>
  </div>
</template>

<style scoped>
.comment {
  border-bottom: 1px solid var(--border);
  padding: 10px 0;
}
.comment:first-of-type {
  padding-top: 0;
}
.comment header {
  margin-bottom: 6px;
}
.comment-files {
  margin-top: 8px;
}
.new {
  margin-top: 12px;
}
.preview {
  min-height: 4.5em;
  padding: 8px 10px;
  border: 1px dashed var(--border);
  border-radius: var(--radius);
}
.file-btn {
  position: relative;
  overflow: hidden;
}
.file-btn input {
  position: absolute;
  inset: 0;
  opacity: 0;
  cursor: pointer;
}
</style>
