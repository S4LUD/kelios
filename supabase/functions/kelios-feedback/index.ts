import { createClient } from "npm:@supabase/supabase-js@2.117.3";
import { feedbackHandler } from "../_shared/feedback_handler.ts";
const url=Deno.env.get("SUPABASE_URL");
const named=JSON.parse(Deno.env.get("SUPABASE_SECRET_KEYS")||"{}");
const key=named.default||Deno.env.get("SUPABASE_SECRET_KEY")||Deno.env.get("SUPABASE_SERVICE_ROLE_KEY");
if(!url || !key)throw new Error("Feedback backend configuration unavailable");
const client=createClient(url,key,{auth:{persistSession:false,autoRefreshToken:false,detectSessionInUrl:false},
  global:{fetch:(input,init)=>fetch(input,{...init,signal:AbortSignal.timeout(8000)})}});
Deno.serve(feedbackHandler({
  async rpc(operation,args){const {data,error}=await client.rpc("kelios_feedback_backend",{p_operation:operation,p_args:args});
    if(error || !data)throw Error("Feedback database unavailable");return data;},
  async endpoint(){const {data,error}=await client.rpc("kelios_feedback_hook");
    if(error || typeof data?.endpoint!=="string")throw Error("Feedback destination unavailable");return data.endpoint;},
  send:(url,payload)=>fetch(url,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(payload),redirect:"error",signal:AbortSignal.timeout(7000)}),
}));
