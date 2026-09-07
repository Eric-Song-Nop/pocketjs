import {createRoot,createSignal,createComputed,createResource,createDeferred,useTransition} from 'solid-js';
const response=[],endToEnd=[];
const micro=async()=>{await Promise.resolve();await Promise.resolve();};
(async()=>{
 let api,observed=0,observations=0,completedAt=0;
 createRoot(dispose=>{
   const [source,set]=createSignal(false),pending=new Map();
   const resource=ASYNC_CASE==='resource'?createResource(source,k=>new Promise((resolve,reject)=>pending.set(k,{resolve,reject})),{initialValue:0})[0]:null;
   const deferred=ASYNC_CASE==='deferred'?createDeferred(source,{timeoutMs:1}):null;
   const [transitionPending,start]=ASYNC_CASE==='transition'?useTransition():[()=>false,null];
   createComputed(()=>{
     try{observed=ASYNC_CASE==='resource'?resource():ASYNC_CASE==='deferred'?deferred():source();}
     catch(e){observed=-1;}
     completedAt=clockMs();observations++;
   });
   api={dispose,set,pending,resource,start,transitionPending};
 });
 for(let i=1;i<=COUNT+100;i++){
   const started=clockMs();let arrived;
   if(ASYNC_CASE==='resource'){
     api.set(2*i);api.set(2*i+1);
     const old=observed;
     api.pending.get(2*i).resolve(-999);await micro();
     if(observed!==old)throw Error('stale response reached observer');
     arrived=clockMs();
     if(i%4===0)api.pending.get(2*i+1).reject(Error('fixture rejection'));
     else api.pending.get(2*i+1).resolve(i);
     await micro();
     if(observed!==(i%4===0?-1:i))throw Error('resource oracle failed');
     api.pending.delete(2*i);api.pending.delete(2*i+1);
   }else if(ASYNC_CASE==='deferred'){
     arrived=clockMs();api.set(i);
     // Polling yields to the test host's scheduler. The completion timestamp
     // comes from the existing observer, not from this polling continuation.
     while(observed!==i)await new Promise(r=>setTimeout(r,1));
     api.pending.delete(i);
   }else{
     arrived=clockMs();await api.start(()=>api.set(i));
     if(observed!==i||api.transitionPending())throw Error('transition oracle failed');
     api.pending.delete(i);
   }
   if(i>100){response.push((completedAt-arrived)*1000);endToEnd.push((completedAt-started)*1000);}
 }
 api.dispose();
 print(JSON.stringify({case:ASYNC_CASE,count:COUNT,response_us:response,transaction_us:endToEnd,observations,checksum:observed}));
})();
