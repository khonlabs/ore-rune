---
sources:
  - crates/ore-core/src/new_mail.rs
  - apps/desktop/src/app/notify.rs
  - features/settings/src/notifications.rs
---

# เมลใหม่ (`ore_core::new_mail`, `app/notify`, `settings/notifications`)

เกี่ยวข้อง: [แจ้งเตือนก่อน event](../calendar/alerts.md), [บอกผู้ใช้ว่าเมลไปถึงไหน](../writing/departures.md)

เมลใหม่คือเมลที่*มาถึง* (`Applied::arrived`) แล้วรออยู่ใน Inbox: กฎอยู่ใน domain ส่วน app แค่ post, ให้ปุ่ม และเก็บคืน. ทางไปถึงระบบ (ขออนุญาต, post, click) เป็นของร่วมกับ alert ของปฏิทินและเมลที่ไปไม่ได้

- **กฎ (`ore_core::new_mail`)** — `announce(store, account, arrived, now, Rule, &mut Told) -> Option<Announcement>`
  - นับเมื่อ: ยังไม่อ่านและไม่ใช่ draft; อยู่ใน mailbox ที่ role เป็น Inbox และไม่อยู่ใน Junk/Trash/Sent/Drafts; ไม่ได้มาจาก
    ที่อยู่ของเจ้าของ (`Account::owns`); ไม่เก่ากว่า `RECENT` (3 วัน; วันในอนาคตนับเป็นตอนนี้) — เมลเก่าที่ server เพิ่งให้มา
    จึงไม่ท่วม notifications
  - บอกอันไหน (`Rule { notify, tabs }`): `Notify::Off` ไม่บอกเลย; `Primary` (ค่าเริ่ม แบบ Gmail) เฉพาะเมลที่ `tab_of` เป็น
    Primary — หมวดที่ไม่มีแท็บและ inbox ที่ไม่มีแท็บเลยนับเป็น Primary, ผู้ส่งที่จัดเองนับตามที่จัด; `All` ทุกแท็บ. เมลที่ไม่บอก
    admit ใน ledger เหมือนกัน (เปลี่ยนใจทีหลังก็ไม่ถูกบอกย้อน) และไม่นับใน `BURST` หรือ `Summary`
  - `Told` (ledger) บอกแต่ละฉบับครั้งเดียว: key คือ Message-ID ที่ normalize (ตัด `<>` และช่องว่าง, ตัวพิมพ์เล็ก) หรือ id ของ
    ที่นี่, จำ 1000 ฉบับล่าสุด — สำเนาเดียวกันในหลาย mailbox บอกครั้งเดียว; admit แม้ notifications ปิดหรือหน้าต่างอยู่หน้าสุด
    เมลจึงไม่ถูกบอกทีหลัง
  - เรียงเก่าก่อน; เกิน `BURST` (5) → `Summary` (นับทั้งหมด, 50 ฉบับใหม่สุด, ผู้ส่งต่างกันไม่เกิน 3 ใหม่สุดก่อน + จำนวนผู้ส่ง)
  - `Posted` จำ notification ที่แสดงอยู่ (`Notice::Message(id)` | `Notice::Summary(account)`, 200 อัน) กับเมลที่แต่ละอันบอก;
    `out_of_date(store)` = อันที่ไม่มีเมลไหนรอใน Inbox แล้ว (`waits_in_inbox`) — อ่าน ย้าย ทิ้ง ลบ ที่นี่หรือเครื่องอื่นเหมือนกัน
- **เมลมาถึงเมื่อไร** — ตาม `Progress::new_since` ([สิ่งที่ server มี](server-copy.md)): อ่านครั้งแรก, reset และ read-back ไม่มีเมลมาถึง
- **บอกเมื่อไร** — `Syncing` เก็บที่มาไว้ (`Came`) จนชุดของมันมาครบ แล้วให้ไปใน `News::arrived` / `inserted` ทีเดียว: เมลที่มาพร้อมกันอ่านได้หลาย
  batch แต่เป็น summary เดียว. ครบเมื่อที่เหลือให้อ่านไม่มีเมลใหม่แล้ว (`ChangeSet::rest` ไม่ใช่ `New`: อ่านถึงปัจจุบัน หรือ server บอกใน
  `all_since` ว่าที่เหลือเก่ากว่า `RECENT` ซึ่งไม่มีวันถูกบอกอยู่ดี) — เมลใหม่จึงไม่รอเมลหลายสัปดาห์ที่กำลังไล่อ่าน หรือ scope อื่นของ pass; ที่เก็บไว้
  มีแต่เมลเก่ารอ pass จบ. pass จบไม่ว่าจบแบบไหนก็ให้ `arrived` ทั้งหมด — เมลอยู่ที่นี่แล้ว;
  `inserted` ของ pass ที่จบสั้นรอ pass ถัดไปที่ไปถึง server ([ดาวน์โหลด](downloads.md))
- **app (`app/notify`)** — `Notifications` บน UI thread; `Notifier` (trait) บน worker ของมันเอง ("ore-notify"; บน Linux call
  แรกต่อ D-Bus นานได้ถึง ~2.5 s)
  - `SystemNotifier` = rune-notify (`register` identity ใน `run()` ก่อนเปิดหน้าต่าง ยกเว้น headless); `MemoryNotifier` (demo,
    scene, test) จำสิ่งที่ถูกขอ (`Asked`) และตอบแบบระบบ — ถูกถามแล้วอนุญาต; test รอ worker ด้วย `take_asked_once` (`Condvar`)
  - job: `Read` | `Ask` | `Post` | `Remove` | `Showing`; คำตอบและ click (จาก thread ไหนก็ได้) เข้า channel แล้วปลุกหน้าต่าง
    (`Teller`); `bring_to_front` บน UI thread
  - ชื่อ: `mail.<id>` (บอกซ้ำแทนอันเดิม), `summary.<account>` (burst ใหม่แทนอันเก่าของ account); เมล: title = ผู้ส่ง, body =
    หัวเรื่อง (`display_subject`) + preview, เสียง, ปุ่ม Mark as Read / Archive / Move to Trash / Reply; summary: "N New
    Messages", ชื่อ account + "Ana, Ben and Cat" / "Ana, Ben, Cat and 2 more", ไม่มีปุ่ม (ปุ่มเป็นของเมลฉบับเดียว)
  - post เมื่อ `Rule` บอกเมลนั้น (`notify_new_mail` + `inbox_tabs`), ระบบอนุญาต (ตามที่ได้ยินล่าสุด) และหน้าต่างไม่ได้ focus (`on_focus`: list แสดงอยู่แล้ว
    และไอคอนนับ); ไม่งั้นแค่ admit ใน ledger
  - เมลใหม่และ alert ผ่าน `show(Telling)` (notification ที่จะแสดงพร้อมกัน + `Announcement` ของเมล, alert ไม่มี): อนุญาต →
    post (+ `Posted`); คำตอบล่าสุดคือ `Denied` → `Refused` อ่าน permission ใหม่แล้วพักไว้ใน `held` — คนอาจเปิดคืนใน settings
    ของระบบตอน Ore อยู่ข้างหลัง ซึ่งไม่มี `Returned`; คำตอบถัดไป (`release`) post ที่พักไว้ถ้าตอนนี้อนุญาต ไม่งั้นทิ้ง (ไม่บอก
    ทีหลัง); ขณะ `Asking`/ยังไม่รู้/`Unavailable` → ทิ้งเหมือนเดิม
  - consent (`notify/consent`): `Reading` → `Known(p)`; `Wanted` ขณะ `Known(NotDetermined)` → `Asking` → `Answered(p)` — ถาม
    คนเฉพาะเมื่อมีอะไรจะบอก: notifications เปิดและมี account ที่ sync ถึง server แล้ว (`Syncs::has_synced`), alert ของปฏิทิน หรือเมลที่ไปไม่ได้, ไม่เกินครั้งละ run แม้ระบบยัง
    ตอบว่าไม่เคยถาม; กลับมาหน้าสุด (`Returned`) อ่านใหม่โดยถือคำตอบเดิมไว้ระหว่างรอ; `Refused` ขณะ `Known(Denied)` /
    `Answered(Denied)` → `Read` (สถานะไม่เปลี่ยน), อย่างอื่นไม่ทำอะไร; `is_settled` รอคำตอบแรก
  - ใน `poll`: `hear_notifications` (คำตอบ + click; สิ่งที่ click ขอ server ไปใน pass นี้) → `poll_sync` บอกเมลที่มาถึง
    (`tell_new_mail`) → `follow_notifications` (ขออนุญาตเมื่อถึงเวลา, เก็บคืนเมื่อ `store.revision()` เปลี่ยน); permission ที่
    เปลี่ยนนับเป็นสิ่งที่หน้าต่างแสดงเปลี่ยน (Settings)
  - click: เมล → ปิด Settings, เปิดเมลที่ list แสดงอยู่ ไม่งั้นใน All Inboxes (ยังรอใน Inbox) หรือ mailbox ที่มัน file แล้ว
    `bring_to_front`; summary → Inbox ของ account นั้น (All Inboxes ถ้าไม่มี); Mark as Read / Archive / Move to Trash ทำที่ Ore
    อยู่กับทั้ง conversation แบบเดียวกับแถวของมัน (`perform_on_rows_unseen`; undo ได้, ไม่ดึงหน้าต่างขึ้นมา, ไม่เปิดอะไรแทนในหน้าต่าง); Reply → เปิดเมล + composer + `bring_to_front`; เมลที่หายไปแล้ว → ไม่ทำอะไร
- **เมลที่ไปไม่ได้** ("Mail Not Sent") — อันเดียวชื่อ `unsent` สำหรับทุกฉบับ [พูดตาม notice ที่ค้างอยู่](../writing/departures.md) เฉพาะเมื่อหน้าต่างไม่ได้ focus และไม่ขึ้นกับ Notify about new mail: ผู้ใช้ที่ปิดเสียงเมลเข้ายังต้องรู้ว่าเมลของตัวเองไม่ไป.
  click → Outbox. เก็บคืนเมื่อไม่เหลือฉบับไหน; ที่ค้างจากการเปิดครั้งก่อนเก็บคืนเมื่อไม่มีฉบับที่รอผู้ใช้ (`Unsent`) แล้ว. ไม่เคยถูกขออนุญาต → ถามตอนนั้นเลย
  อันที่ทำให้ถามไม่ถูกระบบแสดง จึงบอกอีกครั้งเมื่อได้ยินคำตอบแรกว่าอนุญาต (`tell_trouble_elsewhere`)
- **Settings › General › Notifications (`settings/notifications`)** — Notify about new mail เลือก Off / Primary / All
  (`Choice::NotifyNewMail(Notify)`, เก็บเป็น `notifications.new-mail` = `Notify::name`; bool ของ Ore รุ่นก่อนอ่านเป็น Primary
  หรือ Off); ขณะไม่ใช่ Off: ระบบปิดของ Ore (`NotificationAccess::Denied`) → แถวเตือน + Open System
  Settings (Mac: `x-apple.systempreferences:…Notifications-Settings.extension?id=<APP_ID>`) / Open Settings (Windows:
  `ms-settings:notifications`), Linux ไม่มีหน้าให้เปิด; ระบบแสดงของ Ore ไม่ได้ (`Unavailable`) → เหตุผลของ platform (Mac นอก
  .app, Windows ไม่รับ registration, Linux ไม่มี notification service); `NotDetermined` นับเป็น Allowed (Ore ถามเมื่อมีเมลให้บอก)
- **ที่ค้างจากการเปิด Ore ครั้งก่อน** — เมื่อไฟล์เมลเปิดแล้ว (ชื่อ notification คือ id ใน store) Ore ถามระบบว่าอะไรแสดงอยู่ (`look_back`,
  `rune_notify::delivered`) แล้ว `Posted::take_up` รับต่อจากชื่อ: ที่เมลถูกอ่าน เก็บ หรือหายไประหว่างที่ปิดอยู่ถูกเก็บคืนทันที ที่เหลือเก็บคืนเหมือน
  ของครั้งนี้. summary ไม่รู้แล้วว่าบอกฉบับไหน จึงอยู่จนไม่มีเมลไหนของ account รอใน Inbox. ข้อจำกัด: Linux ไม่บอกของครั้งก่อน
  (ทั้ง `org.freedesktop.Notifications` และ portal ไม่มีทางถาม) จึงยังค้างที่นั่น
