<script setup lang="ts">
import { ref } from 'vue'
import { account, toApiError, type ApiError, type TotpSetup } from '../api'
import ErrorBox from './ErrorBox.vue'

const emit = defineEmits<{ done: []; cancel: [] }>()
withDefaults(defineProps<{ cancellable?: boolean }>(), { cancellable: true })

const setup = ref<TotpSetup | null>(null)
const code = ref('')
const recovery = ref<string[] | null>(null)
const busy = ref(false)
const err = ref<ApiError | null>(null)
const copied = ref(false)

async function start() {
  busy.value = true
  err.value = null
  try {
    setup.value = await account.totpSetup()
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function confirm() {
  busy.value = true
  err.value = null
  try {
    const r = await account.totpConfirm(code.value.trim())
    recovery.value = r.recovery_codes
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function copy() {
  if (!recovery.value) return
  try {
    await navigator.clipboard.writeText(recovery.value.join('\n'))
    copied.value = true
  } catch {
    /* ignore */
  }
}

function download() {
  if (!recovery.value) return
  const blob = new Blob([recovery.value.join('\n') + '\n'], { type: 'text/plain' })
  const a = document.createElement('a')
  a.href = URL.createObjectURL(blob)
  a.download = 'evidence-recovery-codes.txt'
  a.click()
  URL.revokeObjectURL(a.href)
}
</script>

<template>
  <div class="totp">
    <ErrorBox :error="err" />

    <template v-if="recovery">
      <div class="alert alert-success">Ověřování pomocí aplikace (TOTP) je aktivní.</div>
      <p>
        <strong>Záložní kódy</strong> – uložte si je na bezpečné místo. Každý lze použít jednou místo kódu
        z aplikace. Znovu už zobrazeny nebudou.
      </p>
      <ul class="codes mono">
        <li v-for="c in recovery" :key="c">{{ c }}</li>
      </ul>
      <div class="form-actions">
        <button type="button" class="btn" @click="copy">{{ copied ? 'Zkopírováno' : 'Kopírovat' }}</button>
        <button type="button" class="btn" @click="download">Stáhnout .txt</button>
        <button type="button" class="btn btn-primary" @click="emit('done')">Hotovo</button>
      </div>
    </template>

    <template v-else-if="setup">
      <p>Naskenujte QR kód v aplikaci (Google Authenticator, Aegis, 1Password…) a zadejte vygenerovaný kód.</p>
      <div class="qr" v-html="setup.qr_svg" />
      <p class="small muted">
        Nebo zadejte klíč ručně: <code class="secret">{{ setup.secret }}</code>
        · <a :href="setup.otpauth_url">otevřít v aplikaci</a>
      </p>
      <form class="row" @submit.prevent="confirm">
        <input
          v-model="code"
          type="text"
          inputmode="numeric"
          autocomplete="one-time-code"
          placeholder="123456"
          maxlength="10"
          required
          title="Aktuální 6místný kód z aplikace autentizátoru, např. 123456"
          class="code-input"
          :aria-invalid="err?.fields.code ? 'true' : undefined"
        />
        <button class="btn btn-primary" :disabled="busy || !code">Ověřit a zapnout</button>
        <button v-if="cancellable" type="button" class="btn" @click="emit('cancel')">Zrušit</button>
      </form>
      <span v-if="err?.fields.code" class="field-error">{{ err.fields.code }}</span>
    </template>

    <template v-else>
      <div class="form-actions">
        <button type="button" class="btn btn-primary" :disabled="busy" @click="start">Nastavit aplikaci (TOTP)</button>
        <button v-if="cancellable" type="button" class="btn" @click="emit('cancel')">Zrušit</button>
      </div>
    </template>
  </div>
</template>

<style scoped>
.qr {
  width: 200px;
  height: 200px;
  background: #fff;
  padding: 8px;
  border-radius: var(--radius);
  border: 1px solid var(--border);
}
.qr :deep(svg) {
  width: 100%;
  height: 100%;
  display: block;
}
.secret {
  overflow-wrap: anywhere;
}
.code-input {
  width: 140px;
  font-family: var(--mono);
  letter-spacing: 0.15em;
}
.codes {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
  gap: 4px 16px;
  padding: 10px 14px;
  list-style: none;
  background: var(--surface-2);
  border-radius: var(--radius);
  margin: 0 0 12px;
}
</style>
