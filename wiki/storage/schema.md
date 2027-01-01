---
sources:
  - crates/ore-store/src/schema.rs
  - crates/ore-store/src/codec.rs
  - crates/ore-store/src/left_out.rs
  - crates/ore-store/src/requests.rs
  - crates/ore-store/src/calendar.rs
---

# schema ของไฟล์เมล (`ore_store::schema`)

ตารางและ column ใน `Mail.sqlite` ว่าเก็บอะไรและทำไม; ไฟล์ถูกอ่านเขียนอย่างไร: [เมลบน disk](database.md)

- schema เป็น `STEPS` ของ migration; `user_version` บอกว่าไฟล์อยู่ version ไหน — ไฟล์จาก Ore ที่ใหม่กว่าถูกปฏิเสธ
  โดยไม่แตะ; ค่าที่ไม่รู้จัก (tag, flag, list) เป็น `Error::Corrupt` ไม่เดา
- kind เก็บเป็น tag คงที่ (`codec::Tagged`, match ครบทุก variant) ไม่ใช้ชื่อที่แสดงผู้ใช้ ไม่ใช้ตัวเลข
- draft ที่เขียนที่นี่: ตาราง `draft` (V4) ข้างเมลที่มัน file ไว้ใน Drafts (field ตามที่พิมพ์, signature ที่ Ore วาง) — body ของเมล
  คือ text ของมัน ไฟล์คือไฟล์ของเมล; `Changes::draft(id)` มากับเมลนั้น
- เมลที่ส่งแล้วยังไม่ไป: ตาราง `outbox` (V5) — ดู [ส่งเมล](../writing/sending.md). แถวมีสำเนาของสิ่งที่เขียนและไฟล์ของมันเอง (ออกจาก Drafts แล้ว) เขียนครั้งเดียว ต่อจากนั้นเปลี่ยนแค่
  [`Phase`](../writing/outbox-phases.md) (`stage` กับ column ที่ phase นั้นถือ) และชื่อของเมลที่มันตอบ. ฉบับที่ไปแล้วแต่[สำเนายังต้อง file](../writing/sent-copies.md) อยู่ต่อในแถวเดิม (`copy-due` / `copy-asked`)
  - `sent` + `stamp` — วันที่ของเมล และเลขที่ทำ Message-ID ของมัน ตามด้วย `@` กับเวลาที่[ผู้ใช้ให้เมลกับ Ore](../writing/sending.md) เมื่อไม่ใช่เวลาเดียวกัน (ฉบับที่ลงวันที่ใหม่ตอนเริ่มไป)
  - `left_as` + `left_name` (V36) — สิ่งที่มีของฉบับนั้นบน server และชื่อของมัน (`Left`): draft ของ Outlook หรือที่ของ upload ของ Gmail (JSON). `ready` ในแถวที่กำลังส่งหรือกำลังถูกถามคือชื่อที่ใช้ส่ง;
    ว่าง = server นั้นไม่ตั้งชื่อ หรือยังไม่มีอะไร
  - `looks` + `asked` (V36) — server ตอบเหมือนเดิมติดกันกี่ครั้งโดยยังไม่รู้ และถามไปกี่ครั้งตั้งแต่คำตอบล่าสุด. ตอบว่าอะไรอยู่ท้าย `stage` (`settling-due-going`); แถวที่ไม่มีท้ายมาจาก Ore ที่ไม่ได้จดไว้ จึงเริ่มนับใหม่
  - ฉบับ Outlook ที่ค้างมาจาก Ore ก่อน V36 เริ่มเป็น `unnamed`: รุ่นนั้นอาจทิ้ง draft ของเมลใหญ่ไว้โดยไม่ได้จดชื่อ
- draft ที่ฉบับซึ่งออกจาก outbox แล้วอาจทิ้งไว้บน server: ตาราง `leftover` (V36: Message-ID, `left_as`/`left_name` และ `stage` ของการขอลบ; ไม่มีเนื้อหา) ห้อยกับ account; id คือ id ที่มันมีใน
  outbox จึงไม่ถูกใช้ซ้ำตราบที่ยังอยู่
- `MessageId` ไม่ถูกใช้ซ้ำแม้เมลถูกลบถาวรแล้ว: ตาราง `last_message` (V28) เก็บ id ล่าสุดที่เคยให้ (`Changes::last_message` → `Saved::last_message`) เพราะแชต,
  notification และแท็บที่จำไว้อ้างเมลด้วย id ได้นานกว่าตัวเมล; ถ้าใช้ซ้ำ แชตจะแนบเมลใหม่ที่ผู้ใช้ไม่ได้เลือกไปให้ผู้ให้บริการ AI. ไฟล์จากก่อน V28 เริ่มนับต่อจาก id สูงสุดทั้งใน
  `message` และใน `chat`. V27 ไม่ทำอะไรแล้ว (เคยสร้างตาราง `note` ของ feature ที่เอาออก) แต่เลขยังอยู่ เพราะไฟล์ที่ผ่านมันมาแล้วมีอยู่จริง
- `MailboxId` ก็เช่นกัน: ตาราง `last_mailbox` (V31) เก็บ id ล่าสุดที่เคยให้ เพราะ filter อ้าง label ด้วย id และอยู่ได้นานกว่า label;
  ถ้าใช้ซ้ำ filter ของ label ที่ลบไปแล้วจะไปติด label ที่สร้างใหม่. ไฟล์จากก่อน V31 เริ่มนับต่อจาก id สูงสุดใน `mailbox` และใน filter
- สิ่งที่ทำกับทั้ง conversation ที่ยังทำไม่ครบ: ตาราง `deed` (V32, `deeds.rs`; action เป็น JSON) — ดู [conversation ที่เหลือ](../sync/rest-of-conversation.md)
- รูปที่ผู้ใช้วางในข้อความของ draft และ Outbox: ตาราง `draft_picture` / `outbox_picture` (V22) — draft ข้างเมลและฉบับใน `outbox` เก็บสิ่งที่
  เขียนไว้ใน column ชื่อเดียวกัน อ่านและเขียนที่เดียว (`drafts.rs`)
- รูปแบบข้อความของ draft และ Outbox: column `formatting` (V21, `formattings.rs`: บรรทัดเป็น token `p b0 n1 c q` แล้ว mark
  ทีละตัว รูปมีช่องที่ห้าเป็นความกว้างเมื่อไม่ใช่ขนาดของมันเอง) — ไม่มีรูปแบบคือ NULL
- สิ่งที่[ต้องถามก่อนส่ง](../writing/drafts.md)ของ draft และ Outbox (V41): `left_out` (list ของที่ขาด: `text`, `files` เมื่อไม่รู้ชื่อ, `file:ชื่อ`; NULL = ไม่ขาด)
  และ `maybe_sent_as` (list ของ Message-ID; '' = ยังไม่เคยไป). ที่เก็บก่อน V41 ไม่ได้จดไว้ จึงอ่านเป็นไม่ขาดและยังไม่เคยไป.
  Outbox มี `untold_since` ด้วย (NULL = ไม่มี): server [บอกไม่ได้](../writing/outbox-phases.md)ตั้งแต่เมื่อไรว่าครั้งก่อนไปหรือยัง โดย `looks` คือกี่ครั้งแล้ว; `maybe_sent` ของฉบับที่จะลองใหม่จึงเหลือความหมายเดียวคือผู้ใช้ยอมเสี่ยง ซึ่งเป็นอย่างนั้นในไฟล์เก่าอยู่แล้ว
- ขนาดของเมลบน server: column `message.size` (V23, bytes; NULL = server ไม่บอก หรือเมลที่เก็บก่อน V23 จนกว่า server
  จะ list มันอีกครั้ง) — IMAP `RFC822.SIZE`, Gmail `sizeEstimate`, demo ความยาว source, Outlook ขนาดที่ Exchange
  เก็บ (`PidTagMessageSize`)
- filter และ address ที่ block ของ account: column `account.filters` (JSON, `filters.rs`) และ `account.blocked` (list) (V24)
- mailing list ของเมล: column `message.list_id` (header `List-Id`; NULL = ไม่ได้มาทาง list หรือเก็บก่อนมี column นี้) —
  Outlook ให้เฉพาะเมื่อ Exchange เก็บ header นั้นไว้เป็น MAPI property
- หมวดของเมลและผู้ส่งที่จัดเข้าแท็บ: column `message.category` (tag ของ `Category`) และ `account.sorted` (JSON, `sorted.rs`)
  (V25; เมลที่เก็บก่อน V25 ได้หมวดที่ Ore เดาจากที่เก็บไว้: ผู้ส่ง หัวเรื่อง และวิธีเลิกรับของ body)
- เมลที่ snooze ไว้: ตาราง `snooze` (V17: message → until, `ON DELETE CASCADE`); `Changes::snoozed(id)` มากับเมลนั้น
- วิธีเลิกรับ list ของเมล: `body.unsubscribe_by` + `body.unsubscribe` (V18: `one-click` / `mail` / `page` + link; `codec::unsubscribe`)
- เมลที่ mute ไว้กับ conversation: ตาราง `mute` (V19: message, `ON DELETE CASCADE`); `Changes::muted(id)` มากับเมลนั้น
- สิ่งที่ server มี (V6): `mailbox.remote` (ชื่อของ mailbox บน server), `server_copy` + `server_filed` (ชื่อของเมลบน
  server, flag และที่ file ตามที่ server บอกล่าสุด; `Changes::server_copy(id)` มากับเมลนั้น เหมือน draft), `sync_progress`
  (cursor, `reached_end`, `new_since` และ `read_to` (V42; NULL = เก็บก่อนมี: [รู้เมื่ออ่านย้อนครั้งถัดไป](../sync/older-mail.md)) ต่อ scope; `new_since` (V30) มาแทน `caught_up`: scope ที่เคยอ่านถึงปัจจุบันแล้วได้เวลาของฉบับใหม่สุดที่เก็บไว้
  ซึ่งไม่ลงวันที่ล่วงหน้า; scope เก็บเป็นข้อความ `account` / `mailbox:<ชื่อ>` — `codec::scope`). ไม่มี UNIQUE บนชื่อ:
  ใน `Changes` ชุดเดียวชื่อหนึ่งย้ายจากเมลเก่าไปเมลใหม่ได้ — `MailStore::restore` เป็นที่ตรวจว่าชื่อหนึ่งเป็นของเมลเดียว
- folder ที่ถูกทิ้งทั้งก้อน: `mailbox.within` (V38, `trash`/`junk`; NULL = ไม่ได้ถูกทิ้ง หรือ server ยังไม่ได้ list ใหม่ตั้งแต่ก่อน V38)
- สิ่งที่ draft และเมลที่ส่งแล้วต้องรู้ให้ไปต่อเหมือนเดิม (V29; NULL = เก็บก่อนมี): `outbox.filed_as` (ฉบับใน Sent ที่นี่ซึ่งสำเนาที่
  ยังต้อง file คือฉบับเดียวกัน), `server_copy.wording` (`Wording` ของ draft ที่ server แก้ในที่), `attachment.given_name`
  (ชื่อไฟล์ตามที่ผู้ใช้ตั้ง เมื่อชื่อที่แสดงถูก sanitize ไปแล้ว: ที่ส่งออกคือชื่อของผู้ใช้)
- ฉบับแก้ของ draft บน server ที่แก้ draft ในที่ (V35): `server_copy.version` (NULL = ไม่ใช่ draft แบบนั้น หรือเก็บก่อน V35: อ่านใหม่เมื่อ server พูดถึงมันอีก).
  version เปลี่ยน → `Changes::forgotten_bodies` ลบแถว `body` และ `file` ของเมลนั้น แล้ว index กลับไปใช้ preview
- เมลที่[ยังไม่รู้ชื่อบน server](../sync/names.md) (V40): `server_copy.name` เป็น NULL ได้; ตาราง `sought` = ที่ลบถาวรไปก่อนรู้ชื่อ แถวละ mailbox ที่มันอาจอยู่ (`likeness` คือข้อความที่ใช้จำมัน, `was` ชื่อเดิม
  เมื่อถูกลบขณะกำลังย้าย). ไฟล์เก่าจำชื่อเดิมไว้หลังย้าย: ชื่อของ account IMAP และ iCloud ที่ไม่ได้ขึ้นต้นด้วย mailbox ที่เมลอยู่จึงกลายเป็น NULL แล้วถูกค้น
- สิ่งที่ขอ server (V7, `ore_store::requests`): `request` + `request_mailbox` (`in`/`out`), `waiting` (เวลาที่เปลี่ยนล่าสุด),
  `doomed` (account + ชื่อ); ทั้งหมดห้อยกับ `server_copy` หรือ account จึงหายตามกัน; `Changes::request(id)` /
  `waiting(id)` มากับเมลนั้น, `doomed()` / `undoomed()`. `doomed.draft_copy` + `version` (V37): สำเนาของ draft ที่ Ore ปล่อย ไม่ใช่เมลที่ผู้ใช้ลบ;
  แถวจากก่อนหน้านั้นแยกไม่ออก จึงเป็นการลบของผู้ใช้ตามเดิม
- draft ที่กำลังไป server (V8): `upload` (save ล่าสุด: `stamp` + ที่ upload อยู่) ห้อยกับ `draft` จึงหายตามกัน;
  `Changes::upload(id)` มากับเมลนั้น; โหลดกลับ `Asked` → `Due` ทันที (ไม่รู้ว่า server เก็บไว้หรือยัง: sync หาเจอเมื่อ list)
- upload ของ draft ที่อาจทิ้งสำเนาไว้บน server โดย Ore ไม่รู้ชื่อ (V33): `stray` (account + draft id + `message_id` ของครั้งนั้น → เมื่อไร; V37 แยกทีละครั้ง, ที่มาก่อนนั้น
  `message_id` = '') ห้อยกับ account ไม่ใช่ `draft` เพราะต้องอยู่ต่อหลัง draft ถูกส่งหรือทิ้ง; `Changes::strays()` / `no_strays()` ([ลืมเมื่อไร](../sync/draft-copies.md))
- draft ที่ server ไม่ยอมเก็บ (V14): `refused_draft` (เหตุผลที่ server ให้) ห้อยกับ `draft` เหมือน `upload` และไม่อยู่พร้อมกัน
  ในเมลเดียว (`Upload::Going` เขียน `upload` ลบ `refused_draft`, `Refused` กลับกัน, ไม่มีทั้งสองลบทั้งสอง): ปิด Ore แล้วเปิด
  draft ก็ยังรอใน Outbox
- server ของ account (V9): `account_server` (account + protocol `imap`/`smtp` → host, port, security, username);
  `account.provider` เก็บแค่ชนิด (`codec::provider_tag`: Outlook ส่วนตัวเป็น `microsoft-personal`, ของที่ทำงานหรือโรงเรียน
  เป็น `microsoft` ซึ่งเป็น tag ที่ Ore ก่อนนี้เขียนให้ทุก Outlook จึงอ่านเป็นของที่ทำงาน, Gmail ที่ sign in ด้วย app password เป็น `gmail-imap`) — iCloud/IMAP/`gmail-imap` ต้องมีครบสองแถว ชนิดอื่นไม่มีเลย, ขาด/เกิน/port
  เกิน u16 → `Corrupt`. รหัสผ่านไม่เคยลงไฟล์นี้. Ore ก่อน V9 เพิ่ม account
  แบบนี้ไม่ได้ V9 จึงแค่สร้างตาราง
- `message`, `filed`, `server_filed` และ `address` ไม่มี index นอกจาก key (V39, V43 เอาออก): เมลของ account, ของ mailbox และของคนหาใน memory ไม่มีใครถามไฟล์
  และเมลทุกฉบับต้องเขียนมัน. ที่เสียไปคือลบ mailbox หรือ account (SQLite หาแถวที่ห้อยกับมันโดยอ่านตารางครั้งหนึ่ง) ซึ่งนาน ๆ ครั้ง: 6 และ 31 ms ที่ 50,000 ฉบับ
- logo ของ domain (V11): ตาราง `logo` — ไม่ใช่เมล ไม่ผ่าน `Changes` (ดู [Avatars](../mail/avatars.md))
- ไฟล์ที่ server ยังไม่ list (V12): `message.unlisted_files` — NULL = list แล้ว (แถว `attachment` คือไฟล์ทั้งหมด),
  0/1 = `Unlisted { files }`; เมลที่ไม่ list แต่มีแถว `attachment` → `Corrupt`. `message.files_read` (V34): 1 = ไฟล์ตามที่เมลเอง
  บอก (`Read`), 0 = ตามที่ server บอก — เมลที่เก็บก่อน V34 เป็น 0 ทั้งหมด จึงถูกอ่านใหม่เมื่อเปิด
  ([ดาวน์โหลด](../sync/downloads.md))
- ปฏิทิน (V13, `ore_store::calendar`) แยกจากเมลทั้งหมด ไม่มี foreign key ไปที่ `account`: service มีทุกอย่างนี้อยู่แล้วยกเว้นคำขอที่ยังไม่ส่ง จึงล้างและอ่าน
  ใหม่ได้โดยไม่แตะเมล
  - `calendar_account` (สี, ค่าตั้ง, kind ที่ service ไม่รับ, token ของรายชื่อ), `calendar` และระยะที่อ่านมันแล้ว (`Listing`), `calendar_event` คือสำเนาของ
    service ทีละแถว, `calendar_request` คือ `Work` กับ stage เหมือนคำขอของเมล. event และคำขอห้อยกับปฏิทิน จึงหายตามกัน
  - **แถวที่อ่านไม่ได้** ต้องไม่พาคำขออื่นหายไปด้วย: ทิ้งเฉพาะแถวนั้น (ปฏิทินไปพร้อม event และคำขอของมัน), ให้รายชื่อและทุกปฏิทินถูกอ่านใหม่ทั้งหมด ที่ทิ้งไปจึง
    กลับมาไม่ว่าเป็นแถวไหน, เขียนไฟล์ใหม่จากที่เหลือ และบอกผู้ใช้ว่าการเปลี่ยนกี่อันหายไป. SQLite เองอ่านไม่ได้ ล้างเฉพาะปฏิทิน (`clear_calendars`)
  - ส่วนที่ database ไม่เคยมองเข้าไป (ตัว event, ปฏิทิน, สี, `Work`) เป็น JSON คอลัมน์เดียว เขียนและอ่านทีละ field ด้วยมือ (`calendar/json.rs`) รูปของไฟล์
    จึงคงที่แม้ชนิดใน code เปลี่ยนชื่อ. ค่าศูนย์ (none, false, 0, ว่าง) ไม่เขียน และ field ที่ไม่มีอ่านเป็นค่าศูนย์: field ที่เพิ่มทีหลังอ่านไฟล์เก่าได้โดยไม่ต้อง migrate.
    รูปที่ Ore ไม่ได้เขียน และแถวที่อยู่ใต้ id ของแถวอื่น เป็น `Corrupt`
- account ที่ถูกลบ: `Changes::removed_accounts()` → `DELETE FROM account` แถวเดียว ที่เหลือ (aliases, mailbox, เมล,
  outbox และทุกอย่างที่ห้อยกับมัน) ตามไปด้วย `ON DELETE CASCADE`; เมลของมันอยู่ในเมลที่ลบด้วย จึงออกจาก search ตามทางปกติ
- secret ที่ต้องลืม (V15): `secret_to_forget` (account id, ไม่มี foreign key: account ไปแล้ว) — `Changes::secrets_to_forget()`
  / `secrets_forgotten()`, save ใน transaction เดียวกับการลบ account
