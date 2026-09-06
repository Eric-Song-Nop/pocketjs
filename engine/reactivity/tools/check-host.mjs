import {writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'..');
const runner=process.env.REACTIVITY_RUNNER||resolve(root,'build/reactivity-runner');
const dir=mkdtempSync(resolve(tmpdir(),'native-host-'));
const cases=[
 ["Promise.reject(Error('unhandled'))",1,'unhandled'],
 ["Promise.reject(Error('handled')).catch(()=>print('handled'))",0,'handled'],
 ["setTimeout(()=>{throw Error('timer-failure')},0)",1,'timer-failure'],
 ["setTimeout((a,b)=>print(a+b),0,20,22)",0,'42'],
 ["clearTimeout(setTimeout(()=>{throw Error('canceled')},0));print('done')",0,'done'],
 ["setTimeout(()=>print('timer'),0);queueMicrotask(()=>print('micro'))",0,'micro\ntimer']
];
try{for(let i=0;i<cases.length;i++){
 const [source,status,output]=cases[i],path=resolve(dir,i+'.js');writeFileSync(path,source);
 const run=spawnSync(runner,[path],{encoding:'utf8',timeout:15000});
 if(run.status!==status || !(status?run.stderr:run.stdout).includes(output))throw Error(`host case ${i}: ${run.status}\n${run.stderr}\n${run.stdout}`);
}console.log('host jobs/timers/rejections: 6 passed');}
finally{rmSync(dir,{recursive:true,force:true});}
