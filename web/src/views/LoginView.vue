<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { ApiError, auth, toApiError, type AuthConfig, type Session } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import PasskeyAdd from '../components/PasskeyAdd.vue'
import TotpEnroll from '../components/TotpEnroll.vue'
import { logout, setSession } from '../session'
import { getCredential, webauthnSupported } from '../webauthn'

type Step = 'loading' | 'login' | 'mfa' | 'setup'

const route = useRoute()
const host = window.location.host
const router = useRouter()

const step = ref<Step>('loading')
const config = ref<AuthConfig | null>(null)
const configError = ref<ApiError | null>(null)
const err = ref<ApiError | null>(null)
const info = ref('')
const session = ref<Session | null>(null)

const username = ref('')
const password = ref('')
const code = ref('')
const busy = ref(false)
const setupMethod = ref<'totp' | 'webauthn'>('totp')

const canTotp = computed(() => !session.value || session.value.mfa_methods.includes('totp'))
const canWebauthn = computed(() => !!session.value?.mfa_methods.includes('webauthn') && webauthnSupported())

function redirectTarget(): string {
  const r = route.query.redirect
  if (typeof r === 'string' && r.startsWith('/') && !r.startsWith('//') && !r.startsWith('/login')) return r
  return '/'
}

function applySession(s: Session) {
  session.value = s
  setSession(s)
  if (s.state === 'authenticated') {
    void router.replace(redirectTarget())
  } else if (s.state === 'mfa_required') {
    step.value = 'mfa'
    code.value = ''
  } else {
    step.value = 'setup'
    setupMethod.value = webauthnSupported() ? setupMethod.value : 'totp'
  }
}

async function init() {
  step.value = 'loading'
  err.value = null
  info.value = ''
  configError.value = null
  const qErr = route.query.error
  if (typeof qErr === 'string' && qErr) err.value = new ApiError(400, 'bad_request', qErr)

  try {
    config.value = await auth.config()
  } catch (e) {
    configError.value = toApiError(e)
    config.value = null
    step.value = 'login'
    return
  }

  let s: Session | null = null
  try {
    s = await auth.me()
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 401)) err.value = toApiError(e)
  }

  if (s) {
    applySession(s)
    return
  }
  session.value = null
  setSession(null)
  if ((route.query.step === 'mfa' || route.query.step === 'setup') && !err.value) {
    info.value = 'Přihlášení vypršelo, přihlaste se prosím znovu.'
  }
  step.value = 'login'
}

onMounted(init)

async function submitLogin() {
  busy.value = true
  err.value = null
  try {
    applySession(await auth.login(username.value.trim(), password.value))
    password.value = ''
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function submitTotp() {
  busy.value = true
  err.value = null
  try {
    applySession(await auth.mfaTotp(code.value.replace(/\s+/g, '')))
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function usePasskey() {
  busy.value = true
  err.value = null
  try {
    const opts = await auth.mfaWebauthnStart()
    let cred
    try {
      cred = await getCredential(opts)
    } catch (e) {
      throw new ApiError(0, 'bad_request', 'Ověření klíčem selhalo: ' + (e instanceof Error ? e.message : String(e)))
    }
    applySession(await auth.mfaWebauthnFinish(cred))
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function enrolled() {
  try {
    const s = await auth.me()
    applySession(s)
    if (s.state === 'mfa_setup_required') {
      err.value = new ApiError(0, 'bad_request', 'Ověření se nepodařilo dokončit, zkuste to znovu.')
    }
  } catch (e) {
    err.value = toApiError(e)
  }
}

async function cancel() {
  try {
    await logout()
  } catch {
    /* ignore */
  }
  session.value = null
  step.value = 'login'
  err.value = null
  void router.replace({ name: 'login' })
}
</script>

<template>
  <div class="center">
    <div class="card box">
      <div class="brand">
        <span class="muted small">Evidence</span>
        <h1>{{ config?.namespace.name ?? (configError ? 'Evidence' : '') }}</h1>
      </div>

      <div v-if="step === 'loading'" class="loading">Načítání…</div>

      <template v-else-if="configError && step === 'login'">
        <template v-if="configError.status === 404">
          <h2>Neznámá doména</h2>
          <div class="alert alert-error">
            Pro doménu <strong>{{ host }}</strong> není nakonfigurován žádný namespace (organizace).
          </div>
          <p class="muted small">
            Zkontrolujte adresu. Správce ji nastaví příkazem <code>evidence ns set &lt;slug&gt; --url https://{{ host }}</code>.
          </p>
        </template>
        <div v-else class="alert alert-error">{{ configError.message }}</div>
        <button type="button" class="btn" @click="init">Zkusit znovu</button>
      </template>

      <!-- ---------- step 1: login ---------- -->
      <template v-else-if="step === 'login' && config">
        <div v-if="info" class="alert alert-info">{{ info }}</div>
        <ErrorBox :error="err" />

        <div v-if="config.idps.length" class="idps">
          <a v-for="idp in config.idps" :key="idp.slug" class="btn btn-block" :href="auth.oidcStartUrl(idp.slug)">
            Přihlásit přes {{ idp.name }}
          </a>
        </div>

        <div v-if="config.idps.length && config.local_login" class="divider"><span>nebo</span></div>

        <form v-if="config.local_login" class="form" @submit.prevent="submitLogin">
          <div class="field">
            <label for="username">Uživatelské jméno</label>
            <input
              id="username"
              v-model="username"
              type="text"
              autocomplete="username"
              required
              autofocus
              :aria-invalid="err?.fields.username ? 'true' : undefined"
              title="Vaše uživatelské (přihlašovací) jméno, které vám přidělil správce"
            />
            <span v-if="err?.fields.username" class="field-error">{{ err.fields.username }}</span>
          </div>
          <div class="field">
            <label for="password">Heslo</label>
            <input
              id="password"
              v-model="password"
              type="password"
              autocomplete="current-password"
              required
              :aria-invalid="err?.fields.password ? 'true' : undefined"
              title="Vaše heslo k tomuto účtu"
            />
            <span v-if="err?.fields.password" class="field-error">{{ err.fields.password }}</span>
          </div>
          <button class="btn btn-primary btn-block" :disabled="busy">Přihlásit</button>
        </form>

        <p v-if="!config.local_login && !config.idps.length" class="muted">
          Pro tuto organizaci není nastaven žádný způsob přihlášení.
        </p>
      </template>

      <!-- ---------- step 2: MFA ---------- -->
      <template v-else-if="step === 'mfa'">
        <h2>Ověření druhým faktorem</h2>
        <p v-if="session" class="muted small">Uživatel {{ session.user.display_name || session.user.username }}</p>
        <ErrorBox :error="err" />

        <form v-if="canTotp" class="form" @submit.prevent="submitTotp">
          <div class="field">
            <label for="code">Kód z aplikace</label>
            <input
              id="code"
              v-model="code"
              type="text"
              inputmode="numeric"
              autocomplete="one-time-code"
              placeholder="123456"
              maxlength="32"
              required
              autofocus
              class="code"
              title="Aktuální 6místný kód z aplikace autentizátoru (např. 123456), nebo jeden ze záložních kódů"
            />
            <span class="hint">Můžete zadat také jeden ze záložních kódů.</span>
          </div>
          <button class="btn btn-primary btn-block" :disabled="busy || !code">Ověřit</button>
        </form>

        <div v-if="canTotp && canWebauthn" class="divider"><span>nebo</span></div>

        <button v-if="canWebauthn" type="button" class="btn btn-block" :disabled="busy" @click="usePasskey">
          Použít passkey / bezpečnostní klíč
        </button>
        <p v-else-if="session?.mfa_methods.includes('webauthn') && !webauthnSupported()" class="muted small">
          Tento prohlížeč nepodporuje passkeys.
        </p>

        <button type="button" class="btn btn-link" @click="cancel">Zrušit a odhlásit</button>
      </template>

      <!-- ---------- step 2b: forced MFA enrollment ---------- -->
      <template v-else-if="step === 'setup'">
        <h2>Nastavení dvoufázového ověření</h2>
        <p class="muted">
          Tato organizace vyžaduje druhý faktor. Než budete pokračovat, nastavte si aplikaci pro ověřovací kódy nebo
          passkey.
        </p>
        <ErrorBox :error="err" />
        <div class="tabs setup-tabs">
          <button type="button" :class="{ active: setupMethod === 'totp' }" @click="setupMethod = 'totp'">
            Aplikace (TOTP)
          </button>
          <button
            type="button"
            :class="{ active: setupMethod === 'webauthn' }"
            :disabled="!webauthnSupported()"
            @click="setupMethod = 'webauthn'"
          >
            Passkey
          </button>
        </div>
        <TotpEnroll v-if="setupMethod === 'totp'" :cancellable="false" @done="enrolled" />
        <PasskeyAdd v-else @added="enrolled" />
        <button type="button" class="btn btn-link" @click="cancel">Zrušit a odhlásit</button>
      </template>
    </div>
  </div>
</template>

<style scoped>
.center {
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 16px;
}
.box {
  width: 100%;
  max-width: 420px;
  display: grid;
  gap: 12px;
}
.brand h1 {
  margin: 2px 0 0;
}
h2 {
  margin: 0;
}
.box p {
  margin: 0;
}
.idps {
  display: grid;
  gap: 8px;
}
.divider {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--muted);
  font-size: 0.85em;
}
.divider::before,
.divider::after {
  content: '';
  flex: 1;
  border-top: 1px solid var(--border);
}
.code {
  font-family: var(--mono);
  letter-spacing: 0.15em;
}
.setup-tabs {
  justify-self: start;
}
</style>
