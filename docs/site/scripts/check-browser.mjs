// Opens the built site in Chrome and checks what a reader does with it.
//
//   npm run build && npm run check:browser
//
// CHROME names the browser. Without it the installed Google Chrome is used.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { chromium } from 'playwright-core';
import { file, serve } from './server.mjs';
import { home, index, SHARED, versioned } from './versions.mjs';

const dist = new URL('../dist/', import.meta.url);
// The built site also stands for the archived releases and the latest alias.
// Latest lacks the page about plugins, so its switcher link falls back to its home.
const versions = index(
  [
    { tag: 'v0.10.0', released: '2027-03-01' },
    { tag: 'v0.9.0', released: '2027-02-01' },
    { tag: 'v0.1.0', released: '2026-12-21' },
  ],
);
async function asset(path) {
  if (path === '/versions.json') return Response.json(versions);
  if (path === '/') return file(dist, '/home/', (html) => home(html, versions));
  if (SHARED.includes(path.slice(1))) return file(dist, path);
  const [, version, page] = /^\/(edge|latest|v0\.9\.0|v0\.10\.0)(\/.*)$/.exec(path) ?? [];
  if (!version || (['latest', 'v0.10.0'].includes(version) && page.startsWith('/plugins/'))) return new Response(null, { status: 404 });
  return file(dist, page, (html) =>
    version === 'edge'
      ? html
      : versioned(html.replaceAll('/edge/', `/${version}/`).replaceAll('"edge"', `"${version === 'latest' ? versions.latest : version}"`), `/${version}/`),
  );
}
// The Worker that hosts the site adds its headers, so a page that its content
// policy breaks also fails here.
const { server, site } = await serve(asset);
const origin = `${site}/edge`;

const pages = [
  '/home/',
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
  '/guides/macros/',
  '/plugins/',
  '/plugins/use/',
  '/plugins/first/',
  '/plugins/languages/',
  '/plugins/gallery/',
  '/plugins/alpha/',
  '/plugins/block-sum/',
  '/plugins/reference/',
  '/hiew/',
  '/hiew/tasks/',
  '/hiew/modules/',
  '/hiew/beyond/',
  '/go/',
  '/reference/keys/',
  '/reference/window-keys/',
  '/reference/more-keys/',
  '/reference/command-line/',
  '/reference/settings/',
  '/reference/messages/',
  '/reference/systems/',
  '/reference/glossary/',
];
const axe = await readFile(createRequire(import.meta.url).resolve('axe-core/axe.min.js'), 'utf8');
const browser = await chromium.launch(
  process.env.CHROME ? { executablePath: process.env.CHROME } : { channel: 'chrome' },
);

let checks = 0;
async function visit(options, work, expected) {
  const context = await browser.newContext(options);
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() !== 'error' || expected?.test(message.text())) return;
    errors.push(`${message.text().slice(0, 200)} at ${page.url()}`);
  });
  await work(page).catch((error) => {
    if (errors.length) throw new Error(`${error.message}\nerrors of the page: ${errors.join('; ')}`, { cause: error });
    throw error;
  });
  assert.deepEqual(errors, [], 'the page has errors');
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

  // A label that the key bar shows only in some states finds its key too.
  for (const [query, id, text] of [
    ['TabOn', 'ctrl-f6-text', 'while a tab is one character'],
    ['Comand', 'alt-f9-code', 'while the search tries every byte'],
    ['OrdOff', 'alt-f5-code', 'while the names are shown'],
    ['OrdOn', 'alt-f5-code', 'while the loaded names are hidden'],
    ['Banks', 'shift-f8-hex', 'Address map of a plugin'],
  ]) {
    await visit(desktop, async (page) => {
      await page.goto(`${origin}/reference/keys/?q=${query}`);
      assert.ok((await visible(page, '.action h3')).includes(id), `the answer to "${query}"`);
      const entry = page.locator('.action', { has: page.locator(`#${id}`) });
      assert.ok((await entry.innerText()).includes(text), `"${query}" does not say "${text}"`);
    });
  }

  // A task of a letter key leads to its row on the other page.
  for (const [query, key] of [['bookmark', 'Alt+1 to Alt+8'], ['macro', 'Ctrl+0 to Ctrl+8'], ['color mark', 'Alt+M']]) {
    await visit(desktop, async (page) => {
      await page.goto(`${origin}/reference/keys/?q=${encodeURIComponent(query)}`);
      const row = page.locator('#other-keys li:visible', { hasText: key }).first();
      await row.locator('a').click();
      await page.waitForURL('**/reference/more-keys/#*');
      const target = page.locator(`tr[id="${new URL(page.url()).hash.slice(1)}"]`);
      assert.ok((await target.innerText()).includes(key), `the row of "${query}"`);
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

  // Back and Forward bring the search and the view of each address back.
  await visit(desktop, async (page) => {
    await page.goto(`${origin}/reference/keys/?q=putblk`);
    const windows = await page.locator('.lookup .windows').innerText();
    assert.match(windows, /of its own: function keys in windows/);
    await page.locator('.action:visible .more a[href="#ctrl-f2-hex"]').first().click();
    await page.locator('#ctrl-f2-hex').waitFor({ state: 'visible', timeout: 5_000 });
    assert.equal(await page.inputValue('#key-query'), '');
    await page.goBack();
    assert.equal(await page.inputValue('#key-query'), 'putblk');
    assert.deepEqual(await visible(page, '.action h3'), ['f2-hex']);
    await page.goForward();
    assert.equal(await page.inputValue('#key-query'), '');
    assert.ok((await visible(page, '.action h3')).length > 60);
    await page.goto(`${origin}/reference/keys/?view=text`);
    await page.locator('.layers button[data-layer="Ctrl"]').click();
    await page.locator('a.slot[href="#ctrl-f2-hex"]').click();
    await page.goBack();
    assert.equal(await page.locator('button.view[data-view="text"]').first().getAttribute('aria-pressed'), 'true');
  });

  await visit(desktop, async (page) => {
    await page.goto(`${origin}/reference/window-keys/?q=ObjTbl`);
    assert.ok((await visible(page, '#windows section')).includes('pe-header-without-tls-callback'));
    for (const [query, id] of [['Apply', 'review-replacements'], ['Always', 'extension-request-with-alt-held'], ['Forget', 'info-of-a-loaded-extension']]) {
      await page.fill('#window-query', query);
      assert.ok((await visible(page, '#windows section')).includes(id), `the answer to "${query}"`);
    }
    assert.ok(!(await visible(page, '#windows section')).includes('goto-address'));
    await page.fill('#window-query', 'Ctrl+F5');
    const windows = await visible(page, '#windows section');
    assert.ok(windows.length > 0);
    await page.fill('#window-query', 'Ctrl + F5');
    assert.deepEqual(await visible(page, '#windows section'), windows);
    await page.fill('#window-query', 'Ctrl+G');
    assert.ok((await visible(page, '#windows section')).includes('goto-address'));
    assert.ok((await page.locator('#goto-address').innerText()).includes('Help'));
  });

  // The search of the site finds the same entries. Starlight adds the input
  // when the browser is idle and the code of Pagefind is there, so a reader can
  // open the window before that. #1562 needs to know which step is missing.
  for (const query of ['F2', 'PutBlk', 'export block']) {
    await visit(desktop, async (page) => {
      const requests = [];
      page.on('requestfinished', (request) => requests.push(`loaded ${request.url()}`));
      page.on('requestfailed', (request) => requests.push(`failed ${request.url()} ${request.failure()?.errorText}`));
      await page.goto(`${origin}/start/install/`);
      await page.locator('#starlight__search input').waitFor({ state: 'attached' }).catch(async (error) => {
        const state = await page.evaluate(() => ({
          ready: document.readyState,
          visibility: document.visibilityState,
          open: document.querySelector('site-search dialog')?.open,
          search: document.querySelector('#starlight__search')?.outerHTML.slice(0, 200),
        }));
        const scripts = requests.filter((line) => line.startsWith('failed') || line.includes('.js'));
        throw new Error([`The search has no input: ${JSON.stringify(state)}`, ...scripts].join('\n'), { cause: error });
      });
      await page.keyboard.press('Control+k');
      await page.locator('dialog input').fill(query);
      const answer = page.locator('dialog a[href*="/reference/keys/#f2-hex"]');
      await answer.first().waitFor({ timeout: 10_000 });
      assert.doesNotMatch(await answer.first().innerText(), /#/, 'the title of the answer has the sign of the link');
    });
  }

  // The sample can be downloaded, and a figure opens in full size and closes again.
  await visit(desktop, async (page) => {
    await page.goto(`${origin}/go/#search`);
    await page.waitForURL(`${origin}/guides/search/`);
    await page.goto(`${origin}/go/`);
    const message = page.locator('#unknown-topic');
    assert.ok(await message.isHidden());
    await page.evaluate(() => { location.hash = '#<b>gone</b>'; });
    await message.waitFor({ state: 'visible', timeout: 5_000 });
    assert.match(await message.innerText(), /There is no page with the name .*gone/);
    assert.equal(await message.locator('b').count(), 0);
    await page.evaluate(() => { location.hash = '#names'; });
    await page.waitForURL(`${origin}/guides/names/`);
  });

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

  // A phone held upright and a zoom of 400% have no room for larger text, so the button is hidden. On
  // its side a phone shows larger text, scrolls it to the end and keeps Close in the window.
  for (const [width, height, room] of [[360, 800, false], [320, 225, false], [844, 390, true]]) {
    const place = `${width}x${height}`;
    await visit({ viewport: { width, height } }, async (page) => {
      await page.goto(`${origin}/start/first-session/`);
      const button = page.locator('.screen .enlarge').first();
      assert.equal(await button.isVisible(), room, place);
      if (!room) return;
      const textSize = (selector) => page.locator(selector).first().evaluate((element) => parseFloat(getComputedStyle(element).fontSize));
      await button.click();
      await page.locator('dialog.screen-dialog').waitFor({ state: 'visible' });
      assert.ok(await textSize('dialog.screen-dialog pre') > await textSize('.screen pre'), `${place}: the full size is not larger`);
      const inside = async (selector) => {
        const { x, y, width: wide, height: high } = await page.locator(selector).boundingBox();
        assert.ok(x >= 0 && y >= 0 && x + wide <= width && y + high <= height, `${place}: ${selector} is outside the window`);
      };
      await inside('dialog.screen-dialog > button');
      await inside('dialog.screen-dialog > .frame');
      const end = await page.locator('dialog.screen-dialog > .frame').evaluate((frame) => {
        frame.scrollTo(frame.scrollWidth, frame.scrollHeight);
        const { right, bottom } = frame.querySelector('pre').getBoundingClientRect();
        const box = frame.getBoundingClientRect();
        return [right - box.right, bottom - box.bottom];
      });
      assert.ok(end.every((rest) => rest <= 1), `${place}: the end of the screen cannot be reached: ${end}`);
    });
  }

  // The home page leads into each version, and the title of every page leads back to it.
  await visit(desktop, async (page) => {
    await page.goto(`${site}/`);
    const list = page.locator('[data-versions] a');
    assert.deepEqual(await list.evaluateAll((all) => all.map((link) => link.getAttribute('href'))), [
      '/edge/',
      '/latest/',
    ]);
    assert.equal(await page.locator('[data-version-picker]').count(), 0);
    await list.nth(1).click();
    await page.waitForURL(`${site}/latest/`);
    await page.locator('.site-title').click();
    await page.waitForURL(`${site}/`);
  });

  // Each part of the screen on the home page is one link, and the message row describes it.
  await visit(desktop, async (page) => {
    await page.goto(`${site}/`);
    const program = page.getByRole('navigation', { name: 'Parts of the screen' });
    const message = program.locator('.message span');
    const idle = await message.innerText();
    await program.getByRole('link', { name: 'F5 Goto' }).hover();
    assert.equal(await message.innerText(), 'F5 Goto: Go to an offset, an address or a name');
    await page.locator('h1').hover();
    assert.equal(await message.innerText(), idle);
    await program.getByRole('link', { name: 'Search', exact: true }).focus();
    assert.equal(await message.innerText(), 'Search: find a text or bytes');
    await page.keyboard.press('Enter');
    await page.waitForURL(`${origin}/guides/search/`);
    await page.goto(`${site}/`);
    await page.getByLabel('What does this key do?').fill('PutBlk');
    await page.keyboard.press('Enter');
    await page.waitForURL(/\/edge\/reference\/keys\/\?/);
  });

  // The address of a page without a version opens edge, and latest opens the newest release.
  await visit(desktop, async (page) => {
    for (const [from, to] of [
      ['/go/#names', '/edge/guides/names/'],
      ['/latest/guides/search/', '/latest/guides/search/'],
    ]) {
      await page.goto(`${site}${from}`);
      await page.waitForURL(`${site}${to}`);
    }
  });

  // The menu opens the same page in another version, or the start page of that version.
  const versionLinks = (page) =>
    page.locator('.version-picker__option').evaluateAll((all) =>
      all.filter((link) => link.checkVisibility()).map((link) => link.getAttribute('href')),
    );
  await visit(desktop, async (page) => {
    await page.goto(`${origin}/plugins/use/`);
    const button = page.getByRole('button', { name: 'Documentation version: edge' });
    await button.click();
    // A release that lacks the page answers with 404, which the browser reports.
    await page.waitForFunction(() => document.querySelector('[data-version="v0.10.0"]').pathname === '/latest/');
    assert.deepEqual(await versionLinks(page), ['/edge/plugins/use/', '/latest/']);
    assert.match(await page.locator('[data-version="v0.10.0"]').innerText(), /latest\s+2027-03-01/i);
    assert.equal(await page.locator('[data-version="v0.1.0"], [data-version="v0.9.0"]').count(), 0);
    await page.keyboard.type('0.10');
    assert.deepEqual(await versionLinks(page), ['/latest/']);
    await page.keyboard.press('Escape');
    assert.equal((await versionLinks(page)).length, 2);
    await page.keyboard.press('Escape');
    assert.ok(await button.evaluate((element) => element === document.activeElement), 'the focus did not return');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.press('Enter');
    await page.waitForURL(`${site}/latest/`);
    assert.equal(await page.locator('.version-picker__value').innerText(), 'v0.10.0');
  }, /404/);

  // A page that a release lacks keeps the menu of that release.
  await visit(desktop, async (page) => {
    const answer = await page.goto(`${site}/latest/plugins/use/`);
    assert.equal(answer.status(), 404);
    assert.equal(page.url(), `${site}/latest/plugins/use/`);
    await page.getByRole('button', { name: 'Documentation version: v0.10.0' }).click();
    assert.deepEqual(await versionLinks(page), ['/edge/plugins/use/', '/latest/plugins/use/']);
    await page.locator('[data-version="edge"]').click();
    await page.waitForURL(`${site}/edge/plugins/use/`);
    await page.goto(`${site}/v0.9.0/guides/search/`);
    await page.getByRole('button', { name: 'Documentation version: v0.9.0' }).click();
    assert.deepEqual(await versionLinks(page), ['/edge/guides/search/', '/latest/guides/search/']);
    // A version that the site does not have gets the error page of the main branch.
    assert.equal((await page.goto(`${site}/v7.0.0/guides/search/`)).status(), 404);
    assert.equal(await page.locator('.version-picker__value').innerText(), 'edge');
  }, /404/);

  // Only a page of an older release has the note, and its link works.
  await visit(desktop, async (page) => {
    const note = page.locator('.version-banner');
    await page.goto(`${site}/v0.9.0/guides/search/`);
    await note.waitFor({ timeout: 5_000 });
    assert.equal(await note.innerText(), 'This page describes v0.9.0, an older release. Read it for v0.10.0, the newest release');
    await note.locator('a').click();
    await page.waitForURL(`${site}/latest/guides/search/`);
    for (const path of ['/latest/guides/search/', '/v0.10.0/guides/search/', '/edge/guides/search/']) {
      await page.goto(`${site}${path}`, { waitUntil: 'networkidle' });
      assert.equal(await note.count(), 0, path);
    }
  });

  // Every catalog entry opens its own page, and the media opens on that page.
  await visit(desktop, async (page) => {
    const { plugins, ready } = JSON.parse(await readFile(new URL('../src/data/plugins.json', import.meta.url), 'utf8'));
    const loaded = [];
    page.on('request', (request) => request.url().endsWith('.gif') && loaded.push(request.url()));
    await page.goto(`${origin}/plugins/gallery/`);
    const examples = page.locator('article h3 a');
    assert.deepEqual((await examples.allInnerTexts()).toSorted(), plugins.map(({ name }) => name).toSorted());
    const entries = await page.locator('main a[data-plugin-link], main article h3 a').evaluateAll(
      (links) => links.map((link) => new URL(link.href).pathname).sort(),
    );
    assert.deepEqual(entries, [...ready, ...plugins].map(({ id }) => `/edge/plugins/${id}/`).sort());
    assert.deepEqual(loaded, [], 'the catalog downloaded an animation');

    await examples.filter({ hasText: plugins.find(({ id }) => id === 'block-sum').name }).click();
    await page.waitForURL(`${origin}/plugins/block-sum/`);
    await page.locator('main summary').click();
    await page.waitForFunction(() => document.querySelector('main details img').naturalWidth > 0);
    assert.equal(loaded.length, 1);

    await page.goBack();
    await page.locator('a[data-plugin-link][href$="/alpha/"]').click();
    await page.waitForURL(`${origin}/plugins/alpha/`);
    await page.waitForFunction(() => document.querySelector('main figure img').naturalWidth > 0);
    assert.equal(await page.locator('main figure figcaption').count(), 1);
  });

  // Every page fits and can be read in both themes, on a desktop and on a phone.
  // The rule left out is about Starlight's search button: its shortcut hint is
  // visible and hidden from the accessible name on purpose.
  const problems = [];
  const address = (path) => (path === '/home/' ? `${site}/` : `${origin}${path}`);
  for (const colorScheme of ['dark', 'light']) {
    for (const viewport of [desktop.viewport, { width: 390, height: 844 }]) {
      for (const path of pages) {
        await visit({ viewport, colorScheme }, async (page) => {
          // The oldest site also has the note about a newer release.
          await page.goto(path === '/start/install/' ? `${site}/v0.9.0${path}` : address(path));
          const place = `${path} ${colorScheme} ${viewport.width}`;
          const width = await page.evaluate(() => document.documentElement.scrollWidth);
          if (width > viewport.width) problems.push(`${place} is ${width} pixels wide`);
          if (path === '/start/install/') await page.locator('.version-picker__trigger').click();
          // Code blocks become focusable when a script has measured them, and the menu fades in.
          await page.waitForTimeout(400);
          await page.evaluate(axe);
          const { violations } = await page.evaluate(() =>
            globalThis.axe.run(document, { runOnly: ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'] }),
          );
          for (const { id, nodes } of violations) {
            // The button of Starlight's search shows its key beside its name. The home page has a
            // picture of the program, where a link shows bytes, or `5` and `Goto`. Its name says which
            // part of the screen it is, or `F5 Goto`.
            const known = 'site-search button, .program > .title, .program > .view > a, .program > .bar > a';
            const found = id !== 'label-content-name-mismatch' ? nodes : await page.evaluate(
              ({ nodes, known }) => nodes.filter(({ target }) => !document.querySelector(target[0])?.matches(known)),
              { nodes: nodes.map(({ target, failureSummary }) => ({ target, failureSummary })), known },
            );
            for (const node of found.slice(0, 5)) problems.push(`${place}: ${id} at ${node.target}\n  ${node.failureSummary}`);
          }
        });
      }
    }
  }
  // At a zoom of 400% a window of 1280 pixels has room for 320, and nothing may need a scroll to the side.
  for (const path of pages) {
    await visit({ viewport: { width: 320, height: 225 }, deviceScaleFactor: 4 }, async (page) => {
      await page.goto(address(path));
      const width = await page.evaluate(() => document.documentElement.scrollWidth);
      if (width > 320) problems.push(`${path} at 400% is ${width} pixels wide`);
    });
  }
  assert.equal(problems.length, 0, `\n${problems.join('\n')}`);
  console.log(`${checks} browser checks passed.`);
} finally {
  await browser.close();
  server.close();
}
