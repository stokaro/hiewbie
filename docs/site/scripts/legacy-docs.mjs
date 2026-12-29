// Releases made before Starlight have their own repository Markdown.
import { mkdir, writeFile } from 'node:fs/promises';
import { join, posix } from 'node:path';
import GithubSlugger from 'github-slugger';
import { micromark } from 'micromark';
import { gfm, gfmHtml } from 'micromark-extension-gfm';
import { parseFragment, serialize } from 'parse5';

const repo = 'https://github.com/stokaro/hiewbie';
const sourceRoot = 'https://raw.githubusercontent.com/stokaro/hiewbie/';
const escape = (text) => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;')
  .replaceAll('>', '&gt;').replaceAll('"', '&quot;');
const slugPath = (file) => file === 'README.md' ? '' : `${file.slice(5, -3)}/`;

function textContent(node) {
  return node.nodeName === '#text' ? node.value : (node.childNodes ?? []).map(textContent).join('');
}

function render(markdown, file, tag, documents) {
  const slugger = new GithubSlugger();
  const html = micromark(markdown, { extensions: [gfm()], htmlExtensions: [gfmHtml()] });
  const fragment = parseFragment(html);
  function visit(node) {
    if (/^h[1-6]$/.test(node.tagName) && !node.attrs.some(({ name }) => name === 'id')) {
      node.attrs.push({ name: 'id', value: slugger.slug(textContent(node)) });
    }
    for (const attribute of node.attrs ?? []) {
      const { name, value } = attribute;
      if ((name !== 'href' && name !== 'src') || !value || /^(?:#|[a-z][a-z0-9+.-]*:|\/\/)/i.test(value)) continue;
      const [, path, fragmentSuffix = ''] = /^([^#]*)(#.*)?$/.exec(value);
      const from = posix.normalize(posix.join(posix.dirname(file), path));
      if (from.startsWith('../')) continue;
      if (documents.has(from)) {
        attribute.value = `/${tag}/${slugPath(from)}${fragmentSuffix}`;
      } else if (name === 'src' && from.startsWith('docs/assets/')) {
        attribute.value = `/${tag}/${from}${fragmentSuffix}`;
      } else {
        const root = name === 'src' ? `${sourceRoot}${tag}/` : `${repo}/blob/${tag}/`;
        attribute.value = `${root}${from}${fragmentSuffix}`;
      }
    }
    for (const child of node.childNodes ?? []) visit(child);
  }
  visit(fragment);
  return serialize(fragment);
}

function page(tag, title, body) {
  return `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(title)} | hiewbie ${tag}</title><link rel="stylesheet" href="/legacy-docs.css"><link rel="stylesheet" href="/version-picker.css"></head>
<body><header><nav aria-label="Documentation"><a href="/">Documentation</a> <a href="/${tag}/">${tag}</a>
<span class="version-picker" data-version-picker data-current="${tag}"></span></nav></header>
<main data-pagefind-body>${body}</main><script src="/version-picker.js"></script></body></html>\n`;
}

export async function buildLegacyDocs(tag, root, git) {
  const files = git('ls-tree', '--full-tree', '-r', '--name-only', '-z', tag, '--', 'README.md', 'docs').split('\0');
  const documents = new Set(files.filter((file) => file === 'README.md' || /^docs\/(?:[a-zA-Z0-9_-]+\/)*[a-zA-Z0-9_.-]+\.md$/.test(file)));
  if (!documents.has('README.md')) throw new Error(`${tag} has no release README`);
  const contents = [...documents].filter((file) => file !== 'README.md').map((file) =>
    `<li><a href="/${tag}/${slugPath(file)}">${escape(file.slice(5))}</a></li>`,
  ).join('');
  for (const file of documents) {
    const text = git('show', `${tag}:${file}`);
    const title = text.match(/^# (.+)$/m)?.[1] ?? file;
    let body = render(text, file, tag, documents);
    if (file === 'README.md') body = `<h2>Release documentation</h2><ul>${contents}</ul>${body}`;
    const directory = join(root, slugPath(file));
    await mkdir(directory, { recursive: true });
    await writeFile(join(directory, 'index.html'), page(tag, title, body));
  }
  await writeFile(join(root, '404.html'), page(tag, 'Page not found', `<h1>Page not found</h1><p><a href="/${tag}/">Read the ${tag} documentation</a></p>`));
  for (const file of files.filter((name) => /^docs\/assets\/[a-zA-Z0-9_.-]+$/.test(name))) {
    const out = join(root, file);
    await mkdir(join(root, 'docs', 'assets'), { recursive: true });
    await writeFile(out, git('show', `${tag}:${file}`, { binary: true }));
  }
}
