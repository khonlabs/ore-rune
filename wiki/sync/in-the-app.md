---
sources:
  - apps/desktop/src/app/sync.rs
  - features/sidebar/src/status.rs
---

# Sync ในหน้าต่าง (`app/sync`)

เกี่ยวข้อง: [รอบของ sync](passes.md), [Sync ต่อ account](account-sync.md), [Sync ปฏิทิน](../calendar/sync.md), [เมลเก่า: Load Older](older-mail.md), [ค้นบน server](server-search.md), [ดาวน์โหลดเมลทั้งฉบับ](downloads.md), [Conversation ที่เหลือจาก server](rest-of-conversation.md)

- **app (`app/sync`)** — `Servers::session(account)` ให้ session ที่ยังไม่ทำงานจน worker ส่ง job ให้ (`None` = Ore ยังไปถึง
  server แบบนั้นไม่ได้ → account นั้นอยู่ที่นี่อย่างเดียว: `unreached`), `Servers::transport(account)` ให้ transport ที่ยังไม่
  ต่อจนเมลแรก (`None` = ยังส่งจาก account แบบนั้นไม่ได้); `Providers` ตาม `Account::provider`: demo → `DemoServer` ใน memory
  (อันเดียวกันตั้งแต่ครั้งแรกที่ขอ), iCloud/IMAP → `ImapSession` + `ImapTransport` (`SmtpServer` + `ImapServer`) ที่ sign in ด้วย
  `Credentials` ของ account จาก keychain ตัวเดียวกับ `Keys` (`Providers::reaching(keychain, microsoft, http)`, จาก
  `Outside::own`), Gmail ด้วย app password → `GmailImapSession` + `GmailImapTransport` ด้วย `Credentials` แบบเดียวกัน, Gmail → `GmailAccount` ต่อ account (อันเดียวกันตั้งแต่ครั้งแรกที่ขอ: session ของ worker, ของ download,
  transport และ watch ใช้ `AccessTokens` ชุดเดียว ที่แลกด้วย `GoogleGrant` ใน keychain — token พร้อม client ของ account นั้นเอง
  ([client ที่ Google](../accounts/google-clients.md)) — และนาฬิกา `format::now`), Outlook → `GraphAccount` ต่อ account แบบเดียวกันด้วย `RefreshToken`
  เมื่อ copy นี้เป็น client ของ Microsoft (ไม่เป็น → `None`);
  `Outside::memory` (demo, scene, test) ไปถึงแค่ demo
  (`Providers::default()`); `Servers::revoker(account)` = วิธีขอ service เลิกให้สิทธิ์ Ore (`Revoker`: รับ secret ของ
  account แล้วเรียก service) เฉพาะ account ที่ `Provider::revocation()` เป็น `OnRequest` (Gmail: `google::revoke`), อย่างอื่น `None`; ทุก poll `Syncs` ตาม account ใน store (account ใหม่ได้
  `Syncing` + worker ของมันเอง บน `rune::task::serve`, account ที่ถูกลบปล่อย channel → worker จบหลัง job ที่ทำอยู่) แล้วรับ `Done`
  เข้า `finished` ส่ง job ถัดไป และ `wake` ตามนาฬิกา; ปลุกหน้าต่างครั้งเดียวที่ `next_wake` ที่เร็วสุด
  - Get Mail (⌘R หรือ ⇧⌘N, เมนู Mailbox, ปุ่ม ⟳ บน toolbar ถัด New Message) → `Refresh` ทุก account; ปุ่มดับเมื่อไม่มี server ให้ถาม
    (`can_get_mail`) และ glyph เป็น loader ระหว่าง full pass ของ account ไหนก็ได้ (`is_checking_mail`) ที่นานถึง 1 s
    (`widgets::working_button`)
  - ทางไป server อาจเปิดอีกครั้ง (`app/sync/reconnecting`): เครื่องตื่นจาก sleep (`on_power`), network กลับมาหรือเปลี่ยน
    (`on_network_change` ขณะ online) → connection จากก่อนนั้นอาจตายแล้วโดยไม่มีอะไรบอก: `Servers::let_go` ทิ้งที่เก็บไว้ใช้ซ้ำ (HTTP ของ API และ IMAP ของทุก session: `Way::reopened`),
    ทุก watch ถูกปล่อย (`Watchers::let_go`) แล้ว `Reconnect` ทุก account และปฏิทิน
  - สิ่งที่ server ปฏิเสธ → notice ต่อ account (`sync/refused.rs`, `refused::told`): call ("… refused your change to a message, so it’s
    undone. …") และ draft ("… refused to keep your draft “…”, so it waits in the Outbox. …"); ที่เลิกเพราะไม่เคยได้คำตอบที่อ่านออกบอกแยกกัน
    ("Ore couldn’t tell whether … took your change …"): server อาจทำไปแล้ว ไม่ได้ปฏิเสธ; หยุดพักเงียบ ๆ (สถานะของ account บอกเอง)
  - สิ่งที่เก็บให้ตรงต่อ account (`app/sync/lines`) — เมลเป็น `Kind` หนึ่ง ปฏิทินเป็นอีกอัน แต่ละอันมี `Lines` ของมันเอง: `Syncing` (`ore_sync::Kept`) บน UI thread กับ worker
    ที่ถือ session. ที่ต่างกันใน app มีแค่ session มาจากไหน, ชื่อ worker และคำที่บอกผู้ใช้. account ที่ไปไม่ถึง server ไม่มี line
  - worker ที่หยุดเอง (panic = bug ของ Ore) ปลุกหน้าต่างตอนจบ (`Waking` drop หลัง channel) → บอกผู้ใช้; line ของมันไม่มี worker จน Get Mail หรือ sign in ใหม่ให้
    ตัวใหม่. `Syncing` เดิมไปต่อ (`Kept::lost_worker`): สิ่งที่ถามไปแล้วไม่มีคำตอบกลับไปรอ (`store.lose_answers`), สิ่งที่ผู้ใช้รอจบ, เมลที่เข้ามาแล้วยังไม่ได้บอกถูกบอกทีหลัง และ
    ตัวใหม่อ่านก่อน ส่ง request ทีหลัง: การเปลี่ยนที่ทำ worker หยุดทุกครั้งจึงไม่กันเมลใหม่
  - สิ่งที่ต้องบอกผู้ใช้เรื่อง worker จดไว้ใน `Lines` แล้วปลุกหน้าต่าง; `poll` เป็นที่เดียวที่บอก
  - หน้าต่างวาดใหม่ต่อเมื่อสิ่งที่มัน*แสดง*เปลี่ยน (`app/sync/shown`: ตัวเมล, สถานะของแต่ละ account, เมลเก่าของ scope ที่เปิด) เทียบก่อนกับหลังของแต่ละ poll ไม่ใช่เมื่อ server ตอบ:
    คำตอบเกือบทั้งหมดคือ mailbox หนึ่งที่ไม่มีอะไรใหม่ pass ที่ไม่เจออะไรจึงวาดสองครั้ง (เริ่ม, จบ) ไม่ใช่ครั้งละ mailbox. สิ่งใหม่ที่หน้าต่างแสดงจาก sync ต้องอยู่ใน `Shown` ด้วย ไม่งั้นมันค้างจนมีอย่างอื่นเปลี่ยน.
    งานที่ตามคำตอบ (composer ที่รอ Drafts ของ account, สำเนาที่ขยับ) ดู `answered` เพราะสิ่งที่ server ถือไม่ขยับ `revision`
  - `is_settled` รอจนไม่มี account ไหนอยู่ระหว่าง pass หรือมีเมลกำลังดาวน์โหลด
  - เมลเก่า (`app/sync/older`) — รวมของทุก account ที่ Ore sync อยู่ซึ่ง server ยังมีเมลเก่าของ scope ที่เปิด: กำลังมาตราบที่มีสัก account อ่านอยู่หรือยังไม่ได้ขอ
    (server อื่นยังให้ได้ต่อแม้ที่หนึ่งล้ม), ล้มเมื่อเหลือแต่ที่ล้ม. ขอทีละ account ตามว่าเมลของมันครบถึงวันไหน ([เมลเก่า](older-mail.md)); เปลี่ยน scope (`open_scope`) → `forget_failed_older`
  - `SidebarHost::sync_status(account)` ← `Syncs::status` (worker หยุดเป็น `Failed`; server ที่ไปไม่ถึงไม่มีสถานะ)
  - worker ทุกชนิด (`app/serving`) เริ่มด้วย `stream(name, session, wake, work)` (งานหนึ่งส่งผลกี่ชิ้นก็ได้
    แต่ละชิ้นปลุกหน้าต่าง, `Waking` ตอนจบ) ได้ `Worker` ที่หน้าต่างส่งงาน (`hand`) และรับผล (`take`) โดยรู้ว่ามันหยุดไปหรือยัง (`Stopped`), generic ตาม session ที่ถือ (server เมลหรือ service ปฏิทิน); sync และดาวน์โหลดใช้
    `serve` (ผลเดียวต่องาน) บน `stream`, ค้นบน server ส่งทีละ part
- **demo provider (`app/sync/demo`)** — demo account แต่ละ account (`Provider::Demo`) ได้ `DemoServer` ของมันเองตั้งแต่ session
  แรก (sync และดาวน์โหลดใช้ server เดียวกัน); เมลตัวอย่างเป็นข้อมูลล้วน (`Sample`: ใคร, ถึงใคร, หัวเรื่อง, text/HTML, ไฟล์,
  เวลาจาก `fixture::DAY0`, flag, ตอบฉบับไหน) สร้างเป็น RFC 5322 ด้วย `builder::build` แล้ว list จาก source เดียวกัน
  (`ParsedMessage::listed`) header กับเมลทั้งฉบับจึงตรงกันโดยโครงสร้าง; ถึง/จากเจ้าของ account, ตอบต่อ conversation
  (In-Reply-To + References); Inbox, Drafts, Sent, Archive, Junk, Trash, Projects/Ore. อ่านครั้งแรกได้ 12 ฉบับใหม่สุด
  (`window(FIRST_READ)`, แบบหน้าแรกของ server จริง) ที่เหลือมาเมื่อเลื่อนไปถึง. server ลืมทุกอย่างเมื่อ Ore ปิด
  - ปฏิทิน (`demo::calendar`) — `DemoCalendar` ที่มีปฏิทินของเจ้าของ (primary, owner, เตือน 10 นาที, Meet), Team (writer) และ
    Holidays in Thailand (reader, Asia/Bangkok) ในสีของ Google; event (`calendar/events`) วางตามวันของสัปดาห์รอบวันที่ Ore เปิด
    ในโซนของผู้ใช้: standup วันธรรมดา (series ตั้งแต่สองสัปดาห์ก่อน, พุธนี้เลื่อนไปสาย, ศุกร์งดเพราะ offsite), design review ที่
    แขกตอบครบทุกแบบ, คำเชิญที่ตอบ ยังไม่แน่ใจ ปฏิเสธ และยังไม่ตอบ, 1:1 รายสัปดาห์, สองประชุมทับ review บนสองปฏิทิน, focus time,
    out of office สัปดาห์หน้า, working location ทุกวันธรรมดา, offsite ทั้งวันหลายวัน, วันเกิดรายปี, วันหยุดวันที่ตายตัวของไทยปีนี้กับ
    ปีหน้า (สงกรานต์สามวัน), ประชุมประจำของห้าสัปดาห์ และ project kickoff เมื่อสองปีก่อน (ก่อน horizon: พบได้ด้วยการค้นบน
    service เท่านั้น); คนเดียวกับเมลตัวอย่าง (Ploy, Mika, Anan), call ของ Meet ที่ service ทำ. ปฏิทินที่ account เพิ่มได้ด้วย
    ID (`with_shared`): ของ Ploy (`ploy@ore.example`: ทริปเชียงใหม่, หมอฟันวันอังคาร), ของ Mika (`mika@ore.example`: ลูกค้ามา
    ก่อนเที่ยงและ talk ตอนบ่ายวันอังคาร — วันของ design review ที่ Find a Time หลบให้) และ Lunch Club
    (`lunch.club@group.calendar.demo.example`: กินข้าวทุกวันพุธ) — ID อื่นถูกปฏิเสธด้วยคำของ `NOT_FOUND`; ปฏิทินของสองคนแรกบอก
    เวลาไม่ว่างของเขา ส่วน Anan (`example.org`) ไม่ได้แชร์
- **ดาวน์โหลด (`app/sync/downloads`)** — เมลทั้งฉบับจาก server ข้าง ๆ sync ด้วย worker และ session ของมันเอง: [ดาวน์โหลดเมลทั้งฉบับ](downloads.md)
- **watch (`app/sync/watching`)** — `Servers::watch(account)` ให้ watch ที่ยังไม่ต่อจนเริ่ม (demo → `DemoWatch`, iCloud/IMAP →
  `ImapWatch` ด้วย `Credentials` เดียวกัน, Gmail ด้วย app password → `GmailImapWatch`, Gmail → `GmailWatch` ของ
  `GmailAccount` เดียวกัน, ที่ Ore ยัง watch ไม่ได้ → `None`); `Watcher` ต่อ account ข้าง worker:
  `Off { after }` | `On(Watching)` | `Never`
  - เริ่มเมื่อ full pass ที่จบหลัง `after` ไปถึง server แล้ว (`State::synced_at() > after`) — ไม่เริ่มคู่กับ pass แรก (รหัสผิดจะได้
    ไม่ถูกปฏิเสธสองครั้ง); รันบน `rune::task::spawn` ("ore-watch"), ทุกข่าว/การจบส่งเข้า channel แล้วปลุกหน้าต่าง (`Teller`:
    channel drop ก่อน wake หน้าต่างจึงเห็นว่า watch ที่ panic หายไป)
  - ทุก poll: ข่าว → `Ask::Pushed(scope)` (เมลใหม่มาทันทีโดย full pass ถัดไปยังถึงเวลาเดิม); account หยุดพักหรือ `SignedOut`
    → หยุด watch (`Off { after: None }`: ระหว่างนั้น Ore ไม่ถาม server อะไร); watch ล้ม/panic หรือถูกปล่อยเพราะ connection อาจตายแล้ว
    (`let_go`) → `Off { after: synced_at }` เริ่มใหม่หลัง full pass *ถัดไป* (`synced_at` ที่เป็นอันอื่น ไม่ใช่ที่มากกว่า: นาฬิกาอาจถูกตั้งถอย) — server ที่ตัด watch ซ้ำ ๆ ถูกลองครั้งละ pass ไม่วน; `Unsupported` / ไม่มี watch → `Never`
  - `Watching` drop (account ถูกลบ, worker หยุด, หยุดพัก) → `WatchHandle::stop` วางสายทันที; watch ที่ถูกหยุดไม่บอกอะไรอีก (channel ปิดแล้ว);
    watch ไม่นับใน `is_settled` (มันรอเสมอ) — test ที่ต้องการข่าวรอด้วย `until(...)`, test ที่ต้องไม่มีข่าวใช้ `DemoServer::silent()`
- **ผู้ใช้มา หันไป และปิด (`app/sync/leaving`)** — `App::focus` → `attend(here)`: กลับมา → ทุก watch เป็น `Pace::CLOSE` (ถามทันที ของ IMAP ภายใน 15 s:
  สิ่งที่เพิ่งทำบนมือถือหรือหน้า Gmail เห็นที่นี่เลย) และเมลหรือปฏิทินของ account ที่หยุดพักได้ `Reconnect`; หันไป → `Pace::EASY` และ `end_hold`:
  สิ่งที่เปลี่ยนและ draft ที่เขียนไปถึง server เลย เพราะผู้ใช้อาจไปดูมันที่อื่น (draft ที่มีไฟล์ใหญ่รอจนปิด composer: [Drafts](../writing/drafts.md)).
  การเปลี่ยนในปฏิทินไม่ถูกเร่งตอนหันไป: hold ของมันกันเมลถึงแขก และหมดเองในไม่กี่วินาที
  - ปิด Ore (`App::close` → `finish_changes`, หลัง `finish_under_way`) — `end_hold` ทั้งเมลและปฏิทิน (ประชุมที่เพิ่ง
    นัดแล้วปิดเลยต้องถึงแขก ไม่ใช่รอเปิดครั้งหน้า), เริ่ม request และ upload ของทุก account แล้วรอทุก account
    พร้อมกัน (`Wake::wait_past`: worker ไหนเสร็จก่อนได้งานถัดไปก่อน server ที่เงียบจึงไม่กันของ account อื่น) ไม่เกิน `CLOSE_WAIT` (3 s) จนไม่มีอะไรค้าง
    (`has_unsent`) และไม่ได้กำลังส่งอะไรให้ server (`Syncing::is_handing_over`: upload ของ draft ที่ส่งหรือทิ้งไปแล้วทิ้งสำเนาไว้บน server ซึ่งต้องลบ;
    การอ่านเมลที่สงสัยใหม่ไม่นับ); ที่ยังไม่ถูกรับอยู่ใน database และไปเมื่อเปิดครั้งหน้า. สิ่งที่ server ปฏิเสธตอนนี้ไม่มีใครให้บอกแล้ว: คืนที่นี่และ save
    ตามปกติ, draft รอใน Outbox พร้อมเหตุผล, การแก้ event ถูกถามใหม่เมื่อเปิดครั้งหน้าแล้วบอกตอนนั้น
- **เทียบทั้ง account (`app/sync/surveys`)** — `Surveys` ต่อ account: `Asking(Worker)` | `Asked { since, after }` | `Unsaid`; เมื่อ full
  pass ของ account ไปถึง server แล้ว (พัก และ `synced_at`) ถาม `Session::survey` บน worker ของมันเอง ("ore-survey", session ใหม่, งานเดียว
  แล้วจบ) ครั้งแรกหลังเปิด Ore แล้ววันละครั้ง (`EVERY`); ถามไม่ได้ → อีก 10 นาที (`SOONEST`); Get Mail (`hurry`) ถามใหม่ถ้าถามไปเกิน 10 นาที
  แล้ว. คำตอบ (`take_surveys`, รับก่อน syncing ของแต่ละ account ขยับในรอบเดียวกัน จึงอ่านใหม่ทันที) → `store.doubt_unlike`: สถานะที่ผิดอยู่ใน database แล้ว ไม่ว่าเพราะอะไร จึงหายเองโดยไม่ต้อง sync ใหม่ทั้ง account
- **เครื่องหมายใน sidebar (`features/sidebar/src/status.rs`)** — ท้าย header ของ account (`SidebarSection::action`,
  key `status_key(account)`) เฉพาะเมื่อน่ามอง: `Updated` ไม่มีอะไร; `Checking` = `Loader` จาง ๆ ที่โผล่เมื่อ pass นานถึง 1 s
  (`enter_delay(widgets::CHECK_SHOWS_AFTER)` — pass เร็ว ๆ ทุก 5 นาทีจึงไม่กระพริบ); หยุดพักเพราะออฟไลน์ = เมฆขีดฆ่า, เพราะ server ให้รอ = นาฬิกา (จาง ๆ);
  sign in ไม่ผ่าน / ไม่มี credential = กุญแจ (กดเพื่อให้รหัสใหม่ เมื่อ account มี server), ล้ม = เครื่องหมายเตือน (สี `warning`); เหตุผลและเวลาที่ลองใหม่อยู่ใน tooltip และ label
