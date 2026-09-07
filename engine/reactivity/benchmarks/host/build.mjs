import {execFileSync} from 'node:child_process';
import {mkdirSync,writeFileSync} from 'node:fs';
import {resolve,dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
const root=resolve(dirname(fileURLToPath(import.meta.url)),'../../../..');
const out=resolve(process.env.BENCH_BUILD||'/tmp/pocket-reactivity-host');
const qjs=process.env.QUICKJS_DIR||'/tmp/quickjs-2025-09-13';
const ui=process.env.BENCH_UI_BUILD||'/tmp/pocket-reactivity-ui';
mkdirSync(out,{recursive:true});
const commands=[];
function run(cmd,args,cwd=root){commands.push({cmd,args,cwd});execFileSync(cmd,args,{cwd,stdio:'inherit'});}
run('cargo',['build','--release','--locked','--features','bare-platform,software-only,host-allocator','--target-dir',ui],resolve(root,'engine/ui-cabi'));
run('cmake',['-S','engine/reactivity','-B',out+'/qjs','-DQUICKJS_DIR='+qjs,'-DCMAKE_BUILD_TYPE=Release']);
run('cmake',['--build',out+'/qjs','-j4']);
const inc=['-I'+qjs,'-Iengine/quickjs-c','-Iengine/ui-cabi/include','-Icontracts/generated','-Iengine/reactivity/bindings/quickjs'];
const flags=['-std=c11','-O2','-g','-Wall','-Wextra',...inc];
for(const memory of [1,0]) {
 for(const [src,name] of [['engine/reactivity/core/graph.c','graph'],['engine/reactivity/bindings/quickjs/graph.c','binding']])
  run('cc',[...flags,...(memory?['-include','engine/reactivity/benchmarks/host/alloc.h','-Dmalloc=graph_malloc','-Dcalloc=graph_calloc','-Drealloc=graph_realloc','-Dfree=graph_free']:[]),'-c',src,'-o',out+'/'+name+memory+'.o']);
 for(const note of [false,true])run('cc',[...flags,...(note?['-DBENCH_NOTE']:[]),'-DBENCH_MEMORY='+memory,'-DPOCKET_RUNTIME_HARNESS','-DPOCKET_RUNTIME_STAGE_HOOKS','-DPOCKET_RUNTIME_BENCH_INSTALL','-DPOCKETJS_TARGET_ID="benchmark-linux"','-DPOCKETJS_HOST_ABI=1','engine/reactivity/benchmarks/host/runner.c','engine/quickjs-c/pocket_runtime.c',...(note?['engine/reactivity/benchmarks/host/note-service.c']:[]),out+'/graph'+memory+'.o',out+'/binding'+memory+'.o',out+'/qjs/libexperiment_quickjs.a',ui+'/release/libpocketjs_symbian_core.a','-lm','-lpthread','-ldl','-o',out+(note?'/runner-note':'/runner')+(memory?'-memory':'')]);
}
writeFileSync(out+'/build-commands.json',JSON.stringify(commands,null,2));
writeFileSync(out+'/empty.pak','');
