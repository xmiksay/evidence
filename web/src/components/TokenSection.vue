<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { account, toApiError, type ApiError, type Token, type TokenScope } from '../api'
import { confirmAction, fmtDate, fmtDateTime } from '../util'
import ErrorBox from './ErrorBox.vue'
import FieldError from './FieldError.vue'

const tokens = ref<Token[]>([])
const err = ref<ApiError | null>(null)
const formErr = ref<ApiError | null>(null)
const busy = ref(false)

const name = ref('')
const scope = ref<TokenScope>('read')
const expires = ref<number | null>(90)

const created = ref<{ token: Token; secret: string } | null>(null)
const copied = ref(false)

const mcpUrl = `${window.location.origin}/mcp`
/** The new secret when one was just created, else a placeholder. */
const tokenText = computed(() => created.value?.secret ?? 'evd_…')
const claudeCodeCmd = computed(
  () => `claude mcp add --transport http evidence ${mcpUrl} \\\n  --header "Authorization: Bearer ${tokenText.value}"`,
)
const jsonConfig = computed(() =>
  JSON.stringify(
    { mcpServers: { evidence: { type: 'http', url: mcpUrl, headers: { Authorization: `Bearer ${tokenText.value}` } } } },
    null,
    2,
  ),
)
const remoteConfig = computed(() =>
  JSON.stringify(
    {
      mcpServers: {
        evidence: {
          command: 'npx',
          args: ['-y', 'mcp-remote', mcpUrl, '--header', `Authorization: Bearer ${tokenText.value}`],
        },
      },
    },
    null,
    2,
  ),
)

async function load() {
  try {
    tokens.value = await account.tokens()
  } catch (e) {
    err.value = toApiError(e)
  }
}
onMounted(load)

function isExpired(t: Token): boolean {
  return !!t.expires_at && new Date(t.expires_at).getTime() < Date.now()
}

async function create() {
  busy.value = true
  formErr.value = null
  copied.value = false
  try {
    created.value = await account.createToken({ name: name.value.trim(), scope: scope.value, expires_in_days: expires.value })
    name.value = ''
    await load()
  } catch (e) {
    formErr.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function copySecret() {
  if (!created.value) return
  try {
    await navigator.clipboard.writeText(created.value.secret)
    copied.value = true
  } catch {
    /* ignore – the user can select the text */
  }
}

async function revoke(t: Token) {
  if (!confirmAction(`Zneplatnit token „${t.name}“ (${t.prefix}…)? Aplikace, které jej používají, ztratí přístup.`)) return
  err.value = null
  try {
    await account.deleteToken(t.id)
    if (created.value?.token.id === t.id) created.value = null
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div class="card">
    <h2>API tokeny</h2>
    <p class="muted small">
      Osobní tokeny pro skripty (<code>/api</code>) a MCP server. MCP endpoint:
      <code>{{ mcpUrl }}</code> s hlavičkou <code>Authorization: Bearer &lt;token&gt;</code>.
    </p>
    <ErrorBox :error="err" />

    <details class="mcp-help">
      <summary>Jak připojit AI asistenta (MCP)</summary>
      <p class="small">
        Vytvořte token níže (pro asistenta, který má jen číst, stačí <em>Jen čtení</em>) a zadejte jej
        v klientovi jako <code>Bearer</code> token. Asistent pak smí totéž co vy, u tokenu pro čtení nic nezmění.
        <template v-if="created">Ukázky níže už obsahují právě vytvořený token.</template>
      </p>

      <h4>claude.ai (web, desktop i mobilní aplikace)</h4>
      <ol class="small">
        <li><strong>Settings → Connectors → Add custom connector</strong> (v týmovém plánu jej přidává vlastník v nastavení organizace).</li>
        <li>Název např. <code>Evidence</code>, URL <code>{{ mcpUrl }}</code>.</li>
        <li>Do autorizace / pokročilého nastavení vložte token <code class="mono">{{ tokenText }}</code> (posílá se jako <code>Authorization: Bearer …</code>).</li>
        <li>V konverzaci konektor zapněte v nabídce nástrojů.</li>
      </ol>
      <p class="hint">claude.ai se připojuje ze serverů Anthropicu – adresa musí být dostupná z internetu (ne <code>localhost</code> ani VPN).</p>

      <h4>Claude Code</h4>
      <pre class="snippet">{{ claudeCodeCmd }}</pre>

      <h4>Cursor, VS Code a další klienti s podporou HTTP</h4>
      <pre class="snippet">{{ jsonConfig }}</pre>
      <p class="hint">VS Code používá klíč <code>servers</code> místo <code>mcpServers</code>.</p>

      <h4>Klienti jen se stdio (např. Claude Desktop přes konfigurační soubor)</h4>
      <pre class="snippet">{{ remoteConfig }}</pre>
      <p class="hint">Most <code>mcp-remote</code> vyžaduje Node.js. Token v konfiguraci chraňte jako heslo.</p>
    </details>

    <div v-if="created" class="alert alert-warning secret-box">
      <strong>Nový token „{{ created.token.name }}“ – zkopírujte si jej hned, znovu už zobrazen nebude.</strong>
      <div class="row">
        <code class="secret">{{ created.secret }}</code>
        <button type="button" class="btn btn-sm" @click="copySecret">{{ copied ? 'Zkopírováno' : 'Kopírovat' }}</button>
        <button type="button" class="btn btn-sm btn-link" @click="created = null">Skrýt</button>
      </div>
    </div>

    <table v-if="tokens.length" class="table">
      <thead>
        <tr>
          <th>Název</th>
          <th>Token</th>
          <th>Oprávnění</th>
          <th>Vytvořen</th>
          <th>Platnost do</th>
          <th>Naposledy použit</th>
          <th />
        </tr>
      </thead>
      <tbody>
        <tr v-for="t in tokens" :key="t.id">
          <td>{{ t.name }}</td>
          <td class="mono small">{{ t.prefix }}…</td>
          <td>
            <span class="badge" :class="t.scope === 'write' ? 'badge-warning' : ''">
              {{ t.scope === 'write' ? 'zápis' : 'čtení' }}
            </span>
          </td>
          <td class="small muted">{{ fmtDate(t.created_at) }}</td>
          <td class="small">
            <span v-if="!t.expires_at" class="muted">bez expirace</span>
            <span v-else :class="{ 'field-error': isExpired(t) }">
              {{ fmtDate(t.expires_at) }}<template v-if="isExpired(t)"> (vypršel)</template>
            </span>
          </td>
          <td class="small muted">{{ fmtDateTime(t.last_used_at) }}</td>
          <td class="actions">
            <button type="button" class="btn btn-sm btn-danger" @click="revoke(t)">Zneplatnit</button>
          </td>
        </tr>
      </tbody>
    </table>
    <p v-else class="muted">Zatím žádné tokeny.</p>

    <form class="token-form" @submit.prevent="create">
      <h3>Nový token</h3>
      <ErrorBox :error="formErr" />
      <div class="form-grid">
        <div class="field">
          <label for="tok-name">Název<span class="req">*</span></label>
          <input
            id="tok-name"
            v-model="name"
            type="text"
            required
            maxlength="100"
            placeholder="např. Claude MCP, export skript"
            title="Pojmenování tokenu, podle kterého poznáte, kdo ho používá, např. Claude MCP (max. 100 znaků)"
          />
          <FieldError :error="formErr" field="name" />
        </div>
        <div class="field">
          <label for="tok-scope">Oprávnění</label>
          <select id="tok-scope" v-model="scope" title="Co smí klient s tokenem dělat: jen číst, nebo i měnit data (vždy maximálně v rozsahu vaší role)">
            <option value="read">Jen čtení</option>
            <option value="write">Čtení i zápis</option>
          </select>
          <span class="hint">Zápis nikdy nepřekročí vaši roli.</span>
          <FieldError :error="formErr" field="scope" />
        </div>
        <div class="field">
          <label for="tok-exp">Platnost</label>
          <select id="tok-exp" v-model="expires" title="Jak dlouho token platí; po vypršení přestane fungovat a je třeba vytvořit nový">
            <option :value="30">30 dní</option>
            <option :value="90">90 dní</option>
            <option :value="365">365 dní</option>
            <option :value="null">Bez expirace</option>
          </select>
          <FieldError :error="formErr" field="expires_in_days" />
        </div>
      </div>
      <div class="form-actions">
        <button class="btn btn-primary" :disabled="busy || !name.trim()">Vytvořit token</button>
      </div>
    </form>
  </div>
</template>

<style scoped>
.secret-box {
  display: grid;
  gap: 8px;
}
.secret {
  background: var(--surface);
  color: var(--text);
  padding: 4px 8px;
  border-radius: var(--radius);
  border: 1px solid var(--border);
  overflow-wrap: anywhere;
  user-select: all;
}
.mcp-help {
  margin: 8px 0 12px;
  padding: 8px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
}
.mcp-help summary {
  cursor: pointer;
  font-weight: 600;
}
.mcp-help h4 {
  margin: 12px 0 4px;
}
.mcp-help ol {
  margin: 0;
  padding-left: 20px;
}
.snippet {
  background: var(--surface-2);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  padding: 8px;
  overflow-x: auto;
  font-size: 12px;
  margin: 4px 0;
  user-select: all;
}
.token-form {
  margin-top: 16px;
  padding-top: 12px;
  border-top: 1px solid var(--border);
  display: grid;
  gap: 12px;
}
.token-form h3 {
  margin: 0;
}
</style>
