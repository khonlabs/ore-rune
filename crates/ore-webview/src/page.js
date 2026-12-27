// Ore's own script in every page it shows, run before the page's document and the only one that runs in
// it, in one scope with fit.js, which fits the page to its view. What it tells Ore, each time one JSON
// object, is read in said.rs.

// The longest a page waits for its pictures before it shows without those still to come, and for its view
// to be made as tall as it, in milliseconds.
const PICTURES_WAIT = 800;
const VIEW_WAIT = 300;

const post = (said) => window.ipc.postMessage(JSON.stringify(said));

// Fits the page to its view, and says how tall that is when it is not as it was.
let laid = { height: 0, spills: false };
const lay = () => {
  const root = document.documentElement;
  const body = document.body;
  if (!root.clientWidth) return;
  fit();
  // As tall as what it holds, set where it may be, and never as its view, which is made as tall as it.
  const box = body.getBoundingClientRect();
  const drawn = body.offsetHeight ? box.height / body.offsetHeight : 1;
  const holds = Math.max(root.getBoundingClientRect().height, box.top + scrollY + body.scrollHeight * drawn);
  const scrollBar = innerHeight - root.clientHeight;
  const now = { height: Math.ceil(holds + scrollBar), spills: spills() };
  if (now.height === laid.height && now.spills === laid.spills) return;
  laid = now;
  post({ kind: 'laid', ...laid });
};

// Says the page is drawn, once, when its view is as tall as it was laid out: two frames on, the first
// drawing it so and the second coming only after. Until then what shows it would show it cut off, or
// not at all.
let isDrawn = false;
const showDrawn = () => {
  if (isDrawn) return;
  isDrawn = true;
  requestAnimationFrame(() => requestAnimationFrame(() => post({ kind: 'drawn' })));
};
const isAsTall = () => Math.abs(innerHeight - laid.height) <= 2;

// The page is ready: laid out now, and again whenever what it holds or its view changes.
let isReady = false;
const ready = () => {
  if (isReady) return;
  isReady = true;
  const follow = () => {
    lay();
    if (isAsTall()) showDrawn();
  };
  follow();
  setTimeout(showDrawn, VIEW_WAIT);
  new ResizeObserver(follow).observe(document.documentElement);
  addEventListener('resize', follow);
  // A picture that comes can make the page wider and no taller.
  addEventListener('load', follow, true);
};
addEventListener('load', ready);

addEventListener('DOMContentLoaded', () => {
  // A page that paints nothing behind itself is on Ore's paper. Said of one that does, its own colour
  // would stop at its body rather than fill the view.
  const paints = (element) => {
    const { backgroundColor, backgroundImage } = getComputedStyle(element);
    return backgroundImage !== 'none' || !['transparent', 'rgba(0, 0, 0, 0)'].includes(backgroundColor);
  };
  const bare = ![document.documentElement, document.body].some(paints);
  document.documentElement.toggleAttribute('data-ore-bare', bare);
  // Its pictures are drawn with the rest of it, not a frame after.
  for (const picture of document.images) picture.decoding = 'sync';
  setTimeout(ready, PICTURES_WAIT);
});

// The view is as tall as the page, so the wheel is Ore's, which scrolls the message. Only across does a
// page wider than its view scroll itself.
addEventListener('wheel', (event) => {
  if (Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
  event.preventDefault();
  if (event.ctrlKey || !event.deltaY) return;
  // A mouse's wheel turns by whole notches of 120; a touchpad glides.
  post({ kind: 'wheel', by: event.deltaY, notched: event.wheelDeltaY % 120 === 0 });
}, { passive: false });

const chooses = () => !getSelection().isCollapsed;

// Whether a key does something in the page itself: moves among its links, presses one, or copies or
// chooses its words.
const isOwn = ({ key, code, shiftKey, ctrlKey }) => {
  if (key === 'Tab') return true;
  if (ctrlKey) return ['KeyA', 'KeyC', 'Insert'].includes(code);
  if (key === 'Enter' || key === ' ') return document.activeElement.matches('a, summary');
  return shiftKey && chooses() && /^(Arrow|Home|End|Page)/.test(key);
};

// Every other key is Ore's, as it is anywhere else in the window. ⌘ is the menu bar's.
addEventListener('keydown', (event) => {
  const { key, code, shiftKey: shift, ctrlKey: ctrl, altKey: alt } = event;
  if (event.metaKey || event.isComposing || isOwn(event)) return;
  if (['Shift', 'Control', 'Alt', 'AltGraph', 'CapsLock', 'Dead'].includes(key)) return;
  event.preventDefault();
  post({ kind: 'key', key, code, shift, ctrl, alt });
});

// Once clicked, the page keeps the keyboard only for words chosen in it, to copy.
addEventListener('click', () => {
  if (!chooses()) post({ kind: 'released' });
});

addEventListener('contextmenu', (event) => {
  event.preventDefault();
  const picture = event.target.closest?.('img')?.src ?? null;
  post({ kind: 'menu', x: event.clientX, y: event.clientY, picture });
});
