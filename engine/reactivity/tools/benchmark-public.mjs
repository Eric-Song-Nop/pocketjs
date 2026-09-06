import {build} from 'esbuild';
import {readFileSync,mkdtempSync,rmSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'..');
const runner=process.env.REACTIVITY_RUNNER||resolve(root,'build/reactivity-runner');
const dir=mkdtempSync(resolve(tmpdir(),'native-public-bench-'));
let source=readFileSync(resolve(root,'benchmarks/workloads.js'),'utf8');
source=source.replace('const before = metrics(), samples = [];','const graphBefore=nativeGraph.stats(); const before = metrics(), samples = [];');
source=source.replace('const after = metrics();','const after = metrics(); const graphAfter=nativeGraph.stats();');
source=source.replace('baseline, before, after','baseline, before, after, graphBefore, graphAfter');
const expected=new Map();
try{
 for(const scenario of ['untracked','fanout','equality','chain','branch','expensive'])for(let repeat=0;repeat<3;repeat++){
  const variants=repeat%2?['native-public','solid']:['solid','native-public'];
  for(const variant of variants){
   const outfile=resolve(dir,variant+'.js');
   const target=resolve(root,variant==='solid'?'node_modules/solid-js/dist/solid.js':'solid/index.js');
   await build({stdin:{contents:source,resolveDir:root},bundle:true,platform:'neutral',format:'iife',outfile,alias:{reactivity:target},define:{VARIANT:JSON.stringify(variant),CASE:JSON.stringify(scenario)}});
   const run=spawnSync(runner,[outfile],{encoding:'utf8',timeout:120000});if(run.status!==0)throw Error(run.stderr);
   const row=JSON.parse(run.stdout),behavior=JSON.stringify([row.computations,row.observations,row.checksum]);
   if(expected.has(scenario)&&expected.get(scenario)!==behavior)throw Error('Behavior mismatch');expected.set(scenario,behavior);
   console.log(JSON.stringify({repeat,...row}));
  }
 }
}finally{rmSync(dir,{recursive:true,force:true});}
