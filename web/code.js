// SPDX-License-Identifier: MIT
// The game's code as WebAssembly (rc-emit-wasm, made by the player module from the dump): compiled,
// its functions put into the player module's function table, its block starts given to the
// runtime. It shares the player module's memory; afterwards the game runs on it, not the
// interpreter.
export async function attachCode(wasm, target, bytes) {
  const mod = await WebAssembly.compile(bytes);
  const entries = new Uint8Array(WebAssembly.Module.customSections(mod, 'rc.entries')[0]);
  const view = new DataView(entries.buffer);
  let count = 0;
  for (let i = 0; i < entries.length; i += 8) count = Math.max(count, view.getUint32(i + 4, true) + 1);
  const table = wasm.__indirect_function_table;
  const base = table.length;
  table.grow(count);
  await WebAssembly.instantiate(mod, {
    env: { memory: wasm.memory, table, table_base: new WebAssembly.Global({ value: 'i32' }, base) },
  });
  return target.attach_code(entries, base);
}
