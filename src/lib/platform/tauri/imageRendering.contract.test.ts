// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const RED_PNG = new Uint8Array([
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
  0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
  0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00,
  0x00, 0x00, 0x03, 0x00, 0x01, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
  0x44, 0xae, 0x42, 0x60, 0x82,
]);

const ROOT = '/home/user/Documents/futo-notes';
const disk = new Map<string, Uint8Array>();
/** Rust's answer for an image (`image_commands::VaultImage`): the file it names. A literal
 *  `{ path }` names `ROOT/path` unless placed otherwise. */
const imageFiles = new Map<string, string>();
type VaultImage = { reference: string } | { path: string };

function rustFileFor(image: VaultImage): string {
  const placed = imageFiles.get(JSON.stringify(image));
  if (placed) return placed;
  if ('path' in image && disk.has(`${ROOT}/${image.path}`)) return `${ROOT}/${image.path}`;
  throw 'not a vault image';
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(
    async (
      cmd: string,
      body?: ArrayBuffer | { image: VaultImage },
      options?: { headers: Record<string, string> },
    ) => {
      if (cmd === 'resolve_default_notes_root') return ROOT;
      if (cmd === 'resolve_notes_root') return ROOT;
      if (cmd === 'notes_dir_override_load') return null;
      if (cmd === 'fs_image_path') return rustFileFor((body as { image: VaultImage }).image);
      if (cmd === 'fs_read_image') {
        const bytes = disk.get(rustFileFor((body as { image: VaultImage }).image))!;
        return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
      }
      if (cmd === 'fs_save_image') {
        const filename = `image-1.${options!.headers['image-extension']}`;
        disk.set(`${ROOT}/${filename}`, new Uint8Array(body as ArrayBuffer));
        return filename;
      }
      return null;
    },
  ),
  convertFileSrc: vi.fn((p: string) => `asset://localhost/${encodeURI(p)}`),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

vi.mock('@tauri-apps/api/path', () => ({
  documentDir: vi.fn(() => Promise.resolve('/home/user/Documents')),
  appDataDir: vi.fn(() => Promise.resolve('/home/user/.local/share/com.futo.notes')),
  join: vi.fn((...parts: string[]) => Promise.resolve(parts.join('/'))),
  isAbsolute: vi.fn((p: string) => Promise.resolve(p.startsWith('/'))),
}));

vi.mock('@tauri-apps/plugin-fs', () => ({
  readTextFile: vi.fn(() =>
    Promise.reject(
      'failed to open file at path: /missing with error: No such file or directory (os error 2)',
    ),
  ),
  writeTextFile: vi.fn(() => Promise.resolve()),
  readFile: vi.fn(async (path: string) => {
    const bytes = disk.get(path);
    if (!bytes) throw new Error(`not found: ${path}`);
    return bytes;
  }),
  readDir: vi.fn(() => Promise.resolve([])),
  remove: vi.fn(() => Promise.resolve()),
  mkdir: vi.fn(() => Promise.resolve()),
  rename: vi.fn(() => Promise.resolve()),
  exists: vi.fn(() => Promise.resolve(true)),
  stat: vi.fn(() => Promise.resolve({ mtime: new Date() })),
}));

vi.mock('@tauri-apps/api/app', () => ({
  getVersion: vi.fn(() => Promise.resolve('0.0.0-test')),
}));

const SRC_TAURI = resolve(
  dirname(fileURLToPath(import.meta.url)),
  '../../../../apps/tauri/src-tauri',
);

/** Whether the CSP a desktop config ships lets an `<img>` load `url`. Dev builds load the page
 *  from Vite, outside Tauri's CSP, so a URL the CSP refuses still renders in `just tauri-dev`
 *  and fails only in a packaged build (GH #65). */
function cspAdmitsImage(configFile: string, url: string): boolean {
  const csp: string = JSON.parse(readFileSync(resolve(SRC_TAURI, configFile), 'utf8')).app.security
    .csp;
  const directive = csp
    .split(';')
    .map((part) => part.trim().split(/\s+/))
    .find(([name]) => name === 'img-src');
  const scheme = `${url.slice(0, url.indexOf(':'))}:`;
  return !!directive?.slice(1).includes(scheme);
}

const blobBytes = new Map<string, Uint8Array>();
/** The files whose asset URL this webview can decode; the rest it cannot (outside the asset
 *  protocol's scope, or a webview that paints it blank). */
const assetServable = new Set<string>();
const assetUrlOf = (path: string) => `asset://localhost/${encodeURI(path)}`;

class FakeImage {
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  naturalWidth = 0;
  private _src = '';
  set src(value: string) {
    this._src = value;
    queueMicrotask(() => {
      const servable = value.startsWith('asset://')
        ? [...assetServable].some((path) => assetUrlOf(path) === value)
        : true;
      if (servable) {
        this.naturalWidth = 1;
        this.onload?.();
      } else {
        this.onerror?.();
      }
    });
  }
  get src(): string {
    return this._src;
  }
}

async function bytesRenderedFrom(url: string): Promise<Uint8Array | null> {
  if (url.startsWith('blob:')) return blobBytes.get(url) ?? null;
  const served = [...assetServable].find((path) => assetUrlOf(path) === url);
  return served ? (disk.get(served) ?? null) : null;
}

/** The bytes each Blob was made from. */
const made = new WeakMap<Blob, Uint8Array>();

/** The page as it is in the app: blobs keep what they were made from, images decode. */
function stubPage(): void {
  let n = 0;
  vi.stubGlobal('URL', {
    ...URL,
    createObjectURL: vi.fn((blob: Blob) => {
      const url = `blob:nodedata:${n++}`;
      blobBytes.set(url, made.get(blob)!);
      return url;
    }),
    revokeObjectURL: vi.fn(),
  });
  const RealBlob = Blob;
  vi.stubGlobal(
    'Blob',
    class extends RealBlob {
      constructor(parts: BlobPart[], options?: BlobPropertyBag) {
        super(parts, options);
        made.set(this, parts[0] as Uint8Array);
      }
    },
  );
  vi.stubGlobal('Image', FakeImage);
}
beforeEach(() => {
  disk.clear();
  imageFiles.clear();
  blobBytes.clear();
  assetServable.clear();
  vi.unstubAllGlobals();
  vi.resetModules();
  vi.clearAllMocks();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

async function saveAndResolve(): Promise<{ url: string; assetUrl: string }> {
  const { tauriFS } = await import('../tauri');

  const filename = await tauriFS.saveImageBytes!(RED_PNG.buffer.slice(0) as ArrayBuffer, 'png');
  const path = `${ROOT}/${filename}`;
  expect(disk.get(path)).toEqual(RED_PNG);

  stubPage();
  const url = await tauriFS.getImageUrl(filename);
  return { url, assetUrl: assetUrlOf(path) };
}

describe('pasted image renders its real pixels (not pure white)', () => {
  it('(A) asset URL undecodable (macOS white-box): falls back to a URL that delivers the saved bytes', async () => {
    const { url } = await saveAndResolve();

    expect(url.startsWith('asset://')).toBe(false);

    const rendered = await bytesRenderedFrom(url);
    expect(rendered).not.toBeNull();
    expect(rendered).toEqual(RED_PNG);
  });

  /* The fallback is also what every vault outside the asset protocol's scope gets — a Windows
   * network share (`\\server\share\notes`), a Linux vault outside $HOME or under a dot folder —
   * so a CSP that refuses its URL leaves those vaults with no images at all (GH #65). */
  it.each(['tauri.conf.json', 'tauri.dev.conf.json'])(
    '(A) the fallback URL is one the %s CSP lets an <img> load',
    async (configFile) => {
      const { url } = await saveAndResolve();

      expect(cspAdmitsImage(configFile, url)).toBe(true);
    },
  );

  it('(B) asset URL decodable (happy path): keeps the zero-copy asset protocol', async () => {
    assetServable.add(`${ROOT}/image-1.png`);

    const { url, assetUrl } = await saveAndResolve();

    expect(url).toBe(assetUrl);

    const rendered = await bytesRenderedFrom(url);
    expect(rendered).toEqual(RED_PNG);
  });
});

/* A note keeps an image reference as it was written, often by another app: `my%20photo.png`
 * (a URL-encoded space), `./img.png`. Which file that names is Rust's rule
 * (`futo_notes_image::vault_image_path`, as on iOS and Android), answered by `fs_image_path`
 * with the platform's own separators; a file's own name on disk is taken literally (GH #65). */
describe('a vault image loads the file Rust says it names', () => {
  const SPACED = new Uint8Array([1, 2, 3]);
  const PERCENT = new Uint8Array([4, 5, 6]);

  function place(image: VaultImage, file: string, bytes: Uint8Array): void {
    imageFiles.set(JSON.stringify(image), file);
    disk.set(file, bytes);
  }

  /* The Images view lists files by their names on disk; a note references them in Markdown.
   * With both `my photo.png` and `my%20photo.png` in the vault, each row shows its own file. */
  it('a reference and a file name each load their own file', async () => {
    const { invoke } = await import('@tauri-apps/api/core');
    const { tauriFS } = await import('../tauri');
    place({ reference: 'my%20photo.png' }, `${ROOT}/my photo.png`, SPACED);
    place({ path: 'my%20photo.png' }, `${ROOT}/my%20photo.png`, PERCENT);
    place({ path: 'my photo.png' }, `${ROOT}/my photo.png`, SPACED);
    stubPage();

    const referenced = await tauriFS.getImageReferenceUrl('my%20photo.png');
    const listed = await tauriFS.getImageUrl('my%20photo.png');
    const listedSpaced = await tauriFS.getImageUrl('my photo.png');

    expect(await bytesRenderedFrom(referenced)).toEqual(SPACED);
    expect(await bytesRenderedFrom(listed)).toEqual(PERCENT);
    expect(await bytesRenderedFrom(listedSpaced)).toEqual(SPACED);
    expect(invoke).toHaveBeenCalledWith('fs_read_image', {
      image: { reference: 'my%20photo.png' },
    });
    expect(invoke).toHaveBeenCalledWith('fs_read_image', { image: { path: 'my%20photo.png' } });
  });

  it.each([
    String.raw`\\server\share\notes\sub\img.png`,
    String.raw`\\?\UNC\server\share\notes\img.png`,
  ])('a vault on a network share loads %s as Rust spelled it', async (file) => {
    const { convertFileSrc, invoke } = await import('@tauri-apps/api/core');
    const { readFile } = await import('@tauri-apps/plugin-fs');
    const { tauriFS } = await import('../tauri');
    place({ reference: 'img.png' }, file, RED_PNG);
    stubPage();

    const url = await tauriFS.getImageReferenceUrl('img.png');

    expect(convertFileSrc).toHaveBeenLastCalledWith(file);
    // Outside the asset protocol's scope: the bytes come from Rust's checked read.
    expect(invoke).toHaveBeenLastCalledWith('fs_read_image', { image: { reference: 'img.png' } });
    expect(readFile).not.toHaveBeenCalled();
    expect(await bytesRenderedFrom(url)).toEqual(RED_PNG);
  });

  /* One vault can hold both: whichever file is asked for first must not decide how the
   * other loads. */
  it.each([
    ['in scope first', ['inside.png', 'outside.png']],
    ['out of scope first', ['outside.png', 'inside.png']],
  ])('each file picks its own transport (%s)', async (_order, names) => {
    const { tauriFS } = await import('../tauri');
    place({ reference: 'inside.png' }, `${ROOT}/inside.png`, SPACED);
    place({ reference: 'outside.png' }, `/mnt/share/outside.png`, PERCENT);
    assetServable.add(`${ROOT}/inside.png`);
    stubPage();

    const urls: Record<string, string> = {};
    for (const name of names) urls[name] = await tauriFS.getImageReferenceUrl(name);

    expect(urls['inside.png']).toBe(assetUrlOf(`${ROOT}/inside.png`));
    expect(urls['outside.png']!.startsWith('blob:')).toBe(true);
    expect(await bytesRenderedFrom(urls['inside.png']!)).toEqual(SPACED);
    expect(await bytesRenderedFrom(urls['outside.png']!)).toEqual(PERCENT);
  });
});
