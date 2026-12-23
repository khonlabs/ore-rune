---
sources:
  - crates/ore-core/src/document.rs
  - crates/ore-mime/src/document.rs
  - apps/desktop/src/app/phone.rs
---

# เนื้อหาเมล (Document)

เกี่ยวข้อง: [Mail format](format.md), [จัดหน้าเมล](layout.md), [หน้าเมลที่วาด](page.md), [Original Layout](original-layout.md)

HTML ในเมลมาจากใครก็ได้ จึง **อ่าน ไม่ run**: `Document` บอกได้แค่สิ่งที่แสดงได้อย่างปลอดภัย. ทางของหน้าเมลมีสามช่วง แต่ละช่วงไม่รู้จักช่วงถัดไป:

```text
HTML ──ore-mime──▶ Document ──ore-layout──▶ Fragment ──ore-page──▶ หน้าจอ
       (หน้าบอกอะไร)      (แต่ละอย่างอยู่ตรงไหน)      (วาดด้วย Rune)
```

เป้าหมายคือ **ได้หน้าเดียวกับที่ browser ได้**: ผู้ส่งลองเมลของเขาใน browser และโปรแกรมที่ใช้ browser วาด หน้าที่ต่างจากนั้นคือหน้าที่ Ore วาดผิด
ทุกขั้นจึงทำตาม CSS และ HTML standard แทนการเดาจากหน้าตาของเมลที่เคยเห็น

## สิ่งที่ Document เก็บ

- **หน้าเป็นต้นไม้ของ `Block`** (`document/blocks.rs`) — คำ, กล่อง, flex, grid, list, ตาราง, รูป และ `Space`. เก็บ *สิ่งที่หน้าขอ* (`Look`: กว้างเท่าไร
  ชิดไหน ลอยไหม) ไม่ใช่ผลลัพธ์ เพราะผลขึ้นกับความกว้างที่อ่าน ซึ่งรู้ตอนวาด ([จัดหน้าเมล](layout.md))
- **ระยะบนล่างของกล่องอยู่ใน `Space` ระหว่าง block** ไม่ใช่ใน `Look`: margin ของ CSS ยุบรวมกันข้ามกล่องได้ และผลของการยุบไม่ขึ้นกับความกว้าง จึงคิดเสร็จ
  ตอนอ่าน (`html/stack.rs`). ข้อแลก: margin ที่เป็น % คิดจากหน้ากว้าง 600 px สมมติ (`known.txt` ใน test ของ layout)
- **คำของย่อหน้าเป็น `Text` ก้อนเดียว** — style, ลิงก์, ช่วงที่ไม่ตัดบรรทัด และกล่องที่ล้อมคำเป็นช่วงของ byte; รูป ปุ่ม และป้ายที่ยืนระหว่างคำเป็น `Atom`
  ที่ตำแหน่งหนึ่ง. หนึ่งย่อหน้ามีหลายขนาดตัวอักษรได้ และบรรทัดสูงไม่เท่ากันได้
- **ยังไม่กำหนด ≠ ค่า default** — สิ่งที่หน้าไม่พูดถึงเป็น `None` หรือตัวเลือกของผู้อ่าน (`LineInk::Reader`, ขนาดที่ไม่ระบุ) เพื่อให้ Ore ใส่ของตัวเองในหน้าที่ไม่มีดีไซน์
- **หน้าที่มีดีไซน์** คือหน้าที่ `color_scheme()` ไม่ใช่ `None`: บอก `color-scheme` เอง หรือกำหนดสีที่ไหนสักแห่ง (พื้น, สีตัวอักษร, สีของเส้น, เงา, รูปพื้นหลัง).
  สองอย่างที่ **ไม่นับ** เพราะโปรแกรมเมลใส่ให้โดยผู้ส่งไม่ได้ออกแบบ: เส้นข้าง quote และสีที่หมายถึง "ของผู้อ่าน" (`windowtext`, `canvastext`, `linktext`,
  กรอบที่ไม่บอกสีอย่าง `<table border="1">`) — จดหมายจาก Outlook ที่มีตารางเส้น `windowtext` จึงยังอ่านด้วยสีของ Ore ในที่มืด
- **หนึ่งหน้า หลาย reading** (`document/reading.rs`) — หน้าที่มี `@media` ตามสีหรือความกว้าง อ่านต่างกันในหน้าต่างต่างกัน; `in_window(Window)` คืน reading ของ
  หน้าต่างนั้น จึงเปลี่ยนตาม appearance หรือความกว้างได้ทันทีโดยไม่อ่าน HTML ใหม่. ทุก reading ใช้ตาราง `sources` เดียวกัน รูปจึงโหลดครั้งเดียว
- **Ore ไม่กลับสีหน้า** ที่ไม่ได้บอกว่าอ่านในที่มืดได้: การเดาแบบ Gmail/Outlook ทำให้ logo ปุ่ม และสีของแบรนด์ผิด หน้านั้นวาดบนหน้าสว่างตามที่ออกแบบ เหมือน Apple Mail
- **รูปอ้าง `SourceId`** ในตาราง `sources` (source เดียวโหลดครั้งเดียวแม้แสดงหลายที่): `Attached` (`cid:` ของเมลเอง), `Embedded` (`data:`),
  `Remote` (`https:` เสมอ — `http` ถูกเปลี่ยนเป็น `https`)

## ลิงก์และเบอร์โทร

- ลิงก์เป็น `Href` (web, mail หรือ phone เท่านั้น — กฎเดียวของสิ่งที่ Ore เปิดได้ ทั้งในเมลและใน event: ที่อยู่ของ video call ก็คือ
  `Conference::video_link` → `Href` ที่เป็น web); `Href::risks` บอกว่าลิงก์หลอกตาไหม (user name หน้า host, IDN,
  IP ตรง ๆ, ข้อความลิงก์เป็น address อื่น) โดยเทียบกับ `Document::link_texts`; `LinkCheck::of(href, shown)` คือลิงก์ที่กดแล้ว
  ต้องถามก่อน (`None` = เปิดได้ทันที) พร้อม `reasons()` เป็นประโยค — reader และรายละเอียดของ event ใช้ตัวเดียวกัน และวาดด้วย
  `ore_ui::widgets::LinkCheckDialog` ตัวเดียวกัน (address เน้น host, เหตุผล, Cancel เป็น default)
- `document::web_addresses(text)` หา web address ที่เขียนเป็นข้อความ (ไม่รวมเครื่องหมายวรรคตอนท้ายประโยค, linear; จบที่
  เครื่องหมายของจีนและญี่ปุ่นอย่าง `。` `、` `」` และที่เครื่องหมายคำพูดโค้ง ซึ่งเขียนติดกับ address ได้โดยไม่เว้นวรรค) — ที่เดียวที่
  ทั้ง `ore_mime` (เมล) และ `ore_calendar::notes` ใช้
- **เบอร์โทร** — `Href` รับ `tel:`: ตัดช่องว่างที่แบ่งกลุ่มตัวเลข, ตัวเบอร์เป็นตัวเลขกับ `-.()` หลัง `+` (มีหรือไม่มี) 3–15 หลัก,
  หลัง `,` เป็นปุ่มที่กดต่อ (`0-9 , * #`), parameter หลัง `;`; ไม่มี host จึงไม่มี risk. `document::phone_numbers(text)` หาเบอร์ที่
  เขียนเป็นข้อความแบบระวัง (linear): สากล `+` 7–15 หลัก (trunk `(0)` ไม่นับ), ในประเทศขึ้นต้น `0` ตามด้วยเลขที่ไม่ใช่ 0 รวม 9–12
  หลัก กลุ่มละ ≥ 2 หลัก, อเมริกาเหนือ 3-3-4 (area กับ exchange ขึ้นต้น 2–9, ตัวคั่นเหมือนกันหรือ area ในวงเล็บ); กลุ่มคั่นด้วย
  ช่องว่าง `-` หรือ `.` ตัวเดียว, เบอร์ที่ใช้ `-`/`.` แล้วจบที่ช่องว่าง (PIN ที่ตามมาไม่ติดไปด้วย), ติดตัวอักษร ตัวเลข สกุลเงิน
  หรือ `/ @ # * = & %` ไม่ใช่เบอร์ — วันที่ เวลา meeting ID, PIN, เลขบัญชี เลขบัตร และ version จึงไม่ถูกเดา; `Href::phone(written)`
  ทำเป็นลิงก์ที่โทรตัวเลขของมัน. ใช้กับ notes ของ event (`ore_calendar::notes`: ลิงก์ที่เขียนไว้แล้วชนะเบอร์หรือ address ที่อยู่ใน
  มัน); เมลไม่หาเบอร์ในข้อความ เหมือนเดิม (มีแค่ลิงก์ `tel:` ที่ผู้ส่งเขียน)
- **เปิด** — `App::open_link`: `Destination::Mail` → composer ของ Ore, `Destination::Phone` → `App::call` → `Phone`
  (`app/phone.rs`, `Workers` ชื่อ "ore-phone"): `Dialer::dial` — `SystemDialer` = crate `open` (`open` ของ macOS, `xdg-open`/`gio` ของ Linux,
  `ShellExecuteW` ของ Windows) เพราะ `Tx::open_url` ของ Rune เปิดแค่ `http:`, `https:` และ `mailto:`; `MemoryDialer` ใน
  `Outside::memory` (demo, scene, test: เบอร์ของ demo เป็นของสมมติ ไม่เคยถึงแอปโทรจริง); ไม่มีแอปไหนโทรได้ → notice
  "Couldn’t call … : no app on this computer makes calls."; web ไปทาง Rune (`open_url_then`) เหมือนเดิม

## อ่าน HTML (`ore_mime::document`)

- **tree** (`document/tree.rs`) — สร้างด้วย parsing algorithm ของ HTML standard (html5ever ของ Servo) จึงได้โครงสร้างเดียวกับทุก browser: ที่ไม่ปิดจบตรงที่
  browser จบ, `tbody`/`tr` ที่ละไว้ถูกสร้าง, ของในตารางนอก cell ไปอยู่ก่อนตาราง. html5ever ไล่ element ที่เปิดอยู่ทุก tag จึงหยุดอ่านเมื่อถือเกิน `MAX_OPEN` 512
  (ขอบความลึกของ Blink) งานจึงตามความยาวหน้าไม่ว่าเขียนมาอย่างไร
- **standards mode เสมอ** ไม่ว่าหน้ามี doctype ไหม: โปรแกรมเมลบนเว็บตัด doctype ทิ้งแล้ววางหน้าไว้ในหน้าของตัวเอง. ค่าที่อ่านไม่ออกถูกทิ้งและค่าก่อนหน้ายังอยู่
  ตาม CSS (รายชื่อฟอนต์ที่ผิดหนึ่งชื่อทิ้งทั้งบรรทัด) แต่ *attribute* สีของ HTML (`bgcolor`, `<font color>`) ใช้กฎเก่าของ HTML ที่อ่านทุกอย่างเป็นสีได้ เพราะ browser
  แยกสองทางนี้จริง
- **cascade** (`html/cascade.rs`) — ค่าของ browser เอง → attribute ที่เป็น style → sheet (specificity, `!important`; rule ใน `@layer` อ่านเหมือนไม่มี layer) → `style`; `var()`
  และ `calc()` อ่านได้. ขนาดเป็นคำ (`small`, `x-large`, `<font size>`) เป็นสัดส่วนของ 14 px ที่ผู้อ่าน Ore ใช้ แต่ `rem` เป็น 16 px เสมอ เพราะหน้าที่ใช้ `rem`
  คำนวณมาจากเลขนั้น
- **สิ่งที่ไม่อ่าน** — script, animation, transition, `transform`, `@font-face`: ไม่มีอะไรรัน โหลด หรือเลื่อนออกนอกพื้นที่ของเมล. `position: fixed` เป็น `absolute`
  และ `sticky` อยู่ในที่ของมัน เพราะหน้าเมลไม่มีหน้าต่างของตัวเองให้เกาะ
- **ซ่อน** (`Declared::hidden`) — ตามที่ browser ไม่แสดงอะไรเลย รวมกล่องที่ถูกบีบเหลือ 0 พร้อม `overflow` (preheader และรูปสลับของ dark mode).
  `mso-hide: all` **ไม่ใช่** การซ่อน: มันซ่อนจาก Outlook ในสิ่งที่โปรแกรมอื่นแสดง
- **media query** (`css/media.rs`) ประเมินแบบ Media Queries 4 (ไม่รู้ = ไม่จริงและไม่เท็จ): Ore ตอบว่าเป็นจอ, สีของหน้าต่าง, ความกว้างของที่ที่เมลมี, มี mouse
  และจอคม. ความสูงของหน้าต่างเป็นค่าคงที่ เพราะเมลเลื่อนไปกับ reader
- **reading ของแต่ละหน้าต่าง** (`html/readings.rs`) — ความกว้างที่ sheet แยกถูกอ่านล่วงหน้าไม่เกิน `MAX_WIDTHS` 6 ค่าในช่วง 280–1600 px (ที่ rule ใช้มากสุดก่อน)
  คูณสองสี; หน้าใหญ่ได้น้อยค่าลงเพราะทุก reading รวมกันอ่านไม่เกิน 200,000 node. สีมาจาก `color-scheme` ของ root หรือ `<meta>` (`css/schemes.rs`), ไม่บอก = สว่าง
- **quote** — `blockquote` เป็น `Quote` แต่ที่ editor ของ Gmail และ Apple Mail ใช้แค่เยื้องบรรทัด (บอก `border: none` เอง) ไม่ใช่. ในหน้าที่ไม่มีดีไซน์ Ore วาด
  เส้นของตัวเองแทนเส้นที่โปรแกรมเมลใส่มา (`gmail_quote`) จึงไม่มีสองเส้น
- **whitespace** (`flow.rs`) — ยุบแบบ CSS ข้าม element; ย่อหน้าที่มีแต่ nbsp ซึ่ง Outlook ใช้เว้นบรรทัดเป็นบรรทัดว่างหนึ่งบรรทัด; tab ในข้อความที่เก็บช่องว่างไว้เป็น space จนถึง
  ช่องละ 8 ตัว
- **ขีดจำกัด** — อ่านเป็น linear ในขนาด input. เกินแล้วหน้ายังอ่านได้แต่ขาดบางอย่าง ซึ่ง `Document::approximations` บอกไว้: กล่องซ้อน `MAX_NESTING` 32,
  รูป `MAX_IMAGES` 256 source, การ match selector ทั้งหน้า `MATCHING_BUDGET` 4,000,000 ครั้ง. ใน release build ใช้ราว 0.1 ms ต่อ KB (เมลทั่วไป 1–4 ms,
  หน้า 1.4 MB ราว 0.3 s) ที่ยาวกว่า 16 KB จึงอ่านบน worker ([app/bodies](page.md))
- web address ที่เขียนเป็นข้อความกลายเป็นลิงก์

## หน้าที่เขียนกลับเป็น HTML (`document/original.rs`)

ทางเดียวที่เมลของคนอื่นออกจาก tree เป็น HTML อีกครั้ง: `written(tree,
target)` เขียนแต่ element, attribute และ style ที่ปลอดภัย และ `Target` ตอบเรื่องที่ต่างกันตามที่ไป (element ไหนอยู่ ลิงก์และรูป
ชี้ไปไหน style ใช้กับอะไร). มีสองที่ไป: `View` (Original Layout ใน web view) และเมลที่ห่อไปในเมลอื่นหรือในหน้าที่พิมพ์
(`document/enclosed.rs`: `enclosed(html, scope, files, picture)` → `Enclosed { styles, page }`)
- เมลที่ห่อไปอยู่ในหน้าของคนอื่น `html` กับ `body` ของมันจึงเป็น `<div>` สองชั้นที่ถือ attribute เดิม (พื้น, `dir`, `lang`, style)
  และทุก selector ใน sheet ของมันถูกจำกัดไว้ใต้ class ของชั้นนอก (`original/scoping.rs`: `html`/`:root` → `.scope`,
  `body` → `.scope > div`) — style ของเมลต้นทางไม่แตะคำที่ผู้ใช้เขียน และของเมลสองฉบับไม่ปนกัน
- กล่องอยู่ที่ที่มันยืน: `position`, `transform` และ margin ติดลบถูกตัดแบบ Gmail (`styles::moves`) เมลต้นทางจึงเลื่อนมาทับคำที่
  ผู้ใช้เขียนข้างบนไม่ได้. `<style media=…>` ใช้เฉพาะที่ media ของมันจริง (`Tree::sheets` บอก media คู่กับ text ทั้งที่ reader อ่าน
  และที่เขียนกลับ)
- tree ที่อ่านไม่ครบ (`Tree::is_whole` เป็น false: ซ้อนเกิน `MAX_OPEN`) ไม่ถูกห่อ: ไปเป็น text แทนหน้าที่ขาดครึ่ง
