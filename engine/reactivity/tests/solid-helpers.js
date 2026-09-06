import * as S from 'reactivity';
const {createRoot,createSignal,createComputed,createMemo,onCleanup,onError,mapArray,indexArray,mergeProps,splitProps,createComponent,createUniqueId,For,Index,Show,Switch,Match,ErrorBoundary,resetErrorBoundaries,Suspense,SuspenseList,lazy,createResource,startTransition,useTransition}=S;
const trace=[];
if(!S.equalFn(0,-0)||S.equalFn(NaN,NaN))throw Error('default equality');
trace.push(Object.keys(S).sort());const eq=(a,b)=>{if(JSON.stringify(a)!==JSON.stringify(b))throw Error(JSON.stringify({a,b}));};
const unwrap=v=>typeof v==='function'?unwrap(v()):Array.isArray(v)?v.map(unwrap):v;
const tick=()=>new Promise(resolve=>setTimeout(resolve,1));
(async()=>{
 createRoot(dispose=>{
  const one={id:1},two={id:2};const [list,set]=createSignal([one,two]);let cleaned=0;
  const map=mapArray(list,(item,index)=>{onCleanup(()=>cleaned++);return {item,index};},{fallback:()=>({empty:true})});
  const first=map()[0];set([two,one]);eq(map()[1]===first,true);eq(first.index(),1);set([one]);map();eq(cleaned,1);set([]);eq(map()[0].empty,true);eq(cleaned,2);
  const [values,setValues]=createSignal(['a','b']);const indexed=indexArray(values,(value,index)=>({value,index}));const old=indexed()[0];setValues(['c']);eq(indexed()[0]===old,true);eq(old.value(),'c');
  trace.push('array identity',cleaned);dispose();
 });
 createRoot(dispose=>{
  const [v,set]=createSignal(1);const props=mergeProps({a:0,b:2},{get a(){return v();}});const [picked,rest]=splitProps(props,['a']);eq([picked.a,rest.b],[1,2]);set(3);eq(picked.a,3);
  eq(createComponent(p=>p.a,props),3);const a=createUniqueId(),b=createUniqueId();eq(a!==b,true);trace.push('props/id');dispose();
 });
 createRoot(dispose=>{
  const [v,set]=createSignal(1);const show=Show({get when(){return v()>1;},fallback:'no',children:'yes'});eq(unwrap(show),'no');set(2);eq(unwrap(show),'yes');
  const choices=Switch({get children(){return [Match({get when(){return v()===2;},children:'two'}),Match({when:true,children:'other'})];}});eq(unwrap(choices),'two');set(3);eq(unwrap(choices),'other');
  const [list,write]=createSignal([1,2]);const keyed=For({get each(){return list();},children:x=>x*2});const indexed=Index({get each(){return list();},children:x=>()=>x()*3});eq(unwrap(keyed),[2,4]);write([3]);eq(unwrap(indexed),[9]);trace.push('control flow');dispose();
 });
 let boundary;createRoot(dispose=>{const [fail,set]=createSignal(true);const view=ErrorBoundary({fallback:(e,reset)=>()=>e.message,get children(){if(fail())throw Error('boundary');return 'ok';}});boundary={view,set,dispose};});
 eq(unwrap(boundary.view),'boundary');boundary.set(false);resetErrorBoundaries();eq(unwrap(boundary.view),'ok');boundary.dispose();trace.push('error boundary');
 let handled;createRoot(dispose=>{onError(e=>handled=e.message);createComputed(()=>{throw Error('owner-error');});createComputed(()=>onCleanup(()=>{}));});eq(handled,'owner-error');trace.push(handled);
 let suspense;createRoot(dispose=>{
  const [key,set]=createSignal(0);const pending=new Map();let data;
  const view=Suspense({fallback:'loading',get children(){[data]=createResource(key,k=>new Promise(resolve=>pending.set(k,resolve)));return createMemo(()=>data());}});
  const [isPending,start]=useTransition();suspense={dispose,set,pending,view,isPending,start,data:()=>data};
 });
 eq(unwrap(suspense.view),'loading');suspense.pending.get(0)('zero');await tick();eq(unwrap(suspense.view),'zero');
 const done=suspense.start(()=>suspense.set(1));await tick();eq(unwrap(suspense.view),'zero');eq(suspense.isPending(),true);
 suspense.pending.get(1)('one');await done;await tick();eq(unwrap(suspense.view),'one');eq(suspense.isPending(),false);trace.push('suspense transition');suspense.dispose();
 const Lazy=lazy(()=>Promise.resolve({default:p=>'lazy:'+p.value}));await Lazy.preload();createRoot(dispose=>{eq(unwrap(createComponent(Lazy,{value:4})),'lazy:4');trace.push('lazy');dispose();});
 createRoot(dispose=>{const list=SuspenseList({revealOrder:'forwards',children:['a','b']});eq(unwrap(list),['a','b']);trace.push('suspense list');dispose();});
 print(JSON.stringify(trace));
})();
