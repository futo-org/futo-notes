import { expect, test } from '@playwright/test';

// Export to PDF on Windows (docs/spec/list/export-pdf.md) prints with Chromium. A quote's bars
// drawn as one repeating gradient reached the PDF as a PostScript function (`/FunctionType 4`)
// that a Windows viewer sampled coarsely: the bar faded and seemed to touch the text. Each bar
// must reach it as a one-colour shading, which every viewer draws flat.
test('quote bars print as one-colour shadings, not a sampled function', async ({ page }) => {
  await page.route('**/print-quote-bars', (route) =>
    route.fulfill({
      contentType: 'text/html',
      body: `<!doctype html>
    <link rel="stylesheet" href="/src/features/editor/desktop/desktopEditor.css?direct">
    <link rel="stylesheet" href="/src/features/editor/desktop/desktopPrint.css?direct">
    <div class="desktop-editor-wrap"><div class="desktop-editor"><div class="chunk">
      <div class="line quote q1">Quote</div>
      <div class="line quote q3">Three deep</div>
    </div></div></div>
  `,
    }),
  );
  await page.goto('/print-quote-bars');
  const pdf = (await page.pdf({ printBackground: true })).toString('latin1');
  // One bar for the first line, three for the second, each its own axial shading object.
  const bars = pdf
    .split('endobj')
    .filter((object) => object.includes('/ShadingType 2'))
    .map((object) => [
      /\/C0 \[([^\]]*)\]/.exec(object)?.[1],
      /\/C1 \[([^\]]*)\]/.exec(object)?.[1],
    ]);
  expect(bars).toHaveLength(4);
  for (const [from, to] of bars) {
    expect(from).toBeDefined();
    expect(from).not.toBe('1 1 1');
    expect(from).toBe(to);
  }
  expect(pdf).not.toContain('/FunctionType 4');
});
