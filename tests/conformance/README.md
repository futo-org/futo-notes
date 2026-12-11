# Note-rule conformance fixtures

The note rules — titles, folder names, tags, previews, image extensions, wikilinks,
the paid license — exist once, in Rust (`futo-notes-model` and the crates it builds
on). Every surface runs that one copy: the desktop page through a small wasm build
(`crates/futo-notes-rules-wasm`, loaded by `src/lib/rules.ts`), the phones through
UniFFI (`crates/futo-notes-ffi`), the store and sync natively. docs/rules.md M6 forbids
a second copy.

The `*.json` files here are hand-reviewed **goldens**: a human decided what each rule
_should_ answer, and the Rust tests assert it. A few rules that really are written
more than once (`server-url.json`, `path-safety.json`, `constants.json`) are pinned
from each language that holds a copy.

## Running

```bash
just test-rust        # the Rust goldens and the crates' own tests
just test-rust-full   # the whole cargo workspace
```

The model test embeds its eight reviewed JSON files, so its executable does not need the original
build checkout. The license loader discovers every `license/*.json` part at runtime in the current
checkout; Cargo runs its tests with the package directory as the working directory. A manually
launched license test binary must use that same package working directory.

`just test-conformance-relocation` builds both real test binaries in an owned copy, runs the model
without its fixture directory, and runs the license after moving the checkout. It then adds a
contradictory named license part without recompiling and requires that vector to fail, proving new
parts are still discovered. It preserves repository fixtures and removes only its own scratch copy;
dependencies must already be fetched because the proof builds offline.

## The corpora

| File                          | Family  | Ops                                                                                                                                                                                                                | TypeScript owner                       | Rust owner                                 |
| ----------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------- | ------------------------------------------ |
| `filename.json`               | title   | `sanitizeTitle`, `validateTitle`, `isValidTitle`, `isWindowsReservedName`, `validateFolderName`, `isValidFolderName`, `hasCaseInsensitiveSiblingCollision`, `validateFolderPath`, `isValidFolderPath`, `pathDepth` | **none** (`$lib/rules` runs the Rust)  | `futo-notes-model/src/{title,filename}.rs` |
| `tags.json`                   | tags    | `tagRegexMatches`, `isValidTagName`, `normalizeTagName`, `extractTags`, `extractHeaderTagBlock`                                                                                                                    | **none** (`$lib/rules` runs the Rust)  | `futo-notes-tags/src/lib.rs`               |
| `image.json`                  | image   | `isImageFilename`, `imageExtensions`                                                                                                                                                                               | **none** (`$lib/rules` runs the Rust)  | `futo-notes-image/src/lib.rs`              |
| `preview.json`                | preview | `makePreview`                                                                                                                                                                                                      | **none** (`$lib/rules` runs the Rust)  | `futo-notes-model/src/note.rs`             |
| `wikilinks-*.json`            | —       | `resolveWikilink`, `shortestUniqueSuffix`, `rewriteWikilinks`                                                                                                                                                      | **none — see below**                   | `futo-notes-wikilinks/src/lib.rs`          |
| `server-url.json`             | —       | `validateServerUrl`                                                                                                                                                                                                | `src/features/sync/syncServiceE2ee.ts` | **none — see below**                       |
| `path-safety.json`            | —       | note-id acceptance                                                                                                                                                                                                 | `src/lib/platform/pathSafety.ts`       | `futo-notes-core/src/files/paths.rs`       |
| `license.json`                | —       | the paid client license: key grammar, input shapes, deep link, v2 activation verification, entry                                                                                                                   | **none — see below**                   | `futo-notes-license`                       |
| `constants.json`              | —       | shared scalars                                                                                                                                                                                                     | several                                | several                                    |
| `vault-image-references.json` | —       | which vault file a note's image loads (`vault_image_path`)                                                                                                                                                         | **none** (Tauri commands)              | `futo-notes-image/src/lib.rs`              |

One corpus is split across several files to stay under the repo's per-file size
limit: `wikilinks-{resolve,suffix,rewrite}.json` hold one op group each. Every loader
reads all of a corpus's parts.

`op` names are the language-neutral verbs the fixtures are written in. Renaming one
means touching the fixtures and the Rust dispatcher
(`crates/futo-notes-model/tests/support/rule_ops.rs`) in the same commit.

Who asserts what:

- Rust goldens → `crates/futo-notes-model/tests/conformance.rs`
  (`crates/futo-notes-core/tests/path_safety_conformance.rs` for path safety,
  `crates/futo-notes-license/tests/conformance.rs` for the license).
- TypeScript goldens → `src/lib/platform/pathSafety.test.ts`, `src/lib/constantsConformance.test.ts`,
  `src/features/sync/syncServiceE2ee.test.ts`.
- Image references → `crates/futo-notes-image/src/lib.rs` (the rule),
  `apps/tauri/src-tauri/src/image_commands.rs` (desktop's whole path),
  `crates/futo-notes-ffi/tests/note_contract.rs` (the mobile entry),
  `apps/ios/Tests/Editor/TextFirst/VaultImageReferenceConformanceTests.swift`,
  `apps/android/app/src/androidTest/java/com/futo/notes/textfirst/VaultImageReferenceConformanceTest.kt`.
- Swift/Kotlin goldens → `apps/ios/Tests/Sync/ServerUrlConformanceTests.swift`,
  `apps/android/app/src/test/java/com/futo/notes/SyncManagerDefaultsTest.kt`.

## Fixtures with a different owner

- **`server-url.json`.** `validateServerUrl` has no Rust implementation at all: it is
  hand-written three times, in TypeScript, Swift, and Kotlin (see the
  `validate-server-url` entry in `scripts/drift-registry.json`), and each shell
  asserts this fixture from its own unit test. For this rule the fixture _is_ the
  lock. Growing it means also bumping the hard-coded case count in
  `SyncManagerDefaultsTest.kt` and re-running both native suites.
- **`license.json`.** The license rules exist once, in `futo-notes-license`: nothing about
  parsing, RSA verification, expiry, or the deep link is per-keystroke work, so docs/rules.md M6
  forbids a TypeScript, Swift, or Kotlin copy. The shells reach the rules through Tauri and UniFFI. The fixture carries a
  test-only RSA key pair, so the v2 FUTOpay activation contract is provable before lib-polar ships
  it; `scripts/gen-license-fixture.mjs` derives the signatures (and only the signatures) that a
  reviewer cannot author by hand. It is split to stay readable: `license.json` plus the
  parts in `license/` (`keys`, `enterKey`, and `evaluate` in three slices), merged by key —
  arrays under the same key concatenate in filename order. Locked by
  `crates/futo-notes-license/tests/conformance.rs`.

- **`wikilinks-*.json`.** The wikilink rules exist once, in `futo-notes-wikilinks`. Every
  platform reaches them through Rust — the editor engine (WASM on desktop, UniFFI on the phones)
  and the store's rename relinking. Locked by `crates/futo-notes-model/tests/conformance.rs`.

- **`path-safety.json`.** `safe_note_path` takes a vault root and returns a resolved
  path, so it lives in `futo-notes-core`, not the pure model. Locked by the fixture
  plus the TS and Rust tests listed above.

## Adding to this

**A new case for an existing rule.** Add it to the golden JSON by hand, with its
reviewed `expected`, and make sure `just test-rust` passes.

**A new op.** Two places, one commit: the case in the fixture and a `match` arm in
`crates/futo-notes-model/tests/support/rule_ops.rs`.

**A rule change (M7).** Change the Rust rule, update the reviewed goldens, run
`just test-rust`, and record the behavior change in `docs/spec/`. If the page calls
the rule, it reaches it through `crates/futo-notes-rules-wasm`; if the phones do,
through `crates/futo-notes-ffi`. Their title fields read the forbidden characters and
the length cap from Rust at startup, so nothing on the native side is regenerated.
