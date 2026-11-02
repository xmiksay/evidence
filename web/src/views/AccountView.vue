<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { account as accountApi, toApiError, type Account, type ApiError, type Passkey } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import PasskeyAdd from '../components/PasskeyAdd.vue'
import TokenSection from '../components/TokenSection.vue'
import TotpEnroll from '../components/TotpEnroll.vue'
import { confirmAction, fmtDateTime, ROLE_LABELS } from '../util'

const account = ref<Account | null>(null)
const loadErr = ref<ApiError | null>(null)
const err = ref<ApiError | null>(null)

const pwCurrent = ref('')
const pwNew = ref('')
const pwNew2 = ref('')
const pwErr = ref<ApiError | null>(null)
const pwBusy = ref(false)
const pwDone = ref(false)

const totpSetupOpen = ref(false)

async function load() {
  try {
    account.value = await accountApi.get()
  } catch (e) {
    loadErr.value = toApiError(e)
  }
}
onMounted(load)

async function changePassword() {
  pwErr.value = null
  pwDone.value = false
  if (pwNew.value !== pwNew2.value) {
    pwErr.value = toApiError(new Error('Nová hesla se neshodují'))
    return
  }
  pwBusy.value = true
  try {
    await accountApi.changePassword(pwCurrent.value, pwNew.value)
    pwCurrent.value = pwNew.value = pwNew2.value = ''
    pwDone.value = true
  } catch (e) {
    pwErr.value = toApiError(e)
  } finally {
    pwBusy.value = false
  }
}

async function disableTotp() {
  if (!confirmAction('Opravdu vypnout ověřování aplikací (TOTP)? Záložní kódy přestanou platit.')) return
  err.value = null
  try {
    await accountApi.totpDisable()
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}

async function totpDone() {
  totpSetupOpen.value = false
  await load()
}

function passkeyAdded(pk: Passkey) {
  account.value?.passkeys.push(pk)
}

async function removePasskey(pk: Passkey) {
  if (!confirmAction(`Odebrat passkey „${pk.name}“?`)) return
  err.value = null
  try {
    await accountApi.webauthnDelete(pk.id)
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div class="page-head">
    <h1>Můj účet</h1>
  </div>
  <ErrorBox :error="loadErr" />
  <template v-if="account">
    <ErrorBox :error="err" />
    <div class="card">
      <dl class="props">
        <dt>Uživatelské jméno</dt>
        <dd>{{ account.user.username }}</dd>
        <dt>Jméno</dt>
        <dd>{{ account.user.display_name || '–' }}</dd>
        <dt>E-mail</dt>
        <dd>{{ account.user.email || '–' }}</dd>
        <dt>Role</dt>
        <dd>{{ ROLE_LABELS[account.user.role] }}</dd>
      </dl>
    </div>

    <div class="grid-2">
      <div class="card">
        <h2>Heslo</h2>
        <form v-if="account.has_password" class="form" @submit.prevent="changePassword">
          <ErrorBox :error="pwErr" />
          <div v-if="pwDone" class="alert alert-success">Heslo bylo změněno.</div>
          <div class="field">
            <label for="pw-cur">Současné heslo</label>
            <input
              id="pw-cur"
              v-model="pwCurrent"
              type="password"
              autocomplete="current-password"
              required
              title="Heslo, kterým se nyní přihlašujete – ověřuje, že změnu provádíte vy"
            />
            <FieldError :error="pwErr" field="current" />
          </div>
          <div class="field">
            <label for="pw-new">Nové heslo</label>
            <input
              id="pw-new"
              v-model="pwNew"
              type="password"
              autocomplete="new-password"
              required
              title="Nové heslo, alespoň 10 znaků"
            />
            <FieldError :error="pwErr" field="new" />
          </div>
          <div class="field">
            <label for="pw-new2">Nové heslo znovu</label>
            <input
              id="pw-new2"
              v-model="pwNew2"
              type="password"
              autocomplete="new-password"
              required
              :aria-invalid="pwNew2 && pwNew !== pwNew2 ? 'true' : undefined"
              title="Zopakujte nové heslo pro kontrolu překlepů"
            />
          </div>
          <div class="form-actions">
            <button class="btn btn-primary" :disabled="pwBusy">Změnit heslo</button>
          </div>
        </form>
        <p v-else class="muted">
          Účet nemá nastavené heslo (přihlašujete se přes poskytovatele identity). Heslo může nastavit správce.
        </p>
      </div>

      <div class="card">
        <h2>Ověřovací aplikace (TOTP)</h2>
        <template v-if="account.totp_enabled">
          <p><span class="badge badge-success">Zapnuto</span></p>
          <button type="button" class="btn btn-danger" @click="disableTotp">Vypnout TOTP</button>
        </template>
        <template v-else>
          <p class="muted">Kódy z aplikace v telefonu jako druhý faktor přihlášení.</p>
          <TotpEnroll v-if="totpSetupOpen" @done="totpDone" @cancel="totpSetupOpen = false" />
          <button v-else type="button" class="btn btn-primary" @click="totpSetupOpen = true">Nastavit</button>
        </template>
      </div>
    </div>

    <div class="card">
      <h2>Passkeys a bezpečnostní klíče</h2>
      <table v-if="account.passkeys.length" class="table passkeys">
        <thead>
          <tr>
            <th>Název</th>
            <th>Přidán</th>
            <th>Naposledy použit</th>
            <th />
          </tr>
        </thead>
        <tbody>
          <tr v-for="pk in account.passkeys" :key="pk.id">
            <td>{{ pk.name }}</td>
            <td class="small muted">{{ fmtDateTime(pk.created_at) }}</td>
            <td class="small muted">{{ fmtDateTime(pk.last_used_at) }}</td>
            <td class="actions">
              <button type="button" class="btn btn-sm btn-danger" @click="removePasskey(pk)">Odebrat</button>
            </td>
          </tr>
        </tbody>
      </table>
      <p v-else class="muted">Zatím žádné passkeys.</p>
      <PasskeyAdd @added="passkeyAdded" />
    </div>

    <TokenSection />
  </template>
</template>

<style scoped>
.passkeys {
  margin-bottom: 12px;
}
</style>
