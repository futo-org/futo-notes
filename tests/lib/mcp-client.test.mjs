import { expect, it } from 'vitest';
import { screenshotPng } from './mcp-client.mjs';

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
const encoded = PNG.toString('base64');

it('decodes a capture reply as a data URL, bare base64 or under dataUrl', () => {
  for (const reply of [
    `data:image/png;base64,${encoded}`,
    encoded,
    { dataUrl: `data:image/png;base64,${encoded}`, width: 12, height: 8 },
  ]) {
    expect(screenshotPng(reply)).toEqual(PNG);
  }
});

it('refuses a reply that does not decode to a PNG', () => {
  expect(() => screenshotPng(Buffer.from('GIF89a, not a png').toString('base64'))).toThrow(
    'not a PNG',
  );
  expect(() => screenshotPng({ width: 12 })).toThrow('no image');
});
