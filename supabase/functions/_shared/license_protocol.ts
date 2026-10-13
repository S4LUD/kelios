// Protocol strings are arrays of ASCII identifiers/digests. No ambiguous JSON
// object ordering or user-controlled plan/expiry values enter a signature.
export const KID = "kelios-licensing-v1";
export const AUDIENCE = "kelios-windows";
export type Operation = "activate" | "refresh" | "deactivate";
export const encoder = new TextEncoder();
const publicKeys = new WeakMap<CryptoKey, Record<string, string>>();
export function generateLicenseKey(): string {
  return `KEL-${Array.from(crypto.getRandomValues(new Uint8Array(24)), (b) => b.toString(16).padStart(2, "0")).join("").toUpperCase()}`;
}
export function base64url(data: Uint8Array): string {
  return btoa(String.fromCharCode(...data)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}
export function decode64(value: string): Uint8Array {
  return Uint8Array.from(atob(value.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
}
export async function digest(value: string): Promise<string> {
  return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(value))), (b) => b.toString(16).padStart(2, "0")).join("");
}
export async function payloadHash(operation: Operation, body: Record<string, unknown>): Promise<string> {
  const payload = operation === "activate"
    ? [1, body.request_id, body.device_public_key, await digest(String(body.license_key).toUpperCase()), body.device_name]
    : [1, body.request_id, body.device_public_key, body.activation_id];
  if (operation === "activate" && Object.hasOwn(body, "contact_email")) payload.push("contact_email", body.contact_email);
  return digest(JSON.stringify(payload));
}
export function proofMessage(operation: Operation, challenge: { challenge_id: string; nonce: string },
  device: string, requestId: string, hash: string): Uint8Array {
  return encoder.encode(JSON.stringify(["kelios-license-v1", operation, challenge.challenge_id, challenge.nonce, device, requestId, hash]));
}
export async function verifyProof(device: string, signature: string, message: Uint8Array): Promise<boolean> {
  try {
    const raw = decode64(device), sig = decode64(signature);
    if (raw.length !== 32 || sig.length !== 64 || base64url(raw) !== device || base64url(sig) !== signature) return false;
    const key = await crypto.subtle.importKey("raw", raw, "Ed25519", false, ["verify"]);
    return await crypto.subtle.verify("Ed25519", key, sig, message);
  } catch { return false; }
}
export async function signerFromSeed(seed: string): Promise<CryptoKey> {
  const raw = decode64(seed);
  if (raw.length !== 32) throw new Error("Invalid signing configuration");
  const prefix = Uint8Array.from([0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20]);
  const pkcs8 = new Uint8Array(prefix.length + raw.length); pkcs8.set(prefix); pkcs8.set(raw, prefix.length);
  try {
    const temporary = await crypto.subtle.importKey("pkcs8", pkcs8, "Ed25519", true, ["sign"]);
    const jwk = await crypto.subtle.exportKey("jwk", temporary);
    if (!jwk.x) throw new Error("Invalid signing configuration");
    const publicKey = { kid: KID, kty: "OKP", crv: "Ed25519", x: jwk.x, alg: "EdDSA", use: "sig" };
    delete jwk.d;
    const signing = await crypto.subtle.importKey("pkcs8", pkcs8, "Ed25519", false, ["sign"]);
    publicKeys.set(signing, publicKey);
    return signing;
  }
  finally { raw.fill(0); pkcs8.fill(0); }
}
export async function verificationKey(key: CryptoKey): Promise<Record<string, string>> {
  const publicKey = publicKeys.get(key);
  if (!publicKey) throw new Error("Signing key has no public component");
  return { ...publicKey };
}
export async function signReceipt(key: CryptoKey, claims: Record<string, unknown>): Promise<string> {
  const header = base64url(encoder.encode(JSON.stringify({ alg: "EdDSA", kid: KID, typ: "kelios-license+jwt" })));
  const payload = base64url(encoder.encode(JSON.stringify(claims)));
  const input = `${header}.${payload}`;
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", key, encoder.encode(input)));
  return `${input}.${base64url(signature)}`;
}
