import { createApp } from 'vue'
import App from './App.vue'
import { setUnauthorizedHandler } from './api'
import { router } from './router'
import { setSession } from './session'
import './style.css'

setUnauthorizedHandler((e) => {
  const cur = router.currentRoute.value
  if (cur.meta.public) return
  setSession(null)
  void router.push({
    name: 'login',
    query: { redirect: cur.fullPath, ...(e.code === 'mfa_required' ? { step: 'mfa' } : {}) },
  })
})

createApp(App).use(router).mount('#app')
