import { base64url, digest, payloadHash, proofMessage, signReceipt, verifyProof, verificationKey } from "./license_protocol.ts";
import type { Operation } from "./license_protocol.ts";

type ObjectBody = Record<string, unknown>;
export interface Backend {
  rpc(operation: string, args: ObjectBody): Promise<ObjectBody>;
  signer(): Promise<CryptoKey>;
  issuer: string;
}
const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i;
const key = /^[A-Za-z0-9_-]{43}$/;
const hash = /^[a-f0-9]{64}$/;
const messages: Record<string, [number, string]> = {
  invalid_request: [400, "The licensing request is invalid."],
  unsupported_client: [400, "Update Kelios to activate this license."],
  invalid_license: [403, "The license could not be activated."],
  license_expired: [403, "This license has expired."],
  license_revoked: [403, "This license is no longer active."],
  device_limit_reached: [409, "Both device slots are in use. Deactivate another device or contact support."],
  activation_revoked: [403, "This installation is no longer activated."],
  proof_invalid: [401, "The installation could not be verified."],
  challenge_expired: [401, "The activation check expired. Try again."],
  idempotency_conflict: [409, "This request ID has already been used for a different request."],
  rate_limited: [429, "Too many licensing requests. Try again shortly."],
  service_unavailable: [503, "License verification is temporarily unavailable."],
  not_found: [404, "This licensing operation does not exist."],
};
class LicensingError extends Error { code: string; constructor(code: string) { super(code); this.code = code; } }
function string(body: ObjectBody, field: string, pattern: RegExp): string {
  const value = body[field];
  if (typeof value !== "string" || !pattern.test(value)) throw new LicensingError("invalid_request");
  return value;
}
function validate(body: ObjectBody, fields: string[]): void {
  if (body.protocol_version !== 1) throw new LicensingError("unsupported_client");
  if (Object.keys(body).some((name) => !fields.includes(name)) || fields.some((name) => !(name in body))) throw new LicensingError("invalid_request");
  string(body, "device_public_key", key); string(body, "request_id", uuid);
}
async function readBody(req: Request): Promise<ObjectBody> {
  if (req.headers.get("content-type")?.split(";")[0].trim() !== "application/json" || !req.body) throw new LicensingError("invalid_request");
  const reader = req.body.getReader(); const chunks: Uint8Array[] = []; let size = 0;
  try {
    for (;;) { const item = await reader.read(); if (item.done) break;
      size += item.value.length; if (size > 8192) { await reader.cancel(); throw new LicensingError("invalid_request"); }
      chunks.push(item.value);
    }
    const bytes = new Uint8Array(size); let offset = 0; for (const part of chunks) { bytes.set(part, offset); offset += part.length; }
    const body = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    if (body === null || Array.isArray(body) || typeof body !== "object") throw new LicensingError("invalid_request");
    return body;
  } catch (error) { if (error instanceof LicensingError) throw error; throw new LicensingError("invalid_request"); }
}
export function licensingHandler(backend: Backend): (req: Request) => Promise<Response> {
  return async (req: Request) => {
    const requestId = crypto.randomUUID();
    const headers: Record<string, string> = { "Content-Type": "application/json", "Cache-Control": "no-store", "X-Request-ID": requestId, "X-Content-Type-Options": "nosniff" };
    const respond = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers });
    try {
      const url = new URL(req.url);
      if (url.search) throw new LicensingError("invalid_request");
      const route = url.pathname.split("/kelios-license")[1];
      if (route === "/v1/keys" && req.method === "GET") return respond({ keys: [await verificationKey(await backend.signer())] });
      if (req.method !== "POST" || !["/v1/challenges", "/v1/activate", "/v1/refresh", "/v1/deactivate"].includes(route)) throw new LicensingError("not_found");
      const body = await readBody(req);
      const common = ["protocol_version", "request_id", "device_public_key"];
      if (route === "/v1/challenges") {
        validate(body, [...common, "operation", "payload_hash"]);
        if (!["activate", "refresh", "deactivate"].includes(String(body.operation))) throw new LicensingError("invalid_request");
        string(body, "payload_hash", hash);
      } else {
        const activation = route === "/v1/activate";
        validate(body, [...common, "challenge_id", "signature", ...(activation ? ["license_key", "device_name", ...(Object.hasOwn(body,"contact_email") ? ["contact_email"] : [])] : ["activation_id"])]);
        string(body, "challenge_id", uuid); string(body, "signature", /^[A-Za-z0-9_-]{86}$/);
        if (activation) {
          string(body, "license_key", /^KEL-[a-fA-F0-9]{48}$/);
          if (typeof body.device_name !== "string" || body.device_name.length < 1 || body.device_name.length > 80 || /[\x00-\x1f\x7f]/.test(body.device_name)) throw new LicensingError("invalid_request");
          if (Object.hasOwn(body,"contact_email") && (typeof body.contact_email !== "string" || body.contact_email.length > 254 || !/^[!-~]+$/.test(body.contact_email) || !/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(body.contact_email))) throw new LicensingError("invalid_request");
        } else string(body, "activation_id", uuid);
      }
      // Global and per-device limits are database-atomic; client IP headers
      // are not trusted as an authorization or anti-abuse identity.
      for (const [bucket, limit] of [["global", 1000], [`device:${body.device_public_key}`, 30]] as const) {
        if (!(await backend.rpc("rate", { bucket, limit })).allowed) throw new LicensingError("rate_limited");
      }
      if (route === "/v1/challenges") {
        const nonce = base64url(crypto.getRandomValues(new Uint8Array(32)));
        return respond(await backend.rpc("challenge", { ...body, nonce }), 201);
      }
      const operation = route.slice(4) as Operation;
      const challenge = await backend.rpc("read_challenge", { challenge_id: body.challenge_id, request_id: body.request_id });
      if (challenge.code) throw new LicensingError(String(challenge.code));
      const payload_hash = await payloadHash(operation, body);
      if (challenge.operation !== operation || challenge.device_public_key !== body.device_public_key
        || challenge.request_id !== String(body.request_id).toLowerCase() || challenge.payload_hash !== payload_hash) throw new LicensingError("proof_invalid");
      if (!await verifyProof(String(body.device_public_key), String(body.signature), proofMessage(operation,
        { challenge_id: String(challenge.id), nonce: String(challenge.nonce) }, String(body.device_public_key), String(body.request_id), payload_hash))) throw new LicensingError("proof_invalid");
      // Resolve signer before mutation: missing signing configuration must not
      // consume a customer's device seat and then fail to return a receipt.
      const signer = operation === "deactivate" ? null : await backend.signer();
      const args: ObjectBody = { request_id: body.request_id, device_public_key: body.device_public_key, challenge_id: body.challenge_id, payload_hash };
      if (operation === "activate") { args.key_hash = await digest(String(body.license_key).toUpperCase()); args.device_name = body.device_name; if (Object.hasOwn(body,"contact_email")) args.contact_email=body.contact_email; }
      else args.activation_id = body.activation_id;
      const result = await backend.rpc(operation, args);
      if (result.code) throw new LicensingError(String(result.code));
      if (operation === "deactivate") return respond(result);
      const { contact_email, ...claims } = result;
      return respond({ receipt: await signReceipt(signer!, { iss: backend.issuer, ...claims }), contact_email: contact_email ?? null });
    } catch (error) {
      const code = error instanceof LicensingError && messages[error.code] ? error.code : "service_unavailable";
      if (code === "rate_limited") headers["Retry-After"] = "60";
      // No raw error, body, license key, signature or backend secret is logged.
      return respond({ code, message: messages[code][1], request_id: requestId }, messages[code][0]);
    }
  };
}
