---
sources:
  - crates/ore-store/src
  - apps/desktop/src/app/disk.rs
  - crates/ore-core/src/store/journal.rs
---

# เมลบน disk (`ore-store`, `app/disk`)

memory ถือสิ่งที่หน้าต่างวาด (account, mailbox, header ของเมล); disk ถือ fact ทั้งหมดรวม body. ส่วนที่คำนวณได้
(conversation, list ของแต่ละ mailbox) คำนวณใหม่ตอนโหลด ไม่เก็บ จึงไม่มีทางค้าง

- **`MailStore` จด journal** — id ของ record ที่เปลี่ยน + body และไฟล์แนบที่เพิ่งมา (`set_body`, `set_file`) หรือที่ต้องลืม;
  `take_changes()` อ่านแต่ละ record ตามที่เป็น *ตอนนี้* เป็น `Changes` (เมลที่ read, flag แล้ว archive ใน frame เดียว
  เขียนครั้งเดียว); store ไม่เก็บ body หรือ bytes ของไฟล์เอง
- **`ore_store::Database`** — SQLite ไฟล์เดียว (WAL, `synchronous=normal`, foreign keys, `secure_delete`: แถวที่ลบและ page
  ที่ว่างถูกเขียนทับด้วยศูนย์; `normal` ไม่รอ disk ทุก commit ไฟดับจึงเสีย commit ท้าย ๆ ได้ แต่ save ที่มีเมลกำลังออกเดินทาง (`Phase::Sending`) ใช้
  `full` และ `fullfsync`: หายไปแล้วเมลจะถูกส่งซ้ำ): `save(&Changes)` ใน
  transaction เดียว (record update ที่เดิม ไม่ลบแล้วสร้างใหม่ — body และการ file ไม่หาย; เมลที่ถูกลบออกก่อน เมลที่ใหม่เข้าทีหลัง:
  draft ที่ถูก file ใหม่ใน save เดียวกันจึงไม่ชนกับแถวเดิมของมัน; account ที่ถูกลบออกหลังสุด: draft ที่ย้ายออกจากมันแล้วไม่ไปกับมัน),
  `load()` → `Saved` → `MailStore::restore`, `body(id)` อ่านทีละ body. ไฟล์ของ draft ที่ bytes หายไปถูกละไว้ตอน `load` (Ore
  เปิดได้ draft เปิดได้) แล้ว `restore` list ไฟล์ที่เหลือใหม่ตามที่มันอยู่ตอนนี้ (`list_files_left`) เพราะไฟล์ของ draft หากันด้วยลำดับ
  - ไฟล์แนบ: ตาราง `file` (message, part → BLOB) เป็นที่เดียวที่ bytes อยู่ ไม่ว่ามากับเมลทั้งฉบับ (ore-mime
    `Content::files`) หรือ provider ดึงทีละ part ภายหลัง; `write_file(id, part, &mut impl Write)` อ่านด้วย incremental
    blob I/O ทีละช่วง ไฟล์ใหญ่จึงไม่เคยอยู่ใน memory ทั้งก้อน; ลบเมล → ไฟล์ไปด้วย (`ON DELETE CASCADE`)
  - schema เป็น `STEPS` ของ migration; `user_version` บอกว่าไฟล์อยู่ version ไหน — ไฟล์จาก Ore ที่ใหม่กว่าถูกปฏิเสธ
    โดยไม่แตะ; ค่าที่ไม่รู้จัก (tag, flag, list) เป็น `Error::Corrupt` ไม่เดา
  - kind เก็บเป็น tag คงที่ (`codec::Tagged`, match ครบทุก variant) ไม่ใช้ชื่อที่แสดงผู้ใช้ ไม่ใช้ตัวเลข
  - draft ที่เขียนที่นี่: ตาราง `draft` (V4) ข้างเมลที่มัน file ไว้ใน Drafts (field ตามที่พิมพ์, signature ที่ Ore วาง) — body ของเมล
    คือ text ของมัน ไฟล์คือไฟล์ของเมล; `Changes::draft(id)` มากับเมลนั้น
  - เมลที่ส่งแล้วยังไม่ไป: ตาราง `outbox` (V5) — ดู [ส่งเมล](../writing/sending.md)
  - `MessageId` ไม่ถูกใช้ซ้ำแม้เมลถูกลบถาวรแล้ว: ตาราง `last_message` (V28) เก็บ id ล่าสุดที่เคยให้ (`Changes::last_message` → `Saved::last_message`) เพราะแชต,
    notification และแท็บที่จำไว้อ้างเมลด้วย id ได้นานกว่าตัวเมล; ถ้าใช้ซ้ำ แชตจะแนบเมลใหม่ที่ผู้ใช้ไม่ได้เลือกไปให้ผู้ให้บริการ AI. ไฟล์จากก่อน V28 เริ่มนับต่อจาก id สูงสุดทั้งใน
    `message` และใน `chat`. V27 ไม่ทำอะไรแล้ว (เคยสร้างตาราง `note` ของ feature ที่เอาออก) แต่เลขยังอยู่ เพราะไฟล์ที่ผ่านมันมาแล้วมีอยู่จริง
  - `MailboxId` ก็เช่นกัน: ตาราง `last_mailbox` (V31) เก็บ id ล่าสุดที่เคยให้ เพราะ filter อ้าง label ด้วย id และอยู่ได้นานกว่า label;
    ถ้าใช้ซ้ำ filter ของ label ที่ลบไปแล้วจะไปติด label ที่สร้างใหม่. ไฟล์จากก่อน V31 เริ่มนับต่อจาก id สูงสุดใน `mailbox` และใน filter
  - สิ่งที่ทำกับทั้ง conversation ที่ยังทำไม่ครบ: ตาราง `deed` (V32, `deeds.rs`; action เป็น JSON) — ดู [conversation ที่เหลือ](../sync/rest-of-conversation.md)
  - รูปที่ผู้ใช้วางในข้อความของ draft และ Outbox: ตาราง `draft_picture` / `outbox_picture` (V22, `pictures.rs`)
  - รูปแบบข้อความของ draft และ Outbox: column `formatting` (V21, `formattings.rs`: บรรทัดเป็น token `p b0 n1 c q` แล้ว mark
    ทีละตัว) — ไม่มีรูปแบบคือ NULL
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
    (cursor, `reached_end` และ `new_since` ต่อ scope; `new_since` (V30) มาแทน `caught_up`: scope ที่เคยอ่านถึงปัจจุบันแล้วได้เวลาของฉบับใหม่สุดที่เก็บไว้
    ซึ่งไม่ลงวันที่ล่วงหน้า; scope เก็บเป็นข้อความ `account` / `mailbox:<ชื่อ>` — `codec::scope`). ไม่มี UNIQUE บนชื่อ:
    ใน `Changes` ชุดเดียวชื่อหนึ่งย้ายจากเมลเก่าไปเมลใหม่ได้ — `MailStore::restore` เป็นที่ตรวจว่าชื่อหนึ่งเป็นของเมลเดียว
  - สิ่งที่ draft และเมลที่ส่งแล้วต้องรู้ให้ไปต่อเหมือนเดิม (V29; NULL = เก็บก่อนมี): `outbox.filed_as` (ฉบับใน Sent ที่นี่ซึ่งสำเนาที่
    ยังต้อง file คือฉบับเดียวกัน), `server_copy.wording` (`Wording` ของ draft ที่ server แก้ในที่), `attachment.given_name`
    (ชื่อไฟล์ตามที่ผู้ใช้ตั้ง เมื่อชื่อที่แสดงถูก sanitize ไปแล้ว: ที่ส่งออกคือชื่อของผู้ใช้)
  - ฉบับแก้ของ draft บน server ที่แก้ draft ในที่ (V35): `server_copy.version` (NULL = ไม่ใช่ draft แบบนั้น หรือเก็บก่อน V35: อ่านใหม่เมื่อ server พูดถึงมันอีก).
    version เปลี่ยน → `Changes::forgotten_bodies` ลบแถว `body` และ `file` ของเมลนั้น แล้ว index กลับไปใช้ preview
  - สิ่งที่ขอ server (V7, `ore_store::requests`): `request` + `request_mailbox` (`in`/`out`), `waiting` (เวลาที่เปลี่ยนล่าสุด),
    `doomed` (account + ชื่อ); ทั้งหมดห้อยกับ `server_copy` หรือ account จึงหายตามกัน; `Changes::request(id)` /
    `waiting(id)` มากับเมลนั้น, `doomed()` / `undoomed()`
  - draft ที่กำลังไป server (V8): `upload` (save ล่าสุด: `stamp` + ที่ upload อยู่) ห้อยกับ `draft` จึงหายตามกัน;
    `Changes::upload(id)` มากับเมลนั้น; โหลดกลับ `Asked` → `Due` ทันที (ไม่รู้ว่า server เก็บไว้หรือยัง: sync หาด้วย draft id)
  - draft ที่ upload อาจทิ้งสำเนาไว้บน server โดย Ore ไม่รู้ชื่อ (V33): `stray` (account + draft id → เมื่อไร) ห้อยกับ account ไม่ใช่ `draft` เพราะ
    ต้องอยู่ต่อหลัง draft ถูกส่งหรือทิ้ง; `Changes::strays()` / `no_strays()` ([ลืมเมื่อไร](../sync/server-copy.md))
  - draft ที่ server ไม่ยอมเก็บ (V14): `refused_draft` (เหตุผลที่ server ให้) ห้อยกับ `draft` เหมือน `upload` และไม่อยู่พร้อมกัน
    ในเมลเดียว (`Upload::Going` เขียน `upload` ลบ `refused_draft`, `Refused` กลับกัน, ไม่มีทั้งสองลบทั้งสอง): ปิด Ore แล้วเปิด
    draft ก็ยังรอใน Outbox
  - server ของ account (V9): `account_server` (account + protocol `imap`/`smtp` → host, port, security, username);
    `account.provider` เก็บแค่ชนิด (`codec::provider_tag`: Outlook ส่วนตัวเป็น `microsoft-personal`, ของที่ทำงานหรือโรงเรียน
    เป็น `microsoft` ซึ่งเป็น tag ที่ Ore ก่อนนี้เขียนให้ทุก Outlook จึงอ่านเป็นของที่ทำงาน, Gmail ที่ sign in ด้วย app password เป็น `gmail-imap`) — iCloud/IMAP/`gmail-imap` ต้องมีครบสองแถว ชนิดอื่นไม่มีเลย, ขาด/เกิน/port
    เกิน u16 → `Corrupt`; save account อีกครั้งเขียนแถวของมันใหม่ทั้งหมด. รหัสผ่านไม่เคยลงไฟล์นี้. Ore ก่อน V9 เพิ่ม account
    แบบนี้ไม่ได้ V9 จึงแค่สร้างตาราง
  - logo ของ domain (V11): ตาราง `logo` — ไม่ใช่เมล ไม่ผ่าน `Changes` (ดู [Avatars](../mail/avatars.md))
  - ไฟล์ที่ server ยังไม่ list (V12): `message.unlisted_files` — NULL = list แล้ว (แถว `attachment` คือไฟล์ทั้งหมด),
    0/1 = `Unlisted { files }`; เมลที่ไม่ list แต่มีแถว `attachment` → `Corrupt`. `message.files_read` (V34): 1 = ไฟล์ตามที่เมลเอง
    บอก (`Read`), 0 = ตามที่ server บอก — เมลที่เก็บก่อน V34 เป็น 0 ทั้งหมด จึงถูกอ่านใหม่เมื่อเปิด
    ([ดาวน์โหลด](../sync/downloads.md))
  - ปฏิทิน (V13, `ore_store::calendar`): `calendar_account` (สี, ค่าตั้ง, kind ที่ service ไม่รับ, token ของรายชื่อ),
    `calendar` (+ ระยะที่อ่าน: `unread` / `glimpsed` / `read` + token / `rereading` + since), `calendar_event` (สำเนาของ
    service ทีละแถว คีย์ = ปฏิทิน + id ของ event + instance เป็นข้อความ `day:<วัน>` / `at:<เวลา>` / `''`), `calendar_request`
    (`Work` + stage เป็นคอลัมน์เหมือนคำขอของเมล); event และคำขอห้อยกับปฏิทินจึงหายตามกัน. `save_calendars(&CalendarChanges)`
    / `load_calendars()` → `SavedCalendars` → `CalendarStore::load` แยกจากเมลทั้งหมด (ไม่มี foreign key ไปที่ `account`):
    ปฏิทินที่อ่านไม่ได้ `clear_calendars()` แล้วอ่านจาก service ใหม่ได้โดยไม่แตะเมล
    - ส่วนที่ database ไม่เคยมองเข้าไป (ตัว event, ปฏิทิน, สี, `Work`) เป็น JSON คอลัมน์เดียว เขียนและอ่านด้วยมือทีละ field
      (`calendar/json.rs`, ไม่มี serde ใน domain): รูปของไฟล์คงที่แม้ชนิดใน code เปลี่ยนชื่อ; field ที่เป็นค่าศูนย์ (none,
      false, 0, ข้อความหรือ list ว่าง) ไม่เขียน และ field ที่ไม่มีอ่านเป็นค่าศูนย์ — field ที่เพิ่มทีหลังอ่านไฟล์เก่าได้โดยไม่ต้อง
      migrate; kind เป็น tag คงที่ (macro `tags!` บน `codec::Tagged`) หรือ object ที่บอก kind ใน `type`; รูปที่ไม่มี Ore
      เขียน และแถวที่อยู่ใต้ id ของแถวอื่น เป็น `Corrupt`
  - account ที่ถูกลบ: `Changes::removed_accounts()` → `DELETE FROM account` แถวเดียว ที่เหลือ (aliases, mailbox, เมล,
    outbox และทุกอย่างที่ห้อยกับมัน) ตามไปด้วย `ON DELETE CASCADE`; เมลของมันอยู่ในเมลที่ลบด้วย จึงออกจาก search ตามทางปกติ
  - secret ที่ต้องลืม (V15): `secret_to_forget` (account id, ไม่มี foreign key: account ไปแล้ว) — `Changes::secrets_to_forget()`
    / `secrets_forgotten()`, save ใน transaction เดียวกับการลบ account
  - `scrub()` (ไม่ใช้ `VACUUM`: มันต้องการที่ว่างเท่าไฟล์และถือ write ไว้นาน) — ร่องรอยที่ `secure_delete` ไม่ถึง: FTS5 `optimize` ของ `search_words` และ `search_thai` (index เก็บคำของแถวที่ลบ
    ไว้จนรวม segment) แล้ว `wal_checkpoint(TRUNCATE)` (WAL เก็บภาพของ page ก่อนลบ); มีโปรแกรมอื่นอ่านไฟล์อยู่ (checkpoint ไม่ครบ)
    → `SQLITE_BUSY` ไม่ใช่สำเร็จแบบเงียบ ๆ. scrub ที่ค้างอยู่ในไฟล์ (V15 `scrub_due`, แถวเดียวหรือไม่มี): save ที่ลบ account เขียน
    ใน transaction เดียวกัน, scrub ที่จบเอาออก — ล้มหรือถูกปิด Ore ตัดกลางทางก็ยังค้างเมื่อเปิดไฟล์ครั้งหน้า (`scrub_due()`)
  - **ใครอ่านได้ (`private.rs`)** — ไฟล์เมลเป็น `0600` ใน folder `0700` ที่ Ore สร้าง: home บน Linux หลายที่เปิดให้ทุกคนในเครื่องอ่าน และ SQLite สร้าง
    ไฟล์ตาม umask. สร้างไฟล์ว่างก่อน SQLite เปิด เพราะ `-wal`/`-shm` ได้สิทธิ์ตามไฟล์หลัก; ไฟล์จาก Ore ก่อนหน้านี้ถูกปรับเมื่อเปิด.
    ห้ามเปิดแล้วปิดไฟล์นี้เองใน process ที่ SQLite เปิดมันอยู่: POSIX ปล่อย lock ทั้งหมดของ process เมื่อ fd ใดของไฟล์ถูกปิด
- **disk thread (`app/disk.rs`)** — `rune::task::serve` ทำ job ทีละอันตามลำดับที่ส่ง (Open → Tidy → Save → Body
  → WriteFile → Close): body และไฟล์ที่ขอหลัง save จึงเจอเสมอ; logo (`RecallLogo` / `KeepLogo` / `ClearLogos`) ใช้ queue
  เดียวกัน
  - `App::poll` ทุก frame: รับผลจาก disk → ส่ง `take_changes()` ของ `MailStore` และ `CalendarStore` ไป save ใน job
    เดียว (`Save(Changes, CalendarChanges)`, ไม่ส่งถ้าว่างทั้งคู่; เขียนคนละ transaction) → ค่อยขอ body (หลัง save ใน queue)
  - save ที่ fail (disk เต็ม) ถูกเก็บไว้ใน thread แล้ว merge กับ save ถัดไป (record ที่ใหม่กว่าทับ: `Changes::merge`,
    `CalendarChanges::merge`), ลองอีกทุก `SAVE_AGAIN` (30 s) แม้ไม่มีอะไรเปลี่ยน และอีกครั้งตอน `Close`; ระหว่างนั้น body อ่านจากที่
    ยังไม่ได้เขียน; บอกผู้ใช้ครั้งเดียวตอนเริ่ม fail (`notice`)
  - save ที่ลบ account → `Database::scrub` หลัง save ทั้งสองสำเร็จ; ไฟล์บอกว่ายังค้าง (`scrub_due`) จึงลองอีกครั้งตอน `Close`
    และหลังเปิดไฟล์ครั้งหน้า (หลังส่งเมลให้หน้าต่างแล้ว) — ไม่ได้ก็เงียบ: account และเมลของมันหายจากหน้าต่างแล้ว ที่เหลือคือร่องรอย
    ที่ครั้งถัดไปล้าง
  - เปิดไฟล์โหลดปฏิทินต่อจากเมล (`Done::Loaded(Loaded { mail, calendars, calendars_unread })`): ปฏิทินที่อ่านไม่ได้ถูกล้าง
    (`clear_calendars`) ให้อ่านใหม่จาก service, เมลเปิดตามปกติ และผู้ใช้ได้ notice ว่าการแก้ event ที่ยังไม่ได้ส่งหายไป
  - `on_quit` / `on_close` → `App::close`: ส่ง draft ที่เปิดอยู่ไป save ก่อนรอ server ใด ๆ (ถูกบังคับปิดระหว่างรอก็ไม่เสียสิ่งที่พิมพ์)
    แล้ว save สิ่งที่ server ตอบและรอไฟล์ปิดไม่เกิน 5 s — ครั้งเดียวที่ UI thread รอ disk. ก่อนหน้านั้น
    `on_quit_request` → `App::may_quit` ถามและรอสิ่งที่ยังไม่เสร็จ (ดู [ออกจาก Ore](../app/quitting.md))
- **เปิดเมล** — หน้าต่างเปิดด้วย `Mail::Opening` (store ว่าง, หน้าต่างว่างไว้แทนที่จะบอกว่าไม่มีเมล); disk thread เปิดไฟล์
  `AppDirs::new("com.khonlabs.ore").data()/Mail.sqlite`, โหลดและ restore แล้วส่ง store มา → `Mail::Open`;
  เปิดไม่ได้ → `Mail::Unopened { path, why }` แสดงเหตุผลแทนเมล โดยไม่แตะไฟล์ (เก็บเมลไม่ได้เลย เช่นไม่มี data folder
  หรือ thread หยุด → `Mail::Failed(why)` ซึ่งไม่มีอะไรให้ทำต่อ)
- **เปิดไม่ได้แล้วทำอะไรได้** — `app/mail.rs`: `step(&mut Mail, MailEvent) -> MailEffect`; ผู้ใช้เลือกได้เฉพาะตอน
  `Unopened` และไฟล์ไม่เปลี่ยนจนกว่าเขาจะขอ:
  - Show in Finder/Explorer/Folder → `tx.reveal_path`
  - Try Again → `Opening` + `MailEffect::Open(path)` → `Disk::open` (สิ่งที่ขวางอาจหายไปแล้ว)
  - Start Over… → `ConfirmingStartOver` (dialog; Cancel เป็น default, Escape = เก็บไฟล์) → ยืนยัน →
    `MailEffect::StartOver(path)` → `Disk::start_over(path, stamp)`: `Database::set_aside` ย้ายไฟล์ + `-wal`/`-shm`/
    `-journal` ไป `Backups/Mail <yyyy-mm-dd hh.mm.ss>[ n]` ข้างไฟล์ (ย้ายครบหรือไม่ย้ายเลย: ย้ายไม่ได้กลางทางก็ย้ายคืน)
    แล้วเปิดไฟล์ใหม่ว่าง ๆ; ย้ายไม่ได้ → กลับ `Unopened` พร้อมเหตุผล ไม่มีอะไรถูกลบ
- **Ore ตัวเดียวต่อไฟล์** — Ore สองตัวบนไฟล์เดียวกันต่างนับ id ของเมลใหม่ต่อจากที่ตัวเองโหลดมา แล้วเขียนทับแถวของกันและกัน จึงกันสองชั้น:
  - `only_instance()` (`rune::single_instance`, ทุก platform, demo ใช้ id ของตัวเอง) ใน `run()` ก่อน `App::new()` แตะไฟล์ใด: ตัวที่สองส่งลิงก์ให้
    ตัวแรกแล้วจบ. มันพลาดได้ (ติดต่อตัวแรกไม่ได้ก็ถือว่าตัวเองเป็นตัวแรก, บน Mac ตัวที่รันนอก bundle ไม่นับกับแอป) จึงไม่ใช่สิ่งที่รักษาไฟล์
  - `ore_store::holding::Hold` คือสิ่งที่รักษาไฟล์: lock ของระบบบน `Mail.sqlite.lock` ข้าง ๆ ถือไว้ตลอดอายุของ `Database` (และระหว่าง `set_aside`);
    ระบบปล่อยเองเมื่อ process จบไม่ว่าจบแบบไหน. ไฟล์ lock ไม่ถูกลบ: ลบแล้วสองตัวอาจต่างถือ lock ของคนละไฟล์ชื่อเดียวกัน.
    ตัวที่มาทีหลังรอ 3 s (`CLOSING`: ตัวเก่ากำลังปิด) แล้ว `Error::InUse` → `Mail::InUse(path)`: "Ore is already open" มีแค่ Try Again
    ไม่มี Start Over เพราะไฟล์ไม่ได้เสีย
  - test ที่อยากเห็นไฟล์ขณะ Ore ยังเปิดอยู่อ่านจากสำเนา (`testing::kept_at`)
- **ค้นหาใน body** — `MailStore::search` ตรวจ header ใน memory และถาม `BodyIndex` เรื่อง body; ความหมายของ
  "body มีคำนี้" นิยามครั้งเดียวที่ `ore-core` (`Folded` + `Reach`: Prefix/Whole ตามขอบคำ, ไทยหาได้ทุกที่ในคำ) และ
  `BodyTexts` (ใน memory) คือคำตอบอ้างอิง. บน disk `Database::search_bodies(query.body_needles())` → `BodyHits`
  ต้องตอบเหมือนกันทุกกรณี (test เทียบทุก needle × ทุกเมล):
  - search text ของเมล = `body.plain` หรือ preview จนกว่า body จะมา; `save` index ใหม่เมื่อ preview เปลี่ยน (ไม่มี body)
    หรือ body มาหรือถูกลืม, ลบเมลก็ลบจาก index; v2 migration index เมลที่มีอยู่แล้ว
  - `IndexText::of` (core) ให้ 2 อย่าง: คำที่ fold แล้วคั่นด้วย space → `search_words` (FTS5 contentless,
    tokenizer `ascii` ที่ตัดแค่ space จึงตัดคำตรงกับ core ทุกตัว) และ Thai runs → `search_thai` (FTS5 `trigram`)
  - `Needle::lookup` (core) บอกวิธีหา: `Word` (prefix/whole token) และ `Thai` (trigram ≥ 3 ตัวอักษร, สั้นกว่านั้น `instr`
    บน Thai ที่เก็บไว้) ตอบตรงเป๊ะ; `Words` (phrase) และ `ThaiRuns` (ไทยปนตัวอื่น) แค่คัดเมลที่ *อาจ* มี แล้วอ่าน text
    มาตรวจด้วย `Needle::is_in` — index ไม่เคยตัดสินเกินที่มันรู้
  - การ fold: ตัวอักษรในช่วงที่ normalizer บอกว่าเป็น NFD อยู่แล้วไม่ต้อง decompose ทีละตัว, ไทยไม่มี case/decomposition
    จึงผ่านตรง (test เทียบกับนิยามทีละตัว); ตำแหน่งต้นฉบับ (`Traced`) เก็บเฉพาะตอน mark คำที่ตรง
- **search text ทีละเมล** — `Database::search_text(id)` (`body.plain` หรือ preview) ให้ excerpt ตัดจาก text เดียวกับที่ค้น
- **demo** — snapshot/scripted run (`rune::is_headless()`) และ `--demo` ใน debug build เปิด demo accounts
  ใน database ใน memory: ไม่อ่านหรือเปลี่ยนเมลจริงของใคร และไฟล์ที่เปิด/บันทึกอยู่ใน folder ของมันเอง (`DEMO_ID`: ตอนเริ่ม Ore
  ล้างไฟล์ที่การบันทึกครั้งก่อนค้างไว้ ซึ่ง Ore จริงที่เปิดอยู่พร้อมกันอาจกำลังเขียน); store สร้างทันทีจึงใช้กับ scene ได้. `--demo` เพิ่ม demo account
  (`add_demo_account`: "Demo", `Provider::Demo`) ข้าง account ของ fixture ซึ่ง sync กับ server ใน memory จริง ๆ;
  snapshot ไม่มี — scene ที่แสดงมัน (`demo-account`, `offline`, `sign-in`) เพิ่มเองในสภาพที่ run ก่อนทิ้งไว้ (sync แล้ว
  ยังไม่ดาวน์โหลด) ผ่าน `Syncing` + `ore_sync::run` เดียวกับ worker
