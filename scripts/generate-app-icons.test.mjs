import { readFileSync, existsSync } from 'node:fs';
import { resolve } from 'node:path';
import sharp from 'sharp';
import { describe, expect, it, vi } from 'vitest';

const root = resolve(import.meta.dirname, '..');
const read = (file) => readFileSync(resolve(root, file), 'utf8');
const choices = [
  'LightStandard',
  'LightReversed',
  'DarkStandard',
  'DarkReversed',
  'Futo',
  'Website',
];
const ids = [
  'light_standard',
  'light_reversed',
  'dark_standard',
  'dark_reversed',
  'futo',
  'website',
];

// Subprocess-driven file: the packaging case reads and hashes every generated icon. The 5s default went red on loaded
// CI runners (audit 2026-11), so the file timeout is set to 30s to cover that bound.
vi.setConfig({ testTimeout: 30_000 });

describe('packaged selectable mobile icons', () => {
  it('packages every iPhone, iPad and marketing icon and every picker preview', async () => {
    const project = read('apps/ios/project.yml');
    const mapping = read('apps/ios/Sources/Settings/AppIcon/AppIcon.swift');
    for (const name of choices) {
      expect(mapping).toContain(`"${name}"`);
      const catalog = name === 'LightStandard' ? 'AppIcon' : `AppIcon${name}`;
      if (name !== 'LightStandard') expect(project).toContain(catalog);
      const dir = `apps/ios/Assets.xcassets/${catalog}.appiconset`;
      const entries = JSON.parse(read(`${dir}/Contents.json`)).images;
      expect(new Set(entries.map((entry) => entry.idiom))).toEqual(
        new Set(['iphone', 'ipad', 'ios-marketing']),
      );
      for (const entry of entries) {
        const metadata = await sharp(resolve(root, dir, entry.filename)).metadata();
        const size = Number(entry.size.split('x')[0]) * Number(entry.scale.replace('x', ''));
        expect([metadata.width, metadata.height]).toEqual([size, size]);
        expect(metadata.hasAlpha).toBe(false);
      }
      const preview = `apps/ios/Assets.xcassets/AppIconPreview${name}.imageset`;
      expect(JSON.parse(read(`${preview}/Contents.json`)).images[0].filename).toBe('preview.png');
      expect((await sharp(resolve(root, preview, 'preview.png')).metadata()).width).toBe(256);
    }
  });
  it('uses the iOS frame artwork for each branded catalog and picker preview', async () => {
    for (const [index, name] of choices.entries()) {
      if (name === 'Website') continue;
      const id = ids[index].replaceAll('_', '-');
      const source = resolve(root, `assets/images/app-icons/ios/${id}.svg`);
      const artwork = await sharp(source).flatten().png().toBuffer();
      const catalog = name === 'LightStandard' ? 'AppIcon' : `AppIcon${name}`;
      for (const [asset, size] of [
        [`${catalog}.appiconset/AppIcon-512@2x.png`, 1024],
        [`AppIconPreview${name}.imageset/preview.png`, 256],
      ]) {
        const expected = await sharp(artwork).resize(size, size).removeAlpha().raw().toBuffer();
        const actual = await sharp(resolve(root, 'apps/ios/Assets.xcassets', asset))
          .raw()
          .toBuffer();
        expect(actual.length, asset).toBe(expected.length);
        // Rasterizers can round antialiased edges differently across platforms.
        const error = actual.reduce((sum, value, i) => sum + Math.abs(value - expected[i]), 0);
        expect(error / actual.length, asset).toBeLessThan(0.1);
      }
    }
  });
  it("places every Android mark where Figma's Android frames put it", async () => {
    // Figma's mark spans (191.98, 220.23)–(831.98, 803.76) of a 1024-unit frame; a 432px layer
    // shows the frame from -256 to 1280.
    const figma = [191.98, 220.23, 831.98, 803.76].map((unit) => ((unit + 256) * 432) / 1536);
    for (const id of ids) {
      const { data, info } = await sharp(
        resolve(root, `apps/android/app/src/main/res/drawable-nodpi/app_icon_${id}_foreground.png`),
      )
        .ensureAlpha()
        .raw()
        .toBuffer({ resolveWithObject: true });
      const bounds = [info.width, info.height, 0, 0];
      for (let y = 0; y < info.height; y++)
        for (let x = 0; x < info.width; x++) {
          if (data[(y * info.width + x) * 4 + 3] < 128) continue;
          bounds[0] = Math.min(bounds[0], x);
          bounds[1] = Math.min(bounds[1], y);
          bounds[2] = Math.max(bounds[2], x + 1);
          bounds[3] = Math.max(bounds[3], y + 1);
        }
      for (let i = 0; i < 4; i++) expect(Math.abs(bounds[i] - figma[i]), id).toBeLessThanOrEqual(1);
    }
  });
  it('keeps MainActivity enabled and binds all six permanent launcher aliases to real assets', async () => {
    const manifest = read('apps/android/app/src/main/AndroidManifest.xml');
    const activities = manifest.match(/<activity\s[\s\S]*?<\/activity>/g);
    const activity = activities.find((block) => block.includes('android:name=".MainActivity"'));
    expect(activity).toContain('android:launchMode="singleTop"');
    expect(activity).not.toContain('android.intent.category.LAUNCHER');
    expect(activity).not.toContain('android:enabled="false"');
    // License links arrive on their own activity, which no icon choice disables.
    const licenseLinks = activities.find((block) => block.includes('android:scheme="futonotes"'));
    expect(licenseLinks).toContain('android:name=".license.LicenseLinkActivity"');
    expect(licenseLinks).not.toContain('android:enabled="false"');
    const aliases = manifest.match(/<activity-alias\s[\s\S]*?<\/activity-alias>/g);
    expect(aliases).toHaveLength(6);
    const mapping = read(
      'apps/android/app/src/main/java/com/futo/notes/ui/settings/appicon/AppIcon.kt',
    );
    for (const [index, alias] of aliases.entries()) {
      expect(alias).toContain(`com.futo.notes.Launcher${choices[index]}`);
      expect(alias).toContain(`android:enabled="${index === 0}"`);
      expect(alias).toContain('android:targetActivity=".MainActivity"');
      expect(alias).toContain('android.intent.category.LAUNCHER');
      expect(mapping).toContain(`"${choices[index]}"`);
      const resource = index === 0 ? 'ic_launcher' : `app_icon_${ids[index]}`;
      expect(alias).toContain(`@mipmap/${resource}`);
      const adaptive = read(`apps/android/app/src/main/res/mipmap-anydpi-v26/${resource}.xml`);
      for (const [, name] of adaptive.matchAll(/android:drawable="@drawable\/([^"]+)"/g)) {
        expect(
          existsSync(resolve(root, `apps/android/app/src/main/res/drawable-nodpi/${name}.png`)),
        ).toBe(true);
      }
      expect(adaptive.match(/android:drawable=/g)).toHaveLength(3);
      expect(adaptive).toContain('<monochrome');
      expect(mapping).toContain(`"${choices[index]}", R.mipmap.${resource})`);
      const background = await sharp(
        resolve(
          root,
          `apps/android/app/src/main/res/drawable-nodpi/app_icon_${ids[index]}_background.png`,
        ),
      ).stats();
      expect(background.isOpaque, `${ids[index]} background`).toBe(true);
    }
  });
});
