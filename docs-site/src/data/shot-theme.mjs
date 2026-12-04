// Inline script (a `head` entry of astro.config.mjs) that keeps the screenshots in step with the site's theme.
//  - A picture's dark `<source data-eo-dark>` carries `(prefers-color-scheme: dark)`, which is right while the theme follows the system. When the
//    theme chosen on the site differs (a light theme on a dark system, or the reverse), the condition becomes `all` or `not all`.
//  - A lazy tile (`<img data-eo-light data-eo-dark-src>`) gets the file of the theme as its `src`. A picture with a `<source>` is not used there:
//    WebKit's preload scanner fetches a matching source at once, lazy or not, and the gallery would load every tile at the first paint.
export const SHOT_THEME_SCRIPT = `(() => {
  const system = matchMedia('(prefers-color-scheme: dark)');
  const sync = () => {
    const dark = document.documentElement.dataset.theme === 'dark';
    const media = dark === system.matches ? '(prefers-color-scheme: dark)' : dark ? 'all' : 'not all';
    document.querySelectorAll('source[data-eo-dark]').forEach((source) => { if (source.media !== media) source.media = media; });
    document.querySelectorAll('img[data-eo-light]').forEach((img) => {
      const file = dark ? img.dataset.eoDarkSrc : img.dataset.eoLight;
      if (img.getAttribute('src') !== file) img.setAttribute('src', file);
    });
  };
  new MutationObserver(sync).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  system.addEventListener('change', sync);
  document.addEventListener('DOMContentLoaded', sync);
  sync();
})();`;
