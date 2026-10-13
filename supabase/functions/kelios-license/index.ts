import { createClient } from "npm:@supabase/supabase-js@2.117.3";
import { licensingHandler } from "../_shared/license_handler.ts";
import { signerFromSeed } from "../_shared/license_protocol.ts";

const url = Deno.env.get("SUPABASE_URL");
const namedSecrets = JSON.parse(Deno.env.get("SUPABASE_SECRET_KEYS") || "{}");
const serviceKey = namedSecrets.default || Deno.env.get("SUPABASE_SECRET_KEY") || Deno.env.get("SUPABASE_SERVICE_ROLE_KEY");
if (!url || !serviceKey) throw new Error("Licensing backend configuration is missing");
const client = createClient(url, serviceKey, { auth: { persistSession: false, autoRefreshToken: false, detectSessionInUrl: false },
  global: { fetch: (input, init) => fetch(input, { ...init, signal: AbortSignal.timeout(8000) }) } });
let signing: Promise<CryptoKey> | undefined;
Deno.serve(licensingHandler({
  issuer: `${url}/functions/v1/kelios-license`,
  async rpc(operation, args) {
    const { data, error } = await client.rpc("kelios_license_backend", { p_operation: operation, p_args: args });
    if (error) {
      if (error.code === "23505") return { code: "idempotency_conflict" };
      throw new Error("Licensing database unavailable");
    }
    if (!data || typeof data !== "object") throw new Error("Invalid licensing database response");
    return data;
  },
  signer() {
    if (!signing) signing = (async () => {
      const { data, error } = await client.rpc("kelios_license_signer");
      if (error || typeof data?.seed !== "string") throw new Error("Licensing signer unavailable");
      return signerFromSeed(data.seed);
    })().catch((error) => { signing = undefined; throw error; });
    return signing;
  },
}));
