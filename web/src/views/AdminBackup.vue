<script setup lang="ts">
import { computed, ref } from 'vue'
import { api, toApiError, type ApiError, type RestoreReport } from '../api'
import ErrorBox from '../components/ErrorBox.vue'
import { session } from '../session'
import { confirmAction, fmtDateTime } from '../util'

const TABLES: Record<string, string> = {
  customers: 'Zákazníci',
  tags: 'Tagy',
  counters: 'Počítadla',
  counter_values: 'Stavy počítadel',
  label_templates: 'Šablony štítků',
  device_types: 'Typy zařízení',
  device_type_parents: 'Povolení předci typů',
  device_type_templates: 'Šablony typů',
  devices: 'Zařízení',
  device_tags: 'Tagy zařízení',
  comments: 'Komentáře',
  attachments: 'Přílohy',
}

const ns = computed(() => session.value?.namespace.slug ?? '')
const withAudit = ref(false)

const file = ref<File | null>(null)
const report = ref<RestoreReport | null>(null)
const err = ref<ApiError | null>(null)
const busy = ref(false)
const understood = ref(false)
const newIds = ref(false)
/** The backup's ids belong to another namespace here: it can only go in with new ids. */
const idConflict = computed(() => err.value?.code === 'conflict' && !newIds.value)

const rows = computed(() =>
  Object.keys(TABLES).map((t) => ({
    key: t,
    label: TABLES[t]!,
    restore: report.value?.restore[t] ?? 0,
    replace: report.value?.replace[t] ?? 0,
  })),
)
const canRestore = computed(
  () => !!report.value && !report.value.restored && report.value.problems.length === 0 && understood.value,
)

function reset() {
  report.value = null
  err.value = null
  understood.value = false
}

function onFile(e: Event) {
  file.value = (e.target as HTMLInputElement).files?.[0] ?? null
  reset()
}

async function run(dryRun: boolean) {
  if (!file.value) return
  busy.value = true
  err.value = null
  try {
    report.value = await api.backup.restore(file.value, dryRun, newIds.value)
  } catch (e) {
    err.value = toApiError(e)
  } finally {
    busy.value = false
  }
}

async function restore() {
  if (!confirmAction(`Opravdu nahradit všechna data organizace ${ns.value} obsahem zálohy? Nelze vrátit zpět.`)) return
  await run(false)
}
</script>

<template>
  <div class="page-head">
    <h1>Záloha a obnova</h1>
  </div>

  <section class="card narrow">
    <h2>Stáhnout zálohu</h2>
    <p>
      Zip se všemi daty organizace: zákazníci, tagy, počítadla včetně stavu, šablony, typy, zařízení, komentáře a
      soubory příloh. <strong>Neobsahuje</strong> uživatele, poskytovatele identity, hesla ani tokeny.
    </p>
    <label class="check" title="Přidá do zálohy celý audit log (jen k archivaci, obnova ho nepoužije)">
      <input v-model="withAudit" type="checkbox" />
      Přiložit audit log
    </label>
    <div class="form-actions">
      <a class="btn btn-primary" :href="api.backup.downloadUrl(withAudit)" download>Stáhnout zálohu</a>
    </div>
  </section>

  <section class="card narrow">
    <h2>Obnovit ze zálohy</h2>
    <div class="alert alert-warning">
      Obnova <strong>nahradí všechna data</strong> této organizace obsahem zálohy (se stejnými ID).
      Uživatelé, nastavení a audit log zůstanou beze změny. Větší zálohy obnovíte přes CLI:
      <code>evidence ns import {{ ns || '&lt;slug&gt;' }} zaloha.zip --yes</code> (s novými ID navíc
      <code>--new-ids</code>)
    </div>
    <ErrorBox :error="err" />
    <div class="field">
      <label for="b-file">Soubor zálohy (.zip)</label>
      <input id="b-file" type="file" accept=".zip,application/zip" :disabled="busy" @change="onFile" />
    </div>
    <label
      class="check"
      title="Každý záznam dostane nové ID. Nutné pro obnovu vedle původní organizace na stejném serveru (kopie)."
    >
      <input v-model="newIds" type="checkbox" :disabled="busy" @change="reset" />
      Přidělit nová ID
    </label>
    <div v-if="idConflict" class="alert alert-warning">
      Záloha pochází z jiné organizace na tomto serveru. Pro vytvoření kopie zaškrtněte <em>Přidělit nová ID</em>
      a zkontrolujte zálohu znovu.
    </div>
    <div class="form-actions">
      <button class="btn" :disabled="!file || busy" @click="run(true)">Zkontrolovat zálohu</button>
    </div>

    <template v-if="report">
      <div v-if="report.restored" class="alert alert-success">Data byla obnovena ze zálohy.</div>
      <p class="small">
        Záloha organizace <strong>{{ report.source.namespace.name }}</strong> (<code>{{ report.source.namespace.slug }}</code>),
        vytvořena {{ fmtDateTime(report.source.created_at) }} ({{ report.source.created_by }}), verze aplikace
        {{ report.source.app_version }}.<template v-if="report.new_ids"> Záznamy dostanou nová ID.</template>
      </p>
      <div v-for="p in report.problems" :key="p" class="alert alert-error">{{ p }}</div>
      <div v-for="w in report.warnings" :key="w" class="alert alert-warning">{{ w }}</div>
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>Záznamy</th>
              <th class="num">{{ report.restored ? 'Obnoveno' : 'V záloze' }}</th>
              <th v-if="!report.restored" class="num">Nyní (bude smazáno)</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in rows" :key="r.key">
              <td>{{ r.label }}</td>
              <td class="num">{{ r.restore }}</td>
              <td v-if="!report.restored" class="num">{{ r.replace }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <template v-if="!report.restored && report.problems.length === 0">
        <label class="check">
          <input v-model="understood" type="checkbox" />
          Rozumím, že současná data organizace budou nahrazena
        </label>
        <div class="form-actions">
          <button class="btn btn-danger" :disabled="!canRestore || busy" @click="restore">Obnovit ze zálohy</button>
        </div>
      </template>
    </template>
  </section>
</template>

<style scoped>
.narrow {
  max-width: 760px;
}
.card + .card {
  margin-top: 1rem;
}
.num {
  text-align: right;
}
</style>
