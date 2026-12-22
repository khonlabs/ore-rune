---
sources:
  - crates/ore-core/src/document.rs
  - crates/ore-mime/src/document.rs
  - apps/desktop/src/app/phone.rs
---

# เนื้อหาเมล (Document)

เกี่ยวข้อง: [Mail format](format.md), [หน้าเมลที่วาด](page.md)

HTML ในเมลมาจากใครก็ได้ จึง **อ่าน ไม่ run**: `Document` บอกได้แค่สิ่งที่แสดงได้อย่างปลอดภัย

- **`ore_core::Document`** — block ของ `Text` ที่มี style และลิงก์: ย่อหน้า, หัวข้อ, pre, quote, list, เส้นคั่น, รูป และสิ่งที่
  หน้าเมลจัดไว้ (เมลจาก service ส่วนใหญ่ออกแบบเป็นหน้า: การ์ดกลางจอ, ตัวเลขเรียงข้างกัน, ตาราง — อ่านเป็นคอลัมน์ข้อความเดียว
  จึงผิดรูป):
  - `Frame` — กล่องที่มี `Look` (`document/look.rs`): พื้น, เส้นขอบ, มุมโค้ง, padding, margin (`Margin::Auto` จัดกลาง), กว้าง/
    max-width (`Length`: px หรือ %), จัดข้อความ, grow; กล่องที่ไม่กำหนดกว้างเต็ม column ของมันจนถึง max-width
  - `Row` — กล่องเรียงข้างกันแบบ flex (grow, justify, cross); `Table` (`document/table.rs`) — grid: span, ความกว้าง column
    (`Table::column_widths` → `ColumnWidth`: `Set` ที่ cell ขอ, `Content` ไม่มี cell ไหนขอแต่มีเนื้อหา, `Empty` ไม่มีทั้งคู่ —
    `Cell::holds`: ช่องว่างและบรรทัดที่มีแต่ space ไม่นับเป็นเนื้อหา), padding/spacing ของ cell, แถวที่ตารางจัดหน้าใช้ก็เป็น grid
    เดียวกัน; `Inline` — รูปและกล่อง inline-block ในบรรทัดเดียว
  - `Space` — ระยะที่หน้ากำหนดระหว่าง block: block ติดกันเว้นแต่มี `Space` คั่น (`Space::PARAGRAPH` = ระยะย่อหน้าของ Ore)
  - `Style` ของข้อความ: หนา, เอียง, ขีดเส้นใต้, ขีดฆ่า, code, สี, พื้น, ขนาด (`TextSize`), line height (`LineHeight`), ลิงก์ที่ไม่
    ขีดเส้น (`unlined`), ตัวพิมพ์ใหญ่หรือเล็ก (`Case`), ระยะระหว่างตัวอักษร (`Tracking`: px หรือส่วนของขนาดตัวอักษร, จำกัด ±64 px /
    ±2 em); ไม่มีฟอนต์ script หรือตำแหน่งอิสระ (position, float) — ทุกอย่างไหลจากบนลงล่างแบบที่ client เมลทำ
  - ย่อหน้าหนึ่งมีบรรทัดขนาดเดียว (ขนาด + line height): Rune ให้ทุกบรรทัดของ text หนึ่งสูงเท่าบรรทัดสูงสุด บรรทัดที่ขนาดต่างจึง
    เป็นย่อหน้าของมันเองที่ติดกัน (ไม่มี `Space`) และ copy ห่างหนึ่งบรรทัด
  - **รูปในบรรทัด** — `Text` มี `TextPicture` (`with_pictures`): รูปที่ยืนระหว่างคำที่ byte offset หนึ่ง (ไอคอนหน้าข้อความ, จุดคั่น
    ระหว่างลิงก์ท้ายเมล); `Image::vertical` คือที่ที่มันอยู่ในบรรทัด (`vertical-align`), `None` = บน baseline. รูปที่ไม่มีคำข้าง ๆ ยังเป็น
    แถว `Inline`. Markdown และ transcript เขียนคำของรูปตรงที่มันยืน
  - **ช่วงที่ไม่ตัดบรรทัด** — `Text::unbroken` (`with_unbroken`): ช่วงที่หน้าให้อยู่บรรทัดเดียว (`white-space: nowrap`) ช่วงละ element
    นอกสุด; สองช่วงที่ติดกันยังตัดบรรทัดตรงรอยต่อได้ แบบ browser ที่รอยต่อเป็นของ element ที่ครอบทั้งสอง. `Text::slice` และการตัด
    ข้อความ (`fresh`) ตัด style, ลิงก์, รูป และช่วงเหล่านี้ไปด้วย
  - **color scheme** (CSS `color-scheme`) — `Document` คือที่หน้าต่างสว่างอ่าน; `color_scheme()` บอกสีที่หน้าออกแบบไว้
    (`ColorScheme::Light`/`Dark`, `None` = ไม่กำหนดสี จึงวาดด้วยสีของ Ore) และหน้าที่อ่านได้ทั้งสองแบบมีที่หน้าต่างมืดอ่าน
    (`with_dark`) — `in_window(window)` คืนที่หน้าต่างนั้นอ่าน; ทั้งสองแบบใช้ตาราง `sources` เดียวกัน (`SourceId` เดียวกัน รูปจึงโหลด
    ครั้งเดียว) และ `Bodies` เก็บ `Document` ทั้งก้อน. Ore ไม่กลับสีหน้าที่ไม่ได้บอกว่าอ่านในที่มืดได้ (การเดาแบบ Gmail/Outlook ทำให้
    logo ปุ่ม และสีของแบรนด์ผิด) — หน้านั้นวาดบนหน้าสว่างตามที่ออกแบบ เหมือน Apple Mail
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
    (`app/phone.rs`, worker "ore-phone"): `Dialer::dial` — `SystemDialer` = crate `open` (`open` ของ macOS, `xdg-open`/`gio` ของ Linux,
    `ShellExecuteW` ของ Windows) เพราะ `Tx::open_url` ของ Rune เปิดแค่ `http:`, `https:` และ `mailto:`; `MemoryDialer` ใน
    `Outside::memory` (demo, scene, test: เบอร์ของ demo เป็นของสมมติ ไม่เคยถึงแอปโทรจริง); ไม่มีแอปไหนโทรได้ → notice
    "Couldn’t call … : no app on this computer makes calls."; web ไปทาง Rune (`open_url_then`) เหมือนเดิม
  - รูปอ้าง `SourceId` ในตาราง `sources` ของ document (source เดียวโหลดครั้งเดียวแม้แสดงหลายที่):
    `Attached` (cid: ของเมลเอง), `Embedded` (data:), `Remote` (https: เสมอ — http ถูกเปลี่ยนเป็น https)
- **`ore_mime::document`** — tree ของ browser + CSS cascade + flow → `Document`:
  - **tree** (`document/tree.rs`) — HTML สร้างเป็น tree ด้วย parsing algorithm ของ HTML standard (html5ever ของ Servo ผ่าน
    `TreeSink` บน arena `Tree`) จึงได้โครงสร้างเดียวกับที่ทุก browser และโปรแกรมเมลได้: element ที่หน้าไม่ปิดจบตรงที่ browser
    จบ, `tbody`/`tr` ที่หน้าละไว้ถูกสร้าง, สิ่งที่เขียนในตารางนอก cell ไปอยู่ก่อนตาราง, emphasis ที่ซ้อนผิดถูกซ่อม, ลิงก์ใน cell
    ของตารางที่ลิงก์ครอบอยู่เป็นลิงก์ของมันเอง ไม่ใช่จุดจบของลิงก์ข้างนอก. `Tree::read` บอก `Reader` (builder ใน `html.rs`)
    ทีละ start / text / end ตามลำดับเอกสาร แบบ iterative; builder ตอบ `Enter::Into` หรือ `Past` (ข้ามทั้ง element: ที่ไม่แสดง,
    ที่ซ่อน, void). แต่ละ element มาพร้อม `Content` (`Words` | `More`) ที่ tree คิดครั้งเดียวหลังสร้าง: มีแต่คำไหม (ข้อความ และ
    element ระดับข้อความของ HTML ที่มีแต่คำ). html5ever ไล่ element ที่ถือเปิดอยู่ทุก tag → อ่านทีละ `READ_AT_ONCE` 1 KB (ตัดก่อน
    `<`) และหยุดอ่านเมื่อถือเกิน `MAX_OPEN` 512 (ขอบความลึกของ Blink, สิบเท่าของเมลดีไซน์) งานจึงตามความยาวหน้าไม่ว่าเขียนมาอย่างไร
  - CSS (`css.rs`, `css/values.rs`): `style` attribute, sheet ใน `<style>` (`css/sheet.rs`) และ presentational attribute (`bgcolor`,
    `align`, `width`, `cellpadding` …) เรียงตามที่ browser ใช้ (specificity, `!important`); ค่าที่สืบทอด (สี, ขนาด, line height,
    จัดข้อความ, ตัวพิมพ์, ระยะตัวอักษร, `white-space`) ไหลลงลูก; ค่า default ของ browser สำหรับ `th`, `small`, `big`, heading, list
    และตาราง (`html/style.rs`). `letter-spacing` เป็น em คิดเป็น px ที่ขนาดของ element เอง ลูกที่ใหญ่กว่าจึงได้ระยะเท่าเดิมแบบ CSS
    (ไม่รู้ขนาดเป็น px เก็บเป็นส่วนของขนาด); `text-transform` วาดได้แค่ `uppercase`/`lowercase` — `capitalize` และแบบอื่นอ่านเป็น
    ตามที่เขียน ไม่ใช่ตัวพิมพ์ของ element ข้างนอก; `white-space` เป็นค่าเดียว `WhiteSpace` (`Normal` | `Unbroken` | `Kept` |
    `KeptWrapping`) ที่บอกทั้งการเก็บช่องว่าง (`keeps`) และการตัดบรรทัด (`wraps`)
  - sheet อ่าน selector แบบ type, class, id, `*`, `:root` ต่อด้วย descendant/child; selector อื่น (sibling, attribute,
    pseudo-class นอกจาก `:link` และ `:root`) ไม่ match อะไร. `@media` (`css/media.rs`) ประเมินแบบ Media Queries 4 (ไม่รู้ = ไม่ใช้)
    ต่อ scheme ที่อ่าน: `prefers-color-scheme` ตอบตาม scheme นั้น, `all`/`screen` จริง, `print` และ media อื่นไม่จริง, feature
    อื่น (ความกว้าง ความละเอียด …) ไม่รู้ — layout ของมือถือจึงไม่ถูกใช้; `@media` ซ้อนได้ `MAX_MEDIA_NESTING` 4 ชั้น
    (ใช้เมื่อทุกชั้นจริง) at-rule อื่นข้ามทั้งก้อน. matching มี
    ขอบเขต: rule ถูกจัดตามสิ่งที่ element ต้องเป็น, ไล่ ancestor ไม่เกิน `MAX_ANCESTORS` 128, ทั้งหน้าไม่เกิน `MATCHING_BUDGET`
    4,000,000 การทดสอบ (เกินแล้ว sheet หยุดใช้ — หน้ายังอ่านได้ด้วย inline style)
  - **readings** (`html.rs`) — scheme ที่หน้าใช้มาจาก `color-scheme` ของ root (`html`/`:root`, ชื่อเก่า `supported-color-schemes`
    ของ WebKit ก็นับ) หรือถ้า root เป็น `normal` ก็ `<meta name="color-scheme">` ตัวแรกที่อ่านได้ (meta ชื่อเก่าเป็นที่สุดท้าย)
    (`css/schemes.rs`): ทั้งสองแบบ → ตามหน้าต่าง, แบบเดียว (`only dark`, `light`) → แบบนั้นเสมอ, ไม่บอก → สว่าง. root อ่าน sheet ที่
    `prefers-color-scheme` ของหน้าต่าง (แบบ browser) แล้วหน้าอ่านด้วย scheme ที่ใช้; หน้าที่สองแบบอ่านเหมือนกันมีแบบเดียว
  - ซ่อน (`Declared::hidden`): `display: none`, `visibility: hidden`, `opacity: 0`, `mso-hide: all` และกล่องสูง 0 ที่ตัดส่วนเกิน (`max-height`/`height` 0 กับ
    `overflow: hidden` — แบบที่เมลใช้สลับรูปของ dark mode) โดยค่าหลังสุดของ cascade ชนะ (rule ใน `@media` เปิดกล่องคืนได้)
  - กล่อง (`html/containers.rs`): element ที่เป็นกล่อง, flex หรือตาราง เป็น `Frame`/`Row`/`Table` — ยกเว้น `blockquote` ที่ style
    วาดแค่เส้นของ quote (ขอบซ้าย, padding ซ้าย, margin ซ้าย: `gmail_quote` ของ Gmail, ของ Yahoo) ซึ่งเป็น `Quote` เปล่า เพราะ Ore
    วาดเส้นข้าง quote เอง (ไม่งั้นมีสองเส้น); quote ที่ออกแบบมากกว่านั้น (พื้น, ขอบด้านอื่น, มุมโค้ง, ความกว้าง) ยังเป็นกล่อง
    (`style::only_quote_line`); ตารางอ่านแถวตาม tree (`RowState`: `Between` | `Open` ที่ถือ `valign` ของแถว) — แถวที่หน้าละไว้
    tree สร้างให้แล้ว (footer ที่เขียนเป็น `</tr><td>` อยู่ใต้การ์ดในแถวของมันเอง ไม่ใช่ column ข้างมัน). inline-block ที่ไม่วาดอะไร
    (`Look::shows` เป็น false) และมีแต่คำ (`Content::Words`) อ่านเป็นคำในบรรทัด ไม่ใช่กล่อง: reader วางกล่องคนละบรรทัดกับคำ กล่อง
    ที่มองไม่เห็นจึงมีแต่จะดึงคำออกจากบรรทัด (ลิงก์ท้ายเมลที่มีจุดคั่น, ชื่อที่หน้ากันไม่ให้ตัดกลางคำ); margin ยุบผ่านกล่องที่ไม่มี
    padding หรือขอบด้านนั้นแบบ CSS, กล่องว่างที่ไม่วาดอะไรไม่เกิดเป็น block; รูปใน `html/pictures.rs`; `flow.rs` ต่อข้อความเป็นย่อหน้า: ย่อหน้าที่มีแต่ nbsp หรือ zero-width (ที่ Outlook ใช้เว้นบรรทัด)
    เป็นบรรทัดว่างสูงเท่าข้อความของมัน, whitespace ล้วนไม่เป็นอะไร, ข้อความขนาด 0 ไม่กินที่
  - รูป inline ยืนในบรรทัดของคำ (`Flow::picture`; ช่องว่างก่อนและหลังมันยังอยู่) และ `Flow::take` ให้ `Written`: `Text` (คำกับรูป
    ที่ยืนระหว่างมัน), `Blank` (บรรทัดว่างที่ถูกถือไว้) หรือ `Pictures` (รูปที่ไม่มีคำข้าง ๆ → แถว `Inline` ที่กล่อง inline-block ข้าง ๆ
    เข้าแถวเดียวกัน); รูปที่ขึ้นบรรทัดอยู่บรรทัดเดียวกับคำที่ตามมา. element ที่ `white-space` ไม่ตัดบรรทัดซึ่งอยู่ใน element ที่ตัด
    เปิดช่วง `unbroken` (`Flow::open_unbroken`/`close_unbroken`, ช่องว่างหน้ามันไม่อยู่ในช่วง แบบลิงก์), ช่วงที่เปิดข้าม `take`
    ไปต่อในย่อหน้าถัดไป
  - linear ในขนาด input, nest ไม่เกิน `MAX_NESTING` 32, รูปไม่เกิน `MAX_IMAGES` 256 source; web address ที่เขียนเป็นข้อความ
    กลายเป็นลิงก์
  - **หน้าที่เขียนกลับเป็น HTML** (`document/original.rs`) — ทางเดียวที่เมลของคนอื่นออกจาก tree เป็น HTML อีกครั้ง: `written(tree,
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
