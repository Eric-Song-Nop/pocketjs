import { build } from 'esbuild';
import { mkdtempSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'..');
const runner=process.env.REACTIVITY_RUNNER||resolve(root,'build/reactivity-runner');
const dir=mkdtempSync(resolve(tmpdir(),'native-solid-'));
try {
 for(const test of process.argv.slice(2).length ? process.argv.slice(2) : ['tests/semantics.js','tests/solid-core.js','tests/solid-async.js','tests/solid-store.js','tests/solid-helpers.js']) {
  let expected;
  for(const variant of ['solid','native']) {
   const outfile=resolve(dir,variant+'.js');
   const target=resolve(root,variant==='solid'?'node_modules/solid-js/dist/solid.js':'solid/index.js');
   await build({entryPoints:[resolve(root,test)],bundle:true,platform:'neutral',format:'iife',outfile,
    alias:{reactivity:target,'solid-js/store':resolve(root,variant==='solid'?'node_modules/solid-js/store/dist/store.js':'solid/store.js'),'solid-js':target},define:{VARIANT:JSON.stringify('solid'),ADAPTER_VARIANT:JSON.stringify(variant)}});
   const run=spawnSync(runner,[outfile],{encoding:'utf8',timeout:120000});
   if(!run.stdout.trim() && run.status===0)throw Error(`${test}: no completion output`);
   if(run.status!==0)throw Error(`${test}/${variant}: ${run.stderr}`);
   if(expected!==undefined&&expected!==run.stdout)throw Error(`${test}: trace mismatch\nSolid ${expected}\nNative ${run.stdout}`);
   expected=run.stdout;
  }
  console.log(test+': identical traces');
 }
} finally {rmSync(dir,{recursive:true,force:true});}
