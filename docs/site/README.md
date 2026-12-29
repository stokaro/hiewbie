# The documentation site

The user documentation of hiewbie, built with [Astro](https://astro.build/) and
[Starlight](https://starlight.astro.build/). It needs Node.js 24 or later.

```sh
cd docs/site
npm ci --ignore-scripts
npm run dev        # http://localhost:4321/edge/, updates while you write
```

`npm run build` writes the site to `dist`, and `npm run preview` serves it at
<http://127.0.0.1:4321/> as docs.hiewbie.com does, with the home page and the version
menu. `edge` is the only version there. The search works only in the built site.

## Pages

The pages are in `src/content/docs`. The sidebar is in `astro.config.mjs`. The
fonts come from `web/assets`, and the colors are those of hiewbie.com
(`src/styles/theme.css`).

Write a link as `/guides/search/`. `src/middleware.mjs` puts the folder of the version
in front of it. In a release it also leads the links to `blob/main`, `raw/main` and
`tree/main` in the repository to the files of that release.

## Versions

`docs.hiewbie.com` serves `edge` from `main`, each published stable release at
its tag, and a copy of the newest included release at `/latest/`. The home page
and version menu link to `edge` and `latest`. Older documentation stays
available at its numbered address. A versionless page address opens in `edge`.
To omit a release, add its tag to [`excluded-releases.json`](excluded-releases.json).

The home page is above the versions, and the title in the header leads to it. It is
`src/pages/home.astro`, so the development server has it at `/edge/home/`.
`scripts/versions.mjs` moves it to the root and writes the list of versions into it. The
folder of a version starts with its contents, `src/content/docs/index.mdx`.

```sh
npm run build
node scripts/versions.mjs /tmp/documentation
```

This puts `dist` into `edge`, builds published releases from their tags, and writes
`versions.json` with the full inventory. It renders the tagged Markdown for
releases that predate Starlight. `npm run preview -- /tmp/documentation` serves
this directory, including old releases.

Each real `edge` article has its own canonical URL. Numbered pages in the
newest release point at their `/latest/` addresses. An older article points at
`/latest/` when its rendered title and body match the latest article at that
path. Changed and removed pages keep their numbered canonical. The root sitemap
lists the canonical pages, and `robots.txt` points to it.

The menu is `public/version-picker.js` with its styles. The pages of all versions load
the one copy at the root of the site, so a change of it also reaches the old releases.
Keep it a plain script, and keep the attributes that it reads from
`src/components/VersionPicker.astro`. It is adapted from the documentation of
[Ptah](https://github.com/stokaro/ptah) (MIT).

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
| `copies` | Files of the repository that the folder of the sample also has |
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
run the check, and the one of the plugin sessions below. It fails when a frame or a written file differs. Look at the
difference, correct the page if the program changed on purpose, and capture the
screens again.

## The plugin pages

`src/data/plugins.json` is generated from the sources. A change of an example
plugin or of the plugin interface needs:

```sh
npm run plugins
```

| Source | Contents |
| --- | --- |
| `examples/plugins/inventory.json` | The examples of the gallery, with their commands and recordings |
| The manifest, the README and the `.hxe` file of each plugin | Its name, its first sentence, the lines and functions that it uses |
| `crates/hiewbie-plugin/src`, `crates/hiewbie-core/src/extensions.rs` | The functions, the records of a report and of a pixels view, and the manifest lines that the program accepts |
| `src/data/plugin-notes.mjs` | What each of them does |

The command fails when the program accepts something without a note, or a note
describes something that the program does not have.

The first plugin is the project `examples/first-plugin/selected-bytes`. The page
shows its files, and `src/data/sessions.json` has the commands of the page with
their output. This runs them all in a new folder, in the order of the page:

```sh
cargo build --package hiewbie --package hiewbie-hxe
python3 docs/site/scripts/sessions.py target/debug
python3 docs/site/scripts/sessions.py --check target/debug
```

The same plugin in other languages is in `examples/first-plugin/languages`, and
`src/data/languages.json` has the command that builds each one. This builds them, runs each
plugin and compares its report:

```sh
python3 docs/site/scripts/languages.py target/debug c cpp zig assemblyscript wat
python3 docs/site/scripts/languages.py --containers target/debug go swift d
```

The job `Native · x86_64-unknown-linux-gnu` does this for C, C++, AssemblyScript and WAT. The images
of the other compilers have gigabytes, so run those by hand after a change of the page or of the
plugin interface.

A session with `"build": true` prints the size or the digest of the built file.
They differ between systems, so the check leaves them out.

## The pages for HIEW users

These pages read the repository while the site is built:

| Page | Source | The build fails when |
| --- | --- | --- |
| All of them | `docs/ux-deviations.md` | `<Decided ids="H01-04" />` names a decision that is not approved |
| Settings of HIEW | `docs/evidence/hiew-8.63-settings-inventory.json` | A setting has no text in `src/data/hiew-settings-notes.mjs` |
| HEM modules | `docs/evidence/hem` | A tested module has no text in `src/data/hem-notes.mjs` |

A new decision does not have to be on these pages. Put it there when a HIEW user
meets the difference in ordinary work. The page of the settings imports
`examples/settings/example.ini` as `hiew8.ini` with `sessions.py`, like the commands of the first
plugin.

## The reference pages

| Page | Where its facts come from |
| --- | --- |
| Command line | The commands of the page in `src/data/sessions.json`, with `hiewbie --help` |
| Settings | The file that `hiewbie --write-config` writes, joined with `src/data/settings-notes.mjs`. A field without a note stops the build |
| Messages | Written by hand. `npm test` looks for each message in the sources of the program |

## Beyond HIEW

`src/content/docs/hiew/beyond.mdx` tells HIEW users what differs on purpose. The
[register](../ux-deviations.md) stays the record of the decisions, and the page only
links to it. A change of an intentional difference needs these steps in one pull
request:

1. Update the entry in the register, with the compared version, the keys to repeat it and the test.
2. When the owner has approved it and a reader meets it in daily work, write it on the
   page: first what the reader gains, then what HIEW 8.63 does. `<Decided ids="…" />`
   adds the link, and the build fails when an ID is not approved.
3. Correct the other pages that describe the same key or window.
4. A proposal, a declined difference and a missing function do not go on this page.
   Missing functions are in the [compatibility status](../compatibility-status.md).

The pages have versions, so a release keeps the text that was true for it.

## Links from the program

The web editor links a topic as `https://docs.hiewbie.com/go/#search`. The page
`/go/` opens the page of the topic, and shows the guide index for an unknown one. The
name after `#` stays in the browser. A link never contains a file name, a path, bytes
or a selection.

`src/data/topics.json` has the names. They are public: keep a name when its page
moves, and change only the `path`. `documentationTopics` in `web/terminal.mjs` says
which window of the editor links which topic.

## Publishing

The **WASM deployment** workflow publishes [docs.hiewbie.com](https://docs.hiewbie.com/)
and the browser editor when the documentation checks pass on `main` or a stable
release finishes publication and verification. It also supports manual dispatch. See
[Hosted development editor](../build-and-release.md#hosted-development-editor).

## Checks

CI runs the first one on every pull request, because the tests read documents and
sources from the whole repository. It needs no installed packages. The others run on
every change of the site and of the files that its data comes from:

```sh
npm test                 # the scripts, and every step of a tour is on a page
npm run check:keys       # keys.json matches the inventories
npm run check:plugins    # plugins.json matches the plugins and the interface
npm run build
npm run check:links      # internal links, fragments and files
npm run check:browser    # lookup, search, topics, versions, both themes, desktop and phone
```

The browser check serves the pages through `online-worker.mjs`, so a page that the
content policy breaks fails too.

The browser check uses the installed Google Chrome, or the program in `CHROME`.
It also runs [axe](https://github.com/dequelabs/axe-core) for the WCAG 2.1 A and
AA rules.
