# Moving tests, benches and fuzz targets into the split crates (§16.5 step 3)

> **Archived.** The move is complete. These instructions record the original
> assignments and checkout layout. See [the current migration status](design.md#165-frontend-migration)
> and [rsemu-dev](https://github.com/rsemu/rsemu-dev) for current development.

Shared brief for the agents doing design §16.5 step 3. Read
`docs/split/design.md` §1.3 (the `tests/`, `benches/`, `fuzz/`, `scripts/`
rows say which crate owns what) and §16.5 first.

## State at the start of the move

- rsemu is split into 44 crates under github.com/rsemu, all published at
  0.2.0 on crates.io. Checkouts sit side by side in
  `/home/magicaltux/projects/rsemu-split/rsemu-*`. The parent's
  `.cargo/config.toml` patches every sibling by path. That config is
  generated, so never commit it into a crate.
- The monolith (`rsemu`, this repo) now holds no family code. It depends on
  the crates and re-exports them at the old paths (`rsemu::dev::stm32`, …).
  Its `tests/`, `benches/`, `fuzz/` and `scripts/` have not moved yet.
- Each family crate has `pub fn register(c: &mut Catalog) -> Result<()>`, and
  its boards' `.machine` files live in its `machines/`.

## Method, per file

1. Decide its owner from §1.3: the board it boots, or the one family whose
   API it uses. A test that needs two families' `register` (for example a
   board whose machine file instantiates devices from `rsemu-dev-periph`) may
   still move if the owning crate can take the other crate as a
   **dev-dependency** at `"0.2"`. Keep it in rsemu only if it needs the whole
   composed catalog, the CLI, `src/wasm.rs`, or more than a couple of
   families. Say why in your report.
2. In the crate, copy the file into `tests/` (or `benches/`, or the crate's own
   `fuzz/` package) and rewrite its paths:
   - `rsemu::dev::stm32::…` → `rsemu_dev_stm32::…`.
   - The catalog becomes `let mut c = Catalog::new(); rsemu_dev_x::register(&mut c)?;`
     plus whatever the composed catalog gave it that the test really needs.
   - Copy its fixtures (`tests/fixtures/<x>`, `machines/tests/*`) along with it.
   - Add the dev-dependencies and `[[test]]`/`[[bench]]` `required-features`
     it needs.
   - Keep the published crate small: check `cargo package --list` and make
     sure `tests/`, `benches/`, `fuzz/` and fixtures are excluded
     (`include = [...]` or `exclude`).
3. Check the moved test **really runs** in the crate: compare the `running N
   tests` count with what it was in rsemu. `running 0 tests` exits 0 and
   proves nothing. Feature-gated tests vanish silently, so run them with the
   features they need.
4. Only then delete the file (and any fixtures nothing else here uses) from
   rsemu, along with its `[[test]]`/`[[bench]]` entries and any dev-dependency
   that only it used.
5. Env-gated tests that need downloaded corpora or real ROMs (`RSEMU_*`
   variables) move the same way, with the same gate. Never commit a ROM,
   firmware image or corpus that isn't already in the repo.

## Two repositories, two branches

- rsemu: you are in an isolated git worktree. Commit there.
- The crate: do **not** edit the shared checkout in `rsemu-split/`. Make a
  worktree of it in your scratchpad on a new branch, for example
  `git -C /home/magicaltux/projects/rsemu-split/rsemu-dev-rp2 worktree add <scratch>/rp2 -b move-tests origin/master`.
  To build it against the patched siblings, put a copy of
  `/home/magicaltux/projects/rsemu-split/.cargo/config.toml` in the worktree's
  **parent** directory, never inside the worktree.
- **Do not push either one.** Commit in small steps. Your report must give
  the worktree path and branch for every repository you touched.

## Rules

- Provenance: rsemu is MIT. Never open QEMU or any GPL/LGPL source. Moving
  existing files is fine.
- Conventional Commits: `test(stm32): …`, `build: …`, `chore: …`. Never add `!`
  or a `BREAKING CHANGE` footer, and never call a change breaking. In the
  crate, moved tests are `test:` commits. A `build:` change to `include` is
  fine; neither type cuts a release.
- No merge commits; rebase. Plain `git commit`; never set `-c user.email`.
- Never name or describe the requesting firmware-emulator peer project in a
  commit, comment or doc.

## Resource budget (the machine is shared)

- Use your own build directory for **every** cargo command:
  `export CARGO_TARGET_DIR=/tmp/claude-1000/s/673127347137/scratchpad/target-<your-tag>`,
  one per repository if you like. Delete it when you finish.
- At most `-j 8` (`CARGO_BUILD_JOBS=8`), one cargo invocation at a time, and
  about 10 GB of RAM. Before any build, if `free -g` shows less than 12 GB
  available, wait and check again.
- Don't leave language servers, browsers or emulators running.

## Gates (quick only)

- In the crate: `cargo fmt --check`;
  `cargo clippy --all-targets --all-features -- -D warnings`; `cargo test`
  with the features the moved tests need (count them); `cargo package --list`.
- In rsemu: `cargo fmt --all --check`;
  `cargo clippy --all-targets -- -D warnings`; `cargo build --no-default-features`.
  Then run the tests that stay in your area to show you broke nothing.

## Report

Keep it short:

- What moved: file count per crate, and the test counts before and after.
- What stayed in rsemu, and why.
- Worktree paths and branches.
- What is left, and anything blocked.
