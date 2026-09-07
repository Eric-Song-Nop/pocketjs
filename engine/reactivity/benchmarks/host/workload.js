import {createRoot,createSignal,createMemo,createComputed,batch,For} from 'solid-js';
import {createStore,reconcile} from 'solid-js/store';
import {installHost,detectHost} from '../../../../framework/src/host.ts';
import {render,createElement,insert,rootMirror,setProp,runSweep} from '../../../../framework/src/renderer-solid.ts';

// Synchronous transactions have one explicit cause. No synthetic observer is
// added by measurement: these consumers are the workload's required sinks.
installHost(detectHost());
let dispose,update,readAnswer=()=>answer,answer=0,seed=1,executions=0;
const mark=globalThis.benchMark;
const kind=SCENARIO;
function graph(n) {
  return createRoot(d=>{
    dispose=d;
    const [source,setSource]=createSignal(0),[other,setOther]=createSignal(0),[branch,setBranch]=createSignal(true);
    if(kind==='chain') {
      let prev=source;
      for(let j=0;j<n;j++){const p=prev;prev=createMemo(()=>{executions++;return p()+1;});}
      createComputed(()=>{answer=prev();mark(2);});
    } else if(kind==='diamond') {
      const a=createMemo(()=>source()+1),b=createMemo(()=>source()*2);
      const joined=createMemo(()=>{executions++;const v=a()+b();mark(1);return v;});
      createComputed(()=>{answer=joined();mark(2);});
    } else {
      const sinks=[];
      for(let j=0;j<n;j++) {
        const derived=createMemo(()=>{
          executions++;let x=(branch()?source():other());
          if(kind==='equality')x=0;
          if(kind==='expensive')for(let k=0;k<200;k++)x=(x*1664525+1013904223)>>>0;
          if(j===n-1)mark(1);
          return x+j;
        });
        createComputed(()=>{sinks[j]=derived();if(j===n-1){answer=sinks[j];mark(2);}});
      }
    }
    update=i=>{
      mark(0);
      if(kind==='untracked'){for(let j=0;j<n;j++)source();return 2;}
      if(kind==='unchanged'){setSource(0);return 1;}
      if(kind==='inactive'){setOther(i+seed);return 2;}
      if(kind==='batch')batch(()=>{for(let j=0;j<8;j++)setSource((i+seed)*8+j);mark(4);});
      else if(kind==='branch')batch(()=>{setBranch(i%2===0);setSource(i+seed);setOther(i+seed+1);mark(4);});
      else setSource(i+seed);
      return kind==='equality'?2:0;
    };
  });
}
function list(n) {
  dispose=render(()=>{
    const initial=Array.from({length:n},(_,id)=>({id,value:id%100}));
    const [records,setRecords]=createSignal(initial);
    const [store,setStore]=createStore({rows:initial});
    const [offset,setOffset]=createSignal(0);
    const data=()=>kind==='store'?store.rows:records();
    readAnswer=()=>data().reduce((s,r)=>(s+r.id+r.value)&0x7fffffff,0);
    const visible=createMemo(()=>{executions++;const v=data().slice(offset(),offset()+20);mark(1);return v;});
    const container=createElement('view');setProp(container,'style',{width:480,height:272});
    insert(container,()=>For({get each(){return visible();},children:row=>{
      const bar=createElement('view');
      createComputed(()=>{executions++;setProp(bar,'style',{width:row.value+1,height:10,bgColor:'#38bdf8'});mark(3);});
      return bar;
    }}));
    update=i=>{
      mark(0);
      batch(()=>{
        let rows=data().slice();
        const op=i%8;
        if(op===0)rows=rows.map((r,j)=>j%10===0?{id:r.id,value:(r.value+1)%100}:r);
        if(op===1){const a=rows[0];rows[0]=rows[rows.length-1];rows[rows.length-1]=a;}
        if(op===2)rows=rows.slice().reverse();
        if(op===3){rows.shift();rows.push({id:n+i,value:i%100});}
        if(op===4)rows=rows.map(r=>({id:r.id,value:(r.value+seed)%100}));
        if(op===5)rows=rows.map((r,j)=>j%100===0?{id:r.id,value:(r.value+1)%100}:r);
        if(kind==='store')setStore('rows',reconcile(rows));else setRecords(rows);
        setOffset((i*7)%(n-20+1));mark(4);
      });
      return 0;
    };
    return container;
  },rootMirror);
}
let size=1;
globalThis.benchDispatch=(op,arg)=>{
  if(op===0){size=arg;kind==='list'||kind==='store'?list(arg):graph(arg);return 0;}
  if(op===4){seed=arg;return 0;}
  if(op===1){if(kind==='churn'){dispose();graph(size);}const result=update(arg);mark(5);return result;}
  if(op===5)return readAnswer()&0x7fffffff;
  if(op===2)return (readAnswer()+executions)&0x7fffffff;
  if(op===3){dispose();runSweep();return 0;}
  throw Error('unknown benchmark opcode');
};
globalThis.frame=()=>runSweep();
