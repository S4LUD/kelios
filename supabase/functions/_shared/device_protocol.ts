// Device signature utilities shared by feedback clients and handlers.
export const encoder = new TextEncoder();
export function base64url(data: Uint8Array): string {
  return btoa(String.fromCharCode(...data)).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}
export function decode64(value: string): Uint8Array {
  return Uint8Array.from(atob(value.replaceAll("-", "+").replaceAll("_", "/")), (c) => c.charCodeAt(0));
}
export async function digest(value: string): Promise<string> {
  return Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", encoder.encode(value))), (b) => b.toString(16).padStart(2, "0")).join("");
}
export async function verifyProof(device: string, signature: string, message: Uint8Array): Promise<boolean> {
  try {
    const raw = decode64(device), sig = decode64(signature);
    if (raw.length !== 32 || sig.length !== 64 || base64url(raw) !== device || base64url(sig) !== signature) return false;
    const key = await crypto.subtle.importKey("raw", raw, "Ed25519", false, ["verify"]);
    return await crypto.subtle.verify("Ed25519", key, sig, message);
  } catch { return false; }
}
