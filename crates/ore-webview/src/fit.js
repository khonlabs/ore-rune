// Fits a page to its view, giving way as Ore's own drawing does (ore-layout, ore-page) and stopping as soon
// as it fits: as the page says; then with its lines let wrap and its longest words break; then drawn
// smaller; and past that it scrolls across. Only the widths a page sets aren't given way in: it is drawn
// smaller for those, in the shape its sender gave it.

// How wide a word is kept whole where a page gives way: a long one, but no address. As wide as Ore keeps
// one itself (ore-layout's LONGEST_KEPT).
const LONGEST_KEPT = 160;

// How small a page is drawn to fit before it scrolls across instead: as small as Ore draws one itself
// (ore-page's SMALLEST).
const SMALLEST = 0.6;

// The words measured: no shorter one comes to LONGEST_KEPT, but in type larger than most headlines'.
const LONG_WORD = /\S{8,}/g;

const spills = () => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1;

const draw = (zoom) => document.body.style.setProperty('zoom', zoom, 'important');

// The box whose lines `text` is in.
const boxOf = (text) => {
  let box = text.parentElement;
  while (box !== document.body && ['inline', 'contents'].includes(getComputedStyle(box).display)) box = box.parentElement;
  return box;
};

// Whether `text` holds a word wider than one is kept whole.
const hasLongWord = (text) => {
  const range = document.createRange();
  return [...text.data.matchAll(LONG_WORD)].some(({ index, 0: word }) => {
    range.setStart(text, index);
    range.setEnd(text, index + word.length);
    return range.getBoundingClientRect().width > LONGEST_KEPT;
  });
};

// Lets the page's lines wrap and its long words break. A box that holds one, marked `data-ore-breaks`,
// still asks for the room a word is kept whole in, so no column comes down to a letter's width. Ore's
// styles for both are in page.rs.
const giveWay = () => {
  const boxes = new Map();
  const texts = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (texts.nextNode()) {
    const box = boxOf(texts.currentNode);
    if (boxes.has(box) || !hasLongWord(texts.currentNode)) continue;
    boxes.set(box, Math.min(parseFloat(getComputedStyle(box).width), LONGEST_KEPT));
  }
  for (const [box, width] of boxes) {
    box.style.setProperty('--ore-kept', `${width}px`);
    box.toggleAttribute('data-ore-breaks', true);
  }
  document.documentElement.toggleAttribute('data-ore-gives', true);
};

// Draws the page as small as it takes to fit, down to SMALLEST. What lies in the middle of the page moves as
// that changes and lines wrap elsewhere, so how much narrower each try came out says how small the next is.
const TRIES = 4;
const shrink = () => {
  const root = document.documentElement;
  const { clientWidth: room, scrollWidth: wide } = root;
  let zoom = room / wide;
  for (let tries = 0; tries < TRIES; tries += 1) {
    draw(Math.max(zoom, SMALLEST));
    if (!spills() || zoom <= SMALLEST) return;
    const narrowed = Math.max((wide - root.scrollWidth) / (1 - zoom), 1);
    zoom -= (root.scrollWidth - room) / narrowed;
  }
};

// Lays the page out to fit its view, afresh: a view made wider asks less of it.
const fit = () => {
  document.documentElement.removeAttribute('data-ore-gives');
  draw(1);
  if (spills()) giveWay();
  if (spills()) shrink();
};
