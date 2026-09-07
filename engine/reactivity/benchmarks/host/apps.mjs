import {execFileSync} from 'node:child_process';
import {mkdirSync,readFileSync,writeFileSync} from 'node:fs';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../../../..');
const build=process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host';
mkdirSync(build,{recursive:true});
for(const variant of ['solid','native'])for(const app of ['hero-main','note-main']) {
 const args=['tools/build.ts',app,`--outdir=/tmp/reactivity-app-${variant}/`];
 const log=execFileSync('bun',args,{cwd:root,env:{...process.env,POCKET_BENCH_REACTIVITY:variant},encoding:'utf8'});
 writeFileSync(`${build}/${app}-${variant}-build.log`,log);
 // The compiler resolves application, store and universal imports together.
 const text=readFileSync(`/tmp/reactivity-app-${variant}/${app}.js`,'utf8');
 if(variant==='native' && !text.includes('nativeGraph'))throw Error('Native binding missing');
 if((text.match(/function createSignal\(/g)||[]).length!==1)throw Error('Expected one signal runtime');
}
const tape=JSON.parse(readFileSync(resolve(root,'tests/tapes/hero-main.tape.json')));
writeFileSync(build+'/hero-main.masks',tape.masks.flatMap(([m,n])=>Array(n).fill(m)).join('\n'));
writeFileSync(build+'/note-main.masks',Array.from({length:180},(_,i)=>i%6===0?(i<90?64:16):0).join('\n'));
