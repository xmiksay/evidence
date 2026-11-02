<script setup lang="ts">
import { ref } from 'vue'
import { account, ApiError, toApiError, type Passkey } from '../api'
import { createCredential, webauthnSupported } from '../webauthn'
import ErrorBox from './ErrorBox.vue'

const emit = defineEmits<{ added: [Passkey] }>()

const name = ref('')
const busy = ref(false)
const err = ref<ApiError | null>(null)
const supported = webauthnSupported()

async function add() {
  busy.value = true
  err.value = null
  try {
    const opts = await account.webauthnRegisterStart(name.value.trim() || 'Passkey')
    let cred
    try {
      cred = await createCredential(opts)
    } catch (e) {
      throw new ApiError(0, 'bad_request', 'Registrace klíče selhala: ' + (e instanceof Error ? e.message : String(e)))
    }
    const pk = await account.webauthnRegisterFinish(cred)
    name.value = ''
    emit('added', pk)
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div>
    <ErrorBox :error="err" list-fields />
    <div v-if="!supported" class="alert alert-warning">Tento prohlížeč nepodporuje WebAuthn / passkeys.</div>
    <form v-else class="row" @submit.prevent="add">
      <input
        v-model="name"
        type="text"
        placeholder="Název klíče (např. YubiKey, telefon)"
        maxlength="100"
        title="Vlastní název klíče, ať ho později poznáte v seznamu, např. YubiKey nebo telefon (nepovinné, max. 100 znaků)"
      />
      <button class="btn btn-primary" :disabled="busy">{{ busy ? 'Čekám na klíč…' : 'Přidat passkey' }}</button>
    </form>
  </div>
</template>
