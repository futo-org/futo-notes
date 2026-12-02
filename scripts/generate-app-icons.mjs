/** Generate only the selectable mobile icon assets from checked-in artwork.
 * Run through `just app-icons`. The primary iOS artwork is checked in, not generated.
 * Requires sharp (the pinned dev dependency); no Figma/sibling checkout/network.
 */
import sharp from 'sharp';
import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const source = path.join(root, 'assets/images/app-icons');
const ios = path.join(root, 'apps/ios/Assets.xcassets');
const android = path.join(root, 'apps/android/app/src/main/res');
const choices = [
  ['light-standard', 'LightStandard'],
  ['light-reversed', 'LightReversed'],
  ['dark-standard', 'DarkStandard'],
  ['dark-reversed', 'DarkReversed'],
  ['futo', 'Futo'],
  ['website', 'Website'],
];
async function save(file, data) {
  await mkdir(path.dirname(file), { recursive: true });
  await writeFile(file, data);
}
const json = (value) => JSON.stringify(value, null, 2) + '\n';
// Figma's Android frames (Icon page, section 422:42) are the 72dp visible viewport; a 108dp
// adaptive layer shows that 1024-unit frame plus 256 units of bleed on each side.
async function renderAdaptiveLayer(content) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="432" height="432" viewBox="-256 -256 1536 1536">${content}</svg>`;
  return sharp(Buffer.from(svg)).png().toBuffer();
}
const svgBody = (svg) => svg.replace(/^<svg\b[^>]*>/, '').replace(/<\/svg>\s*$/, '');
async function renderFigmaLayers(id) {
  const body = svgBody(await readFile(path.join(source, `android/${id}.svg`), 'utf8'));
  const tile = body.match(/<rect width="1024" height="1024"[^>]*\/>/)?.[0];
  if (!tile) throw new Error(`Android icon frame has no 1024px tile: ${id}`);
  const defs = body.match(/<defs>[\s\S]*<\/defs>/)?.[0] ?? '';
  const bleed = tile.replace(
    'width="1024" height="1024"',
    'x="-256" y="-256" width="1536" height="1536"',
  );
  return {
    foreground: await renderAdaptiveLayer(body.replace(tile, '')),
    background: await renderAdaptiveLayer(bleed + defs),
  };
}
// Scanlines has no Android frame: its 748.7-unit mole shrinks to the frames' 640 units.
async function renderScanlinesLayers() {
  const svg = await readFile(path.join(source, 'website-logo.svg'), 'utf8');
  const rect = svg.match(/<rect\b[^>]*\/>/)[0];
  const defs = svg.match(/<defs>[\s\S]*<\/defs>/)?.[0] ?? '';
  const tile = `<svg xmlns="http://www.w3.org/2000/svg" width="432" height="432" viewBox="0 0 1024 1024">${rect}${defs}</svg>`;
  // 2px / 6px at a 64px tile, normalized to the 72dp launcher viewport
  // inside the 108dp adaptive layers (4 pixels per dp).
  const stripes = Buffer.from(
    `<svg xmlns="http://www.w3.org/2000/svg" width="432" height="432"><defs><pattern id="s" width="27" height="27" patternUnits="userSpaceOnUse"><rect width="27" height="9" fill="white" fill-opacity=".09"/></pattern></defs><rect width="432" height="432" fill="url(#s)"/></svg>`,
  );
  return {
    foreground: await renderAdaptiveLayer(
      `<g transform="translate(512 512) scale(${640 / 748.7}) translate(-512 -512)">${svgBody(svg).replace(rect, '')}</g>`,
    ),
    background: await sharp(Buffer.from(tile))
      .ensureAlpha()
      .composite([{ input: stripes, blend: 'overlay' }])
      .png()
      .toBuffer(),
  };
}
for (const [id, name] of choices) {
  let artwork;
  if (id === 'light-standard') {
    artwork = await readFile(path.join(root, 'assets/images/icon.png'));
  } else if (id === 'website') {
    artwork = await readFile(path.join(source, 'website.png'));
    const logo = (await readFile(path.join(source, 'website-logo.svg'), 'utf8')).replace(
      /<rect\b[^>]*\/>/,
      '',
    );
    // The export has a 16px dark outline; keep the textured tile edge-to-edge.
    artwork = await sharp(artwork)
      .extract({ left: 16, top: 16, width: 992, height: 992 })
      .resize(1024, 1024)
      .composite([{ input: await sharp(Buffer.from(logo)).resize(1024, 1024).png().toBuffer() }])
      .png()
      .toBuffer();
  } else {
    // Dark/Reversed's export includes 32px of outside shadow. The launcher
    // tile is its original 1024px rect; discard only that export overflow.
    let svg = await readFile(path.join(source, `${id}.svg`), 'utf8');
    if (id === 'dark-reversed') {
      svg = svg
        .replace('viewBox="0 0 1088 1088"', 'viewBox="32 32 1024 1024"')
        .replace('width="1088" height="1088"', 'width="1024" height="1024"');
    }
    artwork = await sharp(Buffer.from(svg)).resize(1024, 1024).flatten().png().toBuffer();
  }
  const preview = await sharp(artwork).resize(256, 256).removeAlpha().png().toBuffer();
  await save(path.join(ios, `AppIconPreview${name}.imageset/preview.png`), preview);
  await save(
    path.join(ios, `AppIconPreview${name}.imageset/Contents.json`),
    json({
      images: [{ idiom: 'universal', filename: 'preview.png' }],
      info: { version: 1, author: 'xcode' },
    }),
  );
  await save(path.join(android, `drawable-nodpi/app_icon_${id.replaceAll('-', '_')}.png`), preview);
  if (id === 'light-standard') continue;
  const catalog = JSON.parse(
    await readFile(path.join(ios, 'AppIcon.appiconset/Contents.json'), 'utf8'),
  );
  for (const entry of catalog.images) {
    if (!entry.filename) continue;
    const [points] = entry.size.split('x');
    const size = Math.round(Number(points) * Number(entry.scale.replace('x', '')));
    await save(
      path.join(ios, `AppIcon${name}.appiconset`, entry.filename),
      await sharp(artwork).resize(size, size).removeAlpha().png().toBuffer(),
    );
  }
  await save(path.join(ios, `AppIcon${name}.appiconset/Contents.json`), json(catalog));
}
for (const [id] of choices) {
  const layers = `app_icon_${id.replaceAll('-', '_')}`;
  const { foreground, background } =
    id === 'website' ? await renderScanlinesLayers() : await renderFigmaLayers(id);
  await save(path.join(android, `drawable-nodpi/${layers}_foreground.png`), foreground);
  await save(path.join(android, `drawable-nodpi/${layers}_background.png`), background);
  // Themed icons keep only the alpha: the FUTO frame's white mole serves the five Figma choices.
  const monochrome = id === 'website' ? `${layers}_foreground` : 'app_icon_futo_foreground';
  await save(
    path.join(android, `mipmap-anydpi-v26/${id === 'light-standard' ? 'ic_launcher' : layers}.xml`),
    `<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">\n  <background android:drawable="@drawable/${layers}_background"/>\n  <foreground android:drawable="@drawable/${layers}_foreground"/>\n  <monochrome android:drawable="@drawable/${monochrome}"/>\n</adaptive-icon>\n`,
  );
}
console.log('Generated six previews, five alternate iOS catalogs and six adaptive icons.');
