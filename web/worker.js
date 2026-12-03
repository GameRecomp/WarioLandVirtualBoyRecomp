// SPDX-License-Identifier: MIT
// The converter in a worker: rc-web's WebAssembly module (rc-convert and Cranelift built for the
// browser), called through its plain exports. The handler is set at once and waits for the
// module: a message may arrive before it is loaded.
const ready = WebAssembly.instantiateStreaming(fetch(new URL('rc_web.wasm', import.meta.url)), {});
let x;
const copyIn = (bytes) => {
  const p = x.rcw_alloc(bytes.length);
  new Uint8Array(x.memory.buffer, p, bytes.length).set(bytes);
  return p;
};
const read = (p, n) => new Uint8Array(x.memory.buffer, p, n).slice();

self.onmessage = async (e) => {
  const { id, op, rom, template, pack } = e.data;
  try {
    x ??= (await ready).instance.exports;
    if (op !== 'convert') throw new Error(`unknown operation ${op}`);
    const ok = x.rcw_convert(copyIn(template), template.length, copyIn(rom), rom.length,
      pack.length ? copyIn(pack) : 0, pack.length);
    const data = read(x.rcw_result(), x.rcw_result_len());
    if (ok) {
      const name = new TextDecoder().decode(read(x.rcw_name(), x.rcw_name_len()));
      self.postMessage({ id, ok: true, data, name }, [data.buffer]);
    } else {
      self.postMessage({ id, ok: false, error: new TextDecoder().decode(data) });
    }
  } catch (err) {
    self.postMessage({ id, ok: false, error: String(err) });
  }
};
