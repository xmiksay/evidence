// Minimal WebAuthn helpers: converts webauthn-rs style JSON options (base64url binary
// fields) to the browser API shape and the resulting credential back to JSON.

export function b64urlToBuf(s: string): ArrayBuffer {
  const pad = '='.repeat((4 - (s.length % 4)) % 4)
  const b64 = (s + pad).replace(/-/g, '+').replace(/_/g, '/')
  const bin = atob(b64)
  const out = new Uint8Array(bin.length)
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i)
  return out.buffer
}

export function bufToB64url(buf: ArrayBuffer | ArrayBufferView | null): string | null {
  if (!buf) return null
  const bytes = buf instanceof ArrayBuffer ? new Uint8Array(buf) : new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength)
  let bin = ''
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]!)
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

type Json = Record<string, unknown>

function convertCredDescriptors(list: unknown): PublicKeyCredentialDescriptor[] | undefined {
  if (!Array.isArray(list)) return undefined
  return list.map((c: Json) => ({
    ...(c as object),
    type: 'public-key',
    id: b64urlToBuf(String(c.id)),
  })) as PublicKeyCredentialDescriptor[]
}

export function webauthnSupported(): boolean {
  return typeof window !== 'undefined' && !!window.PublicKeyCredential && !!navigator.credentials
}

/** Runs navigator.credentials.create() for `{ publicKey }` creation options; returns JSON to POST. */
export async function createCredential(options: { publicKey: Json }): Promise<Json> {
  const pk = options.publicKey
  const user = pk.user as Json
  const publicKey = {
    ...pk,
    challenge: b64urlToBuf(String(pk.challenge)),
    user: { ...user, id: b64urlToBuf(String(user.id)) },
    excludeCredentials: convertCredDescriptors(pk.excludeCredentials),
  } as unknown as PublicKeyCredentialCreationOptions
  const cred = (await navigator.credentials.create({ publicKey })) as PublicKeyCredential | null
  if (!cred) throw new Error('Registrace klíče byla zrušena')
  const resp = cred.response as AuthenticatorAttestationResponse
  return {
    id: cred.id,
    rawId: bufToB64url(cred.rawId),
    type: cred.type,
    response: {
      attestationObject: bufToB64url(resp.attestationObject),
      clientDataJSON: bufToB64url(resp.clientDataJSON),
      transports: typeof resp.getTransports === 'function' ? resp.getTransports() : undefined,
    },
    extensions: cred.getClientExtensionResults(),
  }
}

/** Runs navigator.credentials.get() for `{ publicKey }` request options; returns JSON to POST. */
export async function getCredential(options: { publicKey: Json }): Promise<Json> {
  const pk = options.publicKey
  const publicKey = {
    ...pk,
    challenge: b64urlToBuf(String(pk.challenge)),
    allowCredentials: convertCredDescriptors(pk.allowCredentials),
  } as unknown as PublicKeyCredentialRequestOptions
  const cred = (await navigator.credentials.get({ publicKey })) as PublicKeyCredential | null
  if (!cred) throw new Error('Ověření klíčem bylo zrušeno')
  const resp = cred.response as AuthenticatorAssertionResponse
  return {
    id: cred.id,
    rawId: bufToB64url(cred.rawId),
    type: cred.type,
    response: {
      authenticatorData: bufToB64url(resp.authenticatorData),
      clientDataJSON: bufToB64url(resp.clientDataJSON),
      signature: bufToB64url(resp.signature),
      userHandle: bufToB64url(resp.userHandle),
    },
    extensions: cred.getClientExtensionResults(),
  }
}
