/* The version menu of the documentation.
 *
 * There is one copy of this file, beside versions.json, and the pages of every
 * version load it. So a change of it also reaches the pages of old releases. A
 * version has only the place for the menu (src/components/VersionPicker.astro):
 *
 *   <div class="version-picker" data-version-picker data-current="v0.2.0">
 *     <span class="version-picker__current">v0.2.0</span>
 *   </div>
 *
 * The text inside is what a reader sees before this script runs, or without it.
 *
 * Each version in the menu is a link to the same page in that version, or to
 * its start page when the page does not exist there. A release without a site
 * has the address of its files in the index.
 *
 * A page of an older release also gets a note at its top, because a reader who
 * comes from a search engine may not look at the menu.
 *
 * Adapted from the documentation of Ptah, docs/site/public/version-picker.js at
 * 5b0b6cce58ba0bc618b23990b9c26d174b3b9268 (MIT, github.com/stokaro/ptah).
 *
 * This is a plain script without a build step and imports, because old releases
 * load it through a tag that nobody can change.
 */
(function () {
  'use strict';

  var MOUNT = '[data-version-picker]';
  var READY = 'data-version-picker-ready';
  var EDGE = 'edge';
  var BANNER = 'version-banner';
  var RELEASE = /^v(\d+)\.(\d+)\.(\d+)$/;
  var mountCount = 0;
  // The folder of this file, which has all versions and their index.
  var ROOT = new URL('./', document.currentScript.src).pathname;

  function folder(slug) {
    return ROOT + encodeURIComponent(slug) + '/';
  }

  function element(tag, className, text) {
    var node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  // olderRelease reports whether `slug` is a release older than the release
  // `than`, comparing numbers rather than text: v0.10.0 is newer than v0.9.0.
  function olderRelease(slug, than) {
    var a = RELEASE.exec(slug || '');
    var b = RELEASE.exec(than || '');
    if (!a || !b) return false;
    for (var i = 1; i <= 3; i += 1) {
      var left = Number(a[i]);
      var right = Number(b[i]);
      if (left !== right) return left < right;
    }
    return false;
  }

  // The path of the page in its version, so a reader of /v0.2.0/guides/search/
  // comes to /v0.3.0/guides/search/.
  function pageBelow(versionBase) {
    var path = window.location.pathname;
    if (path.indexOf(versionBase) === 0) path = path.slice(versionBase.length);
    return path.replace(/^\/+/, '');
  }

  // The index lists edge first and then the releases, the newest first. A
  // version that is not in it, such as a local build, goes to the top, so the
  // menu never says that the page belongs to another version.
  function entries(index, current) {
    var versions = index && Array.isArray(index.versions) ? index.versions : [];
    var list = [];
    var listed = false;
    for (var i = 0; i < versions.length; i += 1) {
      var version = versions[i];
      if (!version || typeof version.slug !== 'string') continue;
      if (version.slug === current) listed = true;
      list.push({
        slug: version.slug,
        released: typeof version.released === 'string' ? version.released : '',
        url: typeof version.url === 'string' ? version.url : '',
        latest: Boolean(index.latest) && version.slug === index.latest,
      });
    }
    if (!listed) list.unshift({ slug: current, released: '', url: '', latest: false });
    return list;
  }

  function Picker(mount) {
    this.mount = mount;
    this.current = mount.getAttribute('data-current');
    this.page = pageBelow(folder(this.current));
    this.versions = entries(null, this.current);
    this.targets = {};
    this.id = 'version-picker-' + (mountCount += 1);
    this.build();
    this.load();
  }

  Picker.prototype.build = function () {
    var self = this;
    var trigger = element('button', 'version-picker__trigger');
    trigger.type = 'button';
    trigger.setAttribute('aria-haspopup', 'dialog');
    trigger.setAttribute('aria-expanded', 'false');
    trigger.setAttribute('aria-controls', this.id);
    trigger.appendChild(element('span', 'sr-only', 'Documentation version: '));
    trigger.appendChild(element('span', 'version-picker__value', this.current));
    var caret = element('span', 'version-picker__caret', '▾');
    caret.setAttribute('aria-hidden', 'true');
    trigger.appendChild(caret);
    this.trigger = trigger;

    var panel = element('div', 'version-picker__panel');
    panel.id = this.id;
    panel.hidden = true;
    panel.tabIndex = -1;
    panel.setAttribute('role', 'dialog');
    panel.setAttribute('aria-label', 'Documentation versions');

    var search = element('div', 'version-picker__search');
    var icon = element('span', 'version-picker__search-icon');
    icon.setAttribute('aria-hidden', 'true');
    search.appendChild(icon);
    var input = element('input', 'version-picker__input');
    input.type = 'search';
    input.placeholder = 'Filter versions';
    input.autocomplete = 'off';
    input.spellcheck = false;
    input.setAttribute('aria-label', 'Filter versions');
    input.setAttribute('aria-controls', this.id + '-list');
    search.appendChild(input);
    panel.appendChild(search);
    this.input = input;

    this.list = element('div', 'version-picker__list');
    this.list.id = this.id + '-list';
    panel.appendChild(this.list);

    this.empty = element('p', 'version-picker__empty');
    this.empty.hidden = true;
    panel.appendChild(this.empty);

    this.status = element('p', 'sr-only');
    this.status.setAttribute('aria-live', 'polite');
    panel.appendChild(this.status);

    var hints = element('p', 'version-picker__hints');
    hints.setAttribute('aria-hidden', 'true');
    [['↑↓', 'move'], ['↵', 'open'], ['esc', 'close']].forEach(function (pair) {
      var hint = element('span');
      hint.appendChild(element('kbd', '', pair[0]));
      hint.appendChild(document.createTextNode(' ' + pair[1]));
      hints.appendChild(hint);
    });
    panel.appendChild(hints);
    this.panel = panel;

    this.mount.textContent = '';
    this.mount.appendChild(trigger);
    document.body.appendChild(panel);
    this.render();

    trigger.addEventListener('click', function () {
      if (self.isOpen()) self.close(false);
      else self.open(true);
    });
    trigger.addEventListener('keydown', function (event) {
      if (event.key === 'ArrowDown' && !self.isOpen()) {
        event.preventDefault();
        self.open(true);
      }
    });
    input.addEventListener('input', function () {
      self.filter();
    });
    panel.addEventListener('keydown', function (event) {
      self.keydown(event);
    });
    panel.addEventListener('click', function (event) {
      self.choose(event);
    });
    document.addEventListener('pointerdown', function (event) {
      if (self.isOpen() && !panel.contains(event.target) && !trigger.contains(event.target)) self.close(false);
    });
    panel.addEventListener('focusout', function (event) {
      var next = event.relatedTarget;
      if (next && !panel.contains(next) && next !== trigger) self.close(false);
    });
    // The keyboard of a phone changes the size of the window when the filter
    // takes the focus, so the menu moves and stays open.
    window.addEventListener('resize', function () {
      if (self.isOpen()) self.place();
    });
  };

  Picker.prototype.load = function () {
    var self = this;
    if (!window.fetch) return;
    window
      .fetch(ROOT + 'versions.json', { headers: { Accept: 'application/json' } })
      .then(function (response) {
        return response.ok ? response.json() : null;
      })
      .then(function (index) {
        if (!index) return;
        self.versions = entries(index, self.current);
        self.render();
        if (self.isOpen()) self.resolve();
        self.announce(index);
      })
      .catch(function () {
        // Without the index the menu has only the version of the page.
      });
  };

  // The address of the files of a release that has no site.
  Picker.prototype.files = function (slug) {
    var version = this.versions.filter(function (entry) {
      return entry.slug === slug;
    })[0];
    return version ? version.url : '';
  };

  // The page in `slug`, or the start page of that version when the page does
  // not exist there. Each version is asked once.
  Picker.prototype.target = function (slug) {
    var root = folder(slug);
    var candidate = root + this.page;
    if (this.targets[slug]) return this.targets[slug];
    if (this.files(slug)) {
      this.targets[slug] = Promise.resolve(this.files(slug));
    } else if (!this.page || !window.fetch) {
      this.targets[slug] = Promise.resolve(root);
    } else {
      this.targets[slug] = window
        .fetch(candidate, { method: 'HEAD' })
        .then(function (response) {
          return response.ok ? candidate : root;
        })
        .catch(function () {
          return root;
        });
    }
    return this.targets[slug];
  };

  // The note is the first child of <main>, where Starlight puts its own. It
  // appears after the newest release has answered, so its link always works.
  Picker.prototype.announce = function (index) {
    var self = this;
    var latest = typeof index.latest === 'string' ? index.latest : '';
    if (!olderRelease(this.current, latest)) return;
    var main = document.querySelector('main');
    if (!main || main.querySelector('.' + BANNER)) return;
    this.target(latest).then(function (href) {
      if (main.querySelector('.' + BANNER)) return;
      var home = href !== folder(latest) + self.page;
      var banner = element('div', BANNER);
      banner.setAttribute('role', 'note');
      banner.setAttribute('data-pagefind-ignore', '');
      var text = element('p', BANNER + '__text', 'This page describes ' + self.current + ', an older release. ');
      var link = element('a', BANNER + '__link', (home ? 'Go to ' : 'Read it for ') + latest + ', the newest release');
      link.href = href;
      text.appendChild(link);
      banner.appendChild(text);
      main.insertBefore(banner, main.firstChild);
    });
  };

  Picker.prototype.row = function (version) {
    var link = element('a', 'version-picker__option');
    link.href = version.url || folder(version.slug) + this.page;
    link.setAttribute('data-version', version.slug);
    var isCurrent = version.slug === this.current;
    if (isCurrent) link.setAttribute('aria-current', 'page');

    var mark = element('span', 'version-picker__mark', isCurrent ? '✓' : '');
    mark.setAttribute('aria-hidden', 'true');
    link.appendChild(mark);
    link.appendChild(element('span', 'version-picker__slug', version.slug));
    if (version.latest) link.appendChild(element('span', 'version-picker__badge', 'latest'));
    var detail = element('span', 'version-picker__meta');
    if (version.slug === EDGE) detail.textContent = 'the main branch';
    if (version.released) {
      var time = element('time', '', version.released);
      time.dateTime = version.released;
      detail.appendChild(time);
    }
    if (version.url) detail.appendChild(document.createTextNode(' on GitHub'));
    link.appendChild(detail);
    link.setAttribute('data-search', [version.slug, version.released, version.latest ? 'latest' : '', version.slug === EDGE ? 'main' : ''].join(' ').toLowerCase());

    var item = element('div', 'version-picker__item');
    item.appendChild(link);
    return { item: item, link: link, group: version.slug === EDGE ? 'development' : 'releases' };
  };

  // Each link starts at the same page in its version and is corrected when that
  // version answers. The question goes out when the menu opens, because most
  // readers never open it.
  Picker.prototype.resolve = function () {
    var self = this;
    this.links.forEach(function (link) {
      var slug = link.getAttribute('data-version');
      if (slug === self.current) return;
      self.target(slug).then(function (href) {
        link.href = href;
      });
    });
  };

  Picker.prototype.render = function () {
    this.list.textContent = '';
    this.links = [];
    this.groups = [];
    var groups = { development: null, releases: null };
    var titles = { development: 'In development', releases: 'Releases' };
    for (var i = 0; i < this.versions.length; i += 1) {
      var row = this.row(this.versions[i]);
      if (!groups[row.group]) {
        var section = element('div', 'version-picker__group');
        section.setAttribute('role', 'group');
        var title = element('p', 'version-picker__group-title', titles[row.group]);
        title.id = this.id + '-' + row.group;
        section.setAttribute('aria-labelledby', title.id);
        section.appendChild(title);
        this.list.appendChild(section);
        groups[row.group] = section;
        this.groups.push(section);
      }
      groups[row.group].appendChild(row.item);
      this.links.push(row.link);
    }
    this.filter();
  };

  Picker.prototype.visible = function () {
    return this.links.filter(function (link) {
      return !link.parentNode.hidden;
    });
  };

  Picker.prototype.filter = function () {
    var query = this.input.value.trim().toLowerCase();
    var shown = 0;
    for (var i = 0; i < this.links.length; i += 1) {
      var match = !query || this.links[i].getAttribute('data-search').indexOf(query) !== -1;
      this.links[i].parentNode.hidden = !match;
      if (match) shown += 1;
    }
    for (var g = 0; g < this.groups.length; g += 1) {
      this.groups[g].hidden = !this.groups[g].querySelector('.version-picker__item:not([hidden])');
    }
    this.empty.hidden = shown > 0;
    this.empty.textContent = shown > 0 ? '' : 'No version matches “' + this.input.value.trim() + '”';
    this.status.textContent = query ? shown + (shown === 1 ? ' version' : ' versions') : '';
  };

  Picker.prototype.isOpen = function () {
    return !this.panel.hidden;
  };

  // Below the button, and inside the window.
  Picker.prototype.place = function () {
    var box = this.trigger.getBoundingClientRect();
    var width = this.panel.offsetWidth;
    var left = Math.min(box.left, window.innerWidth - width - 8);
    this.panel.style.left = Math.max(8, left) + 'px';
    this.panel.style.top = box.bottom + 6 + 'px';
    this.panel.style.setProperty('--version-picker-room', window.innerHeight - box.bottom - 16 + 'px');
  };

  // `search` puts the caret in the filter. A touch screen gets the menu without
  // it, so that the keyboard stays closed.
  Picker.prototype.open = function (search) {
    this.panel.hidden = false;
    this.trigger.setAttribute('aria-expanded', 'true');
    this.place();
    this.resolve();
    var current = this.panel.querySelector('[aria-current="page"]');
    if (current) current.scrollIntoView({ block: 'nearest' });
    var coarse = window.matchMedia && window.matchMedia('(pointer: coarse)').matches;
    if (search && !coarse) this.input.focus();
    else this.panel.focus();
  };

  Picker.prototype.close = function (refocus) {
    if (!this.isOpen()) return;
    this.panel.hidden = true;
    this.trigger.setAttribute('aria-expanded', 'false');
    this.input.value = '';
    this.filter();
    if (refocus) this.trigger.focus();
  };

  Picker.prototype.keydown = function (event) {
    var links = this.visible();
    var at = links.indexOf(document.activeElement);
    var inInput = document.activeElement === this.input;
    if (event.key === 'Escape') {
      event.preventDefault();
      if (inInput && this.input.value) {
        this.input.value = '';
        this.filter();
      } else {
        this.close(true);
      }
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (links.length) links[at < 0 ? 0 : Math.min(at + 1, links.length - 1)].focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (at <= 0) this.input.focus();
      else links[at - 1].focus();
    } else if ((event.key === 'Home' || event.key === 'End') && !inInput && links.length) {
      event.preventDefault();
      links[event.key === 'Home' ? 0 : links.length - 1].focus();
    } else if (event.key === 'Enter' && inInput && links.length) {
      event.preventDefault();
      links[0].click();
    } else if (!inInput && event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      // Typing on the list goes to the filter, as it would in a menu.
      this.input.focus();
    }
  };

  // A plain click waits until the version has answered, so it never opens a page
  // that does not exist. A click for a new tab or window stays a plain link.
  Picker.prototype.choose = function (event) {
    var link = event.target.closest ? event.target.closest('a.version-picker__option') : null;
    if (!link) return;
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    var slug = link.getAttribute('data-version');
    if (slug === this.current) {
      this.close(true);
      return;
    }
    this.target(slug).then(function (href) {
      window.location.assign(href);
    });
  };

  function mount(node) {
    if (node.hasAttribute(READY)) return;
    if (!node.getAttribute('data-current')) return;
    node.setAttribute(READY, '');
    new Picker(node);
  }

  function start() {
    var nodes = document.querySelectorAll(MOUNT);
    for (var i = 0; i < nodes.length; i += 1) mount(nodes[i]);
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', start);
  } else {
    start();
  }
})();
