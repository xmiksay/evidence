<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { api, toApiError, type ApiError, type Settings } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { loadSession, session } from '../session'

const ns = computed(() => session.value?.namespace.slug ?? '')
const settings = ref<Settings | null>(null)
const loadErr = ref<ApiError | null>(null)
const err = ref<ApiError | null>(null)
const busy = ref(false)
const saved = ref(false)

onMounted(async () => {
  try {
    settings.value = await api.settings.get()
  } catch (e) {
    loadErr.value = toApiError(e)
  }
})

async function save() {
  if (!settings.value) return
  busy.value = true
  err.value = null
  saved.value = false
  try {
    const { name, local_login_enabled, local_require_mfa } = settings.value
    const publicUrl = settings.value.public_url
    settings.value = await api.settings.update({ name: name.trim(), local_login_enabled, local_require_mfa })
    if (settings.value.public_url === undefined) settings.value.public_url = publicUrl
    saved.value = true
    void loadSession(true) // namespace name in the header
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="page-head">
    <h1>Nastavení organizace</h1>
  </div>
  <ErrorBox :error="loadErr" />
  <form v-if="settings" class="card form narrow" @submit.prevent="save">
    <ErrorBox :error="err" />
    <div v-if="saved" class="alert alert-success">Uloženo.</div>
    <div class="field">
      <span class="label">Identifikátor</span>
      <code>{{ ns }}</code>
    </div>
    <div class="field">
      <span class="label">Doména</span>
      <code>{{ settings.public_url || '–' }}</code>
      <span class="hint">Mění se přes CLI: <code>evidence ns set {{ ns || '&lt;slug&gt;' }} --url https://…</code></span>
    </div>
    <div class="field">
      <label for="s-name">Název organizace<span class="req">*</span></label>
      <input
        id="s-name"
        v-model="settings.name"
        type="text"
        required
        title="Název organizace (prostoru evidence), zobrazuje se v hlavičce a na přihlašovací stránce"
      />
      <FieldError :error="err" field="name" />
    </div>
    <div class="field">
      <label
        class="check"
        title="Zaškrtnuto: uživatelé se mohou přihlásit jménem a heslem. Nezaškrtnuto: jen přes poskytovatele identity (OIDC)"
      >
        <input v-model="settings.local_login_enabled" type="checkbox" />
        Povolit přihlášení jménem a heslem
      </label>
      <span class="hint">Jinak se lze přihlásit jen přes poskytovatele identity (OIDC).</span>
      <FieldError :error="err" field="local_login_enabled" />
    </div>
    <div class="field">
      <label
        class="check"
        title="Zaškrtnuto: po zadání hesla je nutné ověření TOTP kódem nebo passkey; platí jen pro přihlášení heslem"
      >
        <input v-model="settings.local_require_mfa" type="checkbox" :disabled="!settings.local_login_enabled" />
        Vyžadovat druhý faktor při přihlášení heslem
      </label>
      <span class="hint">Uživatelé bez TOTP ani passkey budou při příštím přihlášení vyzváni k jeho nastavení.</span>
      <FieldError :error="err" field="local_require_mfa" />
    </div>
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="busy">Uložit</button>
    </div>
  </form>
</template>

<style scoped>
.narrow {
  max-width: 640px;
}
</style>
