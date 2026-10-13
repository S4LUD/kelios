import { digest, encoder, verifyProof } from "./license_protocol.ts";
type Body=Record<string,unknown>;
export interface FeedbackBackend {
  rpc(operation:string,args:Body):Promise<Body>;
  endpoint():Promise<string>;
  send(url:string,payload:Body):Promise<Response>;
}
export function feedbackProof(body:Body):Uint8Array {
  return encoder.encode(JSON.stringify(["kelios-feedback-v1",body.request_id,body.device_public_key,body.category,body.message,body.timestamp]));
}
export function feedbackHandler(backend:FeedbackBackend) {
  return async(req:Request):Promise<Response>=>{
    const headers:Record<string,string>={"Content-Type":"application/json","Cache-Control":"no-store","X-Content-Type-Options":"nosniff","X-Request-ID":crypto.randomUUID()};
    const respond=(body:unknown,status=200)=>new Response(JSON.stringify(body),{status,headers});
    const fail=(code:string,status=503)=>{if(status===429)headers["Retry-After"]="60";return respond({code},status);};
    let claim:Body|undefined;
    async function finish(status:string,delivery_id?:string){
      const result=await backend.rpc("finish",{...claim,status,...(delivery_id?{delivery_id}:{})});
      if(result.updated!==true)throw Error("Feedback state unavailable");
    }
    try {
      const url=new URL(req.url);
      if(req.method!=="POST" || url.pathname.split("/kelios-feedback")[1]!=="/v1/messages" || url.search)return fail("not_found",404);
      if(req.headers.get("content-type")?.split(";")[0].trim()!=="application/json" || !req.body)return fail("invalid_request",400);
      const reader=req.body.getReader();let size=0,text="";const decoder=new TextDecoder("utf-8",{fatal:true});
      for(;;){const chunk=await reader.read();if(chunk.done)break;size+=chunk.value.length;
        if(size>8192){await reader.cancel();return fail("invalid_request",400);}text+=decoder.decode(chunk.value,{stream:true});}
      let b:Body;try{b=JSON.parse(text+decoder.decode());}catch{return fail("invalid_request",400);}
      const fields=["protocol_version","request_id","device_public_key","category","message","timestamp","signature"];
      if(!b || typeof b!=="object" || Array.isArray(b) || Object.keys(b).length!==fields.length || fields.some(f=>!(f in b))
        || b.protocol_version!==1 || typeof b.request_id!=="string" || !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(b.request_id)
        || typeof b.device_public_key!=="string" || !/^[A-Za-z0-9_-]{43}$/.test(b.device_public_key)
        || typeof b.signature!=="string" || !/^[A-Za-z0-9_-]{86}$/.test(b.signature)
        || typeof b.category!=="string" || !["general","bug","idea"].includes(b.category)
        || typeof b.message!=="string" || b.message.length<1 || b.message.length>1600 || b.message.trim()!==b.message
        || /[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]/.test(b.message)
        || !Number.isSafeInteger(b.timestamp) || Number(b.timestamp)<1)return fail("invalid_request",400);
      if(Math.abs(Number(b.timestamp)-Math.floor(Date.now()/1000))>300)return fail("clock_changed",400);
      if(!await verifyProof(b.device_public_key,b.signature,feedbackProof(b)))return fail("proof_invalid",401);
      // Resolve and validate the secret before reserving a delivery. Never
      // accept a user-controlled destination or return the URL in errors.
      const destination=new URL(await backend.endpoint());
      if(destination.protocol!=="https:" || destination.hostname!=="discord.com" || destination.port || destination.username || destination.password
        || destination.search || destination.hash || !/^\/api\/webhooks\/\d{16,22}\/[A-Za-z0-9_-]{50,200}$/.test(destination.pathname))throw Error("Invalid feedback configuration");
      destination.search="?wait=true";
      const payload_hash=await digest(JSON.stringify([1,b.request_id,b.device_public_key,b.category,b.message]));
      const args={request_id:b.request_id,device_public_key:b.device_public_key,payload_hash};
      const state=await backend.rpc("begin",args);
      if(state.code)return fail(String(state.code),state.code==="rate_limited"?429:409);
      if(state.sent===true)return respond({sent:true});
      if(state.claimed!==true)return respond({sent:false,code:"delivery_unconfirmed"},202);
      claim=args;
      const category={general:"Feedback",bug:"Bug report",idea:"Idea"}[String(b.category)];
      const delivery=await backend.send(destination.toString(),{
        content:`Kelios · ${category}\n\n${b.message}\n\nReference: ${b.request_id}`,
        allowed_mentions:{parse:[],users:[],roles:[],replied_user:false},flags:4,
      });
      if(delivery.status===429){await finish("failed");claim=undefined;return fail("rate_limited",429);}
      if(delivery.status>=400 && delivery.status<500){await finish("failed");claim=undefined;return fail("service_unavailable");}
      if(delivery.status!==200)throw Error("Unconfirmed feedback delivery");
      const deliveryText=await delivery.text();if(deliveryText.length>32768)throw Error("Invalid delivery receipt");
      const receipt=JSON.parse(deliveryText);
      if(typeof receipt.id!=="string" || !/^\d{16,22}$/.test(receipt.id))throw Error("Invalid delivery receipt");
      await finish("sent",receipt.id);claim=undefined;return respond({sent:true});
    }catch{
      if(claim){try{await finish("unknown");}catch{/* Redacted; pending records also suppress retries. */}
        return respond({sent:false,code:"delivery_unconfirmed"},202);}
      return fail("service_unavailable");
    }
  };
}
