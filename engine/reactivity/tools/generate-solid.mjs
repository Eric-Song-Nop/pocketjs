// Regenerate the attributed adapter from the pinned npm production bundle.
import { readFileSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
const root = new URL('../', import.meta.url);
const read = name => readFileSync(new URL(name, root), 'utf8');
if (JSON.parse(read('node_modules/solid-js/package.json')).version !== '1.9.13') throw Error('Solid version mismatch');
let source = read('node_modules/solid-js/dist/solid.js');
const hash = createHash('sha256').update(source).digest('hex');
// Deliberate anchors: fail on source drift instead of applying a guessed patch.
function block(start, replacement) {
  const index = source.indexOf(start);
  if (index < 0 || source.indexOf(start, index + 1) >= 0) throw Error(`Nonunique patch anchor: ${start}`);
  const begin = source.indexOf('{', index);
  let depth = 1, end = begin + 1;
  while (depth && end < source.length) {
    if (source[end] === '{') depth++;
    if (source[end] === '}') depth--;
    end++;
  }
  if (depth) throw Error('Unterminated patch block');
  source = source.slice(0, index) + replacement + source.slice(end);
}
block('  if (Listener) {', '  if (Listener) graph.track(this, Listener);');
block('    if (node.observers && node.observers.length) {', `    if (graph.hasObservers(node)) {
      runUpdates(() => {
        graph.notify(node, !!(Transition && Transition.running), Updates, Effects, Transition && Transition.disposed);
        if (Updates.length > 10e5) { Updates = []; throw new Error(); }
      }, false);
    }`);
block('function lookUpstream(node, ignore) {', `function lookUpstream(node, ignore) {
  graph.upstream(node, ignore, !!(Transition && Transition.running), ExecCount, runTop);
}`);
block('function markDownstream(node) {', '');
block('  if (node.sources) {', '  graph.detach(node);');
const header = `// Generated from Solid 1.9.13 production client runtime.\n// Copyright (c) 2016-2025 Ryan Carniato. MIT: see LICENSE.solid.\n// Upstream SHA-256: ${hash}\n// Only dependency tracking, invalidation, traversal and detachment are replaced.\nconst graph = globalThis.nativeGraph;\nif (!graph) throw new Error('Native QuickJS graph binding is required');\n`;
const result = header + source;
const output = new URL('solid/index.js', root);
if (process.argv.includes('--check')) {
  if (readFileSync(output, 'utf8') !== result) throw Error('Native Solid adapter needs regeneration');
} else {
  writeFileSync(output, result);
  writeFileSync(new URL('solid/LICENSE.solid', root), read('node_modules/solid-js/LICENSE'));
}

const storeSource=read('node_modules/solid-js/store/dist/store.js');
const store="// Solid 1.9.13, Copyright (c) 2016-2025 Ryan Carniato. MIT: LICENSE.solid.\n"+storeSource.replace("from 'solid-js'", "from './index.js'");
const storePath=new URL('solid/store.js',root);
if(process.argv.includes('--check')) { if(readFileSync(storePath,'utf8')!==store)throw Error('Store adapter drift'); }
else writeFileSync(storePath,store);
