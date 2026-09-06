import * as S from 'reactivity';
const {createRoot,createSignal,createMemo,createComputed,createEffect,createRenderEffect,batch,untrack,onCleanup,getOwner,getListener,runWithOwner,catchError,onError,onMount,on,createReaction,createSelector,createContext,useContext,children}=S;
const trace=[];
const eq=(a,b)=>{if(JSON.stringify(a)!==JSON.stringify(b))throw Error(JSON.stringify({a,b}));};
createRoot(dispose=>{
 const [value,set]=createSignal({n:1},{equals:(a,b)=>a.n===b.n});
 const seen=[];createComputed(()=>{seen.push(value().n);});set({n:1});set({n:2});eq(seen,[1,2]);
 const [v,write]=createSignal();const values=[];createComputed(()=>{values.push(typeof v());});
 write('x');write(null);write(()=>()=>1);write(Symbol());write(2n);eq(values,['undefined','string','object','function','symbol','bigint']);
 trace.push(seen,values);dispose();
});
createRoot(dispose=>{
 const [v,set]=createSignal(0),[other,setOther]=createSignal(0);
 const events=[];
 createComputed(()=>{events.push('computed:'+v());});
 createEffect(()=>{events.push('effect:'+v());});
 createRenderEffect(()=>{events.push('render:'+v());});
 onMount(()=>{events.push('mount');});
 batch(()=>{set(1);set(2);events.push('inside');});
 const m=createMemo(()=>v()+1);batch(()=>{set(3);eq(m(),4);set(4);});
 createComputed(()=>{v();untrack(other);});setOther(1);
 trace.push(events);onCleanup(()=>{trace.push('root-cleanup');});
 createEffect(()=>{dispose();});
});
createRoot(dispose=>{
 const [v,set]=createSignal(0);const events=[];
 createComputed(()=>{events.push(v());onCleanup(()=>events.push('clean'));});
 set(1);set(2);dispose();eq(events,[0,'clean',1,'clean',2,'clean']);trace.push(events);
});
createRoot(dispose=>{
 const owner=getOwner();let listeners=0;const [v,set]=createSignal(0);
 createComputed(()=>{if(getListener())listeners++;v();});
 let ran=0;runWithOwner(owner,()=>createComputed(()=>{v();ran++;}));set(1);eq([listeners,ran],[2,2]);
 catchError(()=>createComputed(()=>{throw Error('expected');}),e=>{eq(e.message,'expected');trace.push(e.message);});
 dispose();
});
createRoot(dispose=>{
 const [v,set]=createSignal(0),[other,setOther]=createSignal(1);const events=[];
 createComputed(on(v,(value,previous)=>{events.push([value,previous]);other();},{defer:true}));
 setOther(2);set(1);set(2);eq(events,[[1,undefined],[2,1]]);
 trace.push(events);dispose();
});
createRoot(dispose=>{
 const [v,set]=createSignal('a');const selected=createSelector(v);let a=0,b=0;
 createComputed(()=>{selected('a');a++;});createComputed(()=>{selected('b');b++;});set('b');set('c');eq([a,b],[2,3]);trace.push([a,b]);dispose();
});
createRoot(dispose=>{
 const context=createContext('default');eq(useContext(context),'default');
 const result=context.Provider({value:'provided',get children(){return useContext(context);}});eq(typeof result==='function'?result():result,'provided');
 const [v,set]=createSignal(1);const kids=children(()=>[()=>v(),[2,null]]);eq(kids.toArray(),[1,2,null]);set(3);eq(kids.toArray(),[3,2,null]);
 trace.push('context/children');dispose();
});
let reaction;
createRoot(dispose=>{const [v,set]=createSignal(0);let calls=0;const track=createReaction(()=>calls++);reaction={dispose,v,set,track,calls:()=>calls};});
reaction.track(reaction.v);reaction.set(1);reaction.set(2);eq(reaction.calls(),1);
reaction.track(reaction.v);reaction.set(3);eq(reaction.calls(),2);trace.push(reaction.calls());reaction.dispose();
if(ADAPTER_VARIANT==='native'){
 const before=nativeGraph.collect();
 (()=>{for(let i=0;i<300;i++)createRoot(dispose=>{const [v,set]=createSignal({n:0});createComputed(()=>v());set({n:1});dispose();});})();
 const after=nativeGraph.collect();eq(after.nodes,before.nodes);eq(after.edges,before.edges);
 if(after.calls<=before.calls)throw Error('native graph was not exercised');
}
print(JSON.stringify(trace));
