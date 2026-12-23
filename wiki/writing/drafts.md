---
sources:
  - crates/ore-core/src/compose.rs
  - crates/ore-core/src/draft.rs
  - crates/ore-core/src/formatting.rs
  - crates/ore-core/src/store/drafts.rs
  - apps/desktop/src/app/compose.rs
---

# เขียนเมล (`ore_core::{compose, draft}`, `features/composer`, `app/compose`)

เกี่ยวข้อง: [Composer](composer.md), [ส่งเมล](sending.md)

composer เขียน `Draft` และไม่เปลี่ยนเมลเอง: เก็บ ทิ้ง และส่ง ผ่าน `ComposerHost` ซึ่ง app ทำกับ store

- **เริ่มจากอะไร** — `Prefill` (ค่าล้วน): ข้อความใหม่, ลิงก์ `mailto:` หรือคำตอบจาก `compose::answer(store, original, text,
  Answer, zone)` ตามกติกาที่ mail client ใช้ร่วมกัน
  - "ตัวเอง" คือทุกแบบที่ mailbox เดียวกันถูกเขียน (`Account::owns`): `me+shop@` ของ Gmail, iCloud และ Microsoft และจุดใน
    address ของ gmail.com ไม่ทำให้เป็นคนอื่น — Reply All จึงไม่ cc กลับมาหาตัวเอง; ส่งจากได้ไหม (`can_send_from`) ยังเทียบตรงตัว
  - Reply ไปที่ Reply-To ไม่มีก็ผู้ส่ง; ตอบเมลของตัวเอง (`is_own`: From เป็น address ของ account หรือเป็น alias ที่ใช้ร่วมกันซึ่ง
    เมลอยู่ใน Sent, และ Reply-To ไม่ได้ชี้ไปหาคนอื่น) ไปหาคนที่เมลนั้นไปถึงแทน (To ที่ไม่ใช่ตัวเอง ไม่มีก็ Cc); Reply All cc ทุกคนที่เหลือ
    ไม่รวมตัวเองและไม่มีใครซ้ำ; ส่งจาก address ที่เมลส่งมาถึงเมื่อ account ส่งจากมันได้ (`Account::reply_sender`); quote ใต้
    "On …, … wrote:"; References ต่อ conversation (เมลขยะ: แค่ตัวมันเอง ไม่ต่อ conversation ที่ขยะอ้าง)
  - `text` ที่ quote คือ `ore_mime::text::quotable_text` (disk ทำใน `original`): text part หรือ HTML ที่ blockquote แต่ละชั้น
    เป็น `>` อีกตัว (`>> ` สองชั้น) — แบบเดียวกับที่ `compose::quote` ซ้อน quote เดิม (`> a` → `>> a`) คำตอบจึงเห็นว่าใครเขียน
    อะไรทุกชั้น ไม่ใช่ `body.plain` ที่ลบชั้นทิ้งไว้สำหรับค้น
  - Forward ส่งจาก address ของ account ยังไม่มีผู้รับ พร้อม block "Forwarded message" และไฟล์ของเมล
  - หัวเรื่อง "Re:" / "Fwd:" ไม่ซ้อน (`reply_subject`, `forward_subject`)
  - เมลต้นทางไม่อยู่ในกล่องพิมพ์: `Prefill::enclosure` = `Enclosure { kind: Forward | Quote, head, said, html, images }` แบบ
    Gmail — `head` คือบรรทัด "On …, … wrote:" หรือ block "Forwarded message", `said` คือ text ที่ quote ได้, `html` คือ HTML
    เดิมที่ปลอดภัยจะห่อ (`ore_mime::enclosing::enclosable`: หน้าจาก `document::enclosed` กับ style ของมันที่จำกัดอยู่ในหน้านั้น,
    `cid:` เป็น id ปกติ, รูปที่ Ore วางไว้แทนไฟล์แนบไม่ติดไปอีกครั้งเมื่อไฟล์นั้นไปกับ forward อยู่แล้ว; `None` = ไปเป็น text) และ
    `images` คือรูป inline ที่หน้านั้นอ้างจริง (disk เปลี่ยนชื่อเป็น id เดียวกับที่หน้าเรียก). composer แสดง Forward ใต้ข้อความทันที, Quote หลัง "…" (`composer-{n}-quoted`)
    พร้อม "Remove Quoted Text"; `Enclosure::text()` คือรูป text ของมัน (`> ` ทีละบรรทัดสำหรับ Quote). เมลที่เขียนเป็น HTML
    แสดงตามที่มันถูกเขียน: `Dock::enclosures()` คือที่ composer แสดงอยู่, app อ่านมันเป็น `Document` แบบ body ของ reader
    (`app/bodies/enclosed.rs`: สั้นอ่านบน frame, ยาวบน worker; รูปที่มันพกมา และรูปบนเว็บเมื่อผู้ใช้ตั้งให้โหลดเอง) แล้ว
    composer วาดด้วย `ore_page` (`composer-{n}-enclosed-body`, ลิงก์เป็นแค่คำ); ระหว่างอ่านแสดงแค่ head ไม่แสดง text แล้วเปลี่ยน
  - ส่ง: `OutgoingMessage::plain()` = ข้อความของผู้ใช้ + `Enclosure::text()`; HTML = ข้อความของผู้ใช้ (`html` หรือ
    `enclosing::lines`) ตามด้วย `div.gmail_quote` (head แล้ว HTML เดิม, ใน `blockquote.gmail_quote` เมื่อเป็น Quote) และรูปที่
    HTML อ้างจริงเป็น multipart/related — ผู้รับเห็นเมลต้นทางตามที่มันถูกเขียน ไม่ใช่แค่ text. style ของเมลที่ห่ออยู่ใน `<head>` ของ
    เมลที่ไป ไม่ใช่กลางเนื้อความ: Gmail อ่านแต่ที่นั่น และทีละ sheet ต่อ `<style>` ตามที่ผู้ส่งวาง (`Enclosed::sheets`) เพราะ Gmail ทิ้ง
    `<style>` ที่ใหญ่เกินราว 8 KB ทั้งอัน รวมเป็นอันเดียวแล้วหายหมด. ช่องว่างติดกัน เยื้องต้นบรรทัด
    และ tab ของผู้ใช้อยู่ครบใน HTML (`linkify::line_into`: `&nbsp;` แบบ Gmail) และ web address เป็นลิงก์ทั้งอันแม้บางส่วนมี
    รูปแบบ
- **รูปแบบข้อความ (`ore_core::formatting`, `composer/formatting.rs`, `composer/link.rs`, `ore_mime::formatted`)** — แบบ Gmail:
  แถบ Formatting Options ใต้ข้อความ (`composer-{n}-format-bar`, ปุ่ม Aa `composer-{n}-formatting` ซ่อน/แสดง) มี Bold, Italic,
  Underline, Strikethrough, สีตัวอักษร (เมนูสีของ Gmail), Numbered / Bulleted List, Indent Less / More, Quote, Remove
  Formatting และ Insert Link (dialog ที่เติม `https://` หรือ `mailto:` เอง). กล่องพิมพ์เป็น rich `TextEdit` ของ Rune ที่รับแค่
  mark และ block เหล่านี้ (ไม่มีขนาดตัวอักษร: Rune ไม่มี mark ของขนาด)
  - `Draft::formatting` = `Formatting { marks, lines }` — mark (`Bold` … `Link(href)`, `Color(hex)`) เป็นช่วง byte ของ `text`,
    line ทีละบรรทัด (`Paragraph` | `Bullet(level)` | `Numbered(level)` | `Quote`); `Formatting::replace` ขยับมันตามที่ text
    เปลี่ยน (signature ที่ตาม From ไป) จึงไม่ลอยไปทับคำอื่น. drafts และ Outbox เก็บมัน (column `formatting`, V21,
    `ore-store/src/formattings.rs`)
  - ส่ง: ข้อความที่มีรูปแบบไปเป็น HTML ของ `formatted::html` — `<div>` ต่อบรรทัด (บรรทัดว่าง `<div><br></div>`), `<ul>`/`<ol>`
    ซ้อนตามระดับ, `<blockquote>` แบบ Gmail, `<a>` `<font color>` `<b>` `<i>` `<u>` `<s>`, URL ที่ไม่ได้ทำเป็นลิงก์กลายเป็นลิงก์;
    plain text (`Formatting::plain`) เขียนรายการเป็น `* ` / `1. `, quote เป็น `> ` และลิงก์เป็นคำของมันตามด้วย ` <address>`
    (เว้นแต่คำนั้นบอก address อยู่แล้ว) — ข้อความไม่มีรูปแบบยังไปแบบเดิม
  - ⇧Return ในรายการขึ้นบรรทัดใหม่ในรายการเดิม (`Line::Continued`: ไม่มีจุดหรือเลขของตัวเอง, ไปเป็น `<br>` ใน `<li>` เดียวกัน และ
    เลขของรายการถัดไปต่อจากเดิม)
  - กล่องพิมพ์บอกแค่เมื่อ*คำ*เปลี่ยน: undo ตัวหนา หรือ Return ที่จบรายการบนข้อว่างไม่เปลี่ยนคำ `Writing` จึงถามรูปแบบเอง
    (`take_formatting`) เมื่อเวลาเดิน (`tick`) และก่อนส่งหรือออก (`settle`) — ที่ไปคือที่เห็น. คำที่ input method ยังประกอบอยู่
    (ญี่ปุ่น จีน เกาหลี) ก็เห็นอยู่ในกล่องแต่ field ยังไม่บอก `settle` จึงจบการประกอบ (`finish_composition`) ในทุก field ก่อน
    (`take_unfinished`) แล้วอ่านเฉพาะ field ที่เพิ่งจบหรือเพิ่งได้ชิป: draft ที่ไม่มีใครแตะไม่ถูกเก็บซ้ำ. คำและรูปแบบนั้นเป็นของผู้ใช้ ออกจาก draft
    ที่หายไปจาก Drafts แล้ว (`Saving::Left`) จึงยังเก็บมัน ส่วนชิปอย่างเดียวไม่
- **รูปในเนื้อความ (`Draft::pictures`, `Mark::Picture`, `composer/pictures.rs`, `app/bodies/drafted.rs`)** — แบบ Gmail:
  ปุ่ม Insert Photo (`composer-{n}-insert-photo`, dialog เลือกรูป) และไฟล์ที่ลากลงบนข้อความ (`Place::Text`) ที่เป็นรูปที่เมล
  แสดงได้ (png, jpeg, gif, webp) ถูกวางตรง caret, ไฟล์อื่นแนบตามปกติ; ลากลงที่อื่นของ composer = แนบ (`Place::Files`)
  - ⌘V (`pictures::pasted`, `on_input_paste` ของข้อความ): รูปอย่างเดียวบน clipboard (เช่น screenshot) วางตรง caret ชื่อ `image.png`
    แบบ Gmail, ไฟล์ที่ copy มาไปทาง `Place::Text`; รูปที่มากับคำ (เช่นตารางที่ copy มา) วางเป็นคำตามปกติ.
    คำที่ copy หรือ cut จาก composer หนึ่งไปวางในอีกอันพารูปของมันไปด้วย (`pictures::bring_along`: จาก composer ที่ยังเปิดอยู่ หรือ
    จาก Drafts: `MailStore::drafted_picture`); รูปที่ไม่มีใครถือแล้ววางเป็นคำของมัน ไม่ใช่รูปที่ผู้รับเปิดไม่ได้
  - รูปคือ `Mark::Picture(content_id)` ทับข้อความ `[image: ชื่อไฟล์]` (`picture_label`, แบบที่ Gmail เขียนรูปใน plain text) ซึ่ง
    ในกล่องพิมพ์เป็น pill ของ Rune (`picture:{id}`, caret ข้ามทั้งก้อน, ลบทั้งก้อน) วาดด้วย `pill_inline_image` ตามขนาดจริงไม่เกิน
    480 pt; ระหว่าง decode แสดงชื่อ. `Draft::new_picture_id` ไม่ซ้ำกับรูปของตัวเองหรือของเมลที่มันห่อ
  - app decode รูปบน image worker ของ Rune (`Bodies::refresh_drafted` จาก `Dock::pictures()`) แล้วปล่อยเมื่อไม่มี composer ถือ
  - ส่ง: `formatted::html` เขียน `<img src="cid:…">` แทนชื่อ (รูปที่อยู่ใต้ลิงก์กดได้), `builder` ใส่รูปที่ HTML อ้างจริงเป็น multipart/related (รูปที่ลบออก
    จากข้อความแล้วไม่ไป); drafts และ Outbox เก็บรูป (`draft_picture` / `outbox_picture`, V22, `ore-store/src/pictures.rs`: เขียน
    รูปใหม่ครั้งเดียวตาม Content-ID และลบที่ draft ไม่มีแล้ว)
- **ถามก่อนส่ง (`Draft::doubt`, `leaving::go`, `Asking::SendAnyway`)** — แบบ Gmail: ส่งได้แล้วแต่อาจไม่ใช่ที่ตั้งใจ → ถามก่อน
  (Send Anyway / Schedule Anyway หรือ Cancel กลับไปแก้): `Doubt::Empty` ไม่มี subject และไม่มีข้อความของผู้ใช้ (signature ไม่นับ,
  ข้อความที่ forward หรือ quote นับ), `Doubt::NoFiles` ข้อความของผู้ใช้พูดถึงไฟล์แนบ (attached / attachment / enclosed, "แนบ"
  ที่ไม่ใช่ แนบแน่น/แนบเนียน/แนบชิด; บรรทัด `>` ไม่นับ) แต่ไม่มีไฟล์. ถามหลังผ่านเรื่องผู้รับแล้ว ตอบแล้วไม่ถามซ้ำ (`Asked::Anyway`)
- **`Draft`** — field address เก็บ string ตามที่พิมพ์ address ที่ยังพิมพ์ไม่จบก็อยู่ครบ อ่านเป็น `Address` ตอนส่งเท่านั้น:
  `Draft::outgoing` → `OutgoingMessage` หรือ `Unsendable` (ไม่มีผู้รับ | entry ที่ไม่ใช่ address ทีละอัน | `NotFrom`: address ที่
  account ไม่ส่งจากแล้ว — ไม่ส่งในนามอื่นเงียบ ๆ ผู้ใช้เห็น From ใหม่ก่อน)
  - อักขระที่มองไม่เห็นซึ่งติดมากับ address ที่ copy จากที่อื่น (zero-width space, เครื่องหมายทิศทาง) ถูกตัดก่อนอ่าน (`clean_email`)
    เพราะไม่มี server ไหนรับ; ลิงก์ในข้อความก็จบที่อักขระพวกนี้ (`document/web.rs`)
  - entry ที่มี address มากกว่าหนึ่ง (`Jane <jane@x.com> bob@y.com`, `<a@x.com> <b@x.com>`, `<` ที่ไม่ปิด) อ่านไม่ออก
    ทั้ง entry ไม่เลือกอันหนึ่งแล้วทิ้งที่เหลือเงียบ ๆ; `<` `>` ใน quote หรือ comment เป็นส่วนของชื่อ (`address/list.rs`: `Brackets`)
  - `Draft::enclosure` อยู่แยกจาก `text`; drafts และ Outbox เก็บมัน (column `enclosure`, รูปใน `draft_image` /
    `outbox_image`, `ore-store/src/enclosures.rs`) และเมลที่ draft file ไว้คือ `Draft::plain()`
  - signature ของ account วางใต้ข้อความของผู้ใช้ เหนือ quote (`Signature { block, after }` จำว่าวางที่ไหน): เปลี่ยน From
    ข้าม account แล้ว signature ตามไป จนกว่าผู้ใช้จะแก้มัน; signature อย่างเดียวไม่นับเป็นเนื้อหา (`has_content`)
  - `Draft::take_up` — draft ที่เขียนที่อื่น (เมลใน Drafts ที่ไม่มี draft ของ Ore อยู่ข้าง ๆ) เป็น draft ของ Ore ที่ไม่มี signature
    ให้ย้าย. รูปในเนื้อความของมันมาเป็นไฟล์แนบ (`start::taken_up`) และ composer บอก: Ore เขียนต่อเป็นคำ รูปจึงไม่มีที่ยืน แต่ไม่หาย
- **Drafts ใน store (`store/drafts.rs`)** — `save_draft` file draft เป็นเมลใน Drafts ของ account (list, เปิด, ค้น และอยู่ใน
  conversation แบบเมลทั่วไป) แล้วเก็บ `Draft` ไว้ข้างเมลนั้น; save ครั้งถัดไป file ใหม่ใต้ `MessageId` เดิม และสิ่งที่ผู้ใช้ทำกับมันแล้ว
  ยังอยู่ (`Kept`: ดาว, label, snooze, การปิดเสียง — label ของฉบับที่อยู่ใน Trash ไม่ตามมา, ย้าย account แล้วเหลือแค่ดาว; label ไปถึงสำเนาใหม่บน
  server เป็นการเปลี่ยนตามหลัง upload เพราะ server file สำเนาใหม่ไว้ใน Drafts อย่างเดียว); draft
  ที่ take up มา save ครั้งแรกแทนที่เมลต้นทาง — คนเขียนต่อเมลฉบับเดียว ไม่มีสำเนา; ไฟล์ที่ยังเป็น bytes เดิม (`Arc::ptr_eq`)
  ไม่เขียนซ้ำ; `discard_draft(id, taken_from, now)` ลบเมลที่ draft file ไว้ (หรือเมลต้นทางเมื่อยังไม่เคย save)
  - `save_draft(draft, taken_from, stamp)` — `Stamp` (เวลา + Message-ID) ของ save นั้นมาจาก app (`app::stamp`, unique สุ่ม)
  - draft ที่ไป (ทิ้ง, ส่ง — `queue` ใช้เวลาใน `Stamp`, หรือ draft ที่เขียนที่อื่นที่ take up มาแล้วย้ายไป account อื่น) ถูกลบจาก
    server ด้วยเมื่อ sync อยู่ (`doom` เหมือนลบถาวร) — ไม่กลับมาใน sync ถัดไป
  - **upload (`store/uploads.rs`)** — account ที่เก็บ draft บน server (Drafts มีชื่อบน server): ทุก save มี `Upload { stamp, stage }`
    รอ `HOLD` หลัง save ล่าสุด (`Again`) แล้ว `claim_saves(account, now)` แจก `DraftSave { copy: Draft::filed(account), stamp,
    mailbox, flags, tries }` ทีละ draft ครั้งเดียวจน `answer_save`: `Saved(ชื่อ)` → สำเนาใหม่เป็นของ draft และสำเนาเดิมถูก `doom`:
    ลบจาก server เป็นคำขอลบของมันเอง ขอซ้ำจนสำเร็จ. **อย่าลบสำเนาเดิมใน upload เดียวกัน**: ลบไม่สำเร็จแล้วชื่อของสำเนาใหม่ที่ server เก็บไปแล้วหายไปด้วย
    draft จึงถูก upload ซ้ำทุกครั้งที่ลองใหม่ (save ใหม่ระหว่างทาง → upload อีกครั้ง; draft ที่ไปแล้ว หรือย้ายไป account อื่นระหว่างทาง → สำเนาใหม่ถูก doom จาก account ที่
    upload นั้นไป และคำตอบของมันไม่แตะ upload ของ account ใหม่), `Later` → ลองใหม่ทีหลัง, `Refused`
    ของ save ล่าสุด → `Upload::Refused { why }`: draft อยู่ที่นี่ตามที่ save ไว้ ไม่มีใครแจกหรือเร่งมัน (`stage()` เป็น `None`)
    จน save ครั้งถัดไปซึ่ง upload ใหม่; `Refused` ของ save ที่มี save ใหม่กว่าตามมาแล้ว → save ใหม่นั้นไปต่อ (อาจถูกเก็บ).
    `Upload` = `Going { stamp, stage }` | `Refused { why }` — draft ที่ถูกปฏิเสธนับเป็น "กำลัง upload" (`is_uploading`) เพราะ
    save ล่าสุดของมันอยู่ที่นี่เท่านั้น: สำเนาเก่าบน server (ถ้ามี) จึงไม่ทับมัน. `refused_drafts()` = draft ที่ถูกปฏิเสธและยัง file
    ใน Drafts ของ account ใหม่สุดก่อน (`RefusedDraft { message, draft, why }`) — ย้ายออกจาก Drafts (เช่นลง Trash) คือปล่อยมันแล้ว
    draft ที่ take up จาก server แล้ว save ที่นี่แทนสำเนานั้นบน server
  - ออกจากหน้าต่าง Ore ไป app อื่น หรือปิด Ore: `end_hold` จบการรอ `HOLD` ของ upload ด้วย (`release_uploads`: ที่ล้มมาแล้วรอ
    รอบของมันตามเดิม) และการปิดรอ draft ที่กำลังไป (`has_unsent`) เท่ากับที่รอการเปลี่ยนอื่น — draft ที่เพิ่งเขียนจึงอยู่ที่โทรศัพท์
    เมื่อผู้ใช้ลุกจากเครื่อง ไม่ใช่เมื่อเปิด Ore ครั้งหน้า
  - ระหว่าง upload: flag ที่เปลี่ยนรอไปพร้อม upload (`releasable` ไม่ปล่อย), `requests_due` / `hurry` นับ upload ด้วย,
    `pending_work.drafts` นับ draft ที่ server ยังไม่มี save ล่าสุด (หรือ account ไม่เก็บบน server)
- **ไฟล์ที่แนบ** — จาก file dialog ของระบบ (⇧⌘A, ปุ่ม) หรือลากมาวาง → `ComposerHost::read_files` → app อ่านทีละไฟล์บน worker
  ของ batch นั้น (`Attaching`) แล้ว `composer::attach(batch, index, read)` ทันทีที่แต่ละไฟล์อ่านเสร็จ; ระหว่างนั้น chip แสดงชื่อ
  และ × (`coming-{attempt}-{index}-stop`) ให้หยุดไฟล์ที่ช้า (`Writing::stop`: ไม่รอแล้ว มาทีหลังก็ทิ้ง) และส่งรอจนไฟล์ที่ยังรออยู่
  มาครบ (`Coming { files, unattached }`); ที่แนบไม่ได้ (`Unattached`) เก็บไว้บอกรวมในประโยคเดียวเมื่อไฟล์สุดท้ายของ batch มาหรือ
  ถูกหยุด: อ่านไม่ได้ (รวม folder, pipe, device — ดู metadata ก่อนเปิด เพราะ pipe
  ไม่มีวันจบและจะค้างทั้ง batch) | ใหญ่เกิน `OutgoingAttachment::LARGEST` (150 MB, อ่านไม่เกินนั้นแม้ไฟล์โตระหว่างอ่าน)
- **`mailto:`** — `ore_mime::mailto::parse` อ่านแค่ to/cc/bcc/subject/body (ไม่รับ attach: ลิงก์ส่งไฟล์ออกจากเครื่องไม่ได้;
  control character ใน field ผู้รับทิ้งทั้ง field จึงเริ่ม header เองไม่ได้) → `App::write_to`:
  - ลิงก์ในเมล: `open_link` ส่ง `Destination::Mail` มาที่นี่แทนการเปิดด้วย app อื่น
  - ระบบเปิดลิงก์ด้วย Ore: `AppSpec::on_open_url` → `App::open_url` (บน macOS ลิงก์ที่ launch Ore มาก่อน frame แรก)
  - `MailEvent::Write(prefill)`: เมลยังโหลดไม่เสร็จ (`Mail::Opening(waiting)`) ลิงก์รอในนั้นตามลำดับ แล้ว `Loaded` → `MailEffect::Write`
    → `App::write_links` เปิดทีละอัน; เปิดเมลไม่ได้ (`Failed`/`Unopened`/`InUse` ทั้งที่รออยู่และที่มาทีหลัง) → `MailEffect::Unwritten`
    → notice "Ore can’t open its mail right now…" แทนการทิ้งเงียบ ๆ; ไม่มี account ให้ส่งจาก → "Add an account first…"
  - ทั้งสองทางปิด Settings ก่อน (`App::close_settings`, ตัวเดียวกับที่ notification และ alert ใช้): Settings คลุมทั้งหน้าต่าง
    composer หรือ notice จะจมอยู่ข้างหลัง
  - เขียนจาก account ของ mailbox ที่หน้าต่างแสดง (`Scope::Mailbox`) ไม่งั้น account แรก — New Message (⌘N, ปุ่ม) ก็เหมือนกัน
