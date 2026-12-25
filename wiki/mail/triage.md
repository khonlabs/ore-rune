---
sources:
  - features/reader/src/asking.rs
  - features/reader/src/triage.rs
  - features/reader/src/toolbar.rs
  - features/reader/src/labeling.rs
  - features/message-list/src/hover.rs
  - crates/ore-core/src/store/labels.rs
  - crates/ore-core/src/store/moving.rs
---

# จัดการเมล (`reader/triage`)

เกี่ยวข้อง: [Snooze, Mute, Filters, Block, Unsubscribe](snooze-mute-filters.md), [สำเนาของข้อความเดียวกัน](message-copies.md), [สิ่งที่ขอ server](../sync/requests.md)

ปุ่มบนแถบของ pane (toolbar, `reader/toolbar`: cluster file แล้ว mark ทางซ้าย, ทางขวาคือการอ่าน — Thread/Chat แล้ว
Summarize, Translate และ More (⋯) ที่มี Mark Important, Mute, Expand/Collapse All, Copy as Markdown, Print All) และคีย์เดี่ยวเรียก `reader::run(host, Command, tx)` ตัวเดียวกันกับข้อความที่เลือกทั้งหมด คีย์จึงทำสิ่งเดียวกับปุ่ม
เสมอ (tooltip บอกคีย์); context menu เรียก `run_on` กับข้อความของมัน

- **Toolbar พอดีห้อง (`reader/toolbar`)** — `Offered` (สิ่งที่มีให้สำหรับข้อความที่เลือก) + `folding(offered, tool, room, kept)`
  (ล้วน): วัดห้องของ toolbar (`reader-actions`) กับความกว้างปุ่ม (`reader-read`) จาก layout ครั้งก่อน แล้วพับเข้า More ทีละอัน
  ตาม `Tool::FOLDING` (View → Translate → Summarize → Label as → Move to → Snooze) จนพอดี; file, mark และ More ไม่พับ; ก่อน
  layout ครั้งแรกไม่พับอะไร. ปุ่มที่เมนูเปิดอยู่ (`kept`) ไม่พับ: คีย์ `v`/`l`/`b` ขณะปุ่มถูกพับจึงพาปุ่มกลับมาให้เมนูเปิดใต้มัน
  แล้วพับอีกเมื่อเมนูปิด. More เป็น `MessagesMenu` แบบ `Opened::Toolbar` บนข้อความที่เลือก (submenu ของ Move/Label/Snooze
  ที่พับใช้ state เดียวกับ context menu)

- **`Command`** — Archive, Junk, Trash, MoveToInbox, MarkRead, ToggleFlag, MoveTo, DeleteForever; `outcome` (ล้วน) ตัดสินว่า
  จบเป็น `Apply(MailIntent)` | `Ask(Asking)` | `Nothing` ตามที่ที่ทุกข้อความอยู่ (`discarded`: ทุกอันอยู่ Trash หรือทุกอันอยู่ Junk
  — ปนกันหรือมีอันที่เก็บไว้ได้ทางเข้าแบบเมลปกติ): Junk ใน Junk คือกลับ Inbox, Trash ใน Trash คือถามก่อนลบถาวร; Read ถ้ามีอัน
  ไหนยังไม่อ่าน, Flag ถ้ามีแถวไหนยังไม่แสดงธง (แถวแสดงธงเมื่อฉบับไหนของ conversation มี); ทั้งหมดเป็น `MailIntent` เดียว undo
  ทีเดียว ส่งให้ `ReaderHost::apply_to_rows` ซึ่งขยายไปใน conversation เท่าที่สิ่งที่ทำไป (`MailStore::reach`) หรือจากเมนูของข้อความเดียว
  `ReaderHost::apply` เฉพาะที่ระบุ (`Extent::{Rows, Messages}`); `reader::ask` เปิดคำถามหรือเมนูโดยไม่ทำอะไร (scene `move-to`,
  `delete-forever` ไม่มี `Tx`)
- **แถบ** — เมลปกติ: Archive · Junk · Trash · Move to…; ใน Junk: Not Junk · Trash · Delete Forever…; ใน Trash:
  Move to Inbox · Delete Forever…; แล้วตามด้วย Read/Unread · Flag
- **`Asking`** (`reader/asking.rs`) — สิ่งที่ reader รอคำตอบ คำถามหรือเมนู ทีละอย่าง overlay จึงไม่ซ้อนกัน; เมนู Move to…, Label as… และ Snooze ของแถบไม่ถือ id: มันเป็นของสิ่งที่เลือกอยู่ และขยายไปทั้ง
  conversation เมื่อเลือกคำตอบแล้ว;
  ระหว่างถาม คีย์เดี่ยวของหน้าต่างไม่ทำงาน (rune ส่งคีย์ที่ modal ไม่ได้ใช้ขึ้นไปถึง `on_key`); คำถามเป็นเรื่องของสิ่งที่ reader
  แสดง จึงจบเมื่อสิ่งที่เลือกเปลี่ยน — `App::choose` เรียก `Reader::leave` — และเมื่อสิ่งที่มันถามถึงหายไปจาก store (ลบจากมือถือ, account
  ถูกลบ, ไฟล์ที่ฉบับเต็มไม่มี): `reader::follow_store` ใน `App::poll` ถาม `Asking::stands` ซึ่งทุก variant ต้องตอบ ไม่อย่างนั้น dialog หายแต่คีย์ของ
  หน้าต่างยังรอคำตอบที่ไม่มีใครเห็น
- **Move to…** — rune-kit `Menu` ของ mailbox ที่รับเมลที่ย้ายมา (`Mailbox::takes_moved_mail`: ไม่ใช่ All Mail, Flagged,
  Important, Drafts, Sent หรือ folder ที่ถูกทิ้ง) ใน account เดียวกับทุกข้อความ (ข้าม account ก็ย้ายไม่ได้) และไปแล้วมีอะไรเปลี่ยน: ไม่ใช่ที่ที่ทุก
  ข้อความอยู่แล้ว และเมลที่ผู้ใช้ส่งไม่มี Archive หรือ Junk ให้ (`MailStore::move_targets`) เรียงและเยื้องแบบ sidebar. ไปที่ไหน
  คือทำอะไรมีที่เดียว `MailStore::move_to`: Inbox, Archive, Junk, Trash คือคำสั่งชื่อนั้น จากเมนูจึงได้ผลเดียวกับปุ่ม คีย์ และการลากไป
  sidebar; `Action::Move` ไปได้แต่ folder หรือ label ของผู้ใช้ ที่อื่น store ปฏิเสธ (`StoreError::NotMovedInto`). บัญชี label:
  ย้ายออกจาก label ที่เปิดอยู่ด้วย (`Move { from }`) เว้นแต่ Sent และ Drafts ซึ่ง server ไม่เคยเอาออก (`MailboxRole::lets_mail_out`)
- **Label as… (`reader/labeling`)** — แบบ Gmail (l, ปุ่ม tag บนแถบถัดจาก Move to…, submenu "Label as" ใน context menu, เมนู
  Message): `MailStore::labels_for(conversations)` = label ที่ผู้ใช้สร้าง (`MailboxRole::Custom`) ของ account เดียวที่ใช้ label พร้อม
  `Labeled { Every, Some, No }` — Every มีเครื่องหมายถูก, Some บอก "On some"; เลือกแล้ว `labeling::toggled` เป็น `Action::Labels` เดียว
  (ทุกอันมีแล้ว → เอาออก ไม่งั้นติดให้ทุกอัน) ไม่ย้ายเมล undo ได้; account แบบ folder ไม่มีเมนูนี้. เครื่องหมายและผลของแถวเป็นของทั้ง
  conversation: ติดที่ทุกฉบับยกเว้น draft (draft ที่ไม่มีจึงไม่ทำให้เป็น Some) เอาออกจากทุกฉบับที่ติดอยู่; ของเมนู ⋮ ในข้อความเป็นของฉบับนั้น
  ฉบับเดียว. context menu เปิด submenu ทีละอัน (`MessagesMenu::submenu: Option<Submenu>`). แถวใน list แสดง label ที่ฉบับไหนก็ตามของ
  มันติด (`MailStore::labels_of`, `Gathered::labels`) เป็น chip เงียบ ๆ (ขอบ `border_muted`, ไม่มีสี — สีเป็นของคนและชนิดไฟล์)
  ก่อนหัวเรื่องไม่เกิน `MOST_CHIPS` (2) ยกเว้น label ที่ list แสดงอยู่ และชื่อของแถวบอก "labelled …"
- **ปุ่มของแถว (`message-list/hover`)** — แบบ Gmail: ชี้ที่แถวแล้ว cluster (`surface::cluster`, ทึบ เพราะทับตัวหนังสือ) โผล่ที่ปลายบรรทัดล่าง
  (`group_opacity` ใต้ `hover_group_pointer` ของแถว) มี Archive / Move to Trash (ใน Junk: Not Junk; ใน Trash: Move to Inbox,
  Delete Forever…) และ Mark as Read/Unread; ธงบนบรรทัดบนกดสลับได้ (ปักแล้วเห็นเสมอเป็นสี `signal`, ยังไม่ปักโผล่เมื่อชี้).
  ทุกปุ่มทำกับแถวนั้นแถวเดียว ไม่แตะสิ่งที่เลือก: `MessageListHost::act(row, RowAct)` → app แปลงเป็น `reader::Command` แล้ว
  `reader::run_on` (feature ไม่พึ่งกัน). กด face = checkbox (`selection::Event::Check(row)`, x ส่งแถวที่คีย์บอร์ดอยู่):
  ชี้แล้วเห็นเครื่องหมายถูกทับ face, แถวที่เช็กอยู่ (เลือกโดยไม่มีอันไหนเปิด) แสดงวงกลม `bg_accent` (หมึก) กับเครื่องหมายถูกสี `knob_on` แทน face.
  ปุ่มเหล่านี้ไม่เป็น Tab stop เพราะคีย์และ context menu ทำได้เหมือนกัน
- **Delete Forever** — เฉพาะเมลใน Trash/Junk จากแถวคือทั้ง conversation ที่อยู่ที่นั่นด้วยกันแม้ list แสดงแค่บางฉบับ (`reach`);
  Dialog ที่ Cancel เป็นปุ่ม default (Return = เก็บไว้) บอกหัวเรื่องเมื่อมีข้อความเดียวและจำนวนเมื่อหลายข้อความ. store ลบเฉพาะที่ยัง
  อยู่ใน Trash/Junk ตอนกดยืนยัน: ฉบับที่ถูกเอากลับระหว่างที่ถามอยู่ (เช่นจากเครื่องอื่น) ไม่หาย
- **คีย์เดี่ยว** แบบ Gmail (e ! # i ⇧I ⇧U s v, ⌫/⌦ = Trash; `;` `:` เปิด/ยุบทั้ง conversation) และ chord แบบ Apple Mail
  ที่ใช้ได้แม้ปิดคีย์เดี่ยว (⌃⌘A, ⇧⌘J, ⌃⌘I, ⇧⌘U/⌥⌘U, ⇧⌘L, ⌥⌘→/⌥⌘←) อยู่ในตาราง `KEYS` ของ
  `triage`/`answer`/`conversation` (ดู [คีย์ลัด](../app/shortcuts.md)) — `ore_ui::keys::typed_single` อ่านตัวที่พิมพ์: layout ที่พิมพ์ตัวละติน
  ใช้ตัวที่พิมพ์ (E ของ Dvorak คือ E), layout อื่นเช่นไทยใช้ตัวของ US keyboard ที่ตำแหน่งนั้น (`tx.physical_key()`) — ตัดสิน
  ต่อ layout ด้วย `tx.key_base()` ไม่ใช่ต่อตัวอักษร: Shift-1 บนไทยพิมพ์ "+" แต่คือ "!"
- **คลิกไม่เอาโฟกัส** — `shell::view` เรียก `cx.keyboard_focus_only()`: ปุ่มที่คลิกไม่รับ keyboard focus (แบบ AppKit)
  คีย์เดี่ยวและ ⌘Z หลังคลิกจึงยังเป็นของหน้าต่าง และปุ่มที่หายไปพร้อมสิ่งที่มันทำ (Trash, Undo บน notice) ไม่ทิ้งโฟกัสให้ตกไป
  ที่ช่องค้นหา; text field และ list ยังรับโฟกัสเมื่อคลิก. สิ่งที่หายไปพร้อม keyboard ก็คืนมันให้หน้าต่าง (`cx.no_focus_rescue()`): ปกติ Rune ยกให้ตัวที่
  อยู่ใกล้ที่สุดโดยไม่มีอะไรบอก หลังส่งเมลมันจึงไปอยู่บนลิงก์ของเมลข้างหลัง และ Return ถัดไปเปิดลิงก์นั้น. ขณะ composer อยู่หน้าให้ Rune ยกต่อได้
  เพราะที่ใกล้ที่สุดอยู่ใน composer เอง
