// Fixed-budget fan-out capacity diagnostic. The threshold and search range are
// frozen before any candidate runs. A capacity result is local to this host.
import {gzipSync} from 'node:zlib';
import {execFileSync} from 'node:child_process';
import {mkdirSync,writeFileSync} from 'node:fs';
const build=process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host';
const out=process.argv[2]||'/tmp/reactivity-capacity';mkdirSync(out,{recursive:true});
const budget=Number(process.env.BENCH_CPU_BUDGET_US||1000), memoryBudget=Number(process.env.BENCH_MEMORY_BUDGET||16777216);
const plan={cpu_p95_us:budget,memory_bytes:memoryBudget,min_size:16,max_size:8192,granularity:16,operations:200,confirm_pairs:20};
const result={plan,runs:[],capacity:{}};writeFileSync(out+'/plan.json',JSON.stringify(plan,null,2));
function run(variant,size,seed,memory=false){
 const args=[`${build}/fanout-${variant}.js`,build+'/empty.pak',variant,'200',String(size),'1','replay',String(seed),'0'];
 const stdout=execFileSync(build+(memory?'/runner-memory':'/runner'),args,{encoding:'utf8',maxBuffer:64*1024*1024});
 writeFileSync(`${out}/raw-${result.runs.length}.jsonl.gz`,gzipSync(stdout));
 const rows=stdout.trim().split('\n').map(JSON.parse),t=rows.filter(x=>x.record_kind==='transaction').map(x=>Number(x.cpu_ns)/1000).sort((a,b)=>a-b);
 const peak=rows.find(x=>x.phase==='active').total_peak;
 const r={variant,size,seed,memory,cpu_p95_us:t[Math.ceil(t.length*.95)-1],peak};result.runs.push(r);writeFileSync(out+'/results.json',JSON.stringify(result,null,2));return r;
}
for(const v of ['solid','native']){
 let lo=0,hi=plan.max_size+16;
 for(let size=16;size<=plan.max_size;size*=2){const a=run(v,size,1),m=run(v,size,1,true);if(a.cpu_p95_us>budget||m.peak>memoryBudget){hi=size;break;}lo=size;}
 while(hi-lo>16){const size=Math.floor((hi+lo)/32)*16,a=run(v,size,2),m=run(v,size,2,true);if(a.cpu_p95_us<=budget&&m.peak<=memoryBudget)lo=size;else hi=size;}
 result.capacity[v]={candidate:lo,next:hi<=plan.max_size?hi:null,confirmed:false};
}
// Confirmation is balanced by variant within each seed/repetition. Report
// every failure; a noisy boundary never becomes a claimed confirmed capacity.
for(let p=0;p<20;p++)for(const v of p%2?['native','solid']:['solid','native'])for(const size of [result.capacity[v].candidate,result.capacity[v].next].filter(Boolean))run(v,size,p%5+1);
for(const v of ['solid','native']){const c=result.capacity[v];c.confirmed=result.runs.filter(r=>r.variant===v&&r.size===c.candidate&&!r.memory).every(r=>r.cpu_p95_us<=budget);}
writeFileSync(out+'/results.json',JSON.stringify(result,null,2));console.log(JSON.stringify(result.capacity));
