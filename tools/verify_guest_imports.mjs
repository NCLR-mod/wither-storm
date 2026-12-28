// Compare against the user's actual original WASM, not an assumed SDK version.
import fs from 'node:fs';
import assert from 'node:assert/strict';
const [baselinePath, candidatePath] = process.argv.slice(2);
assert(baselinePath && candidatePath, 'usage: node verify_guest_imports.mjs original.wasm candidate.wasm');
const read = path => {
  const bytes = fs.readFileSync(path);
  assert(WebAssembly.validate(bytes), 'invalid WASM: ' + path);
  const module = new WebAssembly.Module(bytes);
  return { imports: WebAssembly.Module.imports(module), exports: WebAssembly.Module.exports(module) };
};
const original = read(baselinePath), candidate = read(candidatePath);
const key = x => JSON.stringify([x.module, x.name, x.kind]);
const known = new Set(original.imports.map(key));
const extra = candidate.imports.filter(x => !known.has(key(x)));
assert.equal(extra.length, 0, 'candidate imports absent in original: ' + JSON.stringify(extra));
assert(candidate.imports.some(x => x.module === 'env' && x.name === 'memory' && x.kind === 'memory'));
for (const exp of original.exports.filter(x => x.name.startsWith('horizon_'))) {
  assert(candidate.exports.some(x => x.name === exp.name && x.kind === exp.kind), 'missing exported entry: ' + exp.name);
}
console.log('WebAssembly.validate: PASS (both)');
console.log('Original imports:', original.imports.length, 'candidate imports:', candidate.imports.length, 'new imports:', extra.length);
console.log('Original horizon exports retained; env.memory present: PASS');
console.log('Candidate imports by module:', JSON.stringify(candidate.imports.reduce((s,x)=>(s[x.module]=(s[x.module]||0)+1,s),{})));
console.log('Import names and kinds comparison only; exact host wire layouts and runtime NOT tested.');
