---
sources:
  - features/message-list/src/older.rs
  - apps/desktop/src/app/sync/older.rs
---

# เมลเก่า: Load Older (`message-list/older`, `app/sync/older`)

server ให้แค่เมลใหม่สุดตอนอ่านครั้งแรก (IMAP 200, demo 12); ที่เก่ากว่ามาเมื่อผู้ใช้เลื่อนไปถึง ทีละ batch

- **list (`features/message-list/src/older.rs`)** — `OlderMail`: `None` | `Waiting` | `Loading` | `Failed(ServerError)` จาก
  `MessageListHost::older_mail`; ขอเอง (`load_older(false)`) เมื่อ list ของ scope ที่เปิดใกล้ท้าย — แถวบนจอเลยแถวที่
  `len − 25` (`AHEAD` ใน `lib.rs` ร่วมกับหน้าถัดไปของการค้นบน server, ประมาณสองหน้าจอ ให้มาก่อนผู้ใช้ถึงท้าย) หรือ list ว่าง — และเมลเก่ารออยู่ (`Waiting`): ตรวจทั้งตอนแถวบนจอ
  เปลี่ยน (`on_visible_rows`) และทุก poll (`refresh` คืน true เมื่อขอ: ล้มทันทีได้) จึงอ่านต่อเองจนเลยท้ายจอพอ หรือถึงฉบับแรก;
  list จำแถวที่เห็นบนจอล่าสุด (`visible`) กับสิ่งที่มันแสดงตอนนั้น (`seen_in`) แล้ว `near_end` เทียบกับจำนวนแถว*ตอนนี้* — แถวที่มา
  ทีหลัง (pass แรกของ account ที่เติม list ที่เคยมีไม่กี่แถว) ทำให้ท้ายไกลออกไปทันทีโดยไม่ต้องรอ layout ถัดไป; scope อื่น
  (ก่อน layout แรกของ list ใหม่) และผลการค้นหาไม่ขอ
- **แถวท้าย** — virtual row ถัดจากแถวสุดท้าย (key `message-older`; growth stack ต้องเป็นลูกสุดท้ายของ scroll จึงไม่ใช่ sibling)
  ตราบที่มีเมลเก่า: `Loader` จาง ๆ ระหว่างรอ/อ่าน, ล้ม → "Couldn’t load older messages. {why}" + ปุ่ม Try Again
  (`load_older(true)`); list ว่าง: `Loader` กลางพื้นที่ หรือ empty state "Couldn’t Load Messages" + เหตุผล + Try Again แทนคำว่า
  "… is empty" (มันไม่ว่าง: เมลยังอยู่บน server); ล้มแล้วไม่ขอเองอีกจนผู้ใช้กด หรือเปลี่ยน scope
- scene: `older-mail` (Sent ของ demo account: แถวใหม่สุด + ล้มเพราะ server ไปไม่ถึง), `older-mail-empty` (Archive ที่เมลเก่ากว่า
  ที่อ่านทั้งหมด)
