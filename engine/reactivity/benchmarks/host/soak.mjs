// Retention-only experiment. Two processes run concurrently; do not use their
// CPU/latency fields as comparative performance evidence.
import {spawn} from 'node:child_process';
import {mkdirSync,writeFileSync,readFileSync} from 'node:fs';
import {gzipSync} from 'node:zlib';
import {createHash} from 'node:crypto';
const build=process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host',out=process.argv[2]||'/tmp/reactivity-soak';
mkdirSync(out,{recursive:true});
const manifest={purpose:'retention only; concurrent processes; no timing comparison',seconds:600,count:6000,rate:10,size:128,runner_sha256:createHash('sha256').update(readFileSync(build+'/runner-memory')).digest('hex'),runs:[]};
writeFileSync(out+'/manifest.json',JSON.stringify(manifest,null,2));
await Promise.all(['solid','native'].map(v=>new Promise((resolve,reject)=>{
 const args=[`${build}/churn-${v}.js`,build+'/empty.pak',v,'6000','128','1','paced','1','10'];
 const p=spawn(build+'/runner-memory',args);const stdout=[],stderr=[];
 p.stdout.on('data',b=>stdout.push(b));p.stderr.on('data',b=>stderr.push(b));
 p.on('error',reject);p.on('close',code=>{
   writeFileSync(`${out}/${v}.jsonl.gz`,gzipSync(Buffer.concat(stdout)));
   writeFileSync(`${out}/${v}.stderr`,Buffer.concat(stderr));
   manifest.runs.push({variant:v,args,exit_code:code,raw:v+'.jsonl.gz'});
   writeFileSync(out+'/manifest.json',JSON.stringify(manifest,null,2));
   code===0?resolve():reject(Error('soak failed: '+v));
 });
})));
