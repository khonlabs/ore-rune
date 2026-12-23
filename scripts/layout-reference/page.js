// What a page shows and where, read from the browser that laid it out. `read` runs inside the page.
//
// One line for each thing shown, in the page's order, lengths in CSS pixels from its top left:
//
//   page  width height                    how far the page reaches
//   text  left baseline width size "…"    letters of one size in a row, spaces at its ends left out
//   box   left top width height           what paints a fill, a picture, a frame or a shadow
//   image left top width height           a picture, without the frame and padding round it
//
// Pictures a pixel or two across are left out: they hold room, and Ore leaves it without loading them.
// Text starts anew where something keeps two letters apart: a picture, a box's padding, a line's
// end. A line that reads right to left is one text, whatever order its words stand in. A frame a
// table's cells share is not listed: it has no box, and moves the text and boxes that are.
"use strict";

function read() {
    const lines = [];
    const out = (kind, numbers, rest = "") =>
        lines.push([kind, ...numbers.map((n) => +n.toFixed(2)), rest].join(" ").trimEnd());

    // Whether anything of `rect`, shown in `parent`, is left once the boxes around it have cut what
    // runs past them.
    const seen = (parent, rect) => {
        let { left, top, right, bottom } = rect;
        for (let box = parent; box && box !== document.body; box = box.parentElement) {
            const style = getComputedStyle(box);
            if (style.opacity === "0" || style.visibility !== "visible") return false;
            if (style.overflowX === "visible" || style.display === "inline") continue;
            const around = box.getBoundingClientRect();
            [left, top] = [Math.max(left, around.left), Math.max(top, around.top)];
            [right, bottom] = [Math.min(right, around.right), Math.min(bottom, around.bottom)];
        }
        return right - left > 0.01 && bottom - top > 0.01;
    };
    const px = (length) => parseFloat(length) || 0;
    const clear = (color) => color === "transparent" || /^rgba.*, 0\)$/.test(color);

    const page = document.documentElement;
    out("page", [page.scrollWidth, page.getBoundingClientRect().height]);

    // A letter with the marks on it takes its room as one.
    const letterwise = new Intl.Segmenter("th", { granularity: "grapheme" });
    let text = null;
    const end = () => {
        if (text && text.words.trim()) {
            const { left, right, baseline, size, words } = text;
            out("text", [left, baseline, right - left, size], JSON.stringify(words.trim().replace(/\s+/g, " ")));
        }
        text = null;
    };
    const letters = (node) => {
        const element = node.parentElement;
        const style = getComputedStyle(element);
        const size = px(style.fontSize);
        let backwards = style.direction === "rtl" && element;
        while (backwards && getComputedStyle(backwards).display === "inline") backwards = backwards.parentElement;
        const range = document.createRange();
        for (const { segment: letter, index } of letterwise.segment(node.data)) {
            range.setStart(node, index);
            range.setEnd(node, index + letter.length);
            const rect = [...range.getClientRects()].find((rect) => rect.width > 0);
            const space = /\s/.test(letter);
            if (!rect) {
                // What takes no room, or a space the line has left out.
                if (!space && text) text.words += letter;
                continue;
            }
            if (!space && !seen(element, rect)) continue;
            // A browser rounds how far a typeface reaches above its baseline.
            const baseline = rect.top + Math.round(0.8 * size);
            const meets =
                text && text.size === size && Math.abs(text.baseline - baseline) < 0.02 &&
                (backwards ? text.backwards === backwards : Math.abs(text.end - rect.left) < 0.05);
            if (!meets) {
                if (space) { end(); continue; }
                end();
                text = { left: rect.left, right: rect.right, baseline, size, words: "", backwards };
            }
            text.words += letter;
            text.end = rect.right;
            if (!space) {
                text.left = Math.min(text.left, rect.left);
                text.right = Math.max(text.right, rect.right);
            }
        }
    };

    const picture = (image) => {
        if (!image.complete || !image.naturalWidth) return;
        const style = getComputedStyle(image);
        const rect = image.getBoundingClientRect();
        let left = rect.left + px(style.borderLeftWidth) + px(style.paddingLeft);
        let top = rect.top + px(style.borderTopWidth) + px(style.paddingTop);
        let width = rect.right - px(style.borderRightWidth) - px(style.paddingRight) - left;
        let height = rect.bottom - px(style.borderBottomWidth) - px(style.paddingBottom) - top;
        const [w, h] = [image.naturalWidth, image.naturalHeight];
        const scale = {
            contain: Math.min(width / w, height / h), cover: Math.max(width / w, height / h), none: 1,
        }[style.objectFit];
        if (scale) {
            [left, top] = [left + (width - w * scale) / 2, top + (height - h * scale) / 2];
            [width, height] = [w * scale, h * scale];
        }
        if (width > 2 && height > 2 && seen(image.parentElement, rect)) out("image", [left, top, width, height]);
    };

    const paints = (element, style) => {
        const shared = style.borderCollapse === "collapse" && /^table/.test(style.display);
        const framed = !shared && ["Top", "Right", "Bottom", "Left"].some((side) =>
            px(style[`border${side}Width`]) > 0 && !clear(style[`border${side}Color`]));
        return framed || !clear(style.backgroundColor) || style.backgroundImage !== "none" || style.boxShadow !== "none";
    };
    const rowOf = /^table-(row|row-group|header-group|footer-group)$/;
    const box = (element) => {
        const style = getComputedStyle(element);
        if (rowOf.test(style.display) || /^table-column/.test(style.display)) return;
        // A row's fill, and that of the rows it is among, is painted cell by cell.
        let painted = paints(element, style);
        if (style.display === "table-cell") {
            for (let row = element.parentElement; row && !painted; row = row.parentElement) {
                const around = getComputedStyle(row);
                if (!rowOf.test(around.display)) break;
                painted = paints(row, around);
            }
        }
        if (!painted) return;
        const caption = element.tagName === "TABLE" && element.caption;
        for (const rect of style.display === "inline" ? element.getClientRects() : [element.getBoundingClientRect()]) {
            const above = caption ? caption.getBoundingClientRect().bottom - rect.top : 0;
            if (rect.width > 0 && rect.height > 0 && seen(element.parentElement, rect)) {
                out("box", [rect.left, rect.top + above, rect.width, rect.height - above]);
            }
        }
    };

    const walk = (parent) => {
        for (const node of parent.childNodes) {
            if (node.nodeType === Node.TEXT_NODE) {
                letters(node);
            } else if (node.nodeType === Node.ELEMENT_NODE) {
                const style = getComputedStyle(node);
                if (style.display === "none" || /^(STYLE|SCRIPT|TITLE)$/.test(node.tagName)) continue;
                // What stands in a line, or is named in it and set elsewhere, ends no text by itself:
                // the letters after it go on with those before where it takes no room between them.
                const aside = node.tagName === "IMG" || style.display.startsWith("inline-") ||
                    style.float !== "none" || /absolute|fixed/.test(style.position);
                const around = aside && text;
                if (aside) text = null;
                const apart = style.display !== "inline" || node.tagName === "BR";
                if (apart) end();
                box(node);
                if (node.tagName === "IMG") picture(node);
                walk(node);
                if (apart) end();
                if (aside) text = around;
            }
        }
    };
    walk(document.body);
    end();
    return lines.join("\n") + "\n";
}

module.exports = { read };
