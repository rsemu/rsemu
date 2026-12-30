// The native snapshot checks device layout. The page also knows the
// cartridge and all staged images, so keep their slot key with downloads.
// Only downloaded files need this header. Quick slots already carry the key.
const utf8 = new TextEncoder();
const magic = utf8.encode("RSEMUWEB");
const native = utf8.encode("RSEMUSNP");
const version = 1;
const headerSize = 16;

function startsWith(data, prefix) {
  return prefix.every((b, i) => data[i] === b);
}

/** Return Blob parts, keeping the original snapshot in its own buffer. */
export function stateFile(key, state) {
  if (!key || !startsWith(state, native)) throw new Error("No snapshot to save.");
  const name = utf8.encode(key);
  const header = new Uint8Array(headerSize);
  header.set(magic);
  const view = new DataView(header.buffer);
  view.setUint32(8, version, true);
  view.setUint32(12, name.length, true);
  return new Blob([header, name, state], { type: "application/octet-stream" });
}

/** Validate identity before giving the native loader a view of the state. */
export function readStateFile(key, data) {
  if (!key) throw new Error("Boot the same machine and cartridge before restoring a state.");
  if (startsWith(data, native)) return { state: data, verified: false };
  if (data.length < headerSize || !startsWith(data, magic)) {
    throw new Error("This file is not an rsemu save state.");
  }
  const view = new DataView(data.buffer, data.byteOffset, headerSize);
  if (view.getUint32(8, true) !== version) throw new Error("Unsupported browser save version.");
  const end = headerSize + view.getUint32(12, true);
  const state = data.subarray(end);
  if (end === headerSize || !startsWith(state, native)) {
    throw new Error("The browser save state is incomplete.");
  }
  const expected = utf8.encode(key);
  const found = data.subarray(headerSize, end);
  if (found.length !== expected.length || !startsWith(found, expected)) {
    throw new Error("This state belongs to a different machine, cartridge or staged image.");
  }
  return { state, verified: true };
}
