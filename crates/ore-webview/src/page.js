// Ore's own script in every page it shows, run before the page's document and the only one that runs in
// it. What it tells Ore, each time one JSON object, is read in said.rs.
(() => {
  // How small a page wider than its view is drawn to fit it before it scrolls across instead: as small
  // as Ore draws one itself (ore-page's SMALLEST).
  const LEAST_FIT = 0.6;

  // The longest a page waits for its pictures before it shows without those still to come, in
  // milliseconds.
  const PICTURES_WAIT = 800;

  const post = (said) => window.ipc.postMessage(JSON.stringify(said));

  // Draws the page as large as fits its view, and says how tall that is when it is not as it was.
  let last = '';
  const lay = () => {
    const root = document.documentElement;
    const body = document.body;
    if (!root.clientWidth) return;
    const draw = (zoom) => body.style.setProperty('zoom', zoom, 'important');
    const spills = () => root.scrollWidth > root.clientWidth + 1;
    draw(1);
    if (spills()) draw(Math.max(root.clientWidth / root.scrollWidth, LEAST_FIT));
    // As tall as what it holds, set where it may be, and never as its view, which is made as tall as it.
    const box = body.getBoundingClientRect();
    const drawn = body.offsetHeight ? box.height / body.offsetHeight : 1;
    const holds = Math.max(root.getBoundingClientRect().height, box.top + scrollY + body.scrollHeight * drawn);
    const scrollBar = innerHeight - root.clientHeight;
    const said = { kind: 'laid', height: Math.ceil(holds + scrollBar), spills: spills() };
    const now = JSON.stringify(said);
    if (now === last) return;
    last = now;
    post(said);
  };

  // The page is ready to show: laid out now, and again whenever what it holds or its view changes.
  let shows = false;
  const show = () => {
    if (shows) return;
    shows = true;
    lay();
    new ResizeObserver(lay).observe(document.documentElement);
    addEventListener('resize', lay);
    // A picture that comes can make the page wider and no taller.
    addEventListener('load', lay, true);
  };
  addEventListener('load', show);

  addEventListener('DOMContentLoaded', () => {
    // A page that paints nothing behind itself is on Ore's paper. Said of one that does, its own colour
    // would stop at its body rather than fill the view.
    const paints = (element) => {
      const { backgroundColor, backgroundImage } = getComputedStyle(element);
      return backgroundImage !== 'none' || !['transparent', 'rgba(0, 0, 0, 0)'].includes(backgroundColor);
    };
    const bare = ![document.documentElement, document.body].some(paints);
    document.documentElement.toggleAttribute('data-ore-bare', bare);
    setTimeout(show, PICTURES_WAIT);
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
})();
