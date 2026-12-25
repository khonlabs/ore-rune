---
sources:
  - apps/desktop/src/app.rs
---

# Data flow

เกี่ยวข้อง: [หลักการและชั้น dependency](overview.md), [เมลบน disk](../storage/database.md), [Sync ในหน้าต่าง](../sync/in-the-app.md), [ความเร็ว](../tooling/speed.md)

**อ่าน:** `MailStore` → `*Host::store()` → `view` (ทุก frame ที่ state เปลี่ยน; idle window ไม่วาดอะไร)
- แถวของ list (`message_list::rows`) ประกอบครั้งเดียวผ่าน `rune::Selector` ต่อ `MailStore::listing_revision(scope)` ซึ่งขยับเมื่อ
  สิ่งที่ scope แสดงเปลี่ยน ไม่ใช่เมื่อเมลแค่ถูกอ่านหรือติดธง; สิ่งที่ขึ้นกับการอ่านหรือธงด้วย (ผลค้น, ตัวเลขของแท็บ) ใช้
  `MailStore::revision()`. ตัวเลขไม่อ่านถาม store ได้ทุก frame ไม่ต้อง cache ([ความเร็ว](../tooling/speed.md))

**เขียน:** ปุ่ม/คีย์ → `MailIntent` → `ReaderHost::apply_to_rows` → `App::perform_on_rows` (`MailStore::reach`; ปุ่มของ
notification: `App::perform_on_rows_unseen`; เมนูของข้อความเดียว:
`apply` → `App::perform`) → `MailStore::apply` → `Undo` → `History`
- `perform` ดูแล selection: หาที่ของสิ่งที่เลือกก่อน apply (`App::stood`) แล้ว `follow_change` — ข้อความที่เลือกที่ออกจาก list
  หลุดไป และแถวถัดไปเปิดแทนเฉพาะเมื่อผู้ใช้จบกับฉบับที่เปิดอยู่เอง (ดู [เลือกเมล](../mail/selection.md))
- การเปลี่ยนทุกครั้งที่ undo ได้เข้า `History` (การ mark read เพราะเปิดอ่านไม่นับ); ⌘Z เอาอันใหม่สุดคืน, ปุ่ม Undo บน
  notice เอาคืนเฉพาะการเปลี่ยนที่ notice นั้นบอก (`ChangeId`) แม้มีการเปลี่ยนอื่นตามมา — ปลอดภัยเพราะ `MailStore::undo`
  คืนเฉพาะส่วนที่ยังเป็นอย่างที่การเปลี่ยนนั้นทิ้งไว้ (mailbox และ flag ทีละตัว) จึงไม่ทับการเปลี่ยนที่ใหม่กว่า
- ปฏิทินเดินทางเดียวกัน: `CalendarIntent` → `CalendarHost::change_calendars` → `App::change_calendars` → `CalendarStore::apply`
  → `Change` ที่มี notice เข้า `History` (`Change::Calendar`) พร้อม notice; `take_back_calendars` ปิด notice แล้ว
  `CalendarStore::undo` ซึ่งบอกปัญหาเมื่อเอาคืนไม่ได้แล้ว. เอา account ออก = ลืมการเปลี่ยนของมันทั้งเมลและปฏิทิน
  (`change.account`) และปิด notice ของมัน
- error จาก store และจาก disk/ลิงก์ไม่ panic: กลายเป็น notice ปัญหา (`Notice::Problem`) อยู่จนผู้ใช้ปิด

**[ส่ง](../writing/sending.md):** composer → `ComposerHost::save_draft` + `send` → `MailStore::queue` (Held) → `App::poll` → `MailStore::ask_due` เลือก account ละอย่างเดียว → disk จด phase →
`Mailer` (worker) ทำ `Errand` → `Report` + wake → `Report::keep` ใส่ลง store: ขั้นต่อไป, ไปแล้ว (file ใน Sent) หรือล้ม (`Phase`) → [บอกผู้ใช้](../writing/departures.md) และ `outbox::refresh` (ทุก poll)

**`App::poll` (`app/poll.rs`)** ดูทุกอย่างใหม่ทุก frame เป็นขั้นที่พึ่งขั้นก่อนหน้า: `take_news` (สิ่งที่ thread อื่นและระบบส่งมา; ก่อน sync
account ที่เพิ่งเพิ่มจึงเริ่มเลย) → `move_mail_on` (sync, ส่ง แล้ว save ก่อนขอ body ใด ๆ เพราะ disk ทำงานตามลำดับ) → `follow_mail` (list,
sidebar, เมนู, notice, ปฏิทิน) → `refresh_pages` (body, หน้าเมล, reader และ composer ที่ตามมัน) → การออกจาก Ore, ผู้ช่วย และสิ่งที่ถามไว้ล่วงหน้า (เมลข้าง ๆ, ส่วนที่เหลือของ conversation)
- **ปลุกครั้งเดียว** — ท้าย poll `wake_for_next` ตั้ง `NEXT_DUE` ที่เวลาที่เร็วสุดใน `next_due` รายการเดียวของทุกอย่างที่รอนาฬิกา (hold ของ outbox,
  snooze, sync, เที่ยงคืนของ list, นาทีของปฏิทิน, reminder, notice, …). การปลุกทำอย่างเดียวคือให้ poll อีกรอบ ซึ่งหาเวลาใหม่ทั้งหมดเสมอ
  key เดียวจึงพอ: ของใหม่ที่ต้องรอเวลาเพิ่มบรรทัดใน `next_due` ไม่ตั้ง wake เอง

**บันทึก:** `MailStore` จด journal → `App::poll` ส่ง `take_changes()` ให้ disk thread ทุก frame ที่มีการเปลี่ยน
(write-behind; `app/disk.rs` คือฝั่งหน้าต่าง `app/disk/keeper.rs` คือฝั่ง thread) → `App::close` ตอน quit/close เขียนที่เหลือ

**งานนอก UI thread:** งานที่ถามครั้งหนึ่งตอบครั้งหนึ่งใช้ `Workers` (`app/workers.rs`) ซึ่งนับเองว่ามีอะไรยังไม่ถูกรับเข้า (`is_idle`) และ
ให้งานที่เริ่ม worker ไม่ได้ตอบทางเดียวกัน (`answer`); connection ที่ถือไว้ใช้ `app/serving.rs`. `AppSpec::setup` ส่ง waker ให้ `App::setup`; disk thread หรือ worker ทำงานเสร็จแล้ว wake →
`App::poll` รับผลและเริ่มงานที่หน้าต่างต้องการตอนนี้ (เช่น body ของข้อความที่เพิ่งเปิด) → คืน `true` เฉพาะเมื่อสิ่งที่วาดเปลี่ยน
- `--settle` snapshot รอจน `App::is_settled` (เมลเปิดแล้ว, body มาครบ, รูป decode ครบ, ผลค้นหาและ excerpt มาครบ,
  sign-in ที่เริ่มแล้วจบครบ)
- **การเคลื่อนไหว** — หน้าต่างของ Rune ให้สิ่งที่ input ในหน้าต่างไม่ได้ก่อ (poll, `AppHandle::update`) ลงทันที; list
  เป็นข้อยกเว้นที่ผู้ใช้คาดหวัง: `App::poll` จด `message_list::shown` ตอนเริ่ม แล้ว `move_list` (`app/motion`) ขอ
  `Tx::animated` เมื่อ `Shown::moves_to` บอกว่า list บนจอขยับ — แถวที่ server เอาออกจางแล้วแถวล่างเลื่อนขึ้น, แถวที่สลับที่
  เลื่อน, ผลค้นหาที่หาครบ crossfade เข้ามา; การค้นที่แก้ (`Refine`) สลับแถวทันที และแถวที่แค่ดูต่าง (อ่าน, flag) ไม่ขยับ.
  แถวที่มาใหม่ลงที่ของมันทันทีไม่ว่าอะไรก่อ: growth stack ของ Rune ถือแถวของ list ที่คนกำลังอ่าน (ไม่ได้ปักท้าย) ไว้นิ่ง.
  และ commit ที่ไม่มีเหตุ (หรือ `instant`) ที่ตามมาระหว่างแถวกำลังออก ปิดที่ว่างของแถวนั้นทันที (`apply/growth.rs` ของ Rune
  ทิ้งแถวที่กำลังปิดเมื่อ `cut`) แม้ `Tx::instant` จะบอกว่าการเคลื่อนไหวที่ commit ก่อนเริ่มไว้ยังวิ่งต่อ: แถวจางที่เดิม
  แต่แถวล่างขยับขึ้นทีเดียว
  - ผลที่มาใน frame เดียวกับการพิมพ์ลงพร้อมการพิมพ์: commit ของการพิมพ์เป็น `instant` และ `instant` ชนะ `Tx::animated` ใน
    frame เดียวกัน
  - reader ก้าวไปเมลข้าง ๆ ใน list (ดู [Conversation](../mail/conversation.md): `Arrival`) ด้วย entrance ของหน้า จึงขยับเฉพาะเมื่อคนก่อ (คลิก, ↑/↓,
    คีย์เดี่ยว); เมลที่เปิดเพราะสิ่งที่มาเอง (เช่น server เอาเมลที่เปิดออก) ลงที่ของมันทันที
  - test ของ app สร้างหน้าต่างผ่าน `rune::App::headless_runtime` จาก `spec()` เดียวกับ `run()` จึงใช้กฎ "การเคลื่อนไหวต้องมี
    เหตุ" แบบหน้าต่างจริง (`Runtime::new` ไม่ใช้). `Runtime::settle_all` ไม่ได้ลงทันที แต่ให้ commit ถัดไปลงทุกอย่าง: test ที่จะ
    ดูการเคลื่อนไหวต้องให้ frame หนึ่งรับไปก่อนการเปลี่ยนถัดไป (`rest` ใน `app/motion/tests.rs`)
  - การกดรันใน frame ถัดไป (`Runtime::click` วาด frame นั้นให้) และ server ในหน่วยความจำตอบทันจน `poll` ของ account (วน
    `try_recv` แล้วส่ง job ถัดไป) จบทั้ง pass ใน frame เดียวกัน — ยิ่งเครื่องยุ่งยิ่งทัน: test ไม่ดูสถานะ "กำลังทำ" หลัง click
    แต่ดูผลของมัน (เวลา `Status::Updated` ที่ใหม่กว่า) หรืออ่านสถานะใน `rt.update` ทันทีที่ขอ ก่อน frame ไหนรับคำตอบ
    (`get_mail_in_the_toolbar_checks_every_server_now`)

**sync:** `App::poll_sync` → `Syncing::wake` / `finished` บน UI thread (store) → `Job` → worker ของ account
(`ore_sync::run` ผ่าน `Session`) → `Done` + wake → `finished` (`apply_changes`, `answer`, `answer_save`) → `take_changes` (เมลกับ cursor ใน
transaction เดียว) → view; `Syncs::next_wake` บอกว่า pass, request หรือการหยุดพักถึงเวลาเมื่อไร. session ต่อ server ใน worker เท่านั้น
**body จาก server:** reader แสดง → disk ไม่มี (`Done::Body(_, Ok(None))`) → `body_missing` → `Downloads::want` → worker
(`Session::source` + `ParsedMessage::content`) → wake → `poll_sync` (`set_body`/`set_file` → `take_changes` → disk) →
`Bodies::downloaded` → reader

**เพิ่ม account:** sheet → `Effect::SignIn(Attempt)` → `App::sign_in` (id ใหม่จาก `fresh_account_id`) → worker `ore-sign-in`
(`SignIn::sign_in` แล้ว `Keychain::write`) → `Signed` + wake → `take_signed_in` → `MailStore::add_account` → `take_changes` (disk)
และ `Syncs::follow` เริ่ม worker ของ account → `accounts::signed_in` ปิด sheet
