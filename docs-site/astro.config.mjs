// @ts-check
import { defineConfig, passthroughImageService } from "astro/config";
import starlight from "@astrojs/starlight";
import internalLinks from "./src/integrations/internal-links.mjs";
import rehypeBasePath from "./src/integrations/rehype-base-path.mjs";
import rehypeShot from "./src/integrations/rehype-shot.mjs";
import { SHOT_THEME_SCRIPT } from "./src/data/shot-theme.mjs";
import rehypeTableWrap from "./src/integrations/rehype-table-wrap.mjs";
import { codeBlockLocale } from "./src/data/code-block-locale";
import { NAV } from "./src/data/nav";

// Canonical GitHub Pages project URL. The site is served under /easyoffice, so
// Starlight, raw head assets, and Markdown links all emit the /easyoffice prefix.
const SITE_ORIGIN = "https://aquilaxk.github.io";
const BASE_PATH = "/easyoffice";
const SITE_URL = `${SITE_ORIGIN}${BASE_PATH}`;
const GITHUB_URL = "https://github.com/AquilaXk/easyoffice";

// NOTE: the WebSite / SoftwareApplication JSON-LD deliberately does NOT live here.
// Google only reads site-name markup from the home page of a site, and a global
// `head` entry would replay one `#website` entity (with the root `url`) on every
// docs page and every locale. Duplicated, conflicting WebSite objects are exactly
// what makes Google fall back to the host domain for the site name.
// The markup is emitted once per locale home page from `src/components/SiteJsonLd.astro`.

// The sidebar, the header dropdowns and the landing map all read src/data/nav.ts.
const sidebar = NAV.map((group) => ({
  label: group.label.ko,
  translations: { en: group.label.en },
  items: group.links.map((link) => ({
    label: link.label.ko,
    translations: { en: link.label.en },
    slug: link.slug,
  })),
}));

export default defineConfig({
  site: SITE_ORIGIN,
  base: BASE_PATH,
  trailingSlash: "ignore",
  // The image service never loads `sharp`: its prebuilt libvips binaries are LGPL, so package.json replaces
  // the optional `sharp` dependency of astro with a permissive stand-in (see overrides). Images are shipped
  // as they are, so keep them small in src/assets.
  image: { service: passthroughImageService() },
  markdown: {
    // rehypeShot writes root-relative /media URLs; rehypeBasePath puts the base path in front of them.
    rehypePlugins: [rehypeShot, [rehypeBasePath, BASE_PATH], rehypeTableWrap],
  },
  // lightningcss merges animation-timeline into the `animation` shorthand,
  // which Chrome cannot parse — the scroll-driven animations die silently.
  vite: { build: { cssMinify: "esbuild" } },
  integrations: [
    starlight({
      title: "EasyOffice",
      description:
        "문서·시트·슬라이드·PDF·한글을 한 앱에서 여는 오프라인 올인원 오피스. macOS · Windows · Linux에서 실행하는 Rust 엔진 + Tauri v2 데스크톱 앱.",
      logo: {
        src: "./src/assets/logo.png",
        alt: "EasyOffice",
        replacesTitle: false,
      },
      favicon: "/favicon.ico",
      customCss: [
        "@fontsource-variable/geist",
        "@fontsource-variable/geist-mono",
        "wanted-sans/fonts/webfonts/variable/split/WantedSansVariable.css",
        "./src/styles/custom.css",
        "./src/styles/site-theme.css",
        "./src/styles/media.css",
      ],
      components: {
        Header: "./src/components/Header.astro",
        Footer: "./src/components/Footer.astro",
        PageTitle: "./src/components/PageTitle.astro",
      },
      head: [
        // Screenshot pictures: the dark source follows the site's theme (see src/data/shot-theme.mjs).
        { tag: "script", content: SHOT_THEME_SCRIPT },
        // Google favicon guidelines: PNG at a multiple of 48px, exposed via rel="icon".
        { tag: "link", attrs: { rel: "icon", type: "image/png", sizes: "192x192", href: `${BASE_PATH}/favicon.png` } },
        { tag: "link", attrs: { rel: "apple-touch-icon", href: `${BASE_PATH}/favicon.png` } },
        { tag: "meta", attrs: { property: "og:image", content: `${SITE_URL}/og.png` } },
        { tag: "meta", attrs: { property: "og:image:width", content: "1600" } },
        { tag: "meta", attrs: { property: "og:image:height", content: "1000" } },
        { tag: "meta", attrs: { name: "twitter:card", content: "summary_large_image" } },
        { tag: "meta", attrs: { name: "twitter:image", content: `${SITE_URL}/og.png` } },
        { tag: "meta", attrs: { name: "color-scheme", content: "light dark" } },
        { tag: "meta", attrs: { name: "theme-color", media: "(prefers-color-scheme: light)", content: "#ffffff" } },
        { tag: "meta", attrs: { name: "theme-color", media: "(prefers-color-scheme: dark)", content: "#0a0a0a" } },
      ],
      social: [
        { icon: "github", label: "GitHub", href: GITHUB_URL },
      ],
      editLink: {
        baseUrl: `${GITHUB_URL}/edit/main/docs-site/`,
      },
      lastUpdated: true,
      expressiveCode: { getBlockLocale: ({ file }) => codeBlockLocale(file) },
      // Korean at the site root; English under /en.
      defaultLocale: "root",
      locales: {
        root: { label: "한국어", lang: "ko" },
        en: { label: "English", lang: "en" },
      },
      sidebar,
    }),
    // Runs after Starlight has written the site: refuses a build with a broken internal link.
    internalLinks(),
  ],
});
