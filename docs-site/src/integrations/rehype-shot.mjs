// @ts-check
/**
 * Turns the Markdown image `![alt](shot:<id>)` (alone in its paragraph) into a screenshot figure (files made by
 * scripts/capture-site-media.mjs: /media/shots/<id>-light.webp|png and <id>-dark.webp).
 *
 * One picture holds both themes: a dark source chosen by `prefers-color-scheme`, a light source and the light PNG as the fallback, so a visitor
 * downloads one of the two. The inline script of src/data/shot-theme.mjs moves the dark source's media condition when the theme chosen on the
 * site differs from the system's.
 *
 * Run it before rehype-base-path: the URLs it writes are root-relative and get the site's base path from that plugin.
 */

const SHOT_SIZE = { width: 1280, height: 800 };
const SCHEME = "shot:";

/**
 * @param {string} tagName
 * @param {Record<string, unknown>} properties
 * @param {unknown[]} [children]
 */
const el = (tagName, properties, children = []) => ({ type: "element", tagName, properties, children });

/** @param {string} id @param {string} alt */
function figure(id, alt) {
  const stem = `/media/shots/${id}`;
  return el("figure", { className: ["eo-shot"] }, [
    el("picture", {}, [
      el("source", { srcSet: `${stem}-dark.webp`, type: "image/webp", media: "(prefers-color-scheme: dark)", dataEoDark: "" }),
      el("source", { srcSet: `${stem}-light.webp`, type: "image/webp" }),
      el("img", { src: `${stem}-light.png`, alt, loading: "lazy", decoding: "async", ...SHOT_SIZE }),
    ]),
  ]);
}

/** @param {any} node the shot image of a paragraph, or null */
const shotImage = (node) => {
  const only = node.type === "element" && node.tagName === "p" && node.children.length === 1 ? node.children[0] : null;
  return only?.type === "element" && only.tagName === "img" && String(only.properties?.src ?? "").startsWith(SCHEME) ? only : null;
};

export default function rehypeShot() {
  /** @param {any} node */
  const visit = (node) => {
    if (!Array.isArray(node.children)) return;
    node.children = node.children.map((/** @type {any} */ child) => {
      const image = shotImage(child);
      return image ? figure(String(image.properties.src).slice(SCHEME.length), String(image.properties.alt ?? "")) : child;
    });
    node.children.forEach(visit);
  };
  /** @param {any} tree */
  return (tree) => visit(tree);
}
