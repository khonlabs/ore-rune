#!/usr/bin/env node
// Takes the references the layout's tests compare with (`crates/ore-layout/tests/pages.rs`): lays
// every page of `crates/ore-layout/tests/pages/` out in Chromium, at each width it names, and writes
// where everything on it stands beside it, as `<page>.<width>.txt` (the format is in `page.js`).
//
//   node scripts/layout-reference/measure.js [page…]     all of them where none is named
//   LOOKS=/tmp/looks node …                              and a picture of each there
//
// Needs Playwright and its Chromium. A page names its widths in a comment, `<!-- widths: 640 320 -->`,
// 640 where it doesn't, and its pictures by size: `https://pictures.example/120x40.png` is 120 by 40.
"use strict";

const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");
const { chromium } = require("playwright");
const { read } = require("./page.js");

const PAGES = path.join(__dirname, "../../crates/ore-layout/tests/pages");
const font = (weight) => fs.readFileSync(path.join(__dirname, `font-${weight}.woff2`)).toString("base64");

// What Ore's reader starts a page from where a browser differs: its own size of text, and words too
// long for their line broken anywhere. Every typeface is the test's.
const START = `<!doctype html><meta charset="utf-8"><style>
@font-face { font-family: OreTest; font-weight: 400; src: url(data:font/woff2;base64,${font(400)}) }
@font-face { font-family: OreTest; font-weight: 700; src: url(data:font/woff2;base64,${font(700)}) }
* { font-family: OreTest !important }
body { font-size: 14px; overflow-wrap: break-word }
pre, code, kbd, samp, tt { font-size: 13px }
</style>`;

/** A grey picture of `width` by `height`, as a PNG. */
function png(width, height) {
    const chunk = (kind, data) => {
        const body = Buffer.concat([Buffer.from(kind), data]);
        const [length, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
        length.writeUInt32BE(data.length);
        sum.writeUInt32BE(zlib.crc32(body));
        return Buffer.concat([length, body, sum]);
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.writeUInt8(8, 8);
    const pixels = Buffer.alloc((width + 1) * height, 170);
    for (let row = 0; row < height; row++) pixels[row * (width + 1)] = 0;
    return Buffer.concat([
        Buffer.from("\x89PNG\r\n\x1a\n", "latin1"),
        chunk("IHDR", header), chunk("IDAT", zlib.deflateSync(pixels)), chunk("IEND", Buffer.alloc(0)),
    ]);
}

async function main(named) {
    const pages = fs.readdirSync(PAGES).filter((file) => file.endsWith(".html")).map((file) => file.slice(0, -5));
    const unknown = named.filter((name) => !pages.includes(name));
    if (unknown.length) throw new Error(`no such page: ${unknown.join(", ")}`);
    const looks = process.env.LOOKS;
    if (looks) fs.mkdirSync(looks, { recursive: true });

    const browser = await chromium.launch();
    const page = await browser.newPage();
    await page.route("**/*", (route) => {
        const size = /^https:\/\/pictures\.example\/(\d+)x(\d+)\.png$/.exec(route.request().url());
        return size ? route.fulfill({ contentType: "image/png", body: png(+size[1], +size[2]) }) : route.abort();
    });
    for (const name of named.length ? named : pages) {
        for (const file of fs.readdirSync(PAGES)) {
            if (file.endsWith(".txt") && file.replace(/\.\d+\.txt$/, "") === name) fs.unlinkSync(path.join(PAGES, file));
        }
        const html = fs.readFileSync(path.join(PAGES, `${name}.html`), "utf8");
        const widths = (/<!-- widths: ([\d ]+?) -->/.exec(html)?.[1] ?? "640").split(" ").map(Number);
        for (const width of widths) {
            await page.setViewportSize({ width, height: 800 });
            await page.setContent(START + html, { waitUntil: "load" });
            await page.evaluate(() => Promise.all([...document.fonts].map((font) => font.load())));
            const reference = await page.evaluate(read);
            const reaches = +reference.split(" ")[1];
            if (reaches > width) console.warn(`${name} at ${width}: ${reaches} wide, more than its room`);
            fs.writeFileSync(path.join(PAGES, `${name}.${width}.txt`), reference);
            if (looks) await page.screenshot({ path: path.join(looks, `${name}.${width}.png`), fullPage: true });
        }
    }
    await browser.close();
}

main(process.argv.slice(2)).catch((error) => {
    console.error(error.message);
    process.exit(1);
});
