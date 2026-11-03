<script setup lang="ts">
import { computed } from 'vue'
import { useRouter } from 'vue-router'
import { isAdmin, logout, session } from '../session'
import { ROLE_LABELS } from '../util'

const router = useRouter()

const user = computed(() => session.value?.user)
const nsName = computed(() => session.value?.namespace.name ?? 'Evidence')

async function doLogout() {
  try {
    await logout()
  } finally {
    void router.push({ name: 'login' })
  }
}
</script>

<template>
  <header class="topbar">
    <div class="inner">
      <RouterLink :to="{ name: 'devices' }" class="brand">
        <span class="logo">E</span>
        <span>{{ nsName }}</span>
      </RouterLink>
      <nav class="nav">
        <RouterLink :to="{ name: 'devices' }" :class="{ active: $route.name === 'devices' || $route.path.startsWith('/devices') }">Zařízení</RouterLink>
        <RouterLink :to="{ name: 'customers' }" active-class="active">Zákazníci</RouterLink>
        <RouterLink :to="{ name: 'tags' }" active-class="active">Tagy</RouterLink>
        <RouterLink :to="{ name: 'types' }" active-class="active">Typy</RouterLink>
        <RouterLink :to="{ name: 'templates' }" active-class="active">Šablony</RouterLink>
        <template v-if="isAdmin">
          <RouterLink :to="{ name: 'counters' }" active-class="active">Počítadla</RouterLink>
          <RouterLink :to="{ name: 'admin-users' }" active-class="active">Uživatelé</RouterLink>
          <RouterLink :to="{ name: 'admin-idps' }" active-class="active">IdP</RouterLink>
          <RouterLink :to="{ name: 'admin-settings' }" active-class="active">Nastavení</RouterLink>
          <RouterLink :to="{ name: 'admin-backup' }" active-class="active">Záloha</RouterLink>
          <RouterLink :to="{ name: 'audit' }" active-class="active">Audit</RouterLink>
        </template>
      </nav>
      <div class="user">
        <RouterLink v-if="user" :to="{ name: 'account' }" active-class="active" class="who">
          {{ user.display_name || user.username }}
          <span class="badge">{{ ROLE_LABELS[user.role] }}</span>
        </RouterLink>
        <button type="button" class="btn btn-sm" @click="doLogout">Odhlásit</button>
      </div>
    </div>
  </header>
  <main class="page">
    <RouterView :key="$route.fullPath.split('?')[0]" />
  </main>
</template>

<style scoped>
.topbar {
  background: var(--surface);
  border-bottom: 1px solid var(--border);
  position: sticky;
  top: 0;
  z-index: 30;
}
.inner {
  max-width: 1280px;
  margin: 0 auto;
  padding: 0 24px;
  display: flex;
  align-items: center;
  gap: 20px;
  min-height: 52px;
  flex-wrap: wrap;
}
.brand {
  display: flex;
  align-items: center;
  gap: 8px;
  font-weight: 700;
  color: var(--text);
}
.brand:hover {
  text-decoration: none;
}
.logo {
  display: inline-flex;
  width: 26px;
  height: 26px;
  align-items: center;
  justify-content: center;
  border-radius: 6px;
  background: var(--primary);
  color: var(--primary-text);
  font-size: 14px;
}
.nav {
  display: flex;
  gap: 2px;
  flex-wrap: wrap;
  flex: 1 1 auto;
}
.nav a,
.who {
  color: var(--text);
  padding: 6px 10px;
  border-radius: var(--radius);
}
.nav a:hover,
.who:hover {
  background: var(--surface-2);
  text-decoration: none;
}
.nav a.active,
.who.active {
  background: var(--primary-soft);
  color: var(--primary);
}
.user {
  display: flex;
  align-items: center;
  gap: 8px;
}
.who {
  display: inline-flex;
  gap: 6px;
  align-items: center;
}
</style>
