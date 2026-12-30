// Run with node test-battery.mjs. No browser or wasm build required.
import assert from "node:assert/strict";
import { BatteryKeeper } from "./src/battery.js";

const id = { key: "first", label: "First", machine: "test" };
function fixture(overrides = {}) {
  const shelf = new Map();
  const keeper = new BatteryKeeper({
    get: (key) => shelf.get(key),
    put: (entry) => shelf.set(entry.key, entry).get(entry.key),
    del: (key) => shelf.delete(key),
    ...overrides,
  });
  const ram = Uint8Array.of(0);
  const emu = {
    running: true,
    nvrams: () => [{ index: 0, len: 1, name: "cart" }],
    nvramRead: () => ram.slice(),
    nvramWrite: (_, bytes) => {
      if (bytes.length !== 1) throw new Error("wrong size");
      ram.set(bytes);
    },
  };
  keeper.attach(emu, id, null);
  return { keeper, emu, ram, shelf };
}

// Unchanged RAM must be retried after an unsuccessful write.
for (const retry of ["poll", "flush"]) {
  let attempts = 0;
  let errors = 0;
  const { keeper, ram, shelf } = fixture({
    put(entry) {
      if (++attempts === 1) throw new Error("temporary");
      shelf.set(entry.key, entry);
    },
  });
  keeper.onError = () => errors++;
  ram[0] = 7;
  await keeper.flush();
  assert.equal(errors, 1);
  assert.equal(keeper.saved.cart[0], 0);
  await keeper[retry]();
  await keeper.flush();
  assert.equal(attempts, 2);
  assert.equal(shelf.get(id.key).rams.cart[0], 7);
}

// Pending writes are coalesced. Changing back to the last confirmed value
// while a different one is queued still has to enqueue that change.
{
  const seen = [];
  const { keeper, ram } = fixture({ put: ({ rams }) => { seen.push(rams.cart[0]); } });
  ram[0] = 3;
  keeper.flush();
  keeper.flush();
  ram[0] = 0;
  await keeper.flush();
  assert.deepEqual(seen, [3, 0]);
}

// A late completion, even for a reboot of the same key, belongs only to
// the earlier run.
{
  let finish;
  const { keeper, emu, ram } = fixture({
    put: () => new Promise((resolve) => { finish = resolve; }),
  });
  let callbacks = 0;
  keeper.onSaved = () => callbacks++;
  ram[0] = 8;
  const writing = keeper.flush();
  await Promise.resolve();
  ram[0] = 4;
  keeper.attach(emu, id, null);
  finish();
  await writing;
  assert.equal(keeper.saved.cart[0], 4);
  assert.equal(callbacks, 0);
}

// Bad sizes, missing banks, mismatched identities and failed reads must
// all keep automatic writes away from the existing record.
for (const record of [
  { ...id, rams: { cart: new Uint8Array(2) } },
  { ...id, rams: {} },
  { ...id, rams: { cart: Uint8Array.of(2), unknown: Uint8Array.of(1) } },
  { ...id, key: "different", rams: { cart: Uint8Array.of(5) } },
  new Error("read failed"),
]) {
  const { keeper, ram, shelf, emu } = fixture({
    get() {
      if (record instanceof Error) throw record;
      return record;
    },
  });
  keeper.attach(emu, id, await keeper.lookup(id.key));
  assert.ok(keeper.protected);
  ram[0] = 5;
  keeper.poll(0);
  await keeper.poll(5000);
  await keeper.flush();
  assert.equal(shelf.size, 0);
  assert.equal(keeper.exportFile()[0], 5);
  await keeper.importFile(Uint8Array.of(9));
  assert.equal(keeper.protected, false);
  assert.equal(shelf.get(id.key).rams.cart[0], 9);
}

// Failed erasure keeps both copies intact. A later erase can succeed.
{
  let reject = true;
  const { keeper, ram, shelf } = fixture({
    del(key) {
      if (reject) throw new Error("delete failed");
      shelf.delete(key);
    },
  });
  ram[0] = 6;
  await keeper.flush();
  await assert.rejects(keeper.erase(), /delete failed/);
  assert.equal(ram[0], 6);
  assert.equal(shelf.get(id.key).rams.cart[0], 6);
  reject = false;
  await keeper.erase();
  await keeper.flush();
  assert.equal(ram[0], 0);
  assert.equal(shelf.size, 0);
}

// Imported bytes only become the new baseline if their write succeeds.
{
  const { keeper, ram } = fixture({ put() { throw new Error("quota"); } });
  await assert.rejects(keeper.importFile(Uint8Array.of(9)), /could not be stored/);
  assert.equal(ram[0], 0);
  assert.equal(keeper.unsaved, false);
}

// An erase in flight must not zero the RAM of a replacement cartridge.
{
  let finish;
  const { keeper, ram, emu } = fixture({
    del: () => new Promise((resolve) => { finish = resolve; }),
  });
  const erasing = keeper.erase();
  await Promise.resolve();
  ram[0] = 2;
  keeper.attach(emu, { ...id, key: "other" }, null);
  finish();
  await erasing;
  assert.equal(ram[0], 2);
}
