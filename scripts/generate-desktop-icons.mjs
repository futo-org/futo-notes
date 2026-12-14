/** Generate the Linux and Windows desktop icons: the Light mole on a transparent background.
 * Run through `just desktop-icons`. icon.icns (macOS) keeps its tile and is not touched.
 */
import sharp from 'sharp';
import { readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const icons = path.join(root, 'apps/tauri/src-tauri/icons');
const pngSizes = { '32x32.png': 32, '128x128.png': 128, '128x128@2x.png': 256 };
const icoSizes = [16, 24, 32, 48, 64, 256];

// The goggles and snout are holes in the mark, so they would show the taskbar through them.
// Each subpath filled on its own covers them; the erode keeps that white out of the mark's edge.
async function renderDesktopMark() {
  const svg = await readFile(
    path.join(root, 'assets/images/app-icons/ios/light-standard.svg'),
    'utf8',
  );
  const mark = svg.match(/<path\b[^>]*\/>/)?.[0];
  if (!mark) throw new Error('Desktop icon source has no mark path');
  const gradient = svg.match(/<linearGradient id="paint1[\s\S]*?<\/linearGradient>/)?.[0] ?? '';
  const fills = mark
    .match(/ d="([^"]*)"/)[1]
    .split(/(?=M)/)
    .map((subpath) => `<path d="${subpath}"/>`)
    .join('');
  return Buffer.from(
    `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="104 104 816 816"><defs>${gradient}<filter id="erode"><feMorphology operator="erode" radius="4"/></filter></defs><g fill="white" filter="url(#erode)">${fills}</g>${mark}</svg>`,
  );
}

function encodeIco(pngs) {
  const header = Buffer.alloc(6 + 16 * pngs.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(pngs.length, 4);
  let offset = header.length;
  pngs.forEach(({ size, data }, index) => {
    const entry = 6 + 16 * index;
    header.writeUInt8(size % 256, entry);
    header.writeUInt8(size % 256, entry + 1);
    header.writeUInt16LE(1, entry + 4);
    header.writeUInt16LE(32, entry + 6);
    header.writeUInt32LE(data.length, entry + 8);
    header.writeUInt32LE(offset, entry + 12);
    offset += data.length;
  });
  return Buffer.concat([header, ...pngs.map(({ data }) => data)]);
}

const mark = await renderDesktopMark();
const renderPng = (size) => sharp(mark).resize(size, size).png().toBuffer();
for (const [file, size] of Object.entries(pngSizes)) {
  await writeFile(path.join(icons, file), await renderPng(size));
}
const icoPngs = await Promise.all(
  icoSizes.map(async (size) => ({ size, data: await renderPng(size) })),
);
await writeFile(path.join(icons, 'icon.ico'), encodeIco(icoPngs));
console.log('Generated transparent Linux PNGs and Windows icon.ico.');
