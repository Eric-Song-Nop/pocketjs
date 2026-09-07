import {createSignal,createMemo,createComputed,createSelector,For} from 'solid-js';
import {installHost,detectHost} from '@pocketjs/framework/host';
import {render,createElement,insert,rootMirror,setProp,runSweep} from '@pocketjs/framework/solid/renderer';
installHost(detectHost());
const mark=globalThis.benchMark;
let dispose,update,readAnswer,executions=0,seed=1;
globalThis.frame=()=>runSweep();
globalThis.benchDispatch=(op,arg)=>{
 if(op===0){
   dispose=render(()=>{
     const rows=Array.from({length:arg},(_,id)=>{const [read,set]=createSignal(id%100);return{id,read,set};});
     const [selected,setSelected]=createSignal(-1),isSelected=createSelector(selected);
     const [filtered,setFiltered]=createSignal(false);
     const visible=createMemo(()=>{executions++;const v=(filtered()?rows.filter(r=>r.id%2===0):rows).slice(0,20);mark(1);return v;});
     const box=createElement('view');setProp(box,'style',{width:480,height:272});
     insert(box,()=>For({get each(){return visible();},children:r=>{
       const bar=createElement('view');
       createComputed(()=>{executions++;setProp(bar,'style',{width:r.read()+1,height:10,bgColor:isSelected(r.id)?'#f97316':'#38bdf8'});mark(3);});
       return bar;
     }}));
     update=i=>{
       mark(0);
       if(SCENARIO==='select')setSelected(i%20);
       else if(SCENARIO==='filter')setFiltered(i%2===1);
       else rows[i%20].set((i+seed)%100);
       mark(5);return 0;
     };
     readAnswer=()=>SCENARIO==='select'?selected()+1:SCENARIO==='filter'?visible().reduce((s,r)=>s+r.id,0):rows.reduce((s,r)=>s+r.read(),0);
     return box;
   },rootMirror);return 0;
 }
 if(op===4){seed=arg;return 0;}
 if(op===1)return update(arg);
 if(op===2)return (readAnswer()+executions)&0x7fffffff;
 if(op===5)return readAnswer();
 if(op===3){dispose();runSweep();return 0;}
 throw Error('unknown interaction opcode');
};
