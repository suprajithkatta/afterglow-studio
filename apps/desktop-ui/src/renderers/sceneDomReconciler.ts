/**
 * Renderers remain simple, deterministic HTML scene producers. Within a stable
 * transition key, reuse live DOM nodes and patch only changed attributes/text.
 * This preserves CSS animation identity, focus and delegated input targets.
 */
const identityAttributes = ["id", "data-key", "data-hero-key", "data-verci-word", "data-action",
  "data-nf-dismiss", "data-nf-restore"] as const;

function compatible(a: Node, b: Node): boolean {
  if (a.nodeType !== b.nodeType) return false;
  if (a.nodeType !== Node.ELEMENT_NODE) {
    return a.nodeType === Node.TEXT_NODE || a.nodeType === Node.COMMENT_NODE;
  }
  const old = a as Element, next = b as Element;
  if (old.localName !== next.localName || old.namespaceURI !== next.namespaceURI) return false;
  const heroKey = old.getAttribute("data-hero-key");
  for (const key of identityAttributes) {
    // In rolling lyric scenes the absolute line:word key is the identity;
    // data-verci-word only marks the current line for scoped inspection.
    if (key === "data-verci-word" && heroKey && heroKey === next.getAttribute("data-hero-key")) continue;
    if (old.getAttribute(key) !== next.getAttribute(key)) return false;
  }
  return true;
}

function reconcileNode(old: Node, next: Node): boolean {
  if (!compatible(old, next)) return false;
  if (old.nodeType === Node.ELEMENT_NODE) {
    const oldEl = old as Element, nextEl = next as Element;
    // Namespace awareness is needed for inline SVG scenes.
    for (let i = oldEl.attributes.length - 1; i >= 0; i--) {
      const a = oldEl.attributes.item(i)!;
      if (!nextEl.hasAttributeNS(a.namespaceURI, a.localName)) oldEl.removeAttributeNS(a.namespaceURI, a.localName);
    }
    for (let i = 0; i < nextEl.attributes.length; i++) {
      const a = nextEl.attributes.item(i)!;
      if (oldEl.getAttributeNS(a.namespaceURI, a.localName) !== a.value) {
        oldEl.setAttributeNS(a.namespaceURI, a.name, a.value);
      }
    }
    return reconcileChildren(old, next);
  }
  if (old.nodeValue !== next.nodeValue) old.nodeValue = next.nodeValue;
  return true;
}

/** Only explicit, globally scoped hero keys opt into list reconciliation. */
function heroChildren(parent: Node): Map<string, Element> | null {
  const children = new Map<string, Element>();
  for (let child = parent.firstChild; child; child = child.nextSibling) {
    if (child.nodeType !== Node.ELEMENT_NODE) return null;
    const element = child as Element;
    const key = element.getAttribute("data-hero-key");
    if (!key || children.has(key)) return null;
    children.set(key, element);
  }
  return children.size ? children : null;
}

function reconcileHeroChildren(oldParent: Node, nextParent: Node): boolean {
  const previous = heroChildren(oldParent), next = heroChildren(nextParent);
  if (!previous || !next) return false;
  // Remove only departed words first. Remaining nodes ordinarily stay in
  // place when the scrolling window moves; append/insert arriving words.
  for (const [key, old] of previous) {
    if (!next.has(key)) old.remove();
  }
  let cursor = oldParent.firstChild;
  for (const [key, element] of next) {
    const old = previous.get(key);
    let current: Node;
    if (old && reconcileNode(old, element)) current = old;
    else {
      current = element;
      if (old?.parentNode === oldParent) {
        if (cursor === old) cursor = old.nextSibling;
        old.remove();
      }
    }
    if (current !== cursor) oldParent.insertBefore(current, cursor);
    cursor = current.nextSibling;
  }
  return true;
}

/** Sync sibling lists positionally; rolling word lists may insert/remove by explicit key. */
function reconcileChildren(oldParent: Node, nextParent: Node): boolean {
  // Check the first child before allocating maps: ordinary nested typography
  // remains on the lightweight positional path.
  const firstOld = oldParent.firstChild as Element | null;
  const firstNext = nextParent.firstChild as Element | null;
  if (firstOld?.nodeType === Node.ELEMENT_NODE && firstNext?.nodeType === Node.ELEMENT_NODE &&
      firstOld.hasAttribute("data-hero-key") && firstNext.hasAttribute("data-hero-key")) {
    if (reconcileHeroChildren(oldParent, nextParent)) return true;
  }
  let old = oldParent.firstChild, next = nextParent.firstChild;
  while (old && next) {
    if (!reconcileNode(old, next)) return false;
    old = old.nextSibling;
    next = next.nextSibling;
  }
  return old === null && next === null;
}

interface StyleFrame {
  chunks: string[];
  values: string[];
}

function styleFrame(html: string): StyleFrame | null {
  const values: string[] = [], chunks: string[] = [];
  let cursor = 0;
  // Renderers emit trusted, double-quoted inline style attributes. Any entity
  // or unexpected syntax takes the normal browser-parser reconciliation path.
  const styleAttributes = /\sstyle="([^"]*)"/g;
  for (let match = styleAttributes.exec(html); match; match = styleAttributes.exec(html)) {
    const value = match[1];
    if (value.includes("&")) return null;
    const start = match.index + match[0].length - 1 - value.length;
    chunks.push(html.slice(cursor, start));
    values.push(value);
    cursor = start + value.length;
  }
  if (!values.length) return null;
  chunks.push(html.slice(cursor));
  return { chunks, values };
}

/** Match already verified static chunks without rebuilding/copying the full skeleton. */
function matchStyleFrame(html: string, chunks: readonly string[]): string[] | null {
  const values: string[] = [];
  let cursor = 0;
  for (let i = 0; i < chunks.length - 1; i++) {
    const chunk = chunks[i];
    if (!html.startsWith(chunk, cursor)) return null;
    cursor += chunk.length;
    const end = html.indexOf('"', cursor);
    if (end < 0) return null;
    const value = html.slice(cursor, end);
    if (value.includes("&")) return null;
    values.push(value);
    cursor = end;
  }
  const tail = chunks[chunks.length - 1];
  return cursor + tail.length === html.length && html.startsWith(tail, cursor) ? values : null;
}

export class SceneDomReconciler {
  private template: HTMLTemplateElement | null = null;
  private styleCache: { chunks: string[]; nodes: Element[] } | null = null;

  private rememberStyles(layer: HTMLElement, frame: StyleFrame | null): void {
    this.styleCache = null;
    if (!frame) return;
    const nodes = Array.from(layer.querySelectorAll("[style]"));
    // Confirm the parsed DOM and lexical style values correspond exactly. This
    // prevents accidental fast-path matches inside text, escaped attributes, or
    // nonstandard markup. A failed check simply leaves the safe parser path.
    if (nodes.length !== frame.values.length ||
      nodes.some((node, index) => node.getAttribute("style") !== frame.values[index])) return;
    this.styleCache = { chunks: frame.chunks, nodes };
  }

  commit(layer: HTMLElement, html: string, sameScene: boolean): void {
    if (!sameScene) {
      layer.innerHTML = html;
      this.rememberStyles(layer, styleFrame(html));
      return;
    }
    const cached = this.styleCache;
    const values = cached ? matchStyleFrame(html, cached.chunks) : null;
    if (values && cached && cached.nodes.length === values.length &&
      cached.nodes.every(node => layer.contains(node))) {
      // Most animation frames change only inline transform/opacity/filter.
      // Avoid HTML parsing and structural traversal entirely when the verified
      // scene skeleton (including all semantic keys and text) is unchanged.
      for (let i = 0; i < cached.nodes.length; i++) {
        const node = cached.nodes[i];
        if (node.getAttribute("style") !== values[i]) node.setAttribute("style", values[i]);
      }
      return;
    }
    // Parsing stays detached: no intermediate layouts or inserted animation
    // nodes. In the usual same-tree case only changing style/text reaches DOM.
    const template = this.template ??= layer.ownerDocument.createElement("template");
    template.innerHTML = html;
    if (!reconcileChildren(layer, template.content)) {
      // Keyed reconciliation can already have moved some template nodes
      // before a later incompatible sibling fails. Reparse this rare
      // structural fallback so the replacement always contains every node.
      layer.innerHTML = html;
    }
    this.rememberStyles(layer, styleFrame(html));
  }
}
