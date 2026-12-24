# The documentation site

The user documentation of hiewbie, built with [Astro](https://astro.build/) and
[Starlight](https://starlight.astro.build/). It needs Node.js 24 or later.

```sh
cd docs/site
npm ci --ignore-scripts
npm run dev        # http://localhost:4321, updates while you write
```

`npm run build` writes the site to `dist`, and `npm run preview` serves that
folder. The search works only in the built site.

## Pages

The pages are in `src/content/docs`. The sidebar is in `astro.config.mjs`. The
fonts come from `web/assets`, and the colors are those of hiewbie.com
(`src/styles/theme.css`).

## The key lookup

`src/data/keys.json` is generated. It joins the inventories that the program's
tests write with the notes in `src/data/key-notes.mjs`:

| Source | Contents |
| --- | --- |
| `docs/reference/native-document-functions.md` | Function keys of the six views, Enter, Esc and Backspace |
| `docs/reference/native-dialog-functions.md` | Function keys of the windows |
| `README.md`, Current controls | Keys by task |
| `src/data/key-notes.mjs` | Effect, example, search words and related keys of each action |

After a change of a key, update the inventory with the program's test, then run:

```sh
npm run keys
```

The command fails when an action has no note or a note has no action. Write the
note for a reader who does not know the program: what changes on the screen or in
the file, not how the code does it.

## The screens

The figures are frames of the native program, stored as text and colors in
`src/data/screens`. The scenes are in `scripts/capture.py`. They show the sample
ELF file that the web editor offers.

```sh
cargo build --package hiewbie
python3 docs/site/scripts/capture.py target/debug/hiewbie
python3 docs/site/scripts/capture.py --check target/debug/hiewbie
```

## Checks

CI runs these on every change of the site, the inventories or the README:

```sh
npm test                 # the scripts
npm run check:keys       # keys.json matches the inventories
npm run build
npm run check:links      # internal links, fragments and files
npm run check:browser    # lookup, search, both themes, desktop and phone
```

The browser check uses the installed Google Chrome, or the program in `CHROME`.
It also runs [axe](https://github.com/dequelabs/axe-core) for the WCAG 2.1 A and
AA rules.
