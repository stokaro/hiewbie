// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { EDGE } from './scripts/versions.mjs';

// Each version has its own folder on the site: edge for the main branch, and
// the tag of a release.
const version = process.env.DOCS_VERSION || EDGE;

export default defineConfig({
  site: 'https://docs.hiewbie.com',
  base: `/${version}/`,
  trailingSlash: 'always',
  // The fonts are in web/assets, outside this folder.
  vite: { server: { fs: { allow: ['../..'] } } },
  integrations: [
    starlight({
      title: 'hiewbie docs',
      logo: { src: './public/favicon.svg', alt: '' },
      favicon: '/favicon.svg',
      social: [{ icon: 'github', label: 'GitHub', href: 'https://github.com/stokaro/hiewbie' }],
      // The files of a release do not change.
      editLink: version === EDGE ? { baseUrl: 'https://github.com/stokaro/hiewbie/edit/main/docs/site/' } : undefined,
      components: { SiteTitle: './src/components/SiteTitle.astro' },
      customCss: ['./src/styles/fonts.css', './src/styles/theme.css'],
      sidebar: [
        {
          label: 'Start here',
          items: [
            { label: 'Contents', slug: 'index' },
            { label: 'Compared with HIEW', slug: 'hiew/beyond' },
            { label: 'Install or build', slug: 'start/install' },
            { label: 'Read the screen', slug: 'start/screen' },
            { label: 'Your first session', slug: 'start/first-session' },
          ],
        },
        {
          label: 'Coming from HIEW',
          items: [
            { label: 'Settings of HIEW', slug: 'hiew' },
            { label: 'Common tasks', slug: 'hiew/tasks' },
            { label: 'HEM modules', slug: 'hiew/modules' },
          ],
        },
        {
          label: 'How do I do this?',
          items: [
            { label: 'Find text and bytes', slug: 'guides/search' },
            { label: 'Work with a block', slug: 'guides/blocks' },
            { label: 'Read text in another encoding', slug: 'guides/encodings' },
            { label: 'Name and comment code', slug: 'guides/names' },
            { label: 'Calculate an address', slug: 'guides/calculator' },
            { label: 'Save, undo and recover', slug: 'guides/saving' },
            { label: 'Repeat keys with a macro', slug: 'guides/macros' },
            { label: 'Work with an AI assistant', slug: 'guides/assistant' },
          ],
        },
        {
          label: 'Keys',
          items: [
            { label: 'What does this key do?', slug: 'reference/keys' },
            { label: 'Function keys in windows', slug: 'reference/window-keys' },
            { label: 'Keys by task', slug: 'reference/more-keys' },
          ],
        },
        {
          label: 'Reference',
          items: [
            { label: 'Command line', slug: 'reference/command-line' },
            { label: 'Settings', slug: 'reference/settings' },
            { label: 'Messages and what to do', slug: 'reference/messages' },
            { label: 'Systems and limits', slug: 'reference/systems' },
            { label: 'Glossary', slug: 'reference/glossary' },
          ],
        },
        {
          label: 'Plugins',
          items: [
            { label: 'What a plugin can do', slug: 'plugins' },
            { label: 'Install and run a plugin', slug: 'plugins/use' },
            { label: 'Write your first plugin', slug: 'plugins/first' },
            { label: 'Use another language', slug: 'plugins/languages' },
            { label: 'Plugin catalog', slug: 'plugins/gallery' },
            { label: 'Plugin reference', slug: 'plugins/reference' },
          ],
        },
        {
          label: 'In the repository',
          items: [
            { label: 'Command guide', link: 'https://github.com/stokaro/hiewbie/blob/main/docs/commands.md' },
            { label: 'Differences from HIEW', link: 'https://github.com/stokaro/hiewbie/blob/main/docs/ux-deviations.md' },
          ],
        },
      ],
    }),
  ],
});
