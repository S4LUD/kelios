// Observe outside interactions without blocking the control being clicked.
const root=document.getElementById('app-project-name-input')?.closest('.app-project-name');
let busy=false,dismissed=false;
function outside(event){
  if(busy||dismissed||!root?.isConnected||root.contains(event.target))return;
  dismissed=true;dioxus.send(true);
}
document.addEventListener('pointerdown',outside,true);
document.addEventListener('focusin',outside,true);
try {
  while(true){const message=await dioxus.recv();if(message.stop)break;busy=!!message.busy;dismissed=false;}
}finally{
  document.removeEventListener('pointerdown',outside,true);
  document.removeEventListener('focusin',outside,true);
}
