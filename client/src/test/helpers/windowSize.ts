/**
 * Give the test window a size, for media queries as well as for `innerWidth` and `innerHeight`, and say so to whoever
 * listens. Returns what puts the old size back.
 */
export function setWindowSize(width: number, height: number): () => void {
  const before = { width: window.innerWidth, height: window.innerHeight };
  // Happy DOM takes a media query for one that did not match until the first resize tells it otherwise, and would
  // leave out the change to "no match".
  window.dispatchEvent(new Event("resize"));
  window.innerWidth = width;
  window.innerHeight = height;
  window.dispatchEvent(new Event("resize"));
  return () => setWindowSize(before.width, before.height);
}
