import { digest, generateLicenseKey } from "./license_protocol.ts";
type Body = Record<string, unknown>;
export interface AdminBackend {
  authorize(token: string): Promise<boolean>;
  rpc(token: string, operation: string, args: Body): Promise<Body>;
}
const uuid = /^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$/i;
const fields: Record<string, string[]> = {
  list: ["cursor?", "limit?"], detail: ["id"],
  create: ["request_id", "kind", "expires_at?", "duration_unit?", "duration_count?", "customer_ref"],
  renew: ["request_id", "id", "expires_at?", "duration_unit?", "duration_count?"], revoke: ["request_id", "id"],
  rotate: ["request_id", "id", "revoke_devices"], revoke_device: ["request_id", "id"],
  restore_device: ["request_id", "id"],
};
const statuses: Record<string, number> = { invalid_request:400, unauthorized:401, admin_required:403,
  lifetime_forbidden:403, not_found:404, idempotency_conflict:409, key_already_issued:409, rate_limited:429,
  device_not_revoked:409, license_unavailable:409 };
export function adminHandler(backend: AdminBackend) {
  return async (req: Request): Promise<Response> => {
    const headers: Record<string,string> = { "Content-Type":"application/json", "Cache-Control":"no-store",
      "X-Request-ID":crypto.randomUUID(), "X-Content-Type-Options":"nosniff", "Vary":"Origin" };
    const origin = req.headers.get("origin");
    const allowed = origin === "http://localhost:3000" || origin === "http://127.0.0.1:3000";
    if (allowed) {
      headers["Access-Control-Allow-Origin"] = origin!;
      headers["Access-Control-Allow-Headers"] = "authorization,apikey,content-type";
      headers["Access-Control-Allow-Methods"] = "POST,OPTIONS";
    }
    const respond = (body: unknown, status=200) => new Response(JSON.stringify(body),{status,headers});
    const fail = (code: string, extra: Body={}) => {
      if(code==="rate_limited") headers["Retry-After"]="60";
      return respond({code,message:code==="key_already_issued" ? "The key was already issued. Review this license and rotate its key if the first response was lost."
        : code==="admin_required" ? "An authorized owner account is required."
        : "The administrator operation could not be completed.",...extra},statuses[code]||503);
    };
    try {
      if (origin && !allowed) return fail("admin_required");
      if (req.method==="OPTIONS" && allowed) return new Response(null,{status:204,headers});
      if (req.method!=="POST" || new URL(req.url).pathname.split("/kelios-license-admin")[1]!=="/v1/operations"
        || new URL(req.url).search) return fail("not_found");
      const token = req.headers.get("authorization")?.match(/^Bearer ([A-Za-z0-9_.-]{20,8192})$/)?.[1];
      if (!token || !await backend.authorize(token)) return fail("unauthorized");
      if (req.headers.get("content-type")?.split(";")[0].trim()!=="application/json" || !req.body) return fail("invalid_request");
      const reader=req.body.getReader(); let text=""; let size=0; const decoder=new TextDecoder("utf-8",{fatal:true});
      for (;;) { const chunk=await reader.read(); if(chunk.done)break; size+=chunk.value.length;
        if(size>8192){await reader.cancel();return fail("invalid_request");} text+=decoder.decode(chunk.value,{stream:true}); }
      text+=decoder.decode();
      let body: Body; try {body=JSON.parse(text);} catch{return fail("invalid_request");}
      if(!body || Array.isArray(body) || typeof body!=="object")return fail("invalid_request");
      const op=String(body.operation); const schema=fields[op];
      if(!schema || schema.some(f=>!f.endsWith("?") && !(f in body))
        || Object.keys(body).some(f=>f!=="operation" && !schema.some(s=>s.replace("?","")===f)))return fail("invalid_request");
      for(const f of ["request_id","id","cursor"])if(f in body && (typeof body[f]!=="string" || !uuid.test(body[f] as string)))return fail("invalid_request");
      if("limit" in body && (!Number.isInteger(body.limit) || Number(body.limit)<1 || Number(body.limit)>100))return fail("invalid_request");
      if("kind" in body && !["daily","monthly","yearly","lifetime"].includes(String(body.kind)))return fail("invalid_request");
      if("customer_ref" in body && body.customer_ref!==null && (typeof body.customer_ref!=="string" || body.customer_ref.length>256 || /[\x00-\x1f\x7f]/.test(body.customer_ref)))return fail("invalid_request");
      if("revoke_devices" in body && typeof body.revoke_devices!=="boolean")return fail("invalid_request");
      if("expires_at" in body && body.expires_at!==null && (typeof body.expires_at!=="string" || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,3})?Z$/.test(body.expires_at) || !Number.isFinite(Date.parse(body.expires_at))))return fail("invalid_request");
      if(op==="create" || op==="renew") {
        const hasDate="expires_at" in body;
        const hasDuration="duration_unit" in body || "duration_count" in body;
        if(op==="create" && body.kind==="lifetime") {
          if(!hasDate || body.expires_at!==null || hasDuration)return fail("invalid_request");
        } else if(hasDuration) {
          if(hasDate || !["days","months","years"].includes(String(body.duration_unit))
            || !Number.isInteger(body.duration_count) || Number(body.duration_count)<1 || Number(body.duration_count)>2147483647)return fail("invalid_request");
          const expected:Record<string,string>={daily:"days",monthly:"months",yearly:"years"};
          if(op==="create" && body.duration_unit!==expected[String(body.kind)])return fail("invalid_request");
        } else if(!hasDate || body.expires_at===null || Date.parse(String(body.expires_at))<=Date.now())return fail("invalid_request");
      }
      const {operation:_,...args}=body;
      let raw: string|undefined;
      // Preserve digests for legacy date-based requests; duration hashes use
      // the stable requested count, never a newly calculated expiry on retry.
      const signedFields=(op==="create" || op==="renew")
        ? ("duration_unit" in body
          ? (op==="create"?["request_id","kind","duration_unit","duration_count","customer_ref"]:["request_id","id","duration_unit","duration_count"])
          : (op==="create"?["request_id","kind","expires_at","customer_ref"]:["request_id","id","expires_at"])) : schema;
      if("request_id" in args)args.payload_hash=await digest(JSON.stringify([
        ...(op==="restore_device" ? [["operation",op]] : []),
        ...signedFields.map(f=>[f,body[f]])]));
      if(op==="create" || op==="rotate") {raw=generateLicenseKey();args.key_hash=await digest(raw);args.key_suffix=raw.slice(-8);}
      const result=await backend.rpc(token,op,args);
      if(result.code)return fail(String(result.code));
      if(raw && result.duplicate)return fail("key_already_issued",{id:result.id});
      return respond({...result,...(op==="list"?{server_time:Math.floor(Date.now()/1000)}:{}),...(raw?{license_key:raw}:{})});
    } catch { return fail("service_unavailable"); }
  };
}
