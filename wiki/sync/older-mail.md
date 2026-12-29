---
sources:
  - features/message-list/src/older.rs
  - apps/desktop/src/app/sync/older.rs
  - crates/ore-core/src/remote.rs
  - crates/ore-core/src/store/sync.rs
---

# เมลเก่า: Load Older (`message-list/older`, `app/sync/older`)

เกี่ยวข้อง: [Sync ในหน้าต่าง](in-the-app.md), [Sync ต่อ account](account-sync.md), [อ่าน Gmail](gmail-reading.md), [สำเนาของ server](server-copy.md)

server ให้แค่เมลใหม่สุดตอนอ่านครั้งแรก (IMAP 200, demo 12). ที่เก่ากว่ามาทีละ batch ขณะผู้ใช้เลื่อน และต้องรู้สึกเหมือน list ไม่มีท้าย: เมลมาก่อนผู้ใช้ถึง และเมื่อมาไม่ทัน list ก็ยังเลื่อนต่อได้

## ขอเมื่อไร: ตามวันที่ ไม่ใช่ตามจำนวนแถวที่เหลือ

แต่ละ account ถูกอ่านย้อนถึงคนละวัน: ที่ได้เมลวันละร้อยฉบับอ่านย้อนได้ไม่กี่วัน ขณะที่ที่ได้วันละฉบับอ่านย้อนได้เป็นปี. ใน All Inboxes เมลที่ยังขาดของ account แรกจึงอยู่ *กลาง* list
และท้าย list ไม่บอกอะไรเลย. กฎ:

- `Progress::read_to` — ตั้งแต่เมื่อไรที่เมลของ scope อยู่ที่นี่ครบ. store คิดเองจาก batch ที่อ่านย้อน และ batch ของการอ่านครั้งแรก: เวลาของฉบับ*กลาง*ของชุด (`ChangeSet::listed_to`)
  เพราะ server แทรกฉบับเก่ามากไว้ในชุดใหม่ได้ (เมลที่เพิ่งย้ายเข้า folder ของ IMAP, [รายการของ Gmail](gmail-reading.md)). เคลื่อนลงอย่างเดียว. ฐานข้อมูลจากก่อนมีเลขนี้ไม่รู้ → ขอหนึ่ง batch แล้วจึงรู้
- `MailStore::older_mail(scope)` → `Behind { account, scope, read_to }` ต่อ account ที่ server ยังมีอีก; `is_short_of(วันที่)` = อาจขาดเมลที่มาตั้งแต่วันนั้น
- list ขอด้วยวันที่ของแถวที่อยู่เลยจอไป `LEAD` (150) แถว: server ตอบ 50 ฉบับในราวหนึ่งวินาที ซึ่งการปัดแรง ๆ ผ่านราวสี่สิบแถว. ถามทุก poll (`refresh`) จึงอ่านต่อเองจนพอ หรือถึงฉบับแรก
- แต่ละ account ถูกถามเอง: ที่กำลังอ่านอยู่หรือล้มไม่กันที่เหลือ
- list ที่ยังไม่ได้ layout และผลการค้นหาไม่ขอ; list ว่างขอทันที

Gmail อ่านเป็น account เดียว แต่ Inbox อาจเป็นหนึ่งในสิบของเมลทั้งหมด จึงอ่านย้อน*ทีละ label* เมื่อ list แสดง label เดียว (`Provider::reads_labels_back`): `SyncScope::Mailbox(label)`
มี `Progress` ของมันเองข้าง ๆ ของ account ซึ่งไม่ขยับตาม. `read_to` ของ label คือที่ไกลกว่าของทั้งสอง. ข้อจำกัด: label ที่อ่านถึงฉบับแรกแล้วจะไม่ถูกอ่านย้อนอีก
ฉบับเก่าที่ถูกย้ายเข้ามาระหว่างที่ history ของ Gmail ขาดช่วงและ Ore ไม่เคยมี จึงมาเมื่ออ่านทั้ง account ถึงเท่านั้น

## ท้าย list (`Foot`)

- **`OlderMail::Coming`** (มีที่กำลังอ่านหรือยังไม่ได้ขอ) — ที่ว่างของแถวที่จะมา `PLACES` (40) แถว key `message-older`, `message-older-<n>`: สูงเท่าแถวจริง สีเรียบ นิ่ง. เลื่อนเลยท้ายได้
  และเมลที่มาลงแทนที่ตรงนั้นโดยไม่มีอะไรขยับ เพราะแถวรู้ความสูงก่อนวาดและที่ว่างไม่เป็นหลักของการเลื่อน (`no_scroll_anchor`: Rune ยึดแถวแรกบนจอด้วย key ถ้ายึดที่ว่าง เมลที่มาจะดันมันลงไป)
- **`OlderMail::Failed(why)`** (ไม่เหลือที่ขอได้แล้วนอกจากที่ล้ม) — แถวเดียวบอกเหตุผล + Try Again (`retry_older`). ล้มแล้วไม่ขอเองอีก จนผู้ใช้กด เปลี่ยน scope หรือ
  server ที่ไปไม่ถึงกลับมา (`Syncing::finished`). key ต่างจากที่ว่างเพราะความสูงของมันต้องวัด
- list ว่าง — `Loader` กลางพื้นที่ หรือ "Couldn’t Load Messages" + เหตุผล แทน "… is empty": มันไม่ว่าง เมลยังอยู่บน server

scene: `older-mail-coming` (ถ่ายโดยไม่ `--settle`: settle แล้วเมลมาครบ), `older-mail`, `older-mail-empty`
