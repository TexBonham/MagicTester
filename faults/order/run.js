const fs=require('fs');const m=new WebAssembly.Module(fs.readFileSync(process.argv[2]));
const x=new WebAssembly.Instance(m,{}).exports;console.log('usize bits',x.width());
for(const f of ['own','fx']){const p=x[f]();console.log(f,Array.from(new Uint32Array(x.memory.buffer,p,40)).join(', '));}
