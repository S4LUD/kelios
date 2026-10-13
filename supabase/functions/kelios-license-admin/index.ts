import { createClient } from "npm:@supabase/supabase-js@2.117.3";
import { adminHandler } from "../_shared/admin_handler.ts";
const url=Deno.env.get("SUPABASE_URL");
const named=JSON.parse(Deno.env.get("SUPABASE_PUBLISHABLE_KEYS")||"{}");
const key=named.default||Deno.env.get("SUPABASE_ANON_KEY");
if(!url || !key)throw new Error("Administrator backend configuration is missing");
function client(token: string) {
  return createClient(url!,key,{auth:{persistSession:false,autoRefreshToken:false,detectSessionInUrl:false},
    global:{headers:{Authorization:`Bearer ${token}`},fetch:(input,init)=>fetch(input,{...init,signal:AbortSignal.timeout(8000)})}});
}
Deno.serve(adminHandler({
  async authorize(token){const {data,error}=await client(token).auth.getUser(token);return !error && !!data.user;},
  async rpc(token,operation,args){const {data,error}=await client(token).rpc("kelios_license_admin",{p_operation:operation,p_args:args});
    if(error)throw new Error("Administrator database unavailable");return data;},
}));
