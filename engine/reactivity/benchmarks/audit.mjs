import { build } from 'esbuild';
import { readFileSync, mkdtempSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
const base = new URL('..', import.meta.url).pathname;
const work = mkdtempSync('/tmp/pocket-reactivity-audit-');
if (!process.argv[2]) throw Error('usage: node benchmarks/audit.mjs /path/to/runner');
let source = readFileSync(`${base}/benchmarks/workloads.js`, 'utf8');
source = source.replace('const before = metrics(), samples = [];', 'const before = metrics(); const batchStart = clockMs();');
source = source.replace('const start = clockMs(); update(i + warmup); samples.push(clockMs() - start);', 'update(i + warmup);');
source = source.replace('const after = metrics();', 'const batchMs = clockMs() - batchStart; const after = metrics();');
source = source.replace('samples.sort((a,b) => a-b);', '');
source = source.replace('medianUs: samples[Math.floor(iterations / 2)] * 1000,', 'batchMs, meanUs: batchMs * 1000 / iterations,');
source = source.replace('p95Us: samples[Math.floor(iterations * 0.95)] * 1000,', '');
const expected = new Map();
try {
for (const scenario of ['fanout','equality','chain','branch','expensive']) {
  for (let repeat=0;repeat<3;repeat++) {
    for (const variant of ['solid','reference','native']) {
      const target = `${base}/` + (variant === 'solid' ? 'node_modules/solid-js/dist/solid.js' : variant === 'native' ? 'bindings/quickjs/index.js' : 'benchmarks/reference.js');
      const outfile = `${work}/${scenario}-${variant}.js`;
      await build({stdin:{contents:source, resolveDir:base}, bundle:true, format:'iife', platform:'neutral', outfile, alias:{reactivity:target}, define:{CASE:JSON.stringify(scenario), VARIANT:JSON.stringify(variant)}});
      const start = performance.now();
      const run = spawnSync(process.argv[2], [outfile], {encoding:'utf8', timeout:120000});
      const wallMs = performance.now()-start;
      if(run.status!==0) throw Error(run.stderr);
      const r=JSON.parse(run.stdout);
      const counts=JSON.stringify([r.computations,r.observations,r.checksum]);
      if(expected.has(scenario) && expected.get(scenario)!==counts) throw Error('mismatch');
      expected.set(scenario,counts);
      console.log(JSON.stringify({runner:process.argv[2],repeat,wallMs,...r}));
    }
  }
}

} finally { rmSync(work, {recursive:true, force:true}); }
