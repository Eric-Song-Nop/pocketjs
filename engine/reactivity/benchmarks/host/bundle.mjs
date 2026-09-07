import {build} from '../../node_modules/esbuild/lib/main.js';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {writeFileSync,mkdirSync,readFileSync} from 'node:fs';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../../../..');
const out=process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host';
mkdirSync(out,{recursive:true});
for(const quiet of [false,true])for(const variant of ['solid','native'])for(const scenario of ['fanout','chain','diamond','equality','unchanged','untracked','inactive','batch','branch','expensive','list','store','churn','select','filter','partial']) {
 const base=resolve(root,'engine/reactivity');
 const alias={'@pocketjs/framework/host':resolve(root,'framework/src/host.ts'),'@pocketjs/framework/solid/renderer':resolve(root,'framework/src/renderer-solid.ts'),'solid-js':variant==='solid'?base+'/node_modules/solid-js/dist/solid.js':base+'/solid/index.js','solid-js/store':variant==='solid'?base+'/node_modules/solid-js/store/dist/store.js':base+'/solid/store.js','solid-js/universal':base+'/node_modules/solid-js/universal/dist/universal.js'};
 const fixture=resolve(root,'engine/reactivity/benchmarks/host/'+(['select','filter','partial'].includes(scenario)?'interactions.js':'workload.js'));
 const entry=quiet?{stdin:{contents:readFileSync(fixture,'utf8').replace(/\bmark\(\d\)/g,'void 0'),resolveDir:dirname(fixture),sourcefile:fixture,loader:'js'}}:{entryPoints:[fixture]};
 const suffix=quiet?'-quiet':'';
 const result=await build({...entry,bundle:true,format:'iife',platform:'browser',target:'es2020',outfile:`${out}/${scenario}-${variant}${suffix}.js`,alias,define:{SCENARIO:JSON.stringify(scenario),'process.env.NODE_ENV':'"production"'},metafile:true});
 const inputs=Object.keys(result.metafile.inputs);
 const runtimes=inputs.filter(x=>x.endsWith('/solid.js')||x.endsWith('reactivity/solid/index.js'));
 if(runtimes.length!==1)throw Error('Expected one reactive runtime: '+runtimes);
 writeFileSync(`${out}/${scenario}-${variant}${suffix}.meta.json`,JSON.stringify(result.metafile,null,2));
}
