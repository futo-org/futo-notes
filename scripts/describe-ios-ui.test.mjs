import { describe, expect, it } from 'vitest';
import { keepingAccessibility } from './describe-ios-ui.mjs';

// A fake `xcrun simctl spawn … defaults` over one stored setting.
function simulator(stored) {
  const sim = { stored, writes: [] };
  sim.exec = (command, args) => {
    expect(command).toBe('xcrun');
    const [verb, , , ...value] = args.slice(4);
    if (verb === 'read') {
      if (sim.stored === undefined) throw new Error('does not exist');
      return `${sim.stored}\n`;
    }
    sim.writes.push(value.join(' '));
    sim.stored = value[1] === 'true' ? '1' : '0';
    return '';
  };
  return sim;
}

describe('keepingAccessibility', () => {
  // pc_a707ed20d7db, pc_abc94a1bf94a: `axe describe-ui` left it off, and the next new screen
  // read empty in `just puppet`.
  it('puts back an accessibility setting the AXe call switched off', () => {
    const sim = simulator('1');
    const tree = keepingAccessibility(
      'UDID',
      () => {
        sim.stored = '0';
        return '{"tree":1}';
      },
      sim.exec,
    );
    expect(tree).toBe('{"tree":1}');
    expect(sim.stored).toBe('1');
  });

  it('restores after a failed call too, and leaves a never-written setting alone', () => {
    const sim = simulator('1');
    expect(() =>
      keepingAccessibility(
        'UDID',
        () => {
          sim.stored = '0';
          throw new Error('axe failed');
        },
        sim.exec,
      ),
    ).toThrow('axe failed');
    expect(sim.stored).toBe('1');
    const fresh = simulator(undefined);
    expect(keepingAccessibility('UDID', () => 'ok', fresh.exec)).toBe('ok');
    expect(fresh.writes).toEqual([]);
  });
});
