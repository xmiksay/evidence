import { createRouter, createWebHistory, type RouteLocationNormalized } from 'vue-router'
import type { Role } from './api'
import { hasRole, loadSession } from './session'

declare module 'vue-router' {
  interface RouteMeta {
    /** Minimal role required for the page. */
    role?: Role
    /** Page title (Czech). */
    title?: string
    /** Public page – no session check. */
    public?: boolean
  }
}

// The namespace is determined by the domain (Host header) – routes carry no namespace.
export const router = createRouter({
  history: createWebHistory('/'),
  routes: [
    { path: '/login', name: 'login', component: () => import('./views/LoginView.vue'), meta: { public: true, title: 'Přihlášení' } },
    {
      path: '/',
      component: () => import('./views/AppLayout.vue'),
      children: [
        { path: '', name: 'devices', component: () => import('./views/DeviceList.vue'), meta: { title: 'Zařízení' } },
        { path: 'devices/new', name: 'device-new', component: () => import('./views/DeviceDetail.vue'), meta: { title: 'Nové zařízení', role: 'editor' } },
        { path: 'devices/:id(\\d+)', name: 'device', component: () => import('./views/DeviceDetail.vue'), meta: { title: 'Zařízení' } },
        { path: 'customers', name: 'customers', component: () => import('./views/CustomerList.vue'), meta: { title: 'Zákazníci' } },
        { path: 'tags', name: 'tags', component: () => import('./views/TagList.vue'), meta: { title: 'Tagy' } },
        { path: 'types', name: 'types', component: () => import('./views/TypeList.vue'), meta: { title: 'Typy zařízení' } },
        { path: 'types/:id(\\d+|new)', name: 'type', component: () => import('./views/TypeEdit.vue'), meta: { title: 'Typ zařízení' } },
        { path: 'counters', name: 'counters', component: () => import('./views/CounterList.vue'), meta: { title: 'Počítadla' } },
        { path: 'templates', name: 'templates', component: () => import('./views/TemplateList.vue'), meta: { title: 'Šablony štítků' } },
        { path: 'templates/:id(\\d+|new)', name: 'template', component: () => import('./views/TemplateEdit.vue'), meta: { title: 'Šablona štítku' } },
        { path: 'admin/users', name: 'admin-users', component: () => import('./views/AdminUsers.vue'), meta: { title: 'Uživatelé', role: 'admin' } },
        { path: 'admin/idps', name: 'admin-idps', component: () => import('./views/AdminIdps.vue'), meta: { title: 'Poskytovatelé identity', role: 'admin' } },
        { path: 'admin/settings', name: 'admin-settings', component: () => import('./views/AdminSettings.vue'), meta: { title: 'Nastavení', role: 'admin' } },
        { path: 'admin/backup', name: 'admin-backup', component: () => import('./views/AdminBackup.vue'), meta: { title: 'Záloha', role: 'admin' } },
        { path: 'audit', name: 'audit', component: () => import('./views/AuditView.vue'), meta: { title: 'Audit', role: 'admin' } },
        { path: 'account', name: 'account', component: () => import('./views/AccountView.vue'), meta: { title: 'Můj účet' } },
      ],
    },
    { path: '/:pathMatch(.*)*', redirect: '/' },
  ],
})

function loginRoute(to: RouteLocationNormalized, step?: string) {
  const query: Record<string, string> = {}
  if (step) query.step = step
  if (to.fullPath && to.fullPath !== '/' && to.name !== 'login') query.redirect = to.fullPath
  return { name: 'login', query }
}

router.beforeEach(async (to) => {
  if (to.meta.public) return true
  let s
  try {
    s = await loadSession()
  } catch {
    // backend unreachable etc. – let the page show its own errors
    return true
  }
  if (!s) return loginRoute(to)
  if (s.state === 'mfa_required') return loginRoute(to, 'mfa')
  if (s.state === 'mfa_setup_required') return loginRoute(to, 'setup')
  if (to.meta.role && !hasRole(to.meta.role)) return { name: 'devices' }
  return true
})

router.afterEach((to) => {
  document.title = to.meta.title ? `${to.meta.title} · Evidence` : 'Evidence'
})
