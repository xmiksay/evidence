<script setup lang="ts">
import { onMounted, reactive, ref, watch } from 'vue'
import { api, toApiError, type ApiError, type Customer, type CustomerWrite, type Id } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import FieldError from '../components/FieldError.vue'
import { isEditor } from '../session'
import { confirmAction, useDebounce } from '../util'

const customers = ref<Customer[]>([])
const loading = ref(true)
const err = ref<ApiError | null>(null)
const q = ref('')
const activeFilter = ref<'true' | 'false' | ''>('true')

const empty = (): CustomerWrite => ({
  code: '',
  name: '',
  ico: '',
  dic: '',
  address: '',
  contact_person: '',
  email: '',
  phone: '',
  note: '',
  active: true,
})

const form = reactive({
  open: false,
  id: null as Id | null,
  data: empty(),
  busy: false,
  err: null as ApiError | null,
})

async function load() {
  loading.value = true
  err.value = null
  try {
    customers.value = await api.customers.list({
      q: q.value.trim() || undefined,
      active: activeFilter.value === '' ? undefined : activeFilter.value === 'true',
    })
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    loading.value = false
  }
}
const debouncedLoad = useDebounce(load, 300)
watch(q, () => debouncedLoad())
watch(activeFilter, load)
onMounted(load)

function newCustomer() {
  Object.assign(form, { open: true, id: null, data: empty(), err: null })
}

function editCustomer(c: Customer) {
  const { id: _id, device_count: _dc, created_at: _c, updated_at: _u, ...data } = c
  Object.assign(form, { open: true, id: c.id, data: { ...data }, err: null })
  window.scrollTo({ top: 0, behavior: 'smooth' })
}

async function save() {
  form.busy = true
  form.err = null
  const d = form.data
  const body: CustomerWrite = { ...d, code: d.code.trim(), name: d.name.trim(), ico: d.ico.trim(), dic: d.dic.trim() }
  try {
    if (form.id === null) await api.customers.create(body)
    else await api.customers.update(form.id, body)
    form.open = false
    await load()
  } catch (e) {
    form.err = toApiError(e)
  } finally {
    form.busy = false
  }
}

async function remove(c: Customer) {
  if (!confirmAction(`Smazat zákazníka ${c.code} – ${c.name}?`)) return
  err.value = null
  try {
    await api.customers.remove(c.id)
    if (form.id === c.id) form.open = false
    await load()
  } catch (e) {
    err.value = toApiError(e)
  }
}
</script>

<template>
  <div class="page-head">
    <h1>Zákazníci</h1>
    <button v-if="isEditor" type="button" class="btn btn-primary" @click="newCustomer">+ Nový zákazník</button>
  </div>
  <ErrorBox :error="err" />

  <form v-if="form.open" class="card form" @submit.prevent="save">
    <h2>{{ form.id === null ? 'Nový zákazník' : `Úprava: ${form.data.name}` }}</h2>
    <ErrorBox :error="form.err" />
    <div class="form-grid">
      <div class="field">
        <label for="c-code">Kód<span class="req">*</span></label>
        <input
          id="c-code"
          v-model="form.data.code"
          type="text"
          class="mono"
          required
          pattern="[A-Za-z0-9_\-]+"
          maxlength="32"
          title="Kód zákazníka, krátký a jedinečný (A–Z, 0–9, _ -), např. ACME – vkládá se do čísel zařízení přes {CUST}"
        />
        <span class="hint">Krátký kód (A–Z, 0–9, _ -), vkládá se do čísel přes <code>{CUST}</code>.</span>
        <FieldError :error="form.err" field="code" />
      </div>
      <div class="field">
        <label for="c-name">Název<span class="req">*</span></label>
        <input
          id="c-name"
          v-model="form.data.name"
          type="text"
          required
          title="Celý název zákazníka nebo firmy, např. ACME s.r.o."
        />
        <FieldError :error="form.err" field="name" />
      </div>
      <div class="field">
        <label for="c-ico">IČO</label>
        <input
          id="c-ico"
          v-model="form.data.ico"
          type="text"
          inputmode="numeric"
          title="Identifikační číslo osoby (8 číslic), např. 12345678 – nepovinné"
        />
        <FieldError :error="form.err" field="ico" />
      </div>
      <div class="field">
        <label for="c-dic">DIČ</label>
        <input
          id="c-dic"
          v-model="form.data.dic"
          type="text"
          title="Daňové identifikační číslo včetně předpony státu, např. CZ12345678 – nepovinné"
        />
        <FieldError :error="form.err" field="dic" />
      </div>
      <div class="field">
        <label for="c-contact">Kontaktní osoba</label>
        <input
          id="c-contact"
          v-model="form.data.contact_person"
          type="text"
          title="Jméno osoby, se kterou u zákazníka jednáte, např. Jan Novák – nepovinné"
        />
        <FieldError :error="form.err" field="contact_person" />
      </div>
      <div class="field">
        <label for="c-email">E-mail</label>
        <input
          id="c-email"
          v-model="form.data.email"
          type="email"
          title="Kontaktní e-mail zákazníka, např. servis@acme.cz – nepovinné"
        />
        <FieldError :error="form.err" field="email" />
      </div>
      <div class="field">
        <label for="c-phone">Telefon</label>
        <input
          id="c-phone"
          v-model="form.data.phone"
          type="text"
          inputmode="tel"
          title="Kontaktní telefon, např. +420 123 456 789 – nepovinné"
        />
        <FieldError :error="form.err" field="phone" />
      </div>
      <div class="field">
        <span class="label">Stav</span>
        <label class="check" title="Aktivního zákazníka lze přiřadit k zařízení; neaktivní se v nabídce výběru nezobrazuje">
          <input v-model="form.data.active" type="checkbox" /> Aktivní
        </label>
      </div>
    </div>
    <div class="grid-2">
      <div class="field">
        <label for="c-address">Adresa</label>
        <textarea
          id="c-address"
          v-model="form.data.address"
          rows="3"
          title="Poštovní adresa zákazníka, víceřádkově (ulice, PSČ a město) – nepovinné"
        />
        <FieldError :error="form.err" field="address" />
      </div>
      <div class="field">
        <label for="c-note">Poznámka</label>
        <textarea
          id="c-note"
          v-model="form.data.note"
          rows="3"
          title="Libovolná interní poznámka k zákazníkovi – nepovinné"
        />
        <FieldError :error="form.err" field="note" />
      </div>
    </div>
    <div class="form-actions">
      <button class="btn btn-primary" :disabled="form.busy">Uložit</button>
      <button type="button" class="btn" @click="form.open = false">Zrušit</button>
    </div>
  </form>

  <div class="card filters">
    <input
      v-model="q"
      type="search"
      placeholder="Hledat kód, název nebo IČO…"
      class="search"
      title="Filtr seznamu: část kódu, názvu nebo IČO zákazníka"
    />
    <select v-model="activeFilter" aria-label="Stav" title="Zobrazit aktivní, neaktivní, nebo všechny zákazníky">
      <option value="true">Jen aktivní</option>
      <option value="false">Jen neaktivní</option>
      <option value="">Všichni</option>
    </select>
    <span class="spacer" />
    <span class="muted small">{{ customers.length }}</span>
  </div>

  <div class="card table-card">
    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th>Kód</th>
            <th>Název</th>
            <th>IČO / DIČ</th>
            <th>Kontakt</th>
            <th>Zařízení</th>
            <th v-if="isEditor" />
          </tr>
        </thead>
        <tbody>
          <tr v-for="c in customers" :key="c.id" :class="{ inactive: !c.active }">
            <td class="mono">{{ c.code }}</td>
            <td>
              <strong>{{ c.name }}</strong>
              <span v-if="!c.active" class="badge badge-danger">neaktivní</span>
              <div v-if="c.address" class="muted small addr">{{ c.address }}</div>
            </td>
            <td class="small">
              <div v-if="c.ico">IČO {{ c.ico }}</div>
              <div v-if="c.dic">DIČ {{ c.dic }}</div>
            </td>
            <td class="small">
              <div v-if="c.contact_person">{{ c.contact_person }}</div>
              <div v-if="c.email"><a :href="`mailto:${c.email}`">{{ c.email }}</a></div>
              <div v-if="c.phone">{{ c.phone }}</div>
            </td>
            <td>
              <RouterLink :to="{ name: 'devices', query: { customer_id: c.id } }">{{ c.device_count }}</RouterLink>
            </td>
            <td v-if="isEditor" class="actions">
              <button type="button" class="btn btn-sm" @click="editCustomer(c)">Upravit</button>
              <button
                type="button"
                class="btn btn-sm btn-danger"
                :disabled="c.device_count > 0"
                :title="c.device_count > 0 ? 'Zákazník má zařízení' : ''"
                @click="remove(c)"
              >
                Smazat
              </button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <div v-if="loading" class="empty">Načítání…</div>
    <div v-else-if="!customers.length" class="empty">Žádní zákazníci</div>
  </div>
</template>

<style scoped>
.filters {
  display: flex;
  gap: 10px;
  align-items: center;
  flex-wrap: wrap;
  padding: 10px 12px;
}
.search {
  flex: 1 1 260px;
}
.table-card {
  padding: 0;
  overflow: hidden;
}
.addr {
  white-space: pre-line;
}
tr.inactive td {
  opacity: 0.65;
}
.badge {
  margin-left: 4px;
}
</style>
