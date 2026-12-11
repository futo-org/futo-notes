// Real WASM JSON must match packages/editor/src/wasmPayloads.d.ts exactly (no unknown keys,
// no missing required keys, literal unions respected). The file is generated from the Rust
// types, so this checks that Specta's reading of the serde attributes matches what serde writes.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { Buffer } from 'node:buffer';
import { pathToFileURL, fileURLToPath } from 'node:url';
import process from 'node:process';
import console from 'node:console';
import ts from 'typescript';
const { WasmSession, toolbar_manifest } = await import(pathToFileURL(process.argv[2]).href);

const dts = fileURLToPath(
  new URL('../../../packages/editor/src/wasmPayloads.d.ts', import.meta.url),
);
const file = ts.createSourceFile(dts, readFileSync(dts, 'utf8'), ts.ScriptTarget.Latest, true);
const decls = new Map();
for (const node of file.statements) {
  if (ts.isInterfaceDeclaration(node) || ts.isTypeAliasDeclaration(node)) {
    decls.set(node.name.text, node);
  }
}

function fits(node, value, path) {
  const fail = (why) => {
    throw new Error(`${path}: ${why} (${JSON.stringify(value)?.slice(0, 120)})`);
  };
  if (ts.isParenthesizedTypeNode(node)) return fits(node.type, value, path);
  if (ts.isUnionTypeNode(node)) {
    const errors = [];
    for (const member of node.types) {
      try {
        return fits(member, value, path);
      } catch (error) {
        errors.push(error.message);
      }
    }
    return fail(`no union member matched:\n  ${errors.join('\n  ')}`);
  }
  if (ts.isLiteralTypeNode(node)) {
    if (node.literal.kind === ts.SyntaxKind.NullKeyword) return value === null || fail('not null');
    return value === node.literal.text || fail(`not ${node.literal.text}`);
  }
  if (node.kind === ts.SyntaxKind.NumberKeyword) {
    return (Number.isSafeInteger(value) && value >= 0) || fail('not a count');
  }
  if (node.kind === ts.SyntaxKind.StringKeyword) return typeof value === 'string' || fail('string');
  if (node.kind === ts.SyntaxKind.BooleanKeyword) return typeof value === 'boolean' || fail('bool');
  if (ts.isArrayTypeNode(node)) {
    if (!Array.isArray(value)) fail('not an array');
    value.forEach((item, i) => fits(node.elementType, item, `${path}[${i}]`));
    return true;
  }
  if (ts.isTupleTypeNode(node)) {
    if (!Array.isArray(value) || value.length !== node.elements.length) fail('tuple length');
    node.elements.forEach((element, i) => fits(element, value[i], `${path}[${i}]`));
    return true;
  }
  if (ts.isTypeReferenceNode(node)) {
    const decl = decls.get(node.typeName.text);
    if (!decl) fail(`undeclared ${node.typeName.text}`);
    return ts.isTypeAliasDeclaration(decl)
      ? fits(decl.type, value, path)
      : members(decl.members, value, path);
  }
  if (ts.isTypeLiteralNode(node)) return members(node.members, value, path);
  return fail(`unsupported type node ${ts.SyntaxKind[node.kind]}`);

  function members(list, object, where) {
    if (object === null || typeof object !== 'object' || Array.isArray(object))
      fail('not an object');
    const known = new Set();
    for (const member of list) {
      const name = member.name.text;
      known.add(name);
      if (!(name in object)) {
        if (!member.questionToken) throw new Error(`${where}: missing ${name}`);
        continue;
      }
      fits(member.type, object[name], `${where}.${name}`);
    }
    for (const key of Object.keys(object)) {
      if (!known.has(key)) throw new Error(`${where}: undeclared field ${key}`);
    }
    return true;
  }
}
const covered = new Set();
const reference = (type) =>
  ts.createSourceFile('x.ts', `let x: ${type};`, ts.ScriptTarget.Latest, true).statements[0]
    .declarationList.declarations[0].type;
const shape = (type, json) => {
  covered.add(type.replace(/\W.*/, ''));
  const value = typeof json === 'string' ? JSON.parse(json) : json;
  fits(reference(type), value, type);
  return value;
};

const source =
  '---\ntitle: x\n---\n# Head\n\n**bé** [l](http://x.test "t") [[Road]] ![alt](img.png)\n\n- [ ] task\n1. num\n\n| a | b |\n| --- | --- |\n| c | d |\n\n```rust hl:1\ncode\n```\n---\n';
const session = new WasmSession(1n, source, 0n);
session.update_note_ids('["Road"]');
const length = session.display_len();
const slice = shape('ProjectionSlice', session.project(0n, 0, length));
assert.ok(slice.blocks.some((b) => b.metadata && b.code === null));
assert.ok(slice.blocks.some((b) => b.list && b.code === null) && slice.atoms.length > 0);
assert.ok(slice.links.length && slice.wikilinks.some((w) => w.note_id === 'Road'));
assert.ok(slice.atoms.some((a) => a.image) && slice.code_blocks.some((b) => b.language === 'rust'));
assert.ok(slice.blocks.some((b) => b.code?.line_number === 1 && b.code.mark === 'Highlight'));
assert.deepEqual(
  slice.tables.map((t) => [t.columns, t.alignments]),
  [[2, ['None', 'None']]],
);
assert.ok(slice.blocks.some((b) => b.table?.role === 'Row' && b.table.row === 1));
assert.equal(slice.atoms.filter((a) => a.kind === 'ListMarker').length, 2);
assert.ok(
  slice.atoms.every(
    (a) =>
      a.kind !== 'ListMarker' ||
      Buffer.from(slice.text).subarray(a.range.start, a.range.end).toString() === '\ufffc',
  ),
);
shape('NoteIdChange', session.update_note_ids('["Road","Other"]'));
shape('NoteIdChange', session.update_note_ids('[]'));
const rust = slice.code_blocks.find((b) => b.language === 'rust');
const selectedBlock = JSON.parse(session.select_code_block(0n, rust.range.start));
assert.deepEqual(selectedBlock.selected_block, rust.range);
shape('SelectionChange', JSON.stringify(selectedBlock));
assert.deepEqual(shape('DisplayRange | null', session.selected_block()), rust.range);
shape('SelectionChange', session.select_with_affinity(0n, 3, 3, '"Forward"'));
shape(
  'LinkDescription | null',
  session.inspect_link(0n, slice.links[0].range.start, slice.links[0].range.end),
);
shape(
  'string | null',
  session.link_label(0n, slice.links[0].range.start, slice.links[0].range.end),
);
shape('PortableStatus', session.status());
shape('Composition | null', session.composition());
shape('DisplayUtf16Range', session.display_to_utf16(0n, 0, 1));
shape('DisplayRange', session.utf16_to_display(0n, 0, 1));
shape('string[]', session.tags());
shape('string[]', session.header_tags());
const report = shape('FindReport', session.find_set_query(0n, 'b'));
assert.ok(report.total > 0);
shape('FindReport', session.find_step(0n, true));
shape('FindScanRequest | null', session.find_scan_request());
const scan = shape('FindScanResult', WasmSession.find_scan(session.find_scan_request()));
shape('FindReport | null', session.find_apply_scan(JSON.stringify(scan)));
shape('DisplayRange[]', session.find_matches(0n, 0, length));
shape('FindReport', session.find_close());
const at = Buffer.byteLength(slice.text.slice(0, slice.text.indexOf('c')));
const table = shape('TableDescription | null', session.inspect_table(0n, at, at));
assert.ok(table, 'table expected at the cell');
const cell = table.rows[0][0].content;
session.select_with_affinity(0n, cell.end, cell.end, '"Forward"');
assert.ok(shape('TableDescription', session.inspect_table(0n, cell.end, cell.end)).focus);
shape('PortableTableStep | null', session.table_key(0n, 'Tab'));
shape('PortableTableStep | null', session.enter_table_cell_utf16(0n, slice.text.indexOf('c'), 0));
shape('string', JSON.stringify(session.copy_markdown(0n, 0, 4)));
shape('[string, Applied | null]', session.cut_markdown(0n, 0, 0));

const words = new WasmSession(4n, 'one **two** three', 0n);
assert.equal(words.display_len(), 13);
shape('DisplayRange', words.word_at(0n, 5));
assert.equal(words.word_stop(0n, 0, true), 3);
shape('DisplayRange', words.selection());
shape('Applied[]', words.move_markdown(0n, 4, 7, 13));
assert.equal(words.draft_text(), 'one  three**two**');
assert.equal(typeof session.image_claim(), 'bigint');

// The desktop toolbar's Heading and Quote buttons come from this export alone.
assert.equal(typeof toolbar_manifest, 'function', 'the engine exports toolbar_manifest');
const manifest = shape('ToolbarManifest', toolbar_manifest());
assert.ok(manifest.groups.flat().some((item) => item.id === 'heading-1'));
const toolbar = new WasmSession(10n, '## a\n> b\n\n| x |\n| --- |', 0n);
toolbar.select_with_affinity(0n, 0, 1, '"Forward"');
assert.equal(shape('ToolbarState', toolbar.toolbar_state()).heading, 2);
toolbar.select_with_affinity(0n, 0, 3, '"Forward"');
assert.equal(shape('ToolbarState', toolbar.toolbar_state()).heading, null);
const cells = new WasmSession(11n, '| x |\n| --- |', 0n);
cells.select_with_affinity(0n, 0, 1, '"Forward"');
const tableToolbar = shape('ToolbarState', cells.toolbar_state());
assert.equal(tableToolbar.heading_allowed, false);
assert.equal(tableToolbar.quote_allowed, false);
assert.equal(tableToolbar.heading, null);
assert.deepEqual(tableToolbar.allowed, []);

const completion = new WasmSession(2n, '[[Ro', 0n);
completion.update_note_ids('["Road"]');
completion.select_with_affinity(0n, 4, 4, '"Forward"');
const open = shape('WikilinkCompletion | null', completion.wikilink_completion(0n));
assert.equal(open.candidates[0].note_id, 'Road');
shape(
  'Applied',
  completion.accept_wikilink_completion(0n, open.range.start, open.range.end, open.query, 'Road'),
);

// Requests, acknowledgements (with and without typed errors), snapshots and views.
const edit = new WasmSession(3n, 'abc', 0n);
const { request } = shape('Applied', edit.replace(0n, 1, 1, 'x'));
const ack = {
  token: 3,
  sequence: request.sequence,
  accepted: 1,
  paused: false,
  error: null,
};
shape('HostAck', ack);
assert.deepEqual(shape('HostRequest[]', edit.acknowledge(JSON.stringify(ack))), []);
const second = shape('Applied', edit.replace(1n, 1, 1, 'y'));
assert.ok(second.change);
const failed = {
  ...ack,
  sequence: 2,
  paused: true,
  error: { kind: 'Rejected', message: 'disk full' },
};
shape('HostAck', failed);
shape('HostAck', { ...ack, relink: { revision: 1, source: 'abc' } });
assert.deepEqual(shape('HostRequest[]', edit.acknowledge(JSON.stringify(failed))), []);
shape('PortableStatus', edit.status());
assert.equal(JSON.parse(edit.status()).paused, true);
const resume = shape('HostRequest', edit.resume());
// The reply to a resume re-sends what the worker lacks, renumbered after it.
const resent = shape(
  'HostRequest[]',
  edit.acknowledge(JSON.stringify({ ...ack, sequence: resume.sequence })),
);
assert.equal(resent.length, 1);
assert.equal(resent[0].sequence, resume.sequence + 1);
assert.equal(JSON.parse(edit.status()).paused, false);
const snapshot = { token: 4, source: 'abc', revision: 0, paused: false };
shape('HostSnapshot', snapshot);
WasmSession.restore(JSON.stringify(snapshot)).free();
const block = new WasmSession(5n, 'abc', 0n);
shape('Applied | null', block.block_command_utf16(0n, 0, 0, '{"Heading":2}'));
const toggled = new WasmSession(9n, '## abc', 0n);
const toggleHeading = '{"ToggleHeading":2}';
shape('BlockCommand', toggleHeading);
shape('Applied | null', toggled.block_command_utf16(0n, 0, 0, toggleHeading));
assert.equal(toggled.draft_text(), 'abc');
// A `/` menu's pick: the typed query removed and a table written, one request and one Undo step.
const picked = new WasmSession(12n, 'a\n/ta', 0n);
const tableCommand = '{"Table":{"rows":2,"columns":2}}';
shape('BlockCommand', tableCommand);
shape('Applied | null', picked.block_command_removing_utf16(0n, 2, 5, tableCommand));
assert.equal(picked.draft_text(), 'a\n|  |  |\n| --- | --- |\n|  |  |');
picked.undo(1n);
assert.equal(picked.draft_text(), 'a\n/ta');
shape('HostRequest', new WasmSession(6n, 'abc', 0n).resume());
const fenced = new WasmSession(8n, '```rust hl:1\ncode\n```', 0n);
const header = shape('CodeBlockHeader', { at: 0, language: 'go', name: 'main.go' });
const headed = shape('Applied | null', fenced.set_code_block_header(0n, JSON.stringify(header)));
assert.equal(fenced.draft_text(), '```go name:main.go hl:1\ncode\n```');
assert.equal(headed.change.writes_language, false);
assert.equal(fenced.set_code_block_header(1n, JSON.stringify(header)), 'null');
const spaced = JSON.stringify({ ...header, language: 'a b' });
assert.throws(() => fenced.set_code_block_header(1n, spaced), /InvalidText/);
assert.equal(fenced.writes_language(), false);
shape('SelectionChange', fenced.place_selection(1n, 0, 0, '"Forward"'));
const compose = new WasmSession(7n, 'abc', 0n);
shape('Composition', compose.compose_utf16(0n, 1, 1, Uint16Array.of(0x65e5)));
shape('Composition | null', compose.composition());
const paired = new WasmSession(9n, 'a ``', 0n);
const pairedKey = JSON.stringify(shape('ParagraphKey', JSON.stringify('PairedBackspace')));
shape('Applied', paired.paragraph_key_utf16(0n, 3, 3, pairedKey));
assert.equal(paired.draft_text(), 'a ');
shape('Applied', paired.paragraph_key_utf16(1n, 2, 2, pairedKey));
assert.equal(paired.draft_text(), 'a');
paired.free();
session.free();

console.log('Compiled WASM payload shapes match packages/editor/src/wasmPayloads.d.ts.');
