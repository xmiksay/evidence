<script setup lang="ts">
import { onMounted, reactive, ref } from 'vue'
import { api, toApiError, type ApiError, type Role, type TokenWithUser, type User, type Id } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { session } from '../session'
import { confirmAction, fmtDate, fmtDateTime, ROLE_LABELS } from '../util'
const users = ref<User[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)
const notice = ref('')

const form = reactive({
  open: false,
  id: null as Id | null,
  username: '',
  email: '',
  display_name: '',
  role: 'viewer' as Role,
  active: true,
  password: '',
  busy: false,
  err: null as ApiError | null,
  user: null as User | null,
})

async function load() {
  try {
    users.value = await api.users.list()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}
const tokens = ref<TokenWithUser[]>([])
const tokensErr = ref<ApiError | null>(null)

async function loadTokens() {
  try {
    tokens.value = await api.tokens.list()
  } catch (e) {
    tokensErr.value = toApiError(e)
  }
}

async function revokeToken(t: TokenWithUser) {
  if (!confirmAction(`Zneplatnit token „${t.name}“ uživatele ${t.user.username}?`)) return
  tokensErr.value = null
  try {
    await api.tokens.revoke(t.id)
    await loadTokens()
  } catch (e) {
    tokensErr.value = toApiError(e)
  }
}

function tokenExpired(t: TokenWithUser): boolean {
  return !!t.expires_at && new Date(t.expires_at).getTime() < Date.now()
}

onMounted(() => {
  void load()
  void loadTokens()
})

function newUser() {
  Object.assign(form, {
    open: true,
    id: null,
    username: '',
    email: '',
    display_name: '',
    role: 'viewer',
    active: true,
    password: '',
    err: null,
    user: null,
  })
}

function editUser(u: User) {
  Object.assign(form, {
    open: true,
    id: u.id,
    username: u.username,
    email: u.email,
    display_name: u.display_name,
    role: u.role,
    active: u.active,
    password: '',
    err: null,
    user: u,
  })
  window.scrollTo({ top: 0, behavior: 'smooth' })
}

async function save() {
  form.busy = true
  form.err = null
  notice.value = ''
  const body = {
    username: form.username.trim(),
    email: form.email.trim(),
    display_name: form.display_name.trim(),
    role: form.role,
    active: form.active,
    ...(form.password ? { password: form.password } : {}),
  }
  try {
    if (form.id === null) await api.users.create(body)
    else await api.users.update(form.id, body)
    form.open = false
    notice.value = 'Uživatel uložen.'
    await load()
  } catch (e) {
    form.err = toApiError(e)
  } finally {
    form.busy = false
  }
}

async function remove(u: User) {
  if (!confirmAction(`Smazat uživatele ${u.username}?`)) return
  err.value = null
  try {
    await api.users.remove(u.id)
    if (form.id === u.id) form.open = false
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

async function resetMfa(u: User) {
  if (!confirmAction(`Zrušit všechny druhé faktory (TOTP i passkeys) uživatele ${u.username}?`)) return
  err.value = null
  notice.value = ''
  try {
    await api.users.resetMfa(u.id)
    notice.value = `Druhé faktory uživatele ${u.username} byly zrušeny.`
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div class="page-head">
    <h1>Uživatelé</h1>
    <button type="button" class="btn btn-primary" @click="newUser">+ Nový uživatel</button>
  </div>
  <ErrorBox :error="err" />
  <div v-if="notice" class="alert alert-success">{{ notice }}</div>

  <form v-if="form.open" class="card form" autocomplete="off" @submit.prevent="save">
    <h2>{{ form.id === null ? 'Nový uživatel' : `Úprava: ${form.username}` }}</h2>
    <ErrorBox :error="form.err" />
    <div class="form-grid">
      <div class="field">
        <label for="u-username">Uživatelské jméno<span class="req">*</span></label>
        <input
          id="u-username"
          v-model="form.username"
          type="text"
          required
          autocomplete="off"
          title="Přihlašovací jméno, jedinečné v organizaci, např. jnovak"
        />
        <FieldError :error="form.err" field="username" />
      </div>
      <div class="field">
        <label for="u-name">Zobrazované jméno</label>
        <input
          id="u-name"
          v-model="form.display_name"
          type="text"
          title="Celé jméno zobrazované v aplikaci a v historii změn, např. Jan Novák – nepovinné"
        />
        <FieldError :error="form.err" field="display_name" />
      </div>
      <div class="field">
        <label for="u-email">E-mail</label>
        <input
          id="u-email"
          v-model="form.email"
          type="email"
          title="E-mailová adresa uživatele, např. jan.novak@firma.cz – nepovinné"
        />
        <FieldError :error="form.err" field="email" />
      </div>
      <div class="field">
        <label for="u-role">Role</label>
        <select
          id="u-role"
          v-model="form.role"
          title="Oprávnění: Čtenář jen prohlíží, Editor upravuje zařízení, zákazníky a tagy, Správce může vše včetně uživatelů a nastavení"
        >
          <option value="viewer">{{ ROLE_LABELS.viewer }} – jen čtení</option>
          <option value="editor">{{ ROLE_LABELS.editor }} – zařízení</option>
          <option value="admin">{{ ROLE_LABELS.admin }} – vše</option>
        </select>
        <FieldError :error="form.err" field="role" />
      </div>
      <div class="field">
        <label for="u-pass">{{ form.id === null ? 'Heslo' : 'Nové heslo' }}</label>
        <input
          id="u-pass"
          v-model="form.password"
          type="password"
          autocomplete="new-password"
          :title="
            form.id === null
              ? 'Heslo pro přihlášení jménem a heslem, alespoň 10 znaků; prázdné = jen přihlášení přes IdP'
              : 'Nové heslo, alespoň 10 znaků; prázdné = heslo se nemění'
          "
        />
        <span class="hint">
          {{ form.id === null ? 'Bez hesla se uživatel přihlásí jen přes IdP.' : 'Prázdné = beze změny.' }}
        </span>
        <FieldError :error="form.err" field="password" />
      </div>
      <div class="field">
        <span class="label">Stav</span>
        <label class="check" title="Nezaškrtnuto: uživatel se nemůže přihlásit ani používat API tokeny">
          <input v-model="form.active" type="checkbox" /> Aktivní
        </label>
      </div>
    </div>
    <div v-if="form.user?.identities.length" class="field">
      <span class="label">Propojené identity</span>
      <div>
        <span v-for="i in form.user.identities" :key="`${i.idp_id}-${i.subject}`" class="badge">
          {{ i.idp_slug }}: {{ i.subject }}
        </span>
      </div>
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
            <th>Uživatel</th>
            <th>E-mail</th>
            <th>Role</th>
            <th>Přihlášení</th>
            <th>MFA</th>
            <th>Vytvořen</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <tr v-for="u in users" :key="u.id" :class="{ inactive: !u.active }">
            <td>
              <strong>{{ u.username }}</strong>
              <span v-if="u.display_name" class="muted"> · {{ u.display_name }}</span>
              <span v-if="!u.active" class="badge badge-danger">neaktivní</span>
              <span v-if="u.id === session?.user.id" class="badge badge-primary">vy</span>
            </td>
            <td>{{ u.email }}</td>
            <td>{{ ROLE_LABELS[u.role] }}</td>
            <td>
              <span v-if="u.has_password" class="badge">heslo</span>
              <span v-for="i in u.identities" :key="`${i.idp_id}-${i.subject}`" class="badge" :title="i.subject">
                {{ i.idp_slug }}
              </span>
            </td>
            <td>
              <span v-if="u.totp_enabled" class="badge badge-success">TOTP</span>
              <span v-if="u.passkey_count" class="badge badge-success">passkey ×{{ u.passkey_count }}</span>
              <span v-if="!u.totp_enabled && !u.passkey_count" class="muted">–</span>
            </td>
            <td class="muted small">{{ fmtDate(u.created_at) }}</td>
            <td class="actions">
              <button type="button" class="btn btn-sm" @click="editUser(u)">Upravit</button>
              <button
                v-if="u.totp_enabled || u.passkey_count"
                type="button"
                class="btn btn-sm"
                @click="resetMfa(u)"
              >
                Reset MFA
              </button>
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="u.id === session?.user.id"
                @click="remove(u)"
              >
                Smazat
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
  </div>

  <h2 class="tokens-head">API tokeny uživatelů</h2>
  <ErrorBox :error="tokensErr" />
  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Uživatel</th>
            <th>Název</th>
            <th>Token</th>
            <th>Oprávnění</th>
            <th>Platnost do</th>
            <th>Naposledy použit</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <tr v-for="t in tokens" :key="t.id">
            <td>{{ t.user.username }}</td>
            <td>{{ t.name }}</td>
            <td class="mono small">{{ t.prefix }}…</td>
            <td>
              <span class="badge" :class="t.scope === 'write' ? 'badge-warning' : ''">
                {{ t.scope === 'write' ? 'zápis' : 'čtení' }}
              </span>
            </td>
            <td class="small">
              <span v-if="!t.expires_at" class="muted">bez expirace</span>
              <span v-else :class="{ 'field-error': tokenExpired(t) }">{{ fmtDate(t.expires_at) }}</span>
            </td>
            <td class="small muted">{{ fmtDateTime(t.last_used_at) }}</td>
            <td class="actions">
              <button type="button" class="btn btn-sm btn-danger" @click="revokeToken(t)">Zneplatnit</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="!tokens.length" class="empty">Žádné tokeny</div>
  </div>
</template>

<style scoped>
.tokens-head {
  margin-top: 24px;
}
.table-card {
  padding: 0;
  overflow: hidden;
}
.badge {
  margin-right: 4px;
}
tr.inactive td {
  opacity: 0.6;
}
</style>
