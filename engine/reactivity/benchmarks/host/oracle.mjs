// Independent model: no Solid imports and no renderer/dependency graph.
export function expectedAnswer(name,size,count,seed) {
 const last=99+count;
 if(name==='select')return last%20+1;
 if(name==='filter')return last%2===1?380:190;
 if(name==='partial'){let sum=0;for(let id=0;id<size;id++)sum+=id<20?(last-(last-id)%20+seed)%100:id%100;return sum;}
 if(name==='chain')return last+seed+size;
 if(name==='diamond')return 3*(last+seed)+1;
 if(['equality','unchanged','untracked','inactive'].includes(name))return size-1;
 if(name==='branch')return last+seed+(last%2?1:0)+size-1;
 if(name==='batch')return (last+seed)*8+7+size-1;
 if(name==='fanout'||name==='churn')return last+seed+size-1;
 if(name==='expensive'){let x=last+seed;for(let k=0;k<200;k++)x=(x*1664525+1013904223)>>>0;return (x+size-1)&0x7fffffff;}
 if(name==='list'||name==='store'){
   let rows=Array.from({length:size},(_,id)=>({id,value:id%100}));
   for(let i=0;i<100+count;i++){
     switch(i%8){
       case 0:rows=rows.map((r,j)=>j%10===0?{id:r.id,value:(r.value+1)%100}:r);break;
       case 1:[rows[0],rows[rows.length-1]]=[rows[rows.length-1],rows[0]];break;
       case 2:rows.reverse();break;
       case 3:rows.shift();rows.push({id:size+i,value:i%100});break;
       case 4:rows=rows.map(r=>({id:r.id,value:(r.value+seed)%100}));break;
       case 5:rows=rows.map((r,j)=>j%100===0?{id:r.id,value:(r.value+1)%100}:r);break;
     }
   }
   return rows.reduce((s,r)=>(s+r.id+r.value)&0x7fffffff,0);
 }
 return null;
}
