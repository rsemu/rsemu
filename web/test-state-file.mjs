import assert from "node:assert/strict";
import { readStateFile, stateFile } from "./src/state-file.js";

const key = "machine|builtin:テスト|floppy=one";
const raw = new TextEncoder().encode("RSEMUSNP\x01\x00\x00\x00");
const file = new Uint8Array(await stateFile(key, raw).arrayBuffer());
const offset = new Uint8Array(file.length + 1);
offset.set(file, 1);
assert.deepEqual(readStateFile(key, offset.subarray(1)), { state: raw, verified: true });
assert.deepEqual(readStateFile(key, raw), { state: raw, verified: false });
for (const other of [key.slice(0, -1), key + "2", key.replace("one", "two")]) {
  assert.throws(() => readStateFile(other, file), /different machine/);
}
for (const n of [0, 7, 9, 15, 16, file.length - raw.length]) {
  assert.throws(() => readStateFile(key, file.subarray(0, n)));
}
assert.throws(() => readStateFile(null, file));
const future = file.slice();
future[8]++;
assert.throws(() => readStateFile(key, future), /version/);
const badLength = file.slice();
badLength.fill(255, 12, 16);
assert.throws(() => readStateFile(key, badLength), /incomplete/);
