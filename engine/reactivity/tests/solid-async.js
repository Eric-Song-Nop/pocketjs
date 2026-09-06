import {createRoot,createSignal,createComputed,createEffect,createResource,createDeferred,createMemo,createRenderEffect,useTransition,startTransition,enableScheduling,requestCallback,cancelCallback,observable,from,onCleanup,enableExternalSource,untrack,Suspense,ErrorBoundary,createComponent,lazy} from 'reactivity';
const trace=[];
const eq=(a,b)=>{if(JSON.stringify(a)!==JSON.stringify(b))throw Error(JSON.stringify({a,b}));};
const tick=()=>new Promise(resolve=>setTimeout(resolve,1));
(async()=>{
 let r;createRoot(dispose=>{
  const [key,set]=createSignal(1);const pending=new Map();
  const [data,actions]=createResource(key,(k,info)=>new Promise((resolve,reject)=>pending.set(k,{resolve,reject,previous:info.value})),{initialValue:0});
  r={dispose,set,pending,data,actions};
 });
 eq([r.data(),r.data.loading,r.data.state],[0,true,'refreshing']);
 r.pending.get(1).resolve(10);await tick();eq([r.data(),r.data.state],[10,'ready']);
 r.set(2);r.set(3);r.pending.get(2).resolve(20);await tick();eq(r.data.latest,10);
 r.pending.get(3).resolve(30);await tick();eq(r.data(),30);
 r.actions.mutate(31);eq(r.data(),31);r.actions.refetch('manual');r.pending.get(3).resolve(32);await tick();eq(r.data(),32);
 r.set(4);r.pending.get(4).reject(Error('fetch failed'));await tick();eq(r.data.state,'errored');eq(r.data.error.message,'fetch failed');
 let caught;try{r.data();}catch(e){caught=e.message;}eq(caught,'fetch failed');trace.push('resource',r.data.state,caught);r.dispose();
 let deferred;createRoot(dispose=>{const [v,set]=createSignal(0);deferred={dispose,set,read:createDeferred(v,{timeoutMs:5})};});
 deferred.set(1);deferred.set(2);await tick();await tick();eq(deferred.read(),2);trace.push('deferred');deferred.dispose();
 let t;createRoot(dispose=>{const [v,set]=createSignal(0);const [pending,start]=useTransition();const seen=[];createEffect(()=>{seen.push(v());});t={dispose,v,set,pending,start,seen};});
 await t.start(()=>{t.set(1);t.set(2);});eq(t.v(),2);eq(t.pending(),false);trace.push('transition',t.seen);
 enableScheduling(fn=>setTimeout(fn,0));await startTransition(()=>t.set(3));eq(t.v(),3);trace.push(t.seen.slice());t.dispose();
 let canceled=false,called=false;const task=requestCallback(()=>{canceled=true;});cancelCallback(task);requestCallback(()=>{called=true;});await tick();eq([canceled,called],[false,true]);trace.push('scheduler');
 let sub;createRoot(dispose=>{const [v,set]=createSignal(0),values=[];const subscription=observable(v).subscribe(x=>values.push(x));sub={dispose,set,values,subscription};});
 sub.set(1);sub.subscription.unsubscribe();sub.set(2);eq(sub.values,[0,1]);trace.push(sub.values);sub.dispose();
 let external,cleaned=0;createRoot(dispose=>{let emit;const value=from(set=>{emit=set;set(1);return()=>cleaned++;},0);external={dispose,emit:()=>emit,value};});
 external.emit()(2);eq(external.value(),2);external.dispose();eq(cleaned,1);trace.push('from',cleaned);
 // External source hooks compose around native-backed computations; always reset by ending the process.
 let trigger,externalDisposed=0;
 enableExternalSource((fn,invalidate)=>{trigger=invalidate;return{track:fn,dispose(){externalDisposed++;}};},fn=>fn());
 let ext;createRoot(dispose=>{let raw=1;const m=createMemo(()=>raw);ext={dispose,m,set:x=>{raw=x;}};});
 ext.set(2);trigger();eq(ext.m(),2);ext.dispose();eq(externalDisposed>0,true);trace.push('external source');
 print(JSON.stringify(trace));
})();
