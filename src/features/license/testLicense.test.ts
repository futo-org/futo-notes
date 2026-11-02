import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { TEST_LICENSE } from './testLicense';

// The iOS fixture is the copy the native license tests verify against the staging key,
// so a mistyped or un-re-minted desktop copy goes red here.
function readSwiftFixtureConstant(source: string, name: string): string {
  const match = source.match(new RegExp(`static let ${name} =\\s*"([^"]+)"`));
  if (!match) throw new Error(`LicenseFixture.swift constant not found: ${name}`);
  return match[1];
}

it('the desktop test license is the staging fixture pair', () => {
  const fixture = readFileSync(
    new URL('../../../apps/ios/Tests/License/LicenseFixture.swift', import.meta.url),
    'utf8',
  );

  const key = readSwiftFixtureConstant(fixture, 'key');
  const activation = readSwiftFixtureConstant(fixture, 'activation');

  expect(TEST_LICENSE).toBe(`${key}/${activation}`);
});
