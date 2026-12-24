---
sources:
  - crates/ore-core/src/sync/mail.rs
  - crates/ore-sync/src/session.rs
  - crates/ore-sync/src/transport.rs
  - crates/ore-sync/src/job.rs
  - crates/ore-sync/src/reach.rs
  - crates/ore-sync/src/syncing.rs
  - crates/ore-sync/src/watch.rs
  - crates/ore-sync/src/demo.rs
---

# Sync ต่อ account (`ore_core::sync::mail`, `ore-sync`)

เกี่ยวข้อง: [รอบของ sync](passes.md), [Gmail API](gmail.md), [Microsoft Graph](outlook.md), [IMAP](imap.md), [Sync ในหน้าต่าง](in-the-app.md), [สิ่งที่ server มี](server-copy.md)

เมื่อไรถาม server, ส่งก่อนหรืออ่านก่อน และทำอย่างไรเมื่อล้ม เป็นกฎที่เมลใช้ร่วมกับปฏิทิน: [รอบของ sync](passes.md). `ore_sync::Syncing` อยู่ระหว่าง
state machine กับ store; worker ของ account ทำงานที่ต้องคุยกับ server ทีละ `Job` ผ่าน `Session` ของ provider

- **สิ่งที่รอบของเมลทำเอง (`sync::mail`)** — scope คือ `SyncScope` ตามลำดับที่ session ให้:
  - อ่านทีละ change set. ที่เหลือของ scope (`ChangeSet::rest`) อาจมีเมลใหม่ (`New`) → อ่านต่อเลย, มีแต่เรื่องของเมลเก่า (`Old`) → ท้ายแผน ให้ทุก scope ให้เมลใหม่ก่อน.
    scope สุดท้ายที่อาจมีเมลใหม่ (Gmail มี scope เดียว) อ่านไปแล้ว batch หนึ่งแต่ยังมีต่อ → รอบที่ `ReadFirst` กลับเป็น `HandOverFirst`:
    สิ่งที่ผู้ใช้ทำไม่รอการอ่านยาว ๆ จนจบ
  - change set ที่เอ่ยถึง mailbox ที่ store ไม่รู้จัก (`Answer::Unlisted`) → list ใหม่แล้วอ่าน scope นั้นอีกครั้งเดียว (ไม่อยู่ในรายการแล้ว → ไม่มีอะไรให้อ่าน ไม่นับว่าล้ม); ซ้ำอีก → ข้าม scope
  - server บอกเองว่า scope หนึ่งเปลี่ยน (`Ask::Pushed`, จาก watch) → อ่านหลังเมลใหม่ของ scope ที่วางไว้แล้ว แต่ก่อนเรื่องของเมลเก่า — ครั้งเดียว ไม่ซ้ำกับที่วางไว้;
    ระหว่างหยุดพัก / `SignedOut` ไม่สนใจ เพราะรอบถัดไปอ่านทุก scope
  - ผู้ใช้ขอเมลเก่ากว่าที่นี่ของ scope หนึ่ง (`Ask::Older` → `Fetch::Older`) → อ่านย้อนหนึ่ง batch เป็นงานถัดไป ก่อน scope อื่นและก่อน batch ถัดไปของ scope ที่ยังอ่านไม่จบ
    (การอ่านครั้งแรกของกล่องใหญ่นานหลายนาที); ขอเพิ่มทีละ batch (ไม่อ่านย้อนต่อเอง); ระหว่างหยุดพัก / `SignedOut` ไม่สนใจ;
    `State::loads_older(scope)` = ยังจะอ่านย้อนในรอบนี้
- **คำตอบของ request** — call และ draft ที่ `Refused` → `Outcome::Refused`; คำตอบที่อ่านไม่ออก (`Garbled`) ไม่ใช่การปฏิเสธ:
  server อาจทำไปแล้ว หรืออะไรระหว่างทาง (proxy) ตอบแทน → `Later` ตามจังหวะปกติ จน `TRIES_UNREAD` (100 ครั้ง
  หลายชั่วโมง) แล้วจึงเลิกแบบการปฏิเสธ: การเลิกถอนสิ่งที่ผู้ใช้ทำ จึงต้องนานกว่า server ที่อ่านได้แต่เขียนไม่ได้ชั่วคราว
- **outbox เมื่อ server กลับมา** — `Syncing::finished` เห็น `State::lost_server` เปลี่ยนเป็น false → `store.hurry_outbox`: เมลใน outbox
  และสำเนาที่รอลองใหม่ (ถึงชั่วโมง) ไปทันที. `Refresh` ขณะ server ตอบอยู่แล้วไม่เร่ง: SMTP ที่ไม่รับรหัสซึ่ง IMAP รับจะถูกถามซ้ำไม่จบ.
  สิ่งที่ยังอยู่ใน `HOLD` ไม่ถูกเร่ง แม้นาฬิกาถูกตั้งถอยหลัง: มันไปเมื่อผู้ใช้หันจากหน้าต่างหรือปิด (`end_hold`) หรือเมื่อเวลานั้นมาถึง
- **`Session`** — สิ่งที่ Ore ขอ server ทุกชนิด, blocking บน worker ทีละ call: `mailboxes`, `scopes` (เรียงตามความสำคัญ),
  `sync(scope, state)` → `ChangeSet` เดียว (`more` เมื่อ server ยังมีอีก), `older(scope, state)` → batch ใหม่สุดของเมลที่เก่ากว่า
  ฉบับเก่าสุดที่อ่านถึง (`Reading::Back`; ชื่อที่ server เปลี่ยนชุดแล้วหรือ cursor ที่อ่านไม่ออก → ชุดว่าง: sync ถัดไปอ่านใหม่),
  `perform(call)` → `Answered`: ชะตาของแต่ละฉบับที่ server ตอบถึง (`Fate`: `Done` พร้อมชื่อใหม่ | `Gone` | `Elsewhere` | `Refused`) และเหตุที่ไม่ได้ตอบถึงที่เหลือ
  (`rest`; server ที่ตอบทั้งชุดเป็นคำเดียว — IMAP, Gmail — ใช้ `Answered::as_one`), `refetch(refs)` → เมลตามชื่อ อ่านใหม่ (`vanished` เฉพาะที่ server บอกว่าไม่มีแล้ว; server ที่ไม่ยอมบอก
  → `Refused` ไม่ใช่หายไป; ไม่ยอมบอกเป็นรายฉบับ → `left_out` ซึ่ง `Reread` ตอบ `Later` แยกจากที่เหลือ), `survey()` → `Survey` ว่าเมลทั้งหมดบน server เป็นอย่างไรตอนนี้ (`None` = server
  แบบนี้ไม่บอก: ค่า default; ตอนนี้ทุก provider บอก), `source(ref)` → เมลทั้งฉบับ
  (RFC 5322: เนื้อหาและไฟล์; IMAP `BODY.PEEK[]`, Gmail `format=raw`, Graph `$value`), `save_draft(save, message)` → เก็บ draft
  ใน Drafts ด้วย flag เท่าที่ server รับพร้อม draft (`Provider::flags_kept`) คืน `SavedCopy`: ชื่อใหม่ (IMAP APPEND, Gmail drafts) และ version ที่ server แก้ draft ในที่เก็บไว้ (Outlook); สำเนาที่มันแทนถูกลบด้วย `perform`,
  `search(search, found)` → หน้าหนึ่งของการค้นบน server ทีละ part (ดู [ค้นบน server](server-search.md)), `search_thread(thread)` → สิ่งที่ server
  มีของ conversation หนึ่งซึ่ง Ore ไม่มี (ดู [conversation ที่เหลือจาก server](rest-of-conversation.md)), `senders` → address ที่ account ส่งในนามได้
  ตามที่ server จด (`None` = server แบบนี้ไม่ list: ค่า default; `Provider::lists_senders`: Gmail)
- **`Transport`** — สิ่งที่ส่งเมลของ account ผ่าน server (SMTP ข้าง IMAP, API ของ Gmail/Microsoft), blocking บน worker ส่งเมล:
  `send(&Built)` ส่งทั้งฉบับ; server ที่ส่ง draft ที่มันเก็บไว้ (`Provider::sends_drafts`: Microsoft) ทำทีละขั้นแทน: `prepare`, `send_draft`, `settle`, `clear`
  (ค่า default ปฏิเสธ; ดู [ส่งผ่าน Outlook](outlook-sending.md)); server ที่เก็บสำเนาของสิ่งที่ส่งเอง (`Provider::keeps_sent`: Gmail, Microsoft, demo) มีสำเนาใน Sent (มี Bcc)
  ให้ sync ถัดไปเจอ และคืนชื่อที่ server เก็บสำเนานั้นไว้ (`Option<RemoteRef>`; มีแต่ Gmail API ที่บอก); SMTP ไม่เก็บ → `file_sent(&Built, sent)` file สำเนา (อ่านแล้ว, มี Bcc) ใน Sent ของ server หลังเมลไปแล้ว
  เว้นแต่มีเมลที่ Message-ID เดียวกันอยู่แล้ว (try ก่อนหน้า หรือ server ที่เก็บเองอยู่ดี) — ขอกี่ครั้งก็ file ครั้งเดียว.
  `SendError`: `TurnedBack(ServerError)` (ไม่ได้ไป) / `Uncertain` (server รับแล้วคำตอบไม่มา) → `failure()`: `stops_all` →
  `Failure::Later`, `Refused`/`Garbled` → `Refused`, `Uncertain` → `Uncertain`; `wants_sign_in()` เมื่อ server ไม่รับ
  credentials (หรือไม่มี: `ServerError::wants_sign_in`)
- **`run(session, Job) -> Done`** — `List` → `Listing { mailboxes, scopes, senders }` (`list`: senders ที่อ่านไม่ได้ด้วยเหตุที่
  ไม่หยุดทุกอย่างเป็น `None` ให้ alias ที่มีอยู่คงไว้; ที่หยุดทุกอย่างทำให้ list ล้ม); `Perform { calls, saves }` ส่งทีละ
  call แล้ว upload ทีละ draft (สร้าง bytes บน worker: `build(copy, Purpose::Draft, stamp)`) จนเสีย server ไป (`Reach`):
  `Unavailable` ครั้งเดียวยังสงสัยอยู่ (อาจล้มเพราะสิ่งนั้นเอง) สิ่งถัดไปเป็นตัวบอก, สองครั้งติดกันหรือความล้มเหลวอื่นที่หยุดทุกอย่าง →
  ที่เหลือเป็น `Later` โดยไม่ได้ลอง; call หนึ่งกลายเป็น `Answer` หนึ่งต่อแบบที่ฉบับของมันออกมา จึงไม่มีฉบับไหนถูกขอซ้ำเพราะฉบับข้าง ๆ; ชุดที่ server ปฏิเสธเป็น
  คำเดียวถูกขอใหม่แยกกัน (`apart`: ทีละ `PARTS` = 16 ส่วน ส่วนที่ยังถูกปฏิเสธแบ่งต่อจนถึงทีละฉบับ; ถูกปฏิเสธทุกส่วน = ปฏิเสธสิ่งที่ขอ ไม่แบ่งต่อ); draft ได้ `SaveReply`: `Saved(SavedCopy)` | `Later` | `Refused(why)`; การลบที่ถูกปฏิเสธ และฉบับที่ถูก
  ปฏิเสธเป็นรายฉบับ (server อาจทำไปแล้วบางส่วน เช่น flag) ถูกอ่านกลับ (`ReadBack`: refetch + mailbox ตอนนี้ ให้รู้จักที่ที่มัน file) — การลบที่อ่านกลับ
  ไม่ได้ → `Later` (ขอลบใหม่ ถูกปฏิเสธอีก แล้วค่อยอ่านกลับ) เมลจึงไม่หายจากที่นี่เงียบ ๆ; `Reread(refs)` อ่านเมลที่สงสัยใหม่พร้อมกันทีเดียว ถูกปฏิเสธ → ทีละฉบับ ให้ฉบับที่ server
  ไม่ยอมบอกไม่ขวางฉบับอื่น (`Reread { answers: Vec<DoubtAnswer>, failure }`: `Read(ReadBack)` | `Later` | `Refused`)
- **`Syncing`** — `wake(store, now)` (request ที่ถึงเวลา แล้ว `Tick`), `handle` (ทำสิ่งที่ step ขอจาก store: `hurry`,
  `claim` + `claim_saves` → `Perform`, ว่างทั้งคู่ → `claim_doubtful` → `Reread`, ว่างอีกก็ `Performed` ทันที, `read_on`; คำตอบที่ทำให้มีเมล[ไม่รู้ชื่อ](names.md)เพิ่ม
  ขออ่าน mailbox ของมันเป็นงานถัดไป; คำตอบทุกข้อของชุดเข้า store ก่อนสิ่งที่อ่านกลับ ซึ่งอาจเอาชื่อที่คำตอบอื่นเอ่ยถึงไป),
  `finished(store, done, now) -> Turn` (เอาผลเข้า store: `take_listing` (`replace_mailboxes`, `doubt_unfiled`, `list_senders` เมื่อ listing มี senders), `answer`, `answer_save`; ทุก change set ไม่ว่าจากการอ่านต่อ
  อ่านกลับ หรืออ่านที่สงสัยใหม่ เข้าทางเดียว (`Syncing::take`: `apply_changes` → `keep_muted_out` → `apply_filters` → `wake_answered`) — `UnknownRemoteMailbox` ของการอ่าน scope คือ
  `Unlisted`; สิ่งที่ store ไม่รับเป็น `Garbled`; request ที่ถึงเวลาระหว่าง job ถูกจดไว้ให้ไปก่อนงานถัดไป แต่หลังส่งไปแล้ว
  หนึ่ง lot ที่ยังเหลือสลับกับสิ่งที่ pass ต้องอ่าน: เมลใหม่ไม่รอหลังเมลเป็นพันที่ผู้ใช้ archive) → job ถัดไป + `News`: `inserted` (เมลใหม่สำหรับ Ore), `arrived`
  (ที่มาถึง: อาจเป็น new mail; ทั้งคู่ให้ทีละชุดที่มาด้วยกัน: [บอกเมื่อไร](new-mail.md)) + `refused` (call ที่
  server ปฏิเสธพร้อมเหตุผล) + `unsaved` (draft ที่ server ไม่ยอมเก็บพร้อมเหตุผล — เฉพาะเมื่อ store รับการปฏิเสธนั้น: save
  ใหม่ระหว่างทางไปต่อแทน ไม่มีอะไรต้องบอก);
  `next_wake(store)` เวลาที่ต้องปลุก (request ที่ถึงเวลานับเฉพาะเมื่อ state สนใจ: `heeds_due`); เมลที่อ่านย้อนไม่อยู่ใน
  `inserted` (ไม่ดึงล่วงหน้า)
  - เมลเก่า — `Syncing` จำว่าที่ผู้ใช้ขอแต่ละ scope เป็นอย่างไร (`older(scope)` → `Older::Loading` | `Older::Failed(why)`):
    `load_older(store, scope, now)` → `Loading` จนอ่านแล้ว (หายไป) หรือ `Failed` เมื่อ step ที่จบมันล้ม หรือ account หยุดพัก /
    `SignedOut` (ขอระหว่างนั้น → ล้มทันทีด้วยเหตุผลนั้น); `retry_older` = ขออีกครั้งหลังล้ม: จบการหยุดพัก / รอ sign in ก่อน
    (`Refresh`) แบบที่ Get Mail ทำ; `forget_failed_older()` เมื่อผู้ใช้หันไปดูเมลอื่น
- **`Watch`** — รอให้ server บอกเองว่าอะไรเปลี่ยน บน connection และ thread ของมันเอง: `watch(&WatchHandle, news: FnMut(SyncScope))
  -> Unwatched` บอก scope ของทุกการเปลี่ยนจนกว่าจะถูกหยุด หรือ server/connection ล้ม; `Unwatched`: `Stopped` |
  `Unsupported` (server ไม่บอกอะไรเลย — watch ใหม่ก็ไม่ดีกว่า) | `Failed(ServerError)` (watch ทีหลังอาจดีกว่า)
  - `WatchHandle` — ถือ watch จาก thread ไหนก็ได้ (clone = watch เดียวกัน): `Phase` = `Going { ask, hang_up }` |
    `Stopped` โดย `ask` = `InTurn` | `AtOnce` (จะถาม server เมื่อไร); watch ลงทะเบียนสิ่งที่มันรอ (`hang_up_with`), `stop()`
    วางสายสิ่งนั้น *หลัง* ปล่อย lock ของตัวเอง (hang-up ที่ต้องรอ lock ของ watch จึงไม่ deadlock กับ watch ที่กำลังดู `is_stopped`) — watch จบทันทีไม่ต้องรอ server พูดครั้งหน้า;
    หยุดก่อนลงทะเบียน → วางสายทันทีที่ลงทะเบียน
  - server ที่ไม่เคยบอกเอง (Gmail, Outlook) ถูกถามด้วย `ask_on(handle, news, look)`: รอบน `Condvar` ของ handle ตาม `Pace`
    (`CLOSE` 15 s ขณะผู้ใช้อยู่ที่ Ore, `EASY` 45 s ขณะไม่อยู่; `set_pace` ที่ถี่ขึ้นถามทันที; watch ของ IMAP อ่าน `pace()` ใหม่ทุกครั้งที่รอ); ถามไม่ถึง (`Unavailable`) → ปล่อยผ่าน
    แล้วถามใหม่ตามรอบ, ความล้มเหลวอื่น → `Failed`. watch ที่รอ server อยู่ด้วยถามระหว่างรอด้วย `left(waited)` (อีกนานเท่าไร)
    และ `ask()` (ถามแล้ว) ตาม `Pace` เดียวกัน (Gmail ผ่าน IMAP)
- **`demo::DemoServer`** — mail server ใน memory: อ่านเป็น scope เดียว (ทั้ง account), ทุกการเปลี่ยนได้ version ถัดไป,
  cursor = version ที่อ่านถึง; ส่งเมลที่เปลี่ยนหลัง cursor ทีละ batch (เปลี่ยนก่อนมาก่อน), `vanished` จาก `known` เมื่ออ่านถึงท้าย,
  cursor ที่ server ไม่เคยให้ → reset (ไม่บอก vanished: ลืมของเดิมอยู่แล้ว). `window(n)` = server ที่อ่านครั้งแรก list แค่ n ฉบับใหม่สุด
  (ตามเวลาที่มา แล้วชื่อ): cursor `<version> <วินาที> <ชื่อ>` จำฉบับเก่าสุดที่อ่านถึง, อ่านต่อข้ามเมลที่ไม่รู้จักซึ่งเก่ากว่านั้น,
  `older` ให้ batch ใหม่สุดที่เก่ากว่านั้น จนถึงฉบับแรก (`reached_end`). เก็บเมลทั้งฉบับ: header + source.
  ไฟล์ list ตามโครง MIME อย่างเดียว (`demo::listed`) แบบ server จริง: รูปที่หน้าเมลแสดงและไฟล์ที่ห่ออยู่ข้างในรู้เมื่ออ่านทั้งฉบับ. handle เดียวกันเปลี่ยน server แบบที่อุปกรณ์อื่นทำ
  (`put` / `put_whole` พร้อม source, `change`, `delete`, `list`; `change_unsaid`, `put_unsaid` = เปลี่ยนหรือมาโดยไม่มี sync ไหนบอก), `protect` (ไม่ยอมเปลี่ยน/ลบ), `fail_with` (ทุก call เจอ
  ความล้มเหลว), `hold` (ฉบับหนึ่งดาวน์โหลดไม่เสร็จจนปล่อย: เมลใหญ่บนเน็ตช้า), `calls`. `transport()` ส่งผ่าน server: file สำเนาใน Sent (`Built::senders_copy`, อ่านแล้ว, เวลาจาก Date, ชื่อ `filed-<version>`
  ที่ไม่เคยมีใคร) และเมลที่ส่งถึงตัวเอง (`receiving_at(address)`) เข้า Inbox อีกฉบับ (ไม่มี Bcc, ยังไม่อ่าน); ไม่มี Sent หรือ
  ไม่มี Date → `Refused`; ไม่เคยทิ้งเมลไว้ในความไม่แน่นอน; `file_sent` file สำเนาแบบเดียวกันเมื่อ Sent ยังไม่มี Message-ID
  นั้น. `save_draft` file draft แบบเดียวกัน (เวลาที่ save); mailbox ที่ไม่ list → `Refused`.
  `watch()` → `DemoWatch` ได้ยินทุกการเปลี่ยนจากที่อื่น*หลัง*ที่มันถูกสร้าง (`put`/`change`/`delete` ที่เปลี่ยนอะไรจริง — สิ่งที่ Ore
  ขอเองมันรู้อยู่แล้ว) เป็นข่าวของ `SyncScope::Account`; รอบน `Condvar` ของ server, hang-up ถือ lock ของ server ก่อน notify จึงไม่
  หลุดระหว่างดูกับรอ; สิ่งที่เปลี่ยนก่อน server ล้มยังบอกก่อน แล้ว `fail_with` จบ watch ด้วยความล้มเหลวนั้น; `silent()` = server
  ที่ไม่บอกอะไร (ไม่มี IDLE): ทุก watch จบ `Unsupported` ทันที
