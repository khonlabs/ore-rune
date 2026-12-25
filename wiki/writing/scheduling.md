---
sources:
  - features/composer/src/scheduling.rs
  - crates/ore-core/src/store/scheduled.rs
  - features/reader/src/scheduled.rs
  - apps/desktop/src/app/scheduled.rs
---

# ตั้งเวลาส่ง (`composer/scheduling`, `store/scheduled`)

เกี่ยวข้อง: [ส่งเมล](sending.md), [Outbox](outbox.md), [เก็บ ส่ง ปิด และเอากลับ](leaving.md)

- **Schedule send (`composer/scheduling`, `Phase::Scheduled`, `MailStore::schedule`)** — แบบ Gmail ในเครื่อง: ปุ่มนาฬิกาข้าง Send
  เปิดเมนู Tomorrow morning (08:00) / Tomorrow afternoon (13:00) / Monday morning (08:00, ไม่แสดงถ้าพรุ่งนี้เป็นวันจันทร์) จาก
  `later::SendLater::offered(now, zone)` แต่ละอันบอกเวลา (`format::coming`) และ Pick Date & Time… (`Asking::PickTime` ถือ
  `DateTimeFieldState`; `Dock::when_mut` ให้ field แก้) ที่ไม่รับเวลาที่ผ่านไปแล้ว. เมลออกจาก Drafts ไป outbox เป็น `Scheduled { at }`
  (เก็บลง disk tag "scheduled"), ปิด Ore ไม่ส่ง (`Closing` ไม่แตะ) และเปิด Ore หลังเวลาแล้วส่งทันที. Send Now คือทำให้ถึงเวลาตอนนี้: เมลไปตาม[คิวของ account](sending.md)
  เหมือนฉบับอื่น และ store ลงวันที่ใหม่เป็นเวลาที่มันเริ่มไปจริง. ไปได้ตามปกติไม่มีใครบอก (ผู้ใช้ไม่ได้เพิ่งกดอะไร), [ไปไม่ได้จึงบอก](departures.md). notice "Scheduled for …" มี Undo / ⌘Z (`TakeBack` ได้ทั้ง Held และ
  Scheduled — `Phase::can_take_back`); `App::forget_sent` ปล่อย `Change::Send` ของเมลที่เลยจุดเอาคืนแล้วทุกทาง. ระหว่างรอมันอยู่ใน Outbox ท้ายสุด
  - **Ore เป็นคนส่ง ไม่ใช่ server** จึงไปได้เฉพาะเมื่อ Ore เปิดอยู่: เมนูและ dialog บอกไว้ตรงที่เลือกเวลา (`NEEDS_ORE`) เพราะคนที่มาจาก Gmail คาดว่าปิดเครื่องได้
  - **เอากลับมาแก้แล้วไม่ไปตามเวลาเดิมอีก** (Undo หรือ Edit จาก Outbox) ไม่งั้นเมลที่แก้ค้างอยู่ไปเองทั้งครึ่ง ๆ กลาง ๆ. composer จำเวลา (`Writing::was_for`)
    และบอกเหนือปุ่มว่า "No longer scheduled for …" พร้อม Schedule Again กดครั้งเดียว ตราบที่เวลานั้นยังไม่ผ่าน (`scheduling::taken_back`)
  - เวลาที่ผ่านไปขณะ composer ถามอะไรอยู่ → [ไปทันที](leaving.md)
- **เมลที่ตั้งเวลาส่งไว้บน server (`store/scheduled`, `reader/scheduled`, `app/scheduled`)** — ตั้งจากหน้า Gmail เอง ไม่ได้อยู่ใน
  outbox ของ Ore. Gmail ไม่มีเครื่องหมายของมันในเอกสารของ API หรือ IMAP จึงดูจากสิ่งที่เอกสารบอก: วันที่ของเมลคือเวลาที่มันจะไป
  และ Gmail ติด Sent ให้ทุกฉบับที่ส่งแล้ว, Drafts ให้ draft — `MailStore::scheduled_for(message, now)` = เมลจาก address ที่ account
  ส่งได้ ลงวันที่ข้างหน้า และไม่อยู่ใน Sent, Drafts, Inbox, Trash, Junk; เฉพาะ account ที่ใช้ label (ใน folder เมลที่ส่งแล้วย้ายไปไหนก็ได้).
  ไม่เก็บลง disk เพราะตามจากเมลเอง. มันเป็นเมลของผู้ใช้เองเหมือนที่อยู่ใน Sent และ Drafts (`is_own_outside_inbox`): Junk ทั้ง
  conversation ไม่แตะมัน จึงยังไปตามเวลา. reader บอก "Scheduled for …" แทนวันที่ (การ์ดและ bubble) และเมื่อเปิดขยายบอกว่ายังไม่ได้ส่ง
  และให้ไปแก้หรือยกเลิกใน Gmail (API ไม่มีทางยกเลิก); แถวใน list มีนาฬิกา (`message-{id}-scheduled`,
  `Gathered::scheduled` = ฉบับแรกที่จะไป). `App::follow_scheduled` จำเวลาของฉบับถัดไปให้หน้าต่างตื่นตอนนั้น (`next_scheduled` อ่านแค่หัวของ
  list เรียงใหม่สุดก่อนของแต่ละ account); ส่งแล้วเป็นอย่างไรมากับ sync ถัดไป
