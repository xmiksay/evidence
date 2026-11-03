import { computed, ref } from 'vue'
import { ApiError, auth, type Role, type Session, type Id } from './api'

/** Current session (null = not loaded / not logged in). */
export const session = ref<Session | null>(null)
let loaded = false

/** Loads /api/auth/me. Returns null on 401. Other errors propagate. */
export async function loadSession(force = false): Promise<Session | null> {
  if (loaded && !force) return session.value
  try {
    session.value = await auth.me()
  } catch (e) {
    if (e instanceof ApiError && e.status === 401) {
      session.value = null
    } else {
      throw e
    }
  }
  loaded = true
  return session.value
}

export function setSession(s: Session | null) {
  session.value = s
  loaded = true
}

export async function logout() {
  try {
    await auth.logout()
  } finally {
    setSession(null)
  }
}

const RANK: Record<Role, number> = { viewer: 0, editor: 1, admin: 2 }

export function hasRole(min: Role): boolean {
  const r = session.value?.user.role
  return !!r && RANK[r] >= RANK[min]
}

export const isEditor = computed(() => hasRole('editor'))
export const isAdmin = computed(() => hasRole('admin'))

/** Comments and attachments: the author changes their own, an admin any. */
export function canModify(ownerId: Id | null): boolean {
  return isAdmin.value || (ownerId !== null && ownerId === session.value?.user.id)
}
