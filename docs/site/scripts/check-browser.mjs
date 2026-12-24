// Opens the built site in Chrome and checks what a reader does with it.
//
//   npm run build && npm run check:browser
//
// CHROME names the browser. Without it the installed Google Chrome is used.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { createRequire } from 'node:module';
import { extname } from 'node:path';
import { chromium } from 'playwright-core';

const dist = new URL('../dist/', import.meta.url);
const types = {
  '.css': 'text/css',
  '.gif': 'image/gif',
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.wasm': 'application/wasm',
  '.woff2': 'font/woff2',
};
const server = createServer(async (request, response) => {
  const path = decodeURIComponent(new URL(request.url, 'http://site').pathname);
  const file = new URL(`.${path.endsWith('/') ? `${path}index.html` : path}`, dist);
  try {
    if (!file.href.startsWith(dist.href)) throw new Error('outside the site');
    const body = await readFile(file);
    response.writeHead(200, { 'content-type': types[extname(file.pathname)] ?? 'application/octet-stream' });
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
const origin = `http://127.0.0.1:${server.address().port}`;

const pages = [
  '/',
  '/start/install/',
  '/start/screen/',
  '/start/first-session/',
  '/guides/search/',
  '/guides/blocks/',
  '/guides/encodings/',
  '/guides/names/',
  '/guides/calculator/',
  '/guides/saving/',
  '/plugins/',
  '/plugins/use/',
  '/plugins/first/',
  '/plugins/gallery/',
  '/plugins/reference/',
  '/hiew/',
  '/hiew/tasks/',
  '/hiew/modules/',
  '/hiew/beyond/',
  '/reference/keys/',
  '/reference/window-keys/',
  '/reference/more-keys/',
];
const axe = await readFile(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8');
const browser = await chromium.launch(
  process.env.CHROME ? { executablePath: process.env.CHROME } : { channel: 'chrome' },
);

let checks = 0;
async function visit(options, work) {
  const context = await browser.newContext(options);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await work(page);
  assert.deepEqual(errors, [], 'the page has script errors');
  await context.close();
  checks += 1;
}
const visible = (page, selector) =>
  page.locator(selector).evaluateAll((all) => all.filter((entry) => entry.checkVisibility()).map((entry) => entry.id));

try {
  const desktop = { viewport: { width: 1280, height: 900 } };

  // F2 has its own explanation in Text, in Hex and Code, and in Code edit.
  await visit(desktop, async (page) => {
    await page.goto(`${origin}/reference/keys/`);
    await page.fill('#key-query', 'F2');
    const f2 = await visible(page, '#f2 .action h3');
    assert.deepEqual(f2, ['f2-text', 'f2-hex', 'f2-code-edit']);
    const text = await page.locator('#f2').innerText();
    for (const part of ['line wrapping', 'marked bytes', 'assembler', 'Finish marking a block']) {
      assert.ok(text.includes(part), `F2 does not explain "${part}"`);
    }
    assert.ok(!(await visible(page, '.action h3')).some((id) => id.startsWith('f12-')), 'F2 also finds F12');

    // A view narrows the answer to one entry.
    await page.click('button.view[data-view="code-edit"] >> visible=true');
    assert.deepEqual(await visible(page, '#f2 .action h3'), ['f2-code-edit']);
    assert.equal(new URL(page.url()).search, '?q=f2&view=code-edit');
  });

  for (const query of ['PutBlk', 'export block', 'block.export']) {
    await visit(desktop, async (page) => {
      await page.goto(`${origin}/reference/keys/?q=${encodeURIComponent(query)}`);
      assert.deepEqual(await visible(page, '.action h3'), ['f2-hex'], `the answer to "${query}"`);
    });
  }

  // The start page leads to the lookup, and a link opens an entry that a filter hides.
  await visit(desktop, async (page) => {
    await page.goto(`${origin}/`);
    await page.fill('#ask', 'xref');
    await page.press('#ask', 'Enter');
    await page.waitForURL('**/reference/keys/?q=xref');
    assert.ok((await visible(page, '.action h3')).includes('f6-code'));
    await page.click('.layers button[data-layer="Ctrl"]');
    await page.locator('a.slot[href="#ctrl-f2-hex"]').click();
    await page.locator('#ctrl-f2-hex').waitFor({ state: 'visible', timeout: 5_000 });
    assert.equal(await page.inputValue('#key-query'), '');
  });

  await visit(desktop, async (page) => {
    await page.goto(`${origin}/reference/window-keys/?q=ObjTbl`);
    assert.ok((await visible(page, '#windows section')).includes('pe-header-without-tls-callback'));
    assert.ok(!(await visible(page, '#windows section')).includes('goto-address'));
  });

  // The search of the site finds the same entries.
  for (const query of ['F2', 'PutBlk', 'export block']) {
    await visit(desktop, async (page) => {
      await page.goto(`${origin}/start/install/`);
      await page.keyboard.press('Control+k');
      await page.locator('dialog input').fill(query);
      const answer = page.locator('dialog a[href*="/reference/keys/#f2-hex"]');
      await answer.first().waitFor({ timeout: 10_000 });
    });
  }

  // The sample can be downloaded, and a figure opens in full size and closes again.
  await visit(desktop, async (page) => {
    await page.goto(`${origin}/start/first-session/`);
    const sample = await page.evaluate(async () => {
      const link = document.querySelector('a[download]');
      return [...new Uint8Array(await (await fetch(link.href)).arrayBuffer())];
    });
    assert.equal(sample.length, 512);
    assert.deepEqual(sample.slice(0, 4), [0x7f, 0x45, 0x4c, 0x46]);
    const button = page.locator('.screen .enlarge').first();
    await button.click();
    const dialog = page.locator('dialog.screen-dialog');
    await dialog.waitFor({ state: 'visible' });
    const small = await page.locator('.screen pre').first().boundingBox();
    const large = await dialog.locator('pre').boundingBox();
    assert.ok(large.width > small.width, 'the full size is not larger');
    assert.ok(large.width <= desktop.viewport.width && large.height <= desktop.viewport.height, 'the full size does not fit');
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    assert.ok(await button.evaluate((element) => element === document.activeElement), 'the focus did not return');
  });

  // The gallery has every example, and a recording loads when the reader opens it.
  await visit(desktop, async (page) => {
    const { plugins } = JSON.parse(await readFile(new URL('../src/data/plugins.json', import.meta.url), 'utf8'));
    const loaded = [];
    page.on('request', (request) => request.url().endsWith('.gif') && loaded.push(request.url()));
    await page.goto(`${origin}/plugins/gallery/`);
    const shown = await page.locator('article h3').allInnerTexts();
    assert.deepEqual(shown.toSorted(), plugins.map((plugin) => plugin.name).toSorted());
    assert.deepEqual(loaded, [], 'a closed recording was loaded');
    await page.locator('#block-sum summary').click();
    await page.waitForFunction(() => document.querySelector('#block-sum img').naturalWidth > 0, null, { timeout: 10_000 });
    assert.equal(loaded.length, 1);
  });

  // Every page fits and can be read in both themes, on a desktop and on a phone.
  // The rule left out is about Starlight's search button: its shortcut hint is
  // visible and hidden from the accessible name on purpose.
  const problems = [];
  for (const colorScheme of ['dark', 'light']) {
    for (const viewport of [desktop.viewport, { width: 390, height: 844 }]) {
      for (const path of pages) {
        await visit({ viewport, colorScheme }, async (page) => {
          await page.goto(`${origin}${path}`);
          const place = `${path} ${colorScheme} ${viewport.width}`;
          const width = await page.evaluate(() => document.documentElement.scrollWidth);
          if (width > viewport.width) problems.push(`${place} is ${width} pixels wide`);
          // Code blocks become focusable when a script has measured them.
          await page.waitForTimeout(400);
          await page.evaluate(axe);
          const { violations } = await page.evaluate(() =>
            globalThis.axe.run(document, {
              runOnly: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'],
              rules: { 'label-content-name-mismatch': { enabled: false } },
            }),
          );
          for (const { id, nodes } of violations) {
            for (const node of nodes.slice(0, 5)) problems.push(`${place}: ${id} at ${node.target}\n  ${node.failureSummary}`);
          }
        });
      }
    }
  }
  assert.equal(problems.length, 0, `\n${problems.join('\n')}`);
  console.log(`${checks} browser checks passed.`);
} finally {
  await browser.close();
  server.close();
}
