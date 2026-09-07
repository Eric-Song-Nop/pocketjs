import {expectedAnswer} from './oracle.mjs';
import {execFileSync} from 'node:child_process';
import {readFileSync,writeFileSync,mkdirSync,existsSync} from 'node:fs';
import {gzipSync} from 'node:zlib';
import {createHash} from 'node:crypto';
import os from 'node:os';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../../../..');
const memory=process.env.BENCH_MEMORY==='1';
const build=process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host';
const out=resolve(process.argv[2]||'/tmp/reactivity-campaign');
const runner=build+(memory?'/runner-memory':'/runner');
const pairs=Number(process.env.BENCH_PAIRS||20), count=Number(process.env.BENCH_COUNT||600);
const modeOverride=process.env.BENCH_MODE,traceMode=Number(process.env.BENCH_TRACE??1),rate=Number(process.env.BENCH_RATE||120);
const cases=[['fanout',128],['chain',128],['diamond',1],['equality',128],['unchanged',128],['untracked',128],['inactive',128],['batch',128],['branch',128],['expensive',128],['list',100],['list',1000],['list',5000],['store',1000],['select',1000],['filter',1000],['partial',1000],['churn',128],['hero-main',1,'app'],['note-main',1,'app'],['note-edit',1,'app']];
if(process.env.BENCH_CASES){const names=process.env.BENCH_CASES.split(',');for(let i=cases.length-1;i>=0;i--)if(!names.includes(cases[i][0]))cases.splice(i,1);}
if(process.env.BENCH_SIZE)for(let i=cases.length-1;i>=0;i--)if(cases[i][1]!==Number(process.env.BENCH_SIZE))cases.splice(i,1);
if(!cases.length)throw Error('No matching benchmark cases');
mkdirSync(out,{recursive:true});
const sha=p=>createHash('sha256').update(readFileSync(p)).digest('hex');
const sh=(cmd,args)=>execFileSync(cmd,args,{cwd:root,encoding:'utf8'}).trim();
const manifest={schema_version:1,status:'running',created:new Date().toISOString(),commit:sh('git',['rev-parse','HEAD']),diff:sh('git',['diff']),platform:os.platform(),release:os.release(),cpu:os.cpus()[0],parallelism:os.availableParallelism(),pairs,count,seeds:[1,2,3,4,5],order:'balanced AB/BA; seed=pair%5+1',warmup:100,clock:'CLOCK_MONOTONIC; CLOCK_THREAD_CPUTIME_ID',allocator:memory?'requested bytes; instrumented QuickJS, graph and Rust UI':'stock QuickJS and graph; Rust UI host malloc',memory,viewport:[480,272],burst:Number(process.env.BENCH_BURST||1),rate,traceMode,stack_limit_bytes:Number(process.env.BENCH_STACK_BYTES||2097152),quickjs:'2025-09-13 release -2',solid:'1.9.13',runner_sha256:sha(runner),cases,commands:JSON.parse(readFileSync(build+'/build-commands.json')),capabilities:{presentation:false,desktopEditing:false,asyncCausality:false,uiShutdownRetainsFramebuffer:true},runs:[]};
writeFileSync(out+'/manifest.json',JSON.stringify(manifest,null,2));
function paths(name,v,mode,trace){if(name==='note-edit')name='note-main';return mode==='app'?[`/tmp/reactivity-app-${v}/${name}.js`,`/tmp/reactivity-app-${v}/${name}.pak`]:[`${build}/${name}-${v}${trace===0?'-quiet':''}.js`,build+'/empty.pak'];}
function run(name,size,v,pair,trace,mode='replay',n=count,rate=0){
 const seed=pair%5+1,[bundle,pack]=paths(name,v,mode,trace);
 const maskFile=`${build}/${name}.masks`;
 const env={...process.env};if(mode==='app' && existsSync(maskFile))env.BENCH_INPUT_MASKS=maskFile;
 const args=[bundle,pack,v,String(n),String(size),String(trace),mode,String(seed),String(rate)];
 const selectedRunner=name==='note-edit'?runner.replace(/runner(-memory)?$/,(_,m)=>'runner-note'+(m||'')):runner;
 let data;
 try {data=execFileSync(selectedRunner,args,{encoding:'utf8',env,maxBuffer:128*1024*1024,timeout:Number(process.env.BENCH_TIMEOUT_MS||180000)});}
 catch(e){const failure=`failure-${name}-${size}-${v}-${pair}-${trace}`;writeFileSync(out+'/'+failure+'.stdout',e.stdout||'');writeFileSync(out+'/'+failure+'.stderr',e.stderr||String(e));throw e;}
 const rows=data.trim().split('\n').map(x=>JSON.parse(x));
 const oracle=rows.find(x=>x.record_kind==='oracle');
 const expected=expectedAnswer(name,size,n,seed);
 if(expected!==null && oracle.answer!==expected)throw Error(`${name}: oracle ${oracle.answer} != ${expected}`);
 const summary=rows.find(x=>x.record_kind==='summary'),tx=rows.filter(x=>x.record_kind==='transaction');
 if(tx.length!==n)throw Error('missing outcomes');
 for(let i=0;i<n;i++){const t=tx[i];if(t.operation_id!==i||BigInt(t.settled)<BigInt(t.dispatch))throw Error('invalid causal timestamps');if(trace===2 && mode!=='app' && t.answer!==expectedAnswer(name,size,i+1,seed))throw Error(`${name}: step ${i} oracle mismatch`);}
 const label=`${name}-${size}-${mode}-${v}-p${pair}-t${trace}`;
 writeFileSync(`${out}/${label}.jsonl.gz`,gzipSync(data));
 const record={label,name,size,variant:v,pair,seed,trace,mode,args,runner:selectedRunner,runner_sha256:sha(selectedRunner),input_masks:mode==='app'&&existsSync(maskFile)?readFileSync(maskFile,'utf8'):null,bundle_sha256:sha(bundle),pack_sha256:sha(pack),summary,oracle,memory:rows.filter(x=>x.record_kind==='memory'),raw:`${label}.jsonl.gz`};
 const quantile=(a,p)=>a.sort((x,y)=>x-y)[Math.ceil(a.length*p)-1]??null;
 const durations=tx.filter(t=>trace!==0 && t.result===0).map(t=>Number(BigInt(t.settled)-BigInt(t.write_begin))/1000);
 const responses=tx.filter(t=>t.ui_write_done!=='0').map(t=>Number(BigInt(t.ui_write_done)-BigInt(t.ingress))/1000);
 const observation=tx.filter(t=>trace!==0 && t.result===0 && t.observer_done!=='0').map(t=>Number(BigInt(t.observer_done)-BigInt(t.write_begin))/1000);
 const admission=tx.filter(()=>trace!==0).map(t=>Number(BigInt(t.dispatch)-BigInt(t.ingress))/1000);
 const fullResponse=tx.filter(t=>trace!==0 && t.result===0).map(t=>Number(BigInt(t.settled)-BigInt(t.ingress))/1000);
 const observerResponse=tx.filter(t=>trace!==0 && t.result===0 && t.observer_done!=='0').map(t=>Number(BigInt(t.observer_done)-BigInt(t.ingress))/1000);
 record.metrics={response_p95_us:quantile(fullResponse,.95),observer_response_p95_us:quantile(observerResponse,.95),observer_p95_us:quantile(observation,.95),admission_p95_us:quantile(admission,.95),cpu_us_per_op:tx.reduce((s,t)=>s+Number(t.cpu_ns),0)/n/1000,total_cpu_us_per_op:Number(summary.cpu_ns)/n/1000,propagation_p50_us:quantile(durations,.5),propagation_p95_us:quantile(durations,.95),propagation_p99_us:quantile(durations,.99),ui_p95_us:quantile(responses,.95),ui_samples:responses.length,completed:tx.filter(t=>t.result===0).length,unchanged:tx.filter(t=>t.result===1).length,filtered:tx.filter(t=>t.result===2).length};
 manifest.runs.push(record);return record;
}
try {
 for(const [name,size,defaultMode='replay'] of cases){
   const mode=modeOverride||defaultMode;
   const a=run(name,size,'solid',0,2,defaultMode,40),b=run(name,size,'native',0,2,defaultMode,40);
   if(a.pack_sha256!==b.pack_sha256)throw Error(`${name}: pack identity mismatch`);
   for(const field of ['checksum','state','framebuffer_hash','ui_writes'])if(a.summary[field]!==b.summary[field])throw Error(`${name} ${field}: ${a.summary[field]} != ${b.summary[field]}`);
   for(let p=0;p<pairs;p++) {
     const paired=[];
     for(const v of p%2?['native','solid']:['solid','native'])paired.push(run(name,size,v,p,traceMode,mode,count,mode==='paced'?rate:0));
     for(const field of ['state','checksum','ui_writes'])if(paired[0].summary[field]!==paired[1].summary[field])throw Error(`${name}: timed pair ${p} ${field} mismatch`);
   }
   console.log(`validated and measured ${name}/${size}`);
   writeFileSync(out+'/manifest.json',JSON.stringify(manifest,null,2));
 }
 manifest.status='complete';
} catch(e){manifest.status='failed';manifest.error=String(e);throw e;}
finally{writeFileSync(out+'/manifest.json',JSON.stringify(manifest,null,2));}
