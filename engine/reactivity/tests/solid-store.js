import {createRoot,createComputed,batch} from 'reactivity';
import * as Store from 'solid-js/store';
import {createStore,createMutable,modifyMutable,reconcile,produce,unwrap,$RAW,DEV} from 'solid-js/store';
const trace=[Object.keys(Store).sort()];const eq=(a,b)=>{if(JSON.stringify(a)!==JSON.stringify(b))throw Error(JSON.stringify({a,b}));};
createRoot(dispose=>{
 const [state,set]=createStore({items:[{id:1,n:1},{id:2,n:2}],nested:{value:0},missing:undefined});
 const seen=[];createComputed(()=>{seen.push([state.items.length,state.items[0].n,state.nested.value,'missing' in state]);});
 batch(()=>{set('nested','value',1);set('items',0,'n',3);});
 set('items',item=>item.id===2,'n',n=>n+1);
 const first=state.items[0];set('items',reconcile([{id:2,n:4},{id:1,n:5}]));eq(state.items[1]===first,true);
 set(produce(draft=>{draft.nested.value=2;draft.items.push({id:3,n:6});delete draft.missing;}));
 eq(unwrap(state),{items:[{id:2,n:4},{id:1,n:5},{id:3,n:6}],nested:{value:2}});eq(state[$RAW]===unwrap(state),true);
 trace.push(seen,unwrap(state));dispose();
});
createRoot(dispose=>{
 const m=createMutable({value:0,list:[1,2]});const seen=[];createComputed(()=>{seen.push([m.value,m.list.length]);});
 m.value=1;batch(()=>{m.value=2;m.list.push(3);});modifyMutable(m,reconcile({value:3,list:[4]}));
 eq([m.value,...m.list],[3,4]);trace.push(seen,unwrap(m),typeof DEV);dispose();
});
print(JSON.stringify(trace));
