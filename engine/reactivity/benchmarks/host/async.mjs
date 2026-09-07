import {build} from '../../node_modules/esbuild/lib/main.js';
import {execFileSync} from 'node:child_process';
import {mkdirSync,writeFileSync,readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {gzipSync} from 'node:zlib';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../../../..');
const out=process.argv[2]||'/tmp/reactivity-async';mkdirSync(out,{recursive:true});
const runner=process.env.REACTIVITY_RUNNER||'/tmp/pocket-reactivity-host/qjs/reactivity-runner';
const count=Number(process.env.BENCH_COUNT||600),pairs=Number(process.env.BENCH_PAIRS||20);
const manifest={scope:'standalone QuickJS test host; wall-clock callback completion, no native UI or network',runner_sha256:createHash('sha256').update(readFileSync(runner)).digest('hex'),count,pairs,runs:[]};
for(const name of ['resource','deferred','transition']) {
 const bundles={};
 for(const v of ['solid','native']) {
   const outfile=`${out}/${name}-${v}.js`;
   await build({entryPoints:[resolve(root,'engine/reactivity/benchmarks/host/async.js')],outfile,bundle:true,format:'iife',platform:'neutral',define:{ASYNC_CASE:JSON.stringify(name),COUNT:String(count)},alias:{'solid-js':resolve(root,v==='solid'?'engine/reactivity/node_modules/solid-js/dist/solid.js':'engine/reactivity/solid/index.js')}});bundles[v]=outfile;
 }
 for(let p=0;p<pairs;p++) {
   const paired=[];
   for(const v of p%2?['native','solid']:['solid','native']) {
     const data=execFileSync(runner,[bundles[v]],{encoding:'utf8',timeout:30000,maxBuffer:64*1024*1024});
     const result=JSON.parse(data);if(result.count!==count || result.response_us.some(x=>x<0))throw Error('incomplete or negative response');
     const raw=`${name}-${v}-${p}.json.gz`;writeFileSync(out+'/'+raw,gzipSync(data));
     const record={name,variant:v,pair:p,raw,result};manifest.runs.push(record);paired.push(result);
   }
   if(paired[0].checksum!==paired[1].checksum||paired[0].observations!==paired[1].observations)throw Error('async trace mismatch');
 }
 writeFileSync(out+'/manifest.json',JSON.stringify(manifest,null,2));console.log('async: '+name);
}
