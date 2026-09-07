import {execFileSync} from 'node:child_process';
import {mkdirSync,writeFileSync,readFileSync} from 'node:fs';
import {gzipSync} from 'node:zlib';
import {createHash} from 'node:crypto';
const build=process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host',out=process.argv[2]||'/tmp/reactivity-calibration';
const runner=process.env.BENCH_RUNNER||build+'/runner';
mkdirSync(out,{recursive:true});
const results={runner_sha256:createHash('sha256').update(readFileSync(runner)).digest('hex'),pairs:10,count:200,scope:'incremental stage/per-operation CPU and callback timestamp instrumentation; common callback/allocator paths remain',runs:[]};
for(const name of ['fanout','list','untracked'])for(let p=0;p<10;p++)for(const v of p%2?['native','solid']:['solid','native'])for(const trace of p%2?[1,0]:[0,1]) {
 const args=[`${build}/${name}-${v}.js`,build+'/empty.pak',v,'200',name==='list'?'1000':'128',String(trace),'replay',String(p%5+1),'0'];
 const stdout=execFileSync(runner,args,{encoding:'utf8',maxBuffer:64*1024*1024});
 const label=`${name}-${v}-${p}-${trace}`;
 writeFileSync(`${out}/${label}.jsonl.gz`,gzipSync(stdout));
 const summary=stdout.trim().split('\n').map(JSON.parse).find(r=>r.record_kind==='summary');
 results.runs.push({name,variant:v,pair:p,trace,cpu_ns:summary.cpu_ns,args,raw:label+'.jsonl.gz'});
}
writeFileSync(out+'/results.json',JSON.stringify(results,null,2));
