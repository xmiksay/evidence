<script setup lang="ts">
import { computed, onMounted, reactive, ref } from 'vue'
import { api, toApiError, type ApiError, type Idp, type IdpWrite, type Role, type Id } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { confirmAction, ROLE_LABELS } from '../util'
const idps = ref<Idp[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)

const origin = ref(window.location.origin)
const redirectUri = computed(() => `${origin.value.replace(/\/+$/, '')}/api/auth/oidc/callback`)

const empty = (): IdpWrite & { client_secret: string } => ({
  slug: '',
  name: '',
  issuer_url: '',
  client_id: '',
  client_secret: '',
  scopes: 'openid profile email',
  username_claim: 'preferred_username',
  auto_provision: false,
  default_role: 'viewer' as Role,
  require_mfa: false,
  enabled: true,
})

const form = reactive({
  open: false,
  id: null as Id | null,
  hasSecret: false,
  data: empty(),
  busy: false,
  err: null as ApiError | null,
})

async function load() {
  try {
    idps.value = await api.idps.list()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}
onMounted(async () => {
  void load()
  try {
    const s = await api.settings.get()
    if (s.public_url) origin.value = s.public_url
  } catch {
    /* keep the browser origin */
  }
})

function newIdp() {
  Object.assign(form, { open: true, id: null, hasSecret: false, data: empty(), err: null })
}

function editIdp(i: Idp) {
  const { id: _id, has_secret, ...rest } = i
  Object.assign(form, { open: true, id: i.id, hasSecret: has_secret, data: { ...rest, client_secret: '' }, err: null })
  window.scrollTo({ top: 0, behavior: 'smooth' })
}

async function save() {
  form.busy = true
  form.err = null
  const { client_secret, ...rest } = form.data
  const body: IdpWrite = {
    ...rest,
    slug: rest.slug.trim(),
    issuer_url: rest.issuer_url.trim(),
    client_id: rest.client_id.trim(),
    // write-only: omit to keep the stored secret
    ...(client_secret ? { client_secret } : {}),
  }
  try {
    if (form.id === null) await api.idps.create(body)
    else await api.idps.update(form.id, body)
    form.open = false
    await load()
  } catch (e) {
    form.err = toApiError(e)
  } finally {
    form.busy = false
  }
}

async function remove(i: Idp) {
  if (!confirmAction(`Smazat poskytovatele identity ${i.name}?`)) return
  err.value = null
  try {
    await api.idps.remove(i.id)
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    /* ignore */
  }
}
</script>

<template>
  <div class="page-head">
    <h1>Poskytovatelé identity (OIDC)</h1>
    <button type="button" class="btn btn-primary" @click="newIdp">+ Nový poskytovatel</button>
  </div>

  <div class="alert alert-info">
    Redirect URI pro registraci aplikace u poskytovatele:
    <code class="uri">{{ redirectUri }}</code>
    <button type="button" class="btn btn-sm btn-link" @click="copy(redirectUri)">Kopírovat</button>
    <div class="small muted">
      Adresa vychází z veřejné URL této organizace (viz Nastavení).
    </div>
  </div>
  <ErrorBox :error="err" />

  <form v-if="form.open" class="card form" autocomplete="off" @submit.prevent="save">
    <h2>{{ form.id === null ? 'Nový poskytovatel' : `Úprava: ${form.data.name}` }}</h2>
    <ErrorBox :error="form.err" />
    <div class="form-grid">
      <div class="field">
        <label for="i-slug">Identifikátor (slug)<span class="req">*</span></label>
        <input
          id="i-slug"
          v-model="form.data.slug"
          type="text"
          required
          pattern="[a-z0-9_\-]+"
          placeholder="google"
          title="Krátký jedinečný identifikátor do URL, jen malá písmena, číslice, _ a -, např. google"
        />
        <span class="hint">Login URL: /api/auth/oidc/{{ form.data.slug || '…' }}/start</span>
        <FieldError :error="form.err" field="slug" />
      </div>
      <div class="field">
        <label for="i-name">Název (tlačítko)<span class="req">*</span></label>
        <input
          id="i-name"
          v-model="form.data.name"
          type="text"
          required
          placeholder="Google Workspace"
          title="Text tlačítka na přihlašovací stránce (Přihlásit přes …), např. Google Workspace"
        />
        <FieldError :error="form.err" field="name" />
      </div>
      <div class="field">
        <label for="i-issuer">Issuer URL<span class="req">*</span></label>
        <input
          id="i-issuer"
          v-model="form.data.issuer_url"
          type="url"
          required
          placeholder="https://accounts.google.com"
          title="Adresa OIDC vydavatele (bez /.well-known/openid-configuration), např. https://accounts.google.com"
        />
        <FieldError :error="form.err" field="issuer_url" />
      </div>
      <div class="field">
        <label for="i-client">Client ID<span class="req">*</span></label>
        <input
          id="i-client"
          v-model="form.data.client_id"
          type="text"
          required
          title="Client ID aplikace zaregistrované u poskytovatele (s výše uvedenou Redirect URI)"
        />
        <FieldError :error="form.err" field="client_id" />
      </div>
      <div class="field">
        <label for="i-secret">Client secret</label>
        <input
          id="i-secret"
          v-model="form.data.client_secret"
          type="password"
          autocomplete="new-password"
          :placeholder="form.hasSecret ? '•••••• (uloženo – prázdné = beze změny)' : ''"
          title="Client secret aplikace od poskytovatele; při úpravě nechte prázdné, pokud ho neměníte"
        />
        <FieldError :error="form.err" field="client_secret" />
      </div>
      <div class="field">
        <label for="i-scopes">Scopes</label>
        <input
          id="i-scopes"
          v-model="form.data.scopes"
          type="text"
          title="Požadované OIDC scopes oddělené mezerou, musí obsahovat openid, např. openid profile email"
        />
        <FieldError :error="form.err" field="scopes" />
      </div>
      <div class="field">
        <label for="i-claim">Claim s uživatelským jménem</label>
        <input
          id="i-claim"
          v-model="form.data.username_claim"
          type="text"
          title="Claim z ID tokenu použitý jako uživatelské jméno: preferred_username (výchozí), email, sub nebo name"
        />
        <FieldError :error="form.err" field="username_claim" />
      </div>
      <div class="field">
        <label for="i-role">Výchozí role nových uživatelů</label>
        <select
          id="i-role"
          v-model="form.data.default_role"
          title="Role, kterou dostane automaticky založený uživatel při prvním přihlášení přes tohoto poskytovatele"
        >
          <option value="viewer">{{ ROLE_LABELS.viewer }}</option>
          <option value="editor">{{ ROLE_LABELS.editor }}</option>
          <option value="admin">{{ ROLE_LABELS.admin }}</option>
        </select>
        <FieldError :error="form.err" field="default_role" />
      </div>
    </div>
    <div class="row checks">
      <label class="check" title="Zaškrtnuto: poskytovatel se nabízí na přihlašovací stránce a lze se přes něj přihlásit">
        <input v-model="form.data.enabled" type="checkbox" /> Povoleno
      </label>
      <label
        class="check"
        title="Zaškrtnuto: neznámý uživatel se při prvním přihlášení automaticky založí s výchozí rolí; jinak ho musí založit a propojit administrátor"
      >
        <input v-model="form.data.auto_provision" type="checkbox" /> Automaticky zakládat uživatele
      </label>
      <label
        class="check"
        title="Zaškrtnuto: i po přihlášení přes tohoto poskytovatele je nutné ověření TOTP nebo passkey (jinak se spoléhá na poskytovatele)"
      >
        <input v-model="form.data.require_mfa" type="checkbox" /> Vyžadovat druhý faktor
      </label>
    </div>
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="form.busy">Uložit</button>
      <button type="button" class="btn" @click="form.open = false">Zrušit</button>
    </div>
  </form>

  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Název</th>
            <th>Slug</th>
            <th>Issuer</th>
            <th>Nastavení</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <tr v-for="i in idps" :key="i.id">
            <td>
              <strong>{{ i.name }}</strong>
              <span v-if="!i.enabled" class="badge badge-danger">vypnuto</span>
            </td>
            <td class="mono">{{ i.slug }}</td>
            <td class="small">{{ i.issuer_url }}</td>
            <td>
              <span v-if="i.auto_provision" class="badge">auto-provisioning ({{ ROLE_LABELS[i.default_role] }})</span>
              <span v-if="i.require_mfa" class="badge badge-warning">MFA</span>
              <span v-if="!i.has_secret" class="badge badge-danger">bez secretu</span>
            </td>
            <td class="actions">
              <button type="button" class="btn btn-sm" @click="editIdp(i)">Upravit</button>
              <button type="button" class="btn btn-sm btn-danger" @click="remove(i)">Smazat</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!idps.length" class="empty">Žádní poskytovatelé identity</div>
  </div>
</template>

<style scoped>
.table-card {
  padding: 0;
  overflow: hidden;
}
.uri {
  overflow-wrap: anywhere;
}
.checks {
  gap: 20px;
}
.badge {
  margin-right: 4px;
}
</style>
