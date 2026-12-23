---
sources:
  - crates/ore-core/src/outbox.rs
  - crates/ore-core/src/store/outbox.rs
  - crates/ore-core/src/store/standing_in.rs
  - crates/ore-core/src/store/renaming.rs
  - apps/desktop/src/app/outbox.rs
  - features/outbox/src
---

# ส่งเมล (`ore_core::outbox`, `store/outbox.rs`, `app/outbox`, `features/outbox`)

เกี่ยวข้อง: [เขียนเมล: เนื้อหาและ draft](drafts.md), [ไฟล์และรูปในข้อความ](files.md), [ตั้งเวลาส่ง](scheduling.md)

เมลที่ส่งออกจาก Drafts ไปรอใน outbox ของ store แต่ละฉบับมี `Phase` และเปลี่ยนได้ทาง `outbox::step(&mut Phase, Event) -> Effect`
ทางเดียว; store เก็บสิ่งที่ step ทิ้งไว้ app ทำ effect. ที่ถามผู้ใช้ก่อนส่ง (ใหญ่เกิน, ว่าง, ลืมแนบ) composer ถามจบก่อนเมลมาถึงที่นี่ ทั้ง Send และ
Schedule Send ([ถามก่อนส่ง](drafts.md)): ไฟล์ที่ใหญ่เกินจึงบอกได้ตอนที่ผู้ใช้ยังอยู่ ไม่ใช่วันจันทร์แปดโมงที่ตั้งเวลาไว้

- **`Phase`** — `Held { until }` (รอให้ undo) → `Sending { tries, maybe_sent }` → ไปแล้ว (ออกจาก outbox, file สำเนาใน Sent ต่อ
  conversation) | `Retrying { at, tries, error, maybe_sent }` | `Unsent { tries, error, maybe_sent }`. `maybe_sent` ติดแล้วติดเลย:
  ฉบับที่อาจถึงไปแล้ว ส่งอีกครั้งแล้วต่อไม่ติดหรือถูกปฏิเสธ ก็ยังอาจถึงไปแล้วจากครั้งก่อน
- **`SentCopy { id, draft, stamp, filed_as, stage }`** — ไปแล้วจาก account ที่ server ไม่เก็บสำเนา (`!keeps_sent()`) และ Sent ของมันมีชื่อบน
  server: สำเนาต้อง file ใน Sent ของ server ด้วย. `stage` คือ `request::Stage` (`Due { at, tries }` → `Asked { since, tries }`)
  ผ่าน `request::step` เหมือน request: `Tick` → ขอ, `Later` → รอ `wait_after(tries)`; ไม่แสดงใน Outbox (เมลไปแล้วสำหรับผู้ใช้)
  - `Failure` บอกว่าลองใหม่ได้ไหม: `Later` (ไม่มีเน็ต, server ยุ่งหรือล่ม) → `Retrying` 15 s แล้วเท่าตัวทุกครั้ง ไม่เกินชั่วโมง;
    หรือทันทีที่ sync ของ account กลับมาอ่าน server ได้จนจบ (`Hurry`, ดู `Reach` ใน [Sync ต่อ account](../sync/account-sync.md));
    `Refused` (ผู้รับที่ server ไม่รับ, เมลใหญ่เกิน) → `Unsent`; `Uncertain` (คำตอบของ server ไม่มา อาจถึงแล้ว) →
    `Unsent { maybe_sent: true }` — สองอย่างหลังไม่ลองเองจนกว่าผู้ใช้สั่ง
  - event: `Tick(now)` · `Sent` · `Found` (Sending/Retrying/Unsent: server list สำเนาของมันใน Sent แล้ว = ไปแล้ว
    ไม่ว่า try ไหนเคยได้คำตอบอะไรหรือไม่ได้เลย) · `Failed(failure, now)` · `TakeBack` (เฉพาะ Held) · `SendNow` (Retrying/Unsent) · `Withdraw`
    (Retrying/Unsent: เอาไปแก้หรือทิ้ง) · `Arrived` (Retrying/Unsent ที่ `maybe_sent`: ผู้ใช้รู้ว่าถึงแล้ว → `Delivered`) · `Hurry(now)` (เฉพาะ Retrying: ถึงเวลาเลย, `tries` คงเดิม) · `Closing` (เฉพาะ Held: Ore กำลังปิด ไม่มีใคร undo ได้แล้ว จึงไปเลย ไม่รอเปิดครั้งหน้า);
    event ที่ไม่มีความหมายใน phase นั้นเป็น `Effect::None`
  - `Phase::reopened` — เปิด Ore ใหม่ ฉบับที่กำลังส่งตอนปิดอาจถึง server แล้ว จึงเป็น `Unsent { maybe_sent: true }` รอผู้ใช้
    ไม่ส่งซ้ำเอง
- **store** — `queue(draft, stamp, hold_until)` ตรวจว่าส่งได้ (`Draft::outgoing`) แล้วเอาออกจาก Drafts; `send_due(now)` เริ่มทุกฉบับ
  ที่ถึงเวลา เก่าก่อน; `send_held()` (ตอนปิด) เริ่มทุกฉบับที่ยัง Held; `delivered` / `not_delivered` / `take_back` / `send_now` / `withdraw` เป็น step ละหนึ่ง event;
  `outbox_due()` บอกเวลาที่ต้องปลุกครั้งถัดไป (รวมสำเนาที่ต้อง file); `Stamp { date, unique }` ทำ Date และ Message-ID ครั้งเดียว
  ตอนส่ง ทุก try จึงเป็น bytes เดิม และสำเนาที่ file คือเมลที่ไปจริง
  - `delivered` ทำเครื่องหมาย Answered ให้เมลที่ฉบับนี้ตอบ (`mark_answered`: ตอนไปถึง server ไม่ใช่ตอนกด Send, forward ไม่นับ)
    ไปถึง server ของเมลนั้นแบบ flag อื่น เมื่อ server เก็บได้ (IMAP `\Answered`)
  - `found_in_sent` (จาก `apply_changes`) — เมลที่ server list ใน Sent ด้วย Message-ID ที่ฉบับใน outbox ถูกส่งไป (`Queued::message_id`;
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
    ชื่อไม่ได้เมื่อ server บอกชื่อ**: Gmail API ส่งเมลด้วย Message-ID ของตัวเอง (`CA…@mail.gmail.com`) แทนของ Ore. ไม่บอกชื่อ (SMTP,
    Outlook, demo) → รู้จักกันด้วย Message-ID ที่ส่งไป (`Header::message_ids`)
    - sync เอาสำเนามาก่อนคำตอบของการส่งถูกรับเข้า → ไม่ file ตัวแทน: Message-ID บอกได้ → ออกจาก outbox ไปแล้ว (`found_in_sent`), บอกไม่ได้ →
      รู้จักด้วยชื่อในคำตอบ (`kept_copy`)
    - ตัวแทนไม่มีชื่อที่ค้างจากการเปิดครั้งก่อน ของ account ที่ server เก็บสำเนาเอง (`stand_ins_left`, หาตอน `restore`) ออกเมื่อ scope ของมัน
      ถูกอ่านถึงปัจจุบัน (`relieve_stand_ins`: มี cursor และ `On { more: false }`) เพราะสำเนาของ server อยู่ที่นี่แล้ว — เก็บกวาดฉบับซ้ำที่ Ore
      รุ่นก่อนทิ้งไว้ และกรณี server เปลี่ยน Message-ID โดยไม่บอกชื่อ; account ที่ server ไม่เก็บสำเนาไม่เกี่ยว (ฉบับที่นี่อาจเป็นฉบับเดียว)
    - สำเนาที่มาแทนมี Message-ID อื่น → draft ทุกฉบับและฉบับใน outbox ที่อ้างถึงชื่อเดิม (ตอบเมลที่เพิ่งส่งไปเอง) อ้างชื่อใหม่แทน
      (`store/renaming.rs`: `known_before_as` จาก `inherit`) ไม่งั้นคำตอบอ้างเมลที่ไม่มีใครเคยเห็น และหลุดจาก conversation ของทุกคนที่ได้รับ;
      draft ย้ายเข้า conversation ของสำเนา. composer ที่เปิดค้างถือ draft เดิม จึงแปลงชื่อเมื่อมัน save หรือส่ง (`named_anew`; จำไว้เท่าที่ Ore เปิดอยู่).
      ฉบับที่ออกไปก่อนสำเนามาถึงแก้ไม่ได้แล้ว
  - สำเนา: `delivered` เก็บ `SentCopy` (ถึงเวลาทันที); `file_due(now)` เริ่มทุกสำเนาที่ถึงเวลา; `copy_filed` จบ; `copy_not_filed(id,
    error, now)` — `stops_all` (ไม่มีเน็ต, server ยุ่ง, sign in) → รอแล้วลองใหม่ไม่จำกัด; ปฏิเสธ (เช่นใหญ่กว่าที่ server รับ) → ลองใหม่จนครบ `FILING_TRIES` (5) เพราะ
    NO ของ IMAP มักเป็นเรื่องชั่วคราวที่ server ไม่บอก code แล้วจึงทิ้งและคืนสำเนาให้บอกผู้ใช้ (ฉบับที่ file ไว้ที่นี่อยู่ที่นี่อย่างเดียว); เปิด Ore ใหม่ สำเนาที่กำลัง file ตอนปิดลองใหม่ทันที (`Stage::reopened`: หา Message-ID ก่อนอยู่แล้ว);
    ลบ account เอาสำเนาไปด้วย และ `pending_work.changes` นับมัน; ผู้ใช้ลบฉบับใน Sent ที่นี่ถาวรก่อน (`SentCopy::filed_as`) →
    ไม่ file แล้ว (`leave_unfiled`) ไม่งั้นมันกลับมาจาก server
- **app** — `App::send` (จาก composer หลัง save draft ล่าสุด): `queue` ด้วย hold `choices.undo_send` (เลือกใน Settings: ปิด, 5–30 s) → notice
  "Sending…" + Undo และ ⌘Z (`Change::Send` ใน `History`) → `unsend` เอาคืนแล้วเปิด composer อีกครั้ง (`composer::go_on`)
  - ทุก poll สองจังหวะ: `take_handed` ก่อน sync, `start_due` หลัง `poll_sync` (sync อาจเพิ่งถึง server และเร่งเมลที่รออยู่: ออกใน poll
    เดียวกัน). `take_handed` รับผลจาก `Mailer` → `Came::Sent`: `delivered` แล้ว `Refresh` account นั้น (สำเนาใน Sent ของ server
    มาแทนตัวแทนที่ file ไว้ตอนส่ง; account ไม่มี Sent → notice ว่าส่งแล้วแต่ไม่มีสำเนาเก็บไว้) / `not_delivered(error.failure())` และ `Refresh` เมื่อ `wants_sign_in`
    (sync ของ account ตรวจ sign-in เอง: SMTP ที่ไม่รับรหัสไม่ได้แปลว่า IMAP ไม่รับ); `Came::Filed`: `copy_filed` แล้ว `Refresh` /
    `copy_not_filed` (ทิ้งแล้ว → notice "“…” was sent, but its copy couldn’t be kept in Sent on the server. …"). `start_due`: `send_due` →
    ฉบับที่ออกเดินทางแล้ว undo ไม่ได้ notice ของมันจึงปิด → `start_on_their_way`: save ว่ามันกำลังไป แล้ว `Disk::note`;
    `hand_over` ให้ worker เมื่อ disk ตอบ `Done::Noted` ว่าเขียนแล้วเท่านั้น (save นี้รอจนถึง disk จริง; Ore ที่ถูกตัดกลางทาง หรือไฟดับ จึงเปิดมาถามผู้ใช้ ไม่ส่งซ้ำเอง;
    save ที่ล้มก็ตอบ: ผู้ใช้รู้จาก `SaveFailed` แล้ว และ disk เต็มไม่ห้ามใครส่งเมล); `file_due` → `file_copy`.
    `wake_for_outbox` ปลุกหน้าต่างตอน `outbox_due` (`OUTBOX_DUE`) หลัง `poll_sync` เพราะ sync อาจเร่งเมลที่รออยู่
  - `hand_over` / `file_copy` (UI thread) — ที่ลองไม่ได้ล้มทันทีโดยไม่ถึง server: อ่านเป็นเมลที่ส่งได้ไม่ได้แล้ว (Settings เปลี่ยน)
    → `Refused`; Sent ไม่มีชื่อบน server แล้ว → `Refused` (สำเนา); `Syncs::transport` — account รอ sign-in ใหม่
    (`waits_for_sign_in`) → error นั้น (`Later`: ลองไปก็ถูกปฏิเสธ และ server นับไว้), ไม่มี transport → `Refused` ("Ore can’t
    send from … accounts yet.")
  - `Mailer` — `Workers` ต่อ account (ทีละ job, "ore-send", สร้างเมื่อ account ส่งครั้งแรก) ทำตามลำดับ: ไม่มีฉบับไหนแซง
    ฉบับก่อนจาก account เดียวกัน และ server ที่ตอบช้าหรือเงียบจน connection ยอมแพ้ (`ore_net::stream`: 60 s ต่อการอ่าน
    รวมทุกขั้นของการจับมือ TLS) ถ่วงแค่เมลของ account ตัวเอง ไม่ถ่วง account อื่น; `Job` ถือ `OutgoingMessage`, `Task`
    (`Send` | `File(ชื่อ Sent บน server)`) และ transport ของ account (ใหม่ทุก job: สร้างไม่ทำงาน); `run` บน worker: `build`
    (`Purpose::Transmission`; `Built` ยืมไฟล์จาก job ไม่ copy, ดู [Mail format](../mail/format.md)) แล้ว `Transport::send` หรือ `file_sent`; panic ระหว่างทำเป็นผลของ job นั้น (`Task::lost`: เมล = `Uncertain`,
    สำเนา = `Refused`) — ถ้าปล่อยให้ worker ตาย ฉบับนั้นค้าง `Sending` และทุกฉบับหลังมันไม่ไปอีกเลยจนเปิด Ore ใหม่; start worker ไม่ได้ (`Workers::ask` คืน job) → job นั้น
    เป็น `Unavailable` (`Later`) ใน `handed` ครั้งถัดไป และปลุกหน้าต่าง; `is_idle` นับ job ที่ให้ไปจนผลถูกรับเข้า (`out` ต่อ
    account) ไม่ใช่แค่ worker ว่าง; test ใส่ `Servers` ของตัวเองได้ (`syncing_with`)
  - ปิด Ore — การออกรอทุกฉบับที่กำลังไป ([ออกจาก Ore](../app/quitting.md)); `App::close` จึงมีงานเฉพาะเมื่อระบบไม่รอ: ฉบับที่ยัง Held ไปเลย
    (ถ้ารอเปิดครั้งหน้าอาจออกช้าไปหลายวัน), รับผลของทุก job ที่กลับมาทัน `CLOSE_WAIT` (`finish_sending_by`: `take_in` ตัวเดียวกับ
    `take_handed` แต่ไม่ `Refresh` เพราะเปิดครั้งหน้า sync เอง) — ฉบับที่ server รับแล้วจึงอยู่ใน Sent ไม่ใช่ "may not have been sent" —
    แล้ว file สำเนาใน Sent ของ server ในเวลาที่เหลือ; ที่ยังไม่กลับค้าง `Sending` → `reopened` รอผู้ใช้
- **Outbox (`features/outbox`)** — ปุ่มที่ footer ของ sidebar เฉพาะเมื่อมีสิ่งที่รอ (`waiting` → `Entry`): ฉบับที่ลองแล้วไม่ไป
  (`Phase::has_failed`) และ draft ที่ server ไม่ยอมเก็บ (`refused_drafts`), เรียงตามความเร่ง (`Kind`): ฉบับที่ไม่ได้ส่ง → draft
  ที่ไม่ได้ save (ใหม่สุดก่อน) → ฉบับที่ Ore ยังลองอยู่. ไอคอนเตือนเมื่อสิ่งแรกรอผู้ใช้ ไม่งั้นนาฬิกา, label คือจำนวนที่สำคัญสุด,
  accessible name คือทั้งหมด ("1 Unsent Message, 1 Draft Not Saved, 2 Messages Waiting to Send") → popover ของ rune-kit
  (Escape ปิด): ประโยคเดียวที่บอกสิ่งที่ทุกแถวมีร่วมกัน แล้วแต่ละแถว: หัวเรื่อง (คลิปกับขนาดรวมของไฟล์เมื่อมีไฟล์: ไฟล์ใหญ่คือเหตุที่
  server ไม่รับหรือส่งช้าบ่อยที่สุด) ผู้รับ เหตุผล (เวลาที่จะลองใหม่ด้วย
  `format::time_of_day`) และปุ่ม — เมล: Send Again / Try Now · Edit · Discard… และเฉพาะ `maybe_sent` (ซึ่งบอก
  ทั้งว่าอาจไปแล้วและเหตุผลล่าสุดของ server แม้ตอนที่ Ore ลองอีกครั้งเอง): Show Sent เมื่อ server เก็บสำเนาเอง, Mark as Sent เมื่อไม่เก็บ
  (iCloud, IMAP อื่น: `keeps_sent`) เพราะ Sent ของมันไม่มีวันบอกอะไร ผู้รับเท่านั้นที่รู้; draft: Discard… · Open. draft ที่รอเพราะต่อ server ไม่ได้ชั่วคราวไม่อยู่ในรายการ: สถานะของ account ใน sidebar บอกอยู่แล้ว และมันไป
  เองเมื่อ server กลับมา
  - state machine ของ feature: `Outbox` = `Closed` | `Open` | `Asking(Question)` (`SendAgain(id)` เมื่ออาจส่งไปแล้ว,
    `Discard(Listed)` โดย `Listed` = `Message(OutboxId)` | `Draft(MessageId)`) — Dialog ที่ Cancel เป็น default, คำถามทิ้ง draft
    บอกว่าลบจาก Drafts ของ server ด้วยหรือไม่ (มีสำเนาเก่าบน server หรือไม่); `Event::Waiting(listed)` จาก `outbox::refresh`
    ซึ่ง app เรียกทุก poll (คืนว่าเปลี่ยนสิ่งที่เห็นไหม): คำถามของสิ่งที่ไปแล้ว หรือกำลังไปอีกครั้ง จบเอง (ตอบไปก็ไม่มีผล),
    ไม่เหลืออะไรก็ปิด
  - เปิดอยู่ = คีย์ของหน้าต่างไม่ทำงาน (`Outbox::is_open`); Edit, Open และ Show Sent ปิด popover ก่อน (`Event::Leave`)
  - `OutboxHost::open_unsaved` → `composer::open(Request::Edit)` (draft ยังรอจน save ใหม่); `discard_unsaved` →
    `composer::discard_draft` ซึ่งปิด composer ที่เขียน draft นั้นอยู่โดยไม่ save ก่อนทิ้ง: ไม่มีใคร save มันกลับมา
- **บน disk** — ตาราง `outbox` (V5) เก็บสำเนาของสิ่งที่เขียนและไฟล์ของมันเอง (ออกจาก Drafts แล้ว) เขียนครั้งเดียว ต่อจากนั้นเปลี่ยน
  แค่ phase และชื่อของเมลที่มันตอบ (server อาจให้ Message-ID ใหม่กับเมลที่เพิ่งส่ง); ไป / ถูกเอาคืน / ถูกทิ้ง → ลบพร้อมไฟล์ — ยกเว้นฉบับที่สำเนายังต้อง file: แถวเดิมอยู่ต่อเป็นสำเนา (`stage`
  `copy-due` / `copy-asked`, `due` = ถึงเวลา / ขอเมื่อ, `tries`) จน file แล้วหรือทิ้ง (ไม่ต้อง migration)
