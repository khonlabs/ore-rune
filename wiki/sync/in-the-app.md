---
sources:
  - apps/desktop/src/app/sync.rs
  - features/sidebar/src/status.rs
---

# Sync ในหน้าต่าง (`app/sync`)

เกี่ยวข้อง: [Sync ต่อ account](account-sync.md), [Sync ปฏิทิน](../calendar/sync.md), [เมลเก่า: Load Older](older-mail.md), [ค้นบน server](server-search.md), [Conversation ที่เหลือจาก server](rest-of-conversation.md)

- **app (`app/sync`)** — `Servers::session(account)` ให้ session ที่ยังไม่ทำงานจน worker ส่ง job ให้ (`None` = Ore ยังไปถึง
  server แบบนั้นไม่ได้ → account นั้นอยู่ที่นี่อย่างเดียว: `unreached`), `Servers::transport(account)` ให้ transport ที่ยังไม่
  ต่อจนเมลแรก (`None` = ยังส่งจาก account แบบนั้นไม่ได้); `Providers` ตาม `Account::provider`: demo → `DemoServer` ใน memory
  (อันเดียวกันตั้งแต่ครั้งแรกที่ขอ), iCloud/IMAP → `ImapSession` + `ImapTransport` (`SmtpServer` + `ImapServer`) ที่ sign in ด้วย
  `Credentials` ของ account จาก keychain ตัวเดียวกับ `Keys` (`Providers::reaching(keychain, clients, http)`, จาก
  `Outside::own`), Gmail ด้วย app password → `GmailImapSession` + `GmailImapTransport` ด้วย `Credentials` แบบเดียวกัน, Gmail → `GmailAccount` ต่อ account (อันเดียวกันตั้งแต่ครั้งแรกที่ขอ: session ของ worker, ของ download,
  transport และ watch ใช้ `AccessTokens` ชุดเดียว ที่แลกด้วย `RefreshToken` ใน keychain และนาฬิกา `format::now`) เมื่อ copy นี้
  เป็น client ของ Google, Outlook → `GraphAccount` ต่อ account แบบเดียวกันเมื่อเป็น client ของ Microsoft (ไม่มี client → `None`);
  `Outside::memory` (demo, scene, test) ไปถึงแค่ demo
  (`Providers::default()`); `Servers::revoker(account)` = วิธีขอ service เลิกให้สิทธิ์ Ore (`Revoker`: รับ secret ของ
  account แล้วเรียก service) เฉพาะ account ที่ `Provider::revocation()` เป็น `OnRequest` (Gmail) และ copy นี้เป็น client ของ
  service นั้น (`ore_oauth::revoke` ที่ endpoint `revoke` ของ `Client`), อย่างอื่น `None`; ทุก poll `Syncs` ตาม account ใน store (account ใหม่ได้
  `Syncing` + worker ของมันเอง บน `rune::task::serve`, account ที่ถูกลบปล่อย channel → worker จบหลัง job ที่ทำอยู่) แล้วรับ `Done`
  เข้า `finished` ส่ง job ถัดไป และ `wake` ตามนาฬิกา; ปลุกหน้าต่างครั้งเดียวที่ `next_wake` ที่เร็วสุด
  - Get Mail (⇧⌘N, เมนู Mailbox, ปุ่ม ⟳ บน toolbar ถัด New Message) → `Refresh` ทุก account; ปุ่มดับเมื่อไม่มี server ให้ถาม
    (`can_get_mail`) และ glyph เป็น loader ระหว่าง full pass ของ account ไหนก็ได้ (`is_checking_mail`) ที่นานถึง 1 s
    (`widgets::working_button`)
  - ทางไป server อาจเปิดอีกครั้ง (`app/sync/reconnecting`): เครื่องตื่นจาก sleep (`on_power`), network กลับมาหรือเปลี่ยน
    (`on_network_change` ขณะ online) → connection จากก่อนนั้นอาจตายแล้วโดยไม่มีอะไรบอก: `Servers::let_go` ทิ้งที่เก็บไว้ใช้ซ้ำ (HTTP ของ API และ IMAP ของทุก session: `Way::reopened`),
    ทุก watch ถูกปล่อย (`Watcher::let_go`) แล้ว `Reconnect` ทุก account และปฏิทิน
  - สิ่งที่ server ปฏิเสธ → notice ต่อ account (`sync/refused.rs`, `Refused::told`): call ("… refused your change to a message, so it’s
    undone. …") และ draft ("… refused to keep your draft “…”, so it waits in the Outbox. …"); ที่เลิกเพราะไม่เคยได้คำตอบที่อ่านออกบอกแยกกัน
    ("Ore couldn’t tell whether … took your change …"): server อาจทำไปแล้ว ไม่ได้ปฏิเสธ; หยุดพักเงียบ ๆ (สถานะของ account บอกเอง)
  - worker ที่หยุดเอง (panic = bug ของ Ore) ปลุกหน้าต่างตอนจบ (`Waking` drop หลัง channel) → บอกผู้ใช้, account อยู่ใน
    `stopped` จน Get Mail เริ่ม worker ใหม่; job ที่ส่งไม่ถึง worker → `Job::failed` (call ที่ claim ไว้กลับเป็น `Later`), สิ่งที่
    ถามไปแล้วไม่มีคำตอบ → `store.lose_answers`; worker ใหม่เริ่มจาก `Syncing::restarted` (อ่านก่อน ส่ง request ทีหลัง): การเปลี่ยนที่
    ทำ worker หยุดทุกครั้งจึงไม่กันเมลใหม่
  - `is_settled` รอจนไม่มี account ไหนอยู่ระหว่าง pass หรือมีเมลกำลังดาวน์โหลด
  - เมลเก่า (`app/sync/older`) — `MessageListHost::older_mail()` รวมของทุก account ที่ Ore sync อยู่ซึ่ง server มีเมลเก่าของ
    scope ที่เปิด (`store.older_mail(scope)`): กำลังอ่านถ้ามีที่อ่านอยู่, รอ (`Waiting`) ถ้ามีที่ยังไม่ได้ขอ (server อื่นยังให้ได้ต่อ
    แม้ที่หนึ่งล้ม), ล้มถ้าที่ขอแล้วอ่านไม่ได้, `None` ถ้าไม่มี server ไหนมี; `load_older(again)` ขอทุก server ที่ยังไม่ได้อ่านอยู่
    (`again` = ผู้ใช้กด Try Again: ขอที่ล้มด้วย ผ่าน `retry_older`); เปลี่ยน scope (`open_scope`) → `forget_failed_older`
  - `SidebarHost::sync_status(account)` ← `Syncs::status` (`stopped` เป็น `Failed`; `unreached` ไม่มีสถานะ)
  - worker ทุกชนิด (`app/serving`) เริ่มด้วย `stream(name, session, wake, work)` (`Worker`: งานหนึ่งส่งผลกี่ชิ้นก็ได้
    แต่ละชิ้นปลุกหน้าต่าง, `Waking` ตอนจบ) generic ตาม session ที่ถือ (server เมลหรือ service ปฏิทิน); sync และดาวน์โหลดใช้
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
- **ดาวน์โหลด (`app/sync/downloads`)** — เมลทั้งฉบับจาก server ข้าง ๆ sync: `Downloads` ต่อ account มี worker และ session
  ของมันเอง (session ที่สองจาก `Servers`, เริ่มเมื่อเมลแรกถูกขอ) เมลที่เปิดจึงไม่ต้องรอหลัง sync ยาว ๆ; ทีละฉบับ, ที่ reader
  แสดงหรือ composer ตอบก่อน (`Wanted::Now`, ขอล่าสุดก่อน) แล้วที่ดึงล่วงหน้า (`Wanted::Ahead`, ตามลำดับ); worker อ่านด้วย
  ore-mime (`ParsedMessage::content`) นอก UI thread
  - source ของเมลตามที่ server เก็บ (`Downloads::want_source`, คิว `sources` มาก่อน body ทุกฉบับเพราะผู้ใช้รออยู่) คืนเป็น
    `Sourced` (bytes หรือเหตุผล) ไม่เก็บลง store — สำหรับ Download Message และ Forward as Attachment (`app/sources.rs`)
  - ทุกฉบับที่ขอได้ `Downloaded` กลับเสมอ (body หรือเหตุผล): เก็บไม่ได้, หายจาก server หรือจากที่นี่ระหว่างรอคิว (`GONE`),
    worker หยุด (`DOWNLOADS_STOPPED`) — reader และ composer ที่รอจึงไม่ค้าง
  - เก็บ: `set_body` + `read_files` + `set_file` ทุกไฟล์ — **เมลที่อ่านทั้งฉบับคือความจริงของไฟล์** ไม่ใช่ header: โครงที่ server
    บอกไม่รู้ว่าหน้าเมลแสดงรูปไหน (logo ที่หน้าแสดงจะค้างเป็นไฟล์ รูปที่หน้าไม่แสดงจะหายไป) และ part ที่ติดป้ายผิดเป็นอะไรแน่.
    draft ที่ผู้ใช้เขียนต่อที่นี่ระหว่างดาวน์โหลดไม่ถูกทับ
  - `Attachments` จึงบอกว่ารู้จากไหน: `Unlisted { files }` (Graph ไม่อธิบาย MIME tree รู้แค่ว่ามีไฟล์ไหม แถวยังแสดงคลิปได้) →
    `Listed` (โครงจาก server) → `Read` (เมลเอง). สิ่งที่ server บอกทีหลังแทนได้เฉพาะที่รู้น้อยกว่า (`Attachments::told`) และ
    ไฟล์ไม่นับในตัวตนของเมล (`says_the_same`): เป็นสิ่งที่ Ore **ตีความ** จากที่ server บอก ถ้านับ Ore รุ่นที่ตีความดีขึ้นจะเห็นเมลเดิม
    เป็นเมลอื่น แล้วเปลี่ยน id และทิ้ง body ทั้งกล่อง
  - เปิดเมลที่มี body ที่นี่แล้วแต่ยังไม่ `Read` (`MailStore::may_read_more`: Ore รุ่นก่อนอ่านไว้) → แสดงของเดิมทันทีแล้วดาวน์โหลดใหม่ข้าง ๆ
    ครั้งเดียว (`App::body_here`); ได้มาแล้วหน้าเมลเปลี่ยนเฉพาะเมื่ออ่านได้ต่างจากเดิม, ไม่ได้ก็แสดงของเดิมต่อโดยไม่บ่น. จะให้เมลเก่าทั้งหมด
    ถูกอ่านใหม่อีกเมื่อ ore-mime อ่านดีขึ้น ให้ schema step ใหม่ตั้ง `message.files_read` เป็น 0
  - ดึงล่วงหน้าข้ามเมลที่มีไฟล์แต่ไม่รู้ขนาด (`Unlisted { files: true }`) เหมือนเมลที่ไฟล์ใหญ่
  - ไม่ลองเลยระหว่างที่ account รอผู้ใช้ sign in ใหม่ (`State::waits_for_sign_in`: `SignedOut`, หยุดพักเพราะ `SignInRefused`)
    — ทุก sign-in ที่ server ปฏิเสธพาเข้าใกล้การล็อก account; account ที่ worker หยุด → `Failed(STOPPED)`;
    account ที่ Ore ไปไม่ถึง / เมลที่อยู่ที่นี่อย่างเดียว → `Unavailable`
  - ดึงล่วงหน้า: เมลใหม่ที่ `Syncing` ให้มาแต่ละชุด (`Turn::inserted`, เวลาเดียวกับที่บอก: [เมลใหม่](new-mail.md)) ผ่าน
    `worth_fetching`: ไม่เกิน 15 ฉบับ, ใน Inbox ก่อน ใหม่สุดก่อน แล้วที่เหลือ, ไม่เอาที่ทิ้งแล้ว (Trash/Junk) หรือไฟล์รวมเกิน 2 MB;
    pass ที่จบสั้นไม่ดึง (server ก็คงไม่ให้) เมลใหม่ของมันรอ pass ถัดไปที่ไปถึง server (ที่มาถึงยังถูกบอกทันที)
  - connection หลุดระหว่างดาวน์โหลด — error ที่หยุดทุกอย่าง (`stops_all`) ถูกลองใหม่เองเมื่อ sync ไปถึง server ของ account หลังจากนั้น
    (`State::synced_at` ใหม่กว่าตอนล้ม) จึงไม่เกินครั้งละ full pass: ที่ดึงล่วงหน้าหยุดทั้งคิวแล้วต่อจากฉบับเดิม (`Downloads::cut_off`),
    ที่ reader แสดงอยู่ถูกขอใหม่โดยไม่ต้องกด Try Again (`Bodies::forget_failed`). ที่ server ปฏิเสธเฉพาะฉบับนั้นไม่ลองเอง. ทุกที่ที่เทียบสองเวลานี้ผ่าน
    `reached_since`: เวลาที่มาทีหลังตอนนี้คือจากก่อนนาฬิกาถูกตั้งถอย จึงไม่รอมันและไม่ถามวน
  - ข้าง ๆ ฉบับที่เปิด (`sync/nearby`): ทุกครั้งที่ฉบับที่ reader เปิดเปลี่ยน (`Nearby::moved`) ถาม disk (`Job::WithoutBodies`)
    ว่าแถวข้าง ๆ ข้างละไม่เกิน 2 แถว (ใกล้ก่อน ถัดลงก่อนถัดขึ้น: +1, −1, +2, −2 ตามแถวที่ list แสดงอยู่ รวมผลค้น) ฉบับไหนยังไม่มี
    body แล้วดึงล่วงหน้า (`Wanted::Ahead`) เฉพาะที่ไฟล์ไม่ใหญ่ (`fetches_ahead`: เกณฑ์เดียวกับเมลใหม่) — เดินไปฉบับถัดไปจึงเปิดทันที
    และเปิดได้แม้ offline; ใน Trash/Junk ก็ดึง (คนกำลังอ่านอยู่ตรงนั้น); disk ตอบไม่ได้ก็เงียบ เพราะ reader ยังดาวน์โหลดเองเมื่อแสดง
  - worker ที่หยุดเอง → เมลที่ reader รออยู่ขึ้น Failed ("Ore stopped downloading …"), ขอครั้งหน้าเริ่ม worker ใหม่
- **watch (`app/sync/watching`)** — `Servers::watch(account)` ให้ watch ที่ยังไม่ต่อจนเริ่ม (demo → `DemoWatch`, iCloud/IMAP →
  `ImapWatch` ด้วย `Credentials` เดียวกัน, Gmail ด้วย app password → `GmailImapWatch`, Gmail → `GmailWatch` ของ
  `GmailAccount` เดียวกัน, ที่ Ore ยัง watch ไม่ได้ → `None`); `Watcher` ต่อ account ข้าง worker:
  `Off { after }` | `On(Watching)` | `Never`
  - เริ่มเมื่อ full pass ที่จบหลัง `after` ไปถึง server แล้ว (`State::synced_at() > after`) — ไม่เริ่มคู่กับ pass แรก (รหัสผิดจะได้
    ไม่ถูกปฏิเสธสองครั้ง); รันบน `rune::task::spawn` ("ore-watch"), ทุกข่าว/การจบส่งเข้า channel แล้วปลุกหน้าต่าง (`Teller`:
    channel drop ก่อน wake หน้าต่างจึงเห็นว่า watch ที่ panic หายไป)
  - ทุก poll: ข่าว → `Event::Pushed(scope)` (เมลใหม่มาทันทีโดย full pass ถัดไปยังถึงเวลาเดิม); account หยุดพักหรือ `SignedOut`
    → หยุด watch (`Off { after: None }`: ระหว่างนั้น Ore ไม่ถาม server อะไร); watch ล้ม/panic หรือถูกปล่อยเพราะ connection อาจตายแล้ว
    (`let_go`) → `Off { after: synced_at }` เริ่มใหม่หลัง full pass *ถัดไป* (`synced_at` ที่เป็นอันอื่น ไม่ใช่ที่มากกว่า: นาฬิกาอาจถูกตั้งถอย) — server ที่ตัด watch ซ้ำ ๆ ถูกลองครั้งละ pass ไม่วน; `Unsupported` / ไม่มี watch → `Never`
  - `Watching` drop (account ถูกลบ, worker หยุด, หยุดพัก) → `WatchHandle::stop` วางสายทันที; watch ที่ถูกหยุดไม่บอกอะไรอีก (channel ปิดแล้ว);
    watch ไม่นับใน `is_settled` (มันรอเสมอ) — test ที่ต้องการข่าวรอด้วย `until(...)`, test ที่ต้องไม่มีข่าวใช้ `DemoServer::silent()`
- **ผู้ใช้มา หันไป และปิด (`app/sync/leaving`)** — `App::focus` → `attend(here)`: กลับมา → ทุก watch เป็น `Pace::CLOSE` (ถามทันที:
  สิ่งที่เพิ่งทำบนมือถือหรือหน้า Gmail เห็นที่นี่เลย) และ account ที่หยุดพักได้ `Reconnect`; หันไป → `Pace::EASY` และ `end_hold`:
  สิ่งที่เปลี่ยนและ draft ที่เขียนไปถึง server เลย เพราะผู้ใช้อาจไปดูมันที่อื่น
  - ปิด Ore (`App::close` → `finish_changes`, หลัง `finish_sending`) — `end_hold`, เริ่ม request และ upload ของทุก account แล้วรอทุก account
    พร้อมกัน (`Wake::wait_past`: worker ไหนเสร็จก่อนได้งานถัดไปก่อน server ที่เงียบจึงไม่กันของ account อื่น) ไม่เกิน `CLOSE_WAIT` (3 s) จนไม่มีอะไรค้าง
    (`has_unsent`) และไม่ได้กำลังส่งอะไรให้ server (`Syncing::is_handing_over`: upload ของ draft ที่ส่งหรือทิ้งไปแล้วทิ้งสำเนาไว้บน server ซึ่งต้องลบ;
    การอ่านเมลที่สงสัยใหม่ไม่นับ); ที่ยังไม่ถูกรับอยู่ใน database และไปเมื่อเปิดครั้งหน้า. สิ่งที่ server ปฏิเสธตอนนี้ไม่มีใครให้บอกแล้ว: คืนที่นี่และ save
    ตามปกติ, draft รอใน Outbox พร้อมเหตุผล
- **เทียบทั้ง account (`app/sync/surveys`)** — `Surveys` ต่อ account: `Asking(Receiver)` | `Asked { since, after }` | `Unsaid`; เมื่อ full
  pass ของ account ไปถึง server แล้ว (พัก และ `synced_at`) ถาม `Session::survey` บน worker ของมันเอง ("ore-survey", session ใหม่, งานเดียว
  แล้วจบ) ครั้งแรกหลังเปิด Ore แล้ววันละครั้ง (`EVERY`); ถามไม่ได้ → อีก 10 นาที (`SOONEST`); Get Mail (`hurry`) ถามใหม่ถ้าถามไปเกิน 10 นาที
  แล้ว. คำตอบ (`take_surveys`, รับก่อน syncing ของแต่ละ account ขยับในรอบเดียวกัน จึงอ่านใหม่ทันที) → `store.doubt_unlike`: สถานะที่ผิดอยู่ใน database แล้ว ไม่ว่าเพราะอะไร จึงหายเองโดยไม่ต้อง sync ใหม่ทั้ง account
- **เครื่องหมายใน sidebar (`features/sidebar/src/status.rs`)** — ท้าย header ของ account (`SidebarSection::action`,
  key `status_key(account)`) เฉพาะเมื่อน่ามอง: `Updated` ไม่มีอะไร; `Checking` = `Loader` จาง ๆ ที่โผล่เมื่อ pass นานถึง 1 s
  (`enter_delay(widgets::CHECK_SHOWS_AFTER)` — pass เร็ว ๆ ทุก 5 นาทีจึงไม่กระพริบ); หยุดพักเพราะออฟไลน์ = เมฆขีดฆ่า, เพราะ server ให้รอ = นาฬิกา (จาง ๆ);
  sign in ไม่ผ่าน / ไม่มี credential = กุญแจ (กดเพื่อให้รหัสใหม่ เมื่อ account มี server), ล้ม = เครื่องหมายเตือน (สี `warning`); เหตุผลและเวลาที่ลองใหม่อยู่ใน tooltip และ label
