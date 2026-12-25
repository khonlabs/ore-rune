---
sources:
  - crates/ore-core/src/outbox.rs
  - crates/ore-core/src/store/outbox.rs
  - crates/ore-core/src/store/leftovers.rs
  - crates/ore-core/src/store/standing_in.rs
  - crates/ore-core/src/store/renaming.rs
  - crates/ore-sync/src/errand.rs
  - crates/ore-sync/src/transport.rs
  - apps/desktop/src/app/outbox.rs
---

# ส่งเมล (`ore_core::outbox`, `store/outbox.rs`, `app/outbox`)

เกี่ยวข้อง: [เขียนเมล: เนื้อหาและ draft](drafts.md), [ไฟล์ในข้อความ](files.md), [ตั้งเวลาส่ง](scheduling.md),
[Outbox](outbox.md) (สิ่งที่ผู้ใช้เห็นและทำได้), [ส่งผ่าน Outlook](../sync/outlook-sending.md)

เมลที่ส่งออกจาก Drafts ไปรอใน outbox ของ store แต่ละฉบับมี `Phase` และเปลี่ยนได้ทาง `outbox::step(&mut Phase, Event) -> Effect`
ทางเดียว; store เก็บสิ่งที่ step ทิ้งไว้ app ทำ effect. ที่ถามผู้ใช้ก่อนส่ง (ใหญ่เกิน, ว่าง, ลืมแนบ) composer ถามจบก่อนเมลมาถึงที่นี่ ทั้ง Send และ
Schedule Send ([ถามก่อนส่ง](drafts.md)): ไฟล์ที่ใหญ่เกินจึงบอกได้ตอนที่ผู้ใช้ยังอยู่ ไม่ใช่วันจันทร์แปดโมงที่ตั้งเวลาไว้

- **`Phase`** — server มีสองแบบ (`Provider::sends_drafts`). แบบที่รับเมลทั้งฉบับ (SMTP, Gmail, demo):
  `Held` → `Sending` → ไปแล้ว. แบบที่ส่ง draft ที่มันเก็บไว้ (Outlook) ผ่านทุก phase; แบบแรกผ่าน `Preparing` ไปใน step เดียวกัน เพราะไม่มีอะไรต้องเตรียม
  - `Held { until }` รอให้ undo, `Scheduled { at }` รอเวลาที่ผู้ใช้เลือก
  - `Preparing { left }` กำลังประกอบเป็น draft บน server. ยังไม่ไปแน่นอน ไม่ว่าจบอย่างไร จึงไปต่อเองเสมอ รวมถึงเมื่อ Ore ถูกปิดกลางทาง
  - `Sending { draft }` สั่งให้ server ส่ง draft ชื่อนี้ (ไม่มีชื่อ = ส่งทั้งฉบับไปแล้ว). **ชื่ออยู่บน disk ก่อนสั่งส่งเสมอ**: เป็นสิ่งเดียวที่ใช้ถามทีหลังได้ว่าเมลไปหรือยัง
  - `Settling { draft, error, looks, stage }` คำตอบของการสั่งส่งไม่มา: Ore ถาม server ตามชื่อเอง ที่ 5 s, 20 s, 65 s, 3, 10, 30 นาที แล้วทุกชั่วโมง. นับเป็น
    จำนวนครั้ง (`looks`) ไม่ใช่เวลา เปิด Ore ใหม่จึงไม่ต้องมีนาฬิกา. พบว่าไปแล้ว → ไปแล้ว; ยังเป็น draft ครั้งที่ 3 → ส่งด้วย **ชื่อเดิม** อีกครั้ง; ไม่พบที่ไหน 5 ครั้ง →
    ผู้ใช้; server ว่ากำลังส่งอยู่ครบวัน → ผู้ใช้; ถาม server ไม่ได้ → ไม่นับ รอจนถามได้ แต่ไม่เกินราวหนึ่งวัน
    (`LOOKS_UNANSWERED`: account ที่ sign out ค้างไว้จะล็อกข้อความของผู้ใช้ไว้ไม่ได้) → ผู้ใช้
  - `Retrying { at, error, left }` ลองใหม่เอง, `Unsent { error, left }` รอผู้ใช้
  - `maybe_sent` ติดแล้วติดเลย จนมีใครบอกได้: ฉบับที่อาจถึงไปแล้ว ส่งอีกครั้งแล้วต่อไม่ติดหรือถูกปฏิเสธ ก็ยังอาจถึงไปแล้วจากครั้งก่อน
  - `Left` คือสิ่งที่อาจค้างใน Drafts ของ server: `Nothing`, `Unnamed` (อาจสร้างแล้วแต่ชื่อไม่มา: หาด้วย Message-ID), `Spoiled(ชื่อ)` (ไม่ครบ หรือ
    server ไม่ยอมส่ง: ต้องลบก่อนทำใหม่), `Ready(ชื่อ)` (ครบแล้ว ส่งด้วยชื่อนี้ได้เลย). ฉบับหนึ่งมี draft บน server ได้ไม่เกินหนึ่ง
- **`Leftover`** — ฉบับที่ออกจาก outbox ทางอื่นนอกจากถูกส่ง (Edit, Discard, หรือพบว่าไปแล้วระหว่างที่กำลังทำ draft ใหม่) อาจทิ้ง draft ไว้บน server ให้ผู้ใช้
  เห็นในมือถือเหมือนพร้อมส่ง. เก็บแค่ชื่อกับ Message-ID (ไม่เก็บเนื้อหา) ในตารางของมันเอง แล้วลบผ่าน `Stage` เหมือน request อื่น แม้ปิด Ore ไปก่อน; server ไม่ยอม
  ลบครบ 5 ครั้ง → เลิก มันเป็น draft ธรรมดาที่ผู้ใช้ลบเองได้
- **`SentCopy { id, draft, stamp, filed_as, stage }`** — ไปแล้วจาก account ที่ server ไม่เก็บสำเนา (`!keeps_sent()`) และ Sent ของมันมีชื่อบน
  server: สำเนาต้อง file ใน Sent ของ server ด้วย. `stage` คือ `request::Stage` (`Due { at, tries }` → `Asked { since, tries }`)
  ผ่าน `request::step` เหมือน request: `Tick` → ขอ, `Later` → รอ `wait_after(tries)`; ไม่แสดงใน Outbox (เมลไปแล้วสำหรับผู้ใช้)
  - `Failure` บอกว่าลองใหม่ได้ไหม: `Later` (ไม่มีเน็ต, server ยุ่งหรือล่ม, ผู้รับที่ server ขอให้รอ) → `Retrying` 15 s แล้วเท่าตัวทุกครั้ง ไม่เกินชั่วโมง;
    หรือทันทีที่ sync ของ account กลับมาอ่าน server ได้จนจบ (`Hurry`, ดู `Reach` ใน [รอบของ sync](../sync/passes.md));
    `Refused` (ผู้รับที่ server ไม่รับ, เมลใหญ่เกิน) → `Unsent` ไม่ลองเองจนกว่าผู้ใช้สั่ง; `Uncertain` (คำตอบของ server ไม่มา) → ขณะประกอบ: `Retrying`,
    ส่งด้วยชื่อ: `Settling`, ส่งทั้งฉบับ: `Unsent { maybe_sent: true }` เพราะไม่มีใครตอบได้
  - event ที่ไม่มีความหมายใน phase นั้นเป็น `Effect::None`. `Found` (server list สำเนาของมันแล้ว) จบได้จากทุก phase ที่ลองไปแล้ว ไม่ว่า try ไหนเคยได้คำตอบอะไร;
    `Arrived` (ผู้ใช้บอกว่าถึงแล้ว) เฉพาะ `maybe_sent`; `Closing` ส่งฉบับที่ Held เลย เพราะไม่มีใคร undo ได้แล้ว; `Withdraw` ไม่ได้ขณะ `Settling`: ยังไม่มีใครรู้ว่าเมล
    ที่จะแก้หรือทิ้งไปแล้วหรือยัง
  - `Phase::reopened` — เปิด Ore ใหม่: `Preparing` → ลองใหม่ทันที (`Left::Unnamed`: ลบของที่อาจค้างก่อน), `Sending` มีชื่อ → `Settling` ถามทันที,
    `Sending` ไม่มีชื่อ → `Unsent { maybe_sent: true }` รอผู้ใช้ ไม่ส่งซ้ำเอง
- **store** — `queue(draft, stamp, hold_until)` ตรวจว่าส่งได้ (`Draft::outgoing`) แล้วเอาออกจาก Drafts; `send_due(now)` เริ่มทุกฉบับ
  ที่ถึงเวลา เก่าก่อน; `send_held()` (ตอนปิด) เริ่มทุกฉบับที่ยัง Held; `prepared` / `delivered` / `not_delivered` / `not_settled` / `take_back` / `send_now` / `withdraw`
  เป็น step ละหนึ่ง event; `outbox_due()` บอกเวลาที่ต้องปลุกครั้งถัดไป (รวมสำเนาที่ต้อง file และ draft ที่ต้องลบ); `Stamp { date, unique }` ทำ Date และ Message-ID ครั้งเดียว
  ตอนส่ง ทุก try จึงเป็น bytes เดิม และสำเนาที่ file คือเมลที่ไปจริง
  - `delivered` ทำเครื่องหมาย Answered ให้เมลที่ฉบับนี้ตอบ (`mark_answered`: ตอนไปถึง server ไม่ใช่ตอนกด Send, forward ไม่นับ)
    ไปถึง server ของเมลนั้นแบบ flag อื่น เมื่อ server เก็บได้ (IMAP `\Answered`)
  - `is_outgoing` (จาก `apply_changes`) — draft บน server ที่เป็นเมลซึ่งกำลังจะไป (ชื่อตรงกับของฉบับใน outbox, `Leftover` หรือตัวแทนใน Sent หรือ Message-ID ตรง)
    ไม่ถูก list ใน Drafts ที่นี่ และไม่ถูกนับเป็น draft ที่เขียนจากที่อื่น
  - `found_in_sent` (จาก `apply_changes`) — เมลที่ไม่ใช่ draft แล้วแต่มีชื่อของ draft ที่ฉบับใน outbox ถูกส่งด้วย (อยู่ folder ไหนก็ได้) หรือที่ server list ใน Sent ด้วย Message-ID ที่ฉบับใน outbox ถูกส่งไป (`Queued::message_id`;
    ผู้สร้างเมลใช้ตัวเดียวกัน: `Stamp::message_id`) คือสำเนาของฉบับนั้น → `Found`: ออกจาก outbox เหมือน server ตอบ, ทำเครื่องหมาย Answered,
    ไม่ file ตัวแทนและไม่ file สำเนา. ฉบับที่ "อาจถึงแล้ว" จึงคลายเองเมื่อ sync ถัดไปเห็นสำเนา ไม่ชวนให้ส่งซ้ำ. เทียบ Message-ID ที่มันมีอยู่กับที่มันถูก
    ส่งมา (`Header::message_ids`: Gmail เปลี่ยน Message-ID แล้วเก็บของเดิมไว้ใน `X-Google-Original-Message-ID`) ไม่เดาจากหัวเรื่อง และไม่นับฉบับใน
    Inbox. try ที่ยังเดินทางอยู่ตอนนั้นหยุดไม่ได้ แต่คำตอบของมันไม่พบฉบับใน outbox แล้ว จึงไม่เปลี่ยนอะไร
  - `arrived(id)` — ฉบับที่ผู้ใช้บอกว่าถึงแล้วจบเหมือน `delivered` ทุกอย่าง (อยู่ใน Sent ลงเวลาตาม `Stamp`, สำเนาไป server) ด้วย
    Message-ID ที่มันถือไปจริง (`Queued::message_id`)
  - ตัวแทน (stand-in, `store/standing_in.rs`): `delivered(id, &Receipt, at)` file สำเนาใน Sent ทันทีให้เห็น (ข้อความเต็มตามที่ไป
    รวม quote: `Draft::plain`) จนสำเนาของ server มาแทน —
    เมลหนึ่งฉบับอยู่ที่นี่ครั้งเดียวเสมอ. `Receipt { message_id, kept_as }` คือสิ่งที่ server ตอบตอนรับเมล: `kept_as` ชื่อที่ server
    เก็บสำเนาไว้ ตัวแทนถือเป็น `ServerCopy` ตั้งแต่แรก (อยู่บน disk ด้วย) สำเนาที่ sync มาชื่อเดียวกันจึงเข้าแทน. **Message-ID ใช้แทน
    ชื่อไม่ได้เมื่อ server บอกชื่อ**: Gmail API ส่งเมลด้วย Message-ID ของตัวเอง (`CA…@mail.gmail.com`) แทนของ Ore. ไม่บอกชื่อ (SMTP, demo) → รู้จักกันด้วย Message-ID ที่ส่งไป (`Header::message_ids`)
    - sync เอาสำเนามาก่อนคำตอบของการส่งถูกรับเข้า → ไม่ file ตัวแทน: Message-ID บอกได้ → ออกจาก outbox ไปแล้ว (`found_in_sent`), บอกไม่ได้ →
      รู้จักด้วยชื่อในคำตอบ (`kept_copy`)
    - server ที่ส่ง draft ตอบว่ารับแล้วก่อนส่งจริง ชื่อนั้นจึงยังเป็น draft หรือหาไม่พบอยู่พักหนึ่ง: ตัวแทน **ไม่ให้ที่กับ draft** (`is_unsent`), ไม่ย้ายกลับ Drafts
      (`is_yet_to_be_filed`) และ server บอกว่าไม่มี → ถามใหม่หลัง 10 นาที (`SHOWN_WITHIN`, ผ่าน [ข้อสงสัย](../sync/in-doubt.md)) แล้วจึงเชื่อ. สำเนาที่มาด้วยชื่ออื่นแต่ Message-ID เดิม
      ก็เข้าแทน (`stand_in_for`)
    - ตัวแทนไม่มีชื่อที่ค้างจากการเปิดครั้งก่อน ของ account ที่ server เก็บสำเนาเอง (`stand_ins_left`, หาตอน `restore`) ออกเมื่อ scope ของมัน
      ถูกอ่านถึงปัจจุบัน (`relieve_stand_ins`: มี cursor และ `On { more: false }`) เพราะสำเนาของ server อยู่ที่นี่แล้ว — เก็บกวาดฉบับซ้ำที่ Ore
      รุ่นก่อนทิ้งไว้ และกรณี server เปลี่ยน Message-ID โดยไม่บอกชื่อ; account ที่ server ไม่เก็บสำเนาไม่เกี่ยว (ฉบับที่นี่อาจเป็นฉบับเดียว)
    - สำเนาที่มาแทนมี Message-ID อื่น → draft ทุกฉบับและฉบับใน outbox ที่อ้างถึงชื่อเดิม (ตอบเมลที่เพิ่งส่งไปเอง) อ้างชื่อใหม่แทน
      (`store/renaming.rs`: `known_before_as` จาก `inherit`) ไม่งั้นคำตอบอ้างเมลที่ไม่มีใครเคยเห็น และหลุดจาก conversation ของทุกคนที่ได้รับ;
      draft ย้ายเข้า conversation ของสำเนา. composer ที่เปิดค้างถือ draft เดิม จึงแปลงชื่อเมื่อมัน save หรือส่ง (`named_anew`; จำไว้เท่าที่ Ore เปิดอยู่).
      ฉบับที่ออกไปก่อนสำเนามาถึงแก้ไม่ได้แล้ว
  - สำเนา: `delivered` เก็บ `SentCopy` ให้ file อีก `COPY_WAIT` (10 s): บาง server file สำเนาของ SMTP ใน Sent เองหลังรับเมลครู่หนึ่ง
    ([Zoho](https://www.zoho.com/mail/help/zoho-smtp.html), Exchange) ถ้า Ore หาแล้ว file ทันที Sent จะมีสองฉบับ. sync ที่เห็นสำเนานั้นก่อนก็จบเลย. ที่ยังไม่เคยลอง
    `Hurry` ไม่เร่ง; ปิด Ore ไม่รอ (อุปกรณ์อื่นต้องเห็นเมลที่ส่งไปแล้ว ไม่ใช่เมื่อเปิด Ore ครั้งหน้า). `file_due(now)` เริ่มทุกสำเนาที่ถึงเวลา; `copy_filed` จบ; `copy_not_filed(id,
    error, now)` — `stops_all` (ไม่มีเน็ต, server ยุ่ง, sign in) → รอแล้วลองใหม่ไม่จำกัด; ปฏิเสธ (เช่นใหญ่กว่าที่ server รับ) → ลองใหม่จนครบ `FILING_TRIES` (5) เพราะ
    NO ของ IMAP มักเป็นเรื่องชั่วคราวที่ server ไม่บอก code แล้วจึงทิ้งและคืนสำเนาให้บอกผู้ใช้ (ฉบับที่ file ไว้ที่นี่อยู่ที่นี่อย่างเดียว); เปิด Ore ใหม่ สำเนาที่กำลัง file ตอนปิดลองใหม่ทันที (`Stage::reopened`: หา Message-ID ก่อนอยู่แล้ว);
    ลบ account เอาสำเนาไปด้วย และ `pending_work.changes` นับมัน; ผู้ใช้ลบฉบับใน Sent ที่นี่ถาวรก่อน (`SentCopy::filed_as`) →
    ไม่ file แล้ว (`leave_unfiled`) ไม่งั้นมันกลับมาจาก server
- **app** — `App::send` (จาก composer หลัง save draft ล่าสุด): `queue` ด้วย hold `choices.undo_send` (เลือกใน Settings: ปิด, 5–30 s) → notice
  "Sending…" + Undo และ ⌘Z (`Change::Send` ใน `History`) → `unsend` เอาคืนแล้วเปิด composer [ตามที่มันเป็น](leaving.md) (`composer::go_on`)
  - ทุก poll สองจังหวะ: `take_reports` ก่อน sync, `start_due` หลัง `poll_sync` (sync อาจเพิ่งถึง server และเร่งเมลที่รออยู่: ออกใน poll
    เดียวกัน). `Errand` (`ore_sync`) คือสิ่งที่ phase นั้นให้ถาม server หนึ่งอย่าง: ประกอบ, ส่ง, ถามว่าไปหรือยัง, file สำเนา, ลบของที่ค้าง; รันบน worker ได้ `Report` ซึ่ง
    `Report::keep` ใส่ลง store แล้วบอกสิ่งที่เหลือให้ทำ (`Upshot`): ไปขั้นต่อไป, บอกผู้ใช้. อยู่ใน `ore-sync` ไม่ใช่ app เพื่อให้ทดสอบทั้งเส้นทางกับ `MailStore` จริงและ Outlook ใน memory ได้
    (`errand/tests.rs`: ทุกขั้น × ทุกความล้มเหลว และปิด Ore ทุกจุด → ไปครั้งเดียว). `Report::is_news` (server รับเมลหรือสำเนาไป หรืออยากให้ sign in) → `Refresh` account นั้น
    (sync ของ account ตรวจ sign-in เอง: SMTP ที่ไม่รับรหัสไม่ได้แปลว่า IMAP ไม่รับ). `start_due`: `send_due` →
    ฉบับที่ออกเดินทางแล้ว undo ไม่ได้ notice ของมันจึงปิด → `start_on_their_way`: save phase ที่มันอยู่ แล้ว `Disk::note`;
    `hand_over` ให้ worker เมื่อ disk ตอบ `Done::Noted` ว่าเขียนแล้วเท่านั้น (save นี้รอจนถึง disk จริง; Ore ที่ถูกตัดกลางทาง หรือไฟดับ จึงรู้ตอนเปิดว่าอะไรอาจเกิดไปแล้ว ไม่ส่งซ้ำเอง;
    save ที่ล้มก็ตอบ: ผู้ใช้รู้จาก `SaveFailed` แล้ว และ disk เต็มไม่ห้ามใครส่งเมล). ขั้น "ส่ง draft" ผ่านทางเดียวกันอีกรอบ ชื่อจึงอยู่บน disk ก่อน; แล้ว `tidy_up`: สำเนาที่ต้อง file และ draft ที่ต้องลบ.
    หน้าต่างตื่นตอน `outbox_due` ซึ่งอ่านท้าย poll เพราะ sync อาจเร่งเมลที่รออยู่
  - `ask_for` (UI thread) — ที่ถามไม่ได้ล้มทันทีโดยไม่ถึง server: อ่านเป็นเมลที่ส่งได้ไม่ได้แล้ว (Settings เปลี่ยน)
    → `Refused`; Sent ไม่มีชื่อบน server แล้ว → `Refused` (สำเนา); `Syncs::transport` — account รอ sign-in ใหม่
    (`waits_for_sign_in`) → error นั้น (`Later`: ลองไปก็ถูกปฏิเสธ และ server นับไว้), ไม่มี transport → `Refused` ("Ore can’t
    send from … accounts yet.")
  - `Mailer` — `Workers` ต่อ account (ทีละ job, "ore-send", สร้างเมื่อ account ส่งครั้งแรก) ทำตามลำดับ: ไม่มีฉบับไหนแซง
    ฉบับก่อนจาก account เดียวกัน และ server ที่ตอบช้าหรือเงียบจน connection ยอมแพ้ (`ore_net::stream`: 60 s ต่อการอ่าน
    รวมทุกขั้นของการจับมือ TLS) ถ่วงแค่เมลของ account ตัวเอง ไม่ถ่วง account อื่น; `Job` ถือ `Errand` และ transport ของ account (ใหม่ทุก job: สร้างไม่ทำงาน);
    เมลถูก `build` บน worker (`Purpose::Transmission`; `Built` ยืมไฟล์ ไม่ copy, ดู [Mail format](../mail/format.md)) เฉพาะขั้นที่ต้องใช้ทั้งฉบับ; panic ระหว่างทำเป็นผลของ errand นั้น
    (`Errand::lost`: กำลังส่ง = `Uncertain`, กำลังประกอบ = `Refused` ที่อาจทิ้ง draft ไว้) — ถ้าปล่อยให้ worker ตาย ฉบับนั้นค้าง `Sending` และทุกฉบับหลังมันไม่ไปอีกเลยจนเปิด Ore ใหม่; start worker ไม่ได้ (`Workers::ask` คืน job) → job นั้น
    เป็น `Unavailable` (`Later`) ใน `reports` ครั้งถัดไป (`Workers::answer`); `is_idle` นับ job ที่ให้ไปจนผลถูกรับเข้า
    ไม่ใช่แค่ worker ว่าง; test ใส่ `Servers` ของตัวเองได้ (`syncing_with`)
  - ปิด Ore — การออกรอทุกฉบับที่กำลังไป ([ออกจาก Ore](../app/quitting.md)); `App::close` จึงมีงานเฉพาะเมื่อระบบไม่รอ: ฉบับที่ยัง Held ไปเลย
    (ถ้ารอเปิดครั้งหน้าอาจออกช้าไปหลายวัน), ทำทุกขั้นที่ทัน `CLOSE_WAIT` (`finish_sending_by`: disk จด → server ตอบ → ขั้นต่อไป; ไม่ `Refresh` เพราะเปิดครั้งหน้า sync เอง)
    — ฉบับที่ server รับแล้วจึงอยู่ใน Sent ไม่ใช่ "may not have been sent" — แล้ว file สำเนาและลบของที่ค้างในเวลาที่เหลือ; ที่ยังไม่กลับ → `reopened`. ฉบับที่ `Settling` ไม่รั้งการออก:
    เปิดครั้งหน้าถามต่อได้เหมือนเดิม
- **บน disk** — ตาราง `outbox` (V5) เก็บสำเนาของสิ่งที่เขียนและไฟล์ของมันเอง (ออกจาก Drafts แล้ว) เขียนครั้งเดียว ต่อจากนั้นเปลี่ยน
  แค่ phase และชื่อของเมลที่มันตอบ (server อาจให้ Message-ID ใหม่กับเมลที่เพิ่งส่ง); ไป / ถูกเอาคืน / ถูกทิ้ง → ลบพร้อมไฟล์ — ยกเว้นฉบับที่สำเนายังต้อง file: แถวเดิมอยู่ต่อเป็นสำเนา (`stage`
  `copy-due` / `copy-asked`, `due` = ถึงเวลา / ขอเมื่อ, `tries`) จน file แล้วหรือทิ้ง. ชื่อของ draft บน server และจำนวนครั้งที่ถามอยู่ในแถวเดียวกัน, `Leftover` อยู่ตาราง `leftover`
  (V36: ฉบับ Outlook ที่ Ore รุ่นก่อนค้างไว้เป็น `Unnamed` เพราะรุ่นนั้นไม่ได้จดชื่อ). phase ที่ server กำลังถูกถามถูก sync ถึง disk จริง (`synchronous=full`)
