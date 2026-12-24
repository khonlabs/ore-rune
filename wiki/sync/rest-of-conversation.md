---
sources:
  - crates/ore-core/src/thread_search.rs
  - crates/ore-core/src/store/deeds.rs
  - apps/desktop/src/app/sync/threads.rs
---

# conversation ที่เหลือจาก server (`ore_core::thread_search`, `app/sync/threads`)

sync อ่านแต่ละ mailbox ย้อนไปแค่ช่วงหนึ่ง conversation จึงอาจขาดฉบับเก่า หรือคำตอบที่ file ไว้ในที่ที่ sync ยังอ่านไม่ถึง
(Sent, Archive): เปิดมัน หรือทำอะไรที่ต้องไปถึงทุกฉบับของมัน เมื่อไร ถาม server ของ account ครั้งเดียวว่ามีอะไรของ conversation
นั้นอีก แล้วเก็บแบบ hit ของการค้น และทำสิ่งที่ผู้ใช้ทำไปแล้วกับฉบับที่ได้มาด้วย

- **domain (`ore_core::thread_search`)** — `ThreadSearch { hint, message_ids, mailboxes, cursors, known }`: id ที่ server ให้กับ
  conversation (`threadId` ของ Gmail, `conversationId` ของ Outlook) ถ้ามี, Message-ID ทุกอันที่ conversation เอ่ยถึง (References,
  In-Reply-To, Message-ID; ฉบับเก่าก่อน ไม่ซ้ำ), mailbox ของ account, cursor ของ sync ทุก scope, ชื่อเมลที่ Ore มี;
  `related(headers, ids)` = เฉพาะ header ที่ Message-ID, In-Reply-To หรือ References ตรงกับ id ของ conversation ทั้งตัว (server ที่ค้น
  header field หา text ข้างใน จึงเจอเมลที่แค่อ้าง id ในข้อความได้)
- **store** — `thread_search(message)` → `(account, thread, ThreadSearch)` หรือ None เมื่อไม่มีอะไรให้ถาม: เมลไม่อยู่, server ของ
  account ไม่มีเมลเก่ากว่าที่ sync อ่านนอก Trash/Junk (`older_mail(AllMail)`), หรือ conversation ไม่มีอะไรให้หา; `take_thread(account,
  cursors, found)` เก็บแต่ละ change set แบบ `take_hits` (ชื่อ mailbox ที่ server ไม่ list → ปฏิเสธทั้งชุด) คืนเมลที่ใหม่ต่อ Ore
- **`Session::search_thread(thread)`** — change set ที่ไม่มี cursor (ไม่ขยับ scope ไหน และไม่มีเมลไหน "มาถึง"), ไม่ดูใน Trash/Junk,
  ไม่เปลี่ยนอะไรบน server; เมลใหม่ที่ sync ยังไม่อ่านปล่อยให้ sync เว้นแต่ sync บอกได้ทีหลังว่ามันมา (Gmail, Outlook); IMAP ให้ชุดละ mailbox ที่เหลือให้ทั้ง account ชุดเดียว
  - IMAP (`threads`): ไม่มี id ของ conversation จึงหาด้วย Message-ID ของฉบับแรกกับสามฉบับท้าย (`SEARCHED_IDS` = 4) ใน
    Message-ID / In-Reply-To / References (`UID SEARCH` ด้วย `HEADER` ซ้อน OR ทางขวา); ทีละ mailbox ที่ sync อ่าน (เลือกใหม่,
    UIDVALIDITY ต้องตรงกับ cursor) เอาเฉพาะ UID ต่ำกว่าที่ sync อ่านถึงซึ่ง Ore ไม่มี ใหม่สุดไม่เกิน 50 (`MOST`) แล้ว list และกรองด้วย
    `related`; mailbox ที่ server ไม่ยอมค้นข้ามไป เว้นแต่ไม่ยอมเลยสักที่
  - Gmail (`threads`): `GET /threads/{hint}` (`format=full`, เฉพาะ field ของ header) — thread ไม่มีแล้ว (404) → ว่าง; ข้าม
    Spam/Trash และที่ Ore มี (เมลใหม่กว่าที่ sync อ่านถึงก็เอา: sync บอกทีหลังว่ามันมา); ไม่มี hint หรือ cursor ที่ session นี้ไม่ได้เขียน → ไม่ถาม
  - Graph (`threads`): `/me/messages?$filter=conversationId eq '<hint>'` (`$top=100`, ไม่มี `$orderby`: Graph ไม่ยอมเรียงคู่กับ
    filter นี้) ตามหน้า `@odata.nextLink`; ข้าม folder ที่ไม่แสดงหรือถูกทิ้ง และที่ Ore มี; ทั้งการค้นและ conversation ให้ change set ต่อ folder (`reading::by_folder`): sync ของ Outlook อ่านทีละ folder
    เมลที่เจอจึงต้องอยู่ใน scope ที่ sync จะอ่านต่อจริง (`Doubt::Beside`)
  - demo: เมลที่ Ore ไม่มี, ไม่ใช่เมลใหม่, อยู่นอก Trash/Junk ซึ่ง `related` กับ conversation, เก่าก่อน
- **สิ่งที่ทำกับทั้ง conversation (`Deed`, `store/deeds`)** — archive ในเครื่องแล้วแต่ฉบับที่ Ore ไม่มียังอยู่ใน Inbox บน server คือ
  conversation ที่ยังอยู่ใน Inbox ของทุกเครื่องอื่น จึงต้องจำไว้จนทำครบ และจำข้ามการเปิด Ore: ปิดก่อนถึงตาถามหรือตอน offline งานยังอยู่
  - `note_deed(message, action, at)` เก็บ `Deed { account, message, action, seen }` ใต้ `DeedId` ที่นับขึ้น (ลำดับที่ทำ) ใน `MailStore`
    ไปดิสก์กับ journal (`Changes::deeds` / `deeds_over` → ตาราง `deed`, V32). `Seen` (`seen_of`) = เวลาที่ทำ, เวลาของฉบับใหม่สุด*จากคนอื่น*ที่อยู่
    ที่นี่ตอนนั้น, Message-ID ของฉบับที่อยู่ที่นี่. `ThreadId` คำนวณใหม่ทุกครั้งที่เปิดจึงไม่เก็บ: `done_to(id)` หา conversation จากเมลที่ทำ หรือฉบับอื่นใน `Seen::held`
  - `do_deeds(ids, brought, now)` ทำกับฉบับที่มา ตามลำดับที่ทำ เท่าที่แต่ละอันไปถึง (`reach_brought`): ฉบับที่มาหลังทำ หรือมาก่อนแต่ใหม่กว่าทุกฉบับจาก
    คนอื่นที่เห็นและยังไม่อ่าน (reply ที่กำลังเดินทางมา) ยังเป็นเมลใหม่ของผู้ใช้ ไม่โดน archive หรืออ่านโดยไม่เคยเห็น; ฉบับที่ Message-ID เคยอยู่ที่นี่แล้ว
    คือฉบับที่ถูกย้ายบนเครื่องอื่นหลังจากนั้น (IMAP ตั้งชื่อใหม่ทุกครั้งที่ย้าย) จึงอยู่ที่ผู้ใช้ย้ายไป; Move to Inbox ล้างการ file ก่อนหน้า;
    snooze ที่หมดเวลาแล้วไม่เหลืออะไรให้ทำ. คืน `Undo` ของแต่ละอัน
  - จบ (`forget_deed`) เมื่อ server ตอบแล้ว, ไม่มีอะไรให้ถาม (server ไม่มีเมลเก่ากว่าที่อ่าน หรือไม่เหลือฉบับไหนให้หา), ผู้ใช้ undo, ทำซ้ำอีกครั้ง (เปิดซ้ำ
    ๆ ตอน offline ไม่สะสม) หรือ account ถูกลบ — ล้มกี่ครั้งก็ไม่ทิ้ง
- **app (`app/sync/threads`)** — `Threads` ถือแค่จังหวะการถาม (`lookups` ของแต่ละ conversation, `Queue` ของแต่ละ account: อันที่ถามอยู่ อันที่รอตามคิว อันที่ล้ม,
  `paced`, `unreached`) และว่า deed ไหนเป็นของ `ChangeId` ไหน; poll ดูแค่หัวคิว archive สองพันแถวไว้จึงไม่ทำให้ทุก frame ต้องไล่ดูสองพันอัน; ไฟล์เปิดแล้ว `resume` ตั้ง lookup ให้ deed ที่ค้างจากครั้งก่อน. แต่ละ conversation มี `Lookup` ของตัวเอง
  ขยับด้วย `step(&mut Lookup, Event)`: `Unasked` | `Waiting(ask, turn)` | `Asking(ask)` | `Failed(ask, until)` | `Answered`.
  ทุก poll (`App::look_up_threads`) ส่งอันถัดไปของแต่ละ account: `thread_search` → `Job::Thread` ให้ worker ค้นของ account
  (`Searching::hand`, worker เดียวกับหน้าของการค้นบน server: `Job` = `Page` | `Thread`, `Answer` = `Page` | `Thread`, `working`
  นับทั้งสองแบบ); ไม่ถาม account ที่ Ore ไม่ sync หรือที่รอ sign in ใหม่ (server จะปฏิเสธรหัสเดิมอีก): มันรออยู่ใน `Waiting`
  - **ถามเมื่อไร** — ฉบับที่เปิดเปลี่ยน (`moved`) หรือทำกับแถวสิ่งที่ `Action::needs_every_message` (archive, trash, junk, ย้าย,
    snooze, mute, อ่านแล้ว, เอาธง, important หรือ label ออก) และ account นั้นยังมีเมลเก่ากว่าที่อ่าน (`older_mail`)
  - **ทีละอันต่อ account** — ที่เปิดล่าสุดก่อน (`Turn::Opened`) แล้วที่ทำไว้ตามลำดับ (`Turn::ActedOn`) ซึ่งเว้นจากที่
    ถามครั้งก่อนอย่างน้อย `APART` (5 วินาทีตามนาฬิกาของหน้าต่าง, ปลุกตอน `next_lookup`): archive ทีละร้อยแถวจึงไม่ถล่ม server และไม่
    กินโควตาต่อนาทีของ account (`threads.get` ของ Gmail แพงสุด) ไปจาก sync และสิ่งที่ผู้ใช้ทำ
  - **ทำกับสิ่งที่มา** — ทุกอย่างที่ทำกับทั้ง conversation ก่อนคำตอบมา (การเปิดคือ `MarkRead(true)`) เป็น deed ใน `Ask::deeds`. เมลของ conversation
    มาได้หลายทางก่อนถึงตาถาม (Load Older, history, การค้น, survey) จึงไม่ผูกกับคำตอบ: `Threads::follow_mail` ดูทุกฉบับที่เข้า store หลังจากดู
    ครั้งก่อน (`last_in` / `came_after`) แล้ว `do_deeds` — ฉบับที่มาอยู่ใน Trash/Junk แล้วไปอยู่ที่นั่นด้วยเรื่องของมันเอง. `App::finish_threads` เรียกมันหลัง
    ทุก poll ของ sync และหลังรอ server ตอนปิด *ก่อน* save เสมอ: ครั้งหน้าที่เปิดถือว่าเมลที่อยู่ในไฟล์ถูกทำไปแล้ว. มันรวม `Undo` เข้ากับการเปลี่ยนเดิม
    (`History::join`) — ⌘Z ครั้งเดียวคืนทั้งหมด; undo ก่อนคำตอบมา → `Event::Forgotten` และเลิกถามถ้าไม่เหลืออะไรให้ทำ.
    conversation ที่เมลใหม่รวมเข้าด้วยกันเก็บ lookup ของตัวเอง (`by_conversation`) สิ่งที่ทำหลังจากนั้นลงทุกอัน และจบเมื่อทุกอันจบ;
    ฉบับที่ใช้ถามหายไป → ถามด้วยฉบับอื่นของ conversation (`found_by`)
  - ตอบสำเร็จ → `take_thread` แล้ว `Answered` ทั้ง conversation ที่ถามและ conversation ที่ฉบับนั้นอยู่ตอนนี้ (เมลที่มาอาจรวมมันเข้ากับ
    conversation อื่น; อันที่รอถามของตัวเองอยู่ยังรอต่อ); ล้ม (หรือเก็บไม่ได้, worker หยุด) → ไม่มีอะไรค้างให้ทำก็ลืม เปิดครั้งหน้าถามใหม่ มีก็ `Failed`: ถามใหม่ทันทีที่เปิดมัน
    หรือเมื่อ sync ถึง server อีกครั้งหลังจากนั้น (`unreached` เทียบ `synced_at`) และรอครบ `retry::wait_after` ของจำนวนครั้งที่ล้ม (15 วินาที เท่าตัวไปจนชั่วโมงละครั้ง; เวลาที่มาทีหลังตอนนี้เกินกว่านั้นคือนาฬิกาถูกตั้งถอย ไม่รอ):
    conversation ที่ server ตอบไม่ได้เสมอไม่กันอันอื่นของ account และไม่ถูกถามถี่;
    reader แสดงสิ่งที่ Ore มีเงียบ ๆ (ไม่มีใครรอ); account ถูกลบ → `follow` ลืม
  - change set ของคำตอบเข้า store บน UI thread ตามลำดับเดียวกับของ sync; สิ่งที่เปลี่ยนระหว่างคำตอบเดินทางกับ pass ที่กำลังอ่าน
    เป็นเรื่องของ `Doubt::Beside`
