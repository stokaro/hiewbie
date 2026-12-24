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

## The tours and their screens

The walkthrough and the pages under "How do I do this?" show tours. A tour is a
sequence of keys on the sample ELF file that the web editor offers.
`src/data/tours.json` has them:

| Field | Meaning |
| --- | --- |
| `options` | The options of the command line |
| `file` | Another name for the sample |
| `steps` | An `id` and the `keys` of each step. A leading `"` marks typed text |
| `files` | What the tour must leave in a file: `text`, or `bytes` in hexadecimal at the offset `at` |

`scripts/capture.py` runs the native program, presses the keys and stores the
frame after each step as text and colors in `src/data/screens`. A step with
`"screen": false` has no stored frame, for a message with a temporary path.

```mdx
<Step tour="search" at="hit" label="What the figure shows, for a screen reader">
  The caption.
</Step>
```

`Step` writes the keys from `tours.json`, so the text cannot differ from what
ran. Without a `label` it shows the keys and the text, but no figure.

```sh
cargo build --package hiewbie
python3 docs/site/scripts/capture.py target/debug/hiewbie
python3 docs/site/scripts/capture.py --check target/debug/hiewbie
```

The jobs `Native · x86_64-unknown-linux-gnu` and `Native · aarch64-apple-darwin`
run the check. It fails when a frame or a written file differs. Look at the
difference, correct the page if the program changed on purpose, and capture the
screens again.

## Checks

CI runs these on every change of the site, the inventories or the README:

```sh
npm test                 # the scripts, and every step of a tour is on a page
npm run check:keys       # keys.json matches the inventories
npm run build
npm run check:links      # internal links, fragments and files
npm run check:browser    # lookup, search, both themes, desktop and phone
```

The browser check uses the installed Google Chrome, or the program in `CHROME`.
It also runs [axe](https://github.com/dequelabs/axe-core) for the WCAG 2.1 A and
AA rules.
