---
sources:
  - crates/ore-core/src/remote.rs
  - crates/ore-core/src/store/sync.rs
  - crates/ore-core/src/store/threading.rs
  - crates/ore-core/src/store/strays.rs
---

# สิ่งที่ server มี (`ore-core` `remote`, `store/sync.rs`, `store/listing.rs`)

เกี่ยวข้อง: [สิ่งที่ขอ server](requests.md), [เมลที่อาจไม่ตรงกับ server](in-doubt.md), [Sync ต่อ account](account-sync.md)

ชื่อที่ server ให้เมลและ mailbox และ bookmark ว่าอ่านถึงไหนเป็นของ provider — core เก็บ เทียบ และส่งคืน ไม่อ่านข้างใน
(`RemoteRef`, `RemoteMailboxId`, `SyncCursor` เป็น `Arc<str>` clone ถูก)

- **scope** — `SyncScope::Account` (ทั้ง account ทีเดียว: Gmail history, demo) หรือ `Mailbox(ชื่อ)` (IMAP folder);
  แต่ละ scope มี `Progress { cursor, reached_end, new_since }` ของตัวเอง — `new_since`: ตั้งแต่เมื่อไรที่สิ่งที่มายัง scope เป็นของใหม่
  = เวลาที่ฉบับใหม่สุดจากคนอื่นมา ตอนที่ scope ถูกอ่านถึงปัจจุบันครั้งแรก (ไม่นับฉบับของผู้ใช้เอง: ที่ตั้งเวลาส่งไว้บน Gmail ลงวันที่ล่วงหน้า; ไม่มีฉบับไหน
  = ทุกอย่างที่มาเป็นของใหม่) เป็นเวลาของ server ทั้งคู่ นาฬิกาของเครื่องจึงไม่เกี่ยว; `None` (`has_caught_up` = false) ตลอดการอ่านครั้งแรก
  (อ่านของที่มีอยู่แล้ว) และหลัง reset; `reached_end`: อ่าน
  ย้อนถึงฉบับแรกของ scope แล้ว ไม่มีเมลเก่ากว่านี้บน server
- **`ChangeSet::reading`** — change set บอกว่าอ่านมาอย่างไร: `Reading::On { more }` ต่อจากที่ scope อ่านถึง (`more` = server
  ยังมีอีก ให้อ่าน scope เดิมต่อ) หรือ `Reading::Back` ย้อนลงไปใต้ฉบับเก่าสุดที่อ่านแล้ว (`ChangeSet::older(scope)`): เมลเก่าที่ผู้ใช้
  ขอ (Load Older). ที่ยังมีอีกบอกได้ใน `all_since` ว่าเมลที่มาตั้งแต่เมื่อไรครบแล้ว (ที่เหลือเก่ากว่านั้น): เมลใหม่ถูก[บอก](new-mail.md)โดยไม่รอที่เหลือ
- **`MailStore::replace_mailboxes(account, Vec<RemoteMailbox>)`** — รายการจาก server คือ mailbox ของ account ตอนนี้: จับคู่ด้วย
  ชื่อบน server (เปลี่ยนชื่อ/ย้าย/เปลี่ยน role ได้ `MailboxId` เดิม), ที่ใหม่ได้ id ใหม่, ที่ไม่อยู่ในรายการหายไป
  - ปฏิเสธรายการที่ไม่มี Inbox หรือมีชื่อซ้ำ; รายการเดิมซ้ำ (ลำดับใดก็ได้) ไม่เปลี่ยนอะไร — ไม่มี revision ไม่มี journal
  - folder หาย → เมลที่ sync มาซึ่ง server เก็บไว้ที่นั่นที่เดียวหายไปด้วย เมื่อชื่อเมลเป็นของ folder (IMAP); ชื่อที่อยู่รอดการย้าย (Outlook) อาจถูกย้ายออกมาก่อน
    จึงไม่อยู่ที่ไหนจนกว่าจะ[ถาม](in-doubt.md) (`doubt_unfiled`). label หาย → เมลเหลือใน label อื่น (ไม่มีเลย = All Mail); mailbox ที่ถูกเปลี่ยนเป็น role ที่ไม่ file อะไร (All Mail, Flagged) ปฏิบัติแบบเดียวกัน
  - เมลที่อยู่ที่นี่ที่เดียว (draft ที่เขียนที่นี่) ไม่หายเด็ดขาด: ย้ายไป mailbox ที่ตอนนี้ทำหน้าที่เดียวกัน หรือ Inbox
    (account แบบ folder) เมื่อไม่มี
  - folder ของผู้ใช้ที่อยู่ใต้ Trash หรือ Junk (`within`) ถูกทิ้งทั้งก้อน: ถามว่าเมลถูกทิ้งไหมด้วย `Mailbox::discarded` ไม่ใช่ role
  - role หรือ `within` เปลี่ยน → เมลที่นั่นออกจากทุก list ด้วย role เดิมแล้วเข้าใหม่ด้วย role ใหม่ (`unindex` / `reindex`)
  - scope ของ mailbox ที่หายไปถูกลืม (`Changes::removed_progress`)
- **`MailStore::apply_changes(account, ChangeSet)`** — ทั้งชุดหรือไม่เลย: หา mailbox ทุกชื่อก่อนเปลี่ยนอะไร ชื่อที่ server
  ยังไม่ list → `StoreError::UnknownRemoteMailbox` (coordinator list ใหม่แล้วขอใหม่). ทำตามลำดับ field: `reset` →
  `upserts` → `placements` → `flags` → `changed` → `categories` → `vanished` → `left_out` → `came` → cursor
  - `left_out` — ฉบับที่นี่ซึ่งรายการของทั้ง scope ไม่มี (หายไป หรือแค่ถูกข้ามขณะเมลย้ายระหว่างหน้า) หรือที่ server เอ่ยถึงแต่ไม่ยอมบอกว่าเป็นอย่างไร → สงสัย (`Beside` ที่ไม่มี `as_of`) แล้วถามด้วยชื่อ ไม่ลบเอง
  - `came` — server ที่แยกเมลที่เพิ่งมาออกจากเมลเก่าที่ถูก file ใหม่ได้ (Gmail, Outlook) บอกชื่อที่มา: ในฉบับที่ใหม่ต่อ Ore มีแค่นั้นที่ "มาถึง";
    `None` = ไม่บอก ถือว่ามาทั้งหมด
  - `changed` — `Change` ของแต่ละเมล (flag และ label ที่เพิ่ม/ออก) สำหรับ server ที่บอกแค่ว่าอะไรเปลี่ยน ไม่บอกว่าเมลเป็นอย่างไร
    ตอนนี้ (history ของ Gmail); วางทับ copy ที่นี่ ส่วนที่ไม่ได้เอ่ยถึงคงเดิม
  - `reset` — ชื่อใน scope หมดอายุ (IMAP UIDVALIDITY): ลืมเมลที่ scope ถือและ progress ของมัน (scope ทั้ง account ลืม
    ทุก scope ของ account); provider ที่ชื่อไม่เคยหมดอายุไม่ตั้ง
  - upsert ชื่อที่รู้จัก: ถ้าเนื้อหาเหมือนเดิม (`says_the_same`: ทุกอย่างยกเว้นที่ file, flag, preview; ไฟล์ที่ list ที่นี่แล้ว
    ไม่ขัดกับ server ที่ list ไม่ได้ — `Attachments::agrees_with`) อยู่ที่เดิม `MessageId` เดิม; ถ้าพูดอย่างอื่นแล้ว (draft ที่แก้บน server) เป็นอีกฉบับ — ฉบับเก่าออก (body ไปด้วย) ฉบับใหม่เข้าแทน
  - upsert ชื่อใหม่ที่พูดเหมือนฉบับหนึ่งใน `vanished` ของชุดเดียวกัน (`renamed`) = ฉบับนั้นได้ชื่อใหม่ `MessageId` เดิม: การย้ายที่คำตอบไม่เคยมาถึง
    ทิ้งไว้แบบนี้ ถ้านับเป็นเมลใหม่จะเตือนว่ามีเมลเข้า และเสีย body, snooze, การปิดเสียงของมันไป. หาจากเวลาที่ server ได้รับ (`Vanishing::here`)
    เพราะ mailbox ที่ UIDVALIDITY เปลี่ยนส่งทั้งกล่องมาในชุดเดียว; ชื่อเก่าหนึ่งเป็นของฉบับเดียว สำเนาที่มาด้วยกันเป็นเมลของตัวเอง
  - `vanished` ของเมลที่ Ore เคยขอให้ย้ายแล้วไม่รู้คำตอบ (`may_have_moved`, เฉพาะ server ที่ตั้งชื่อตาม mailbox: IMAP) = ถือว่าย้ายแล้ว ไม่ลบ:
    mailbox ต้นทางถูกอ่านก่อนปลายทางเสมอได้ จึงบอกได้แค่ว่ามันไปจากที่นั่น. เมลอยู่ปลายทางด้วยชื่อเดิมจนปลายทางถูกอ่าน ซึ่งให้ชื่อใหม่
    (`renamed`) หรือบอกว่าไม่อยู่ที่นั่นเหมือนกัน (ถูกลบที่อื่นจริง) แล้วจึงหาย. ลบทันทีจะเสีย snooze และการปิดเสียงไปกับฉบับที่ยังอยู่
  - upsert สำเนาของเมลที่ส่ง — ตัวแทนที่ file ไว้ที่นี่ตอนส่ง (stand-in, `store/standing_in.rs`, [ส่งเมล](../writing/sending.md)) ออก (body และไฟล์ไปด้วย)
    สำเนาของ server เข้าแทนด้วย `MessageId` ใหม่ เพราะ body ของ id หนึ่งไม่เคยเปลี่ยน (reader และ disk ถือตามนั้น). รู้จักกันด้วยชื่อบน
    server ที่ตัวแทนถืออยู่แล้ว (`SyncState::stand_ins` บอก provider ว่าฉบับไหนยังรอคำบอกของ server: Gmail ส่งด้วย Message-ID ของมันเอง)
    ไม่มีชื่อก็ด้วย Message-ID ที่มันมีหรือที่มันถูกส่งมา (`Header::message_ids`; `stand_in_for` หาผ่าน index ของ Message-ID, `Threads::carriers`, ไม่ไล่ทุกฉบับ และไม่ว่าอยู่ conversation ไหน). แทนได้เฉพาะสำเนาที่
    server file ไว้ใน Sent: ส่งถึงตัวเองแล้วฉบับใน Inbox มาก่อน ฉบับใน Sent ยังอยู่. draft ของ
    Ore ไม่มี Message-ID จึงไม่ถูกแทน; ตัวแทนที่มีชื่อแล้วแต่ server file สำเนาไว้ด้วยชื่ออื่นก็ถูกแทน, เมลที่ server list แล้วไม่ถูกแทนด้วยชื่ออื่น (ส่งถึงตัวเอง = สองฉบับ).
    draft ไม่แทนอะไร: server ที่ส่ง draft ตอบว่ารับแล้วก่อนส่งจริง ชื่อของสำเนาจึงยังเป็น draft อยู่พักหนึ่ง
  - ฉบับที่ให้ที่แก่อีกฉบับซึ่งเป็นเมลเดียวกันสำหรับผู้ใช้ (`store/succession.rs`: ตัวแทน → สำเนาของ server, ชื่อเดิมที่พูดอย่างอื่นแล้ว)
    ทิ้งมรดกไว้ให้ (`give_way` → `inherit`): request ที่ขออยู่, การเปลี่ยนที่รอ, snooze, การปิดเสียง — สิ่งที่ผู้ใช้ทำกับมันจึงไม่หายไปกับ id เก่า
    และ store จำไว้เท่าที่ Ore เปิดอยู่ว่า id เก่าไปต่อเป็น id ไหน (`goes_on_as`; รวมฉบับที่มาซ้ำแล้วออกเมื่อคำตอบของการย้ายมาถึง): undo
    เอาคืนจากฉบับที่แทน และทุกอย่างในหน้าต่างที่ถือ id ตามไป (`App::follow_successors`: ที่เปิดและเลือกอยู่ในทุก tab, สิ่งที่ผู้ใช้กางหรือโหลดรูปไว้ใน
    reader, คำตอบที่กำลังเขียนใต้มัน) — สิ่งใหม่ที่ถือ `MessageId` ไว้ข้ามเฟรมต้องเพิ่มที่นั่น. สำเนาที่ยังรอ file ใน Sent ของฉบับที่ให้ที่แล้วไม่ถูก file
    (`leave_unfiled`): server มีอยู่แล้ว
  - flag ที่ server ของ account อาจไม่บอกแม้เมลมี (`Provider::flags_unsaid`: ตอบแล้ว/ส่งต่อแล้ว บน Gmail และ Outlook) คงอยู่ตามที่ Ore มี ไม่ว่า server
    พูดถึง flag มาทางไหน (upsert, `flags`, `changed`): ใส่ที่เดียวใน `show_server_state`
  - สำเนาของ draft ที่เขียนที่นี่ (`Header::draft_id` จาก `X-Ore-Draft-ID` และ upload ที่สงสัย, `drafts_copy` → `DraftsCopy`) — ชื่อใหม่ใน Drafts
    ที่เป็นของ draft ของ account นี้: `Of` = เป็นสำเนาของมัน (draft ยังไม่มีสำเนา หรือสำเนาหายในชุดเดียวกัน ขณะ upload ที่ไม่รู้ผลเดินทางอยู่),
    `Stray` = สำเนาที่ upload อาจทิ้งไว้โดย Ore ไม่รู้ชื่อ (ข้างล่าง) → ถูกปล่อย (`LettingGo`) ไม่กลับมาเป็น draft ของเมลที่ส่งหรือทิ้งแล้ว,
    `Apart` = draft ที่เขียนบนเครื่องอื่นหรือแก้ที่อื่น → เป็นเมลของตัวเอง ไม่มีฝั่งไหน
    ถูกลบทิ้ง; ที่ mailbox อื่น (draft ที่ถูกทิ้งลง Trash หรือส่งไปแล้วที่อื่น) เป็นเมลธรรมดา. ระหว่าง upload draft ที่นี่ชนะ: ชื่อที่รู้จักมาอีกครั้งยังเป็นของ
    draft (แสดงแค่ flag และที่ file), สำเนาหาย → ลืมแค่สำเนา (upload ใหม่), `reset` → ลืมสำเนาของ draft ทุกอันแต่ draft อยู่; ไม่มี upload ค้าง
    สำเนาหาย = draft ถูกลบที่อื่น → ออกจากที่นี่ด้วย. server ที่แก้ draft ในที่ (ข้อถัดไป) ต่างไป: ชื่อเดิมไม่ได้แปลว่าฉบับเดิม
  - ชื่อที่รู้จักของ draft ที่เขียนที่นี่ถูก list อีกครั้งแต่ไม่ใช่ draft แล้ว (ส่งจากที่อื่น) หรือถูกแก้ที่อื่นหลัง upload ล่าสุด → `Apart`: ฉบับของ server
    เข้าแทน ไม่เหลือ draft ให้ส่งซ้ำ; ที่นี่มี save ที่ server ยังไม่มี → เก็บทั้งสอง: ฉบับของ server เป็นเมลของตัวเอง draft ที่นี่ upload เป็นฉบับใหม่.
    server ส่วนใหญ่ให้ชื่อใหม่ทุกครั้งที่ draft ถูกแก้ ชื่อจึงบอกพอ แต่ Outlook แก้และส่งในที่ชื่อเดิม (`Provider::changes_drafts_in_place`)
  - **`DraftVersion`** (`Header::version`; เมลอื่นและ provider อื่นเป็น `None`) บอกว่า draft บน server แบบนั้นเป็นฉบับแก้ครั้งไหน มีสองส่วน: *mark* ของ server
    ที่ขยับทุกครั้งที่อะไรเปลี่ยน แม้แค่ flag, การย้าย หรือสิ่งที่ server ทำเอง และเมื่อถูกอ่านทั้งฉบับ *สิ่งที่มันพูด* (`saying`). "ใครแก้ที่อื่นไหม" ถามจากส่วนหลังเท่านั้น
    (`says_as`; `None` = บอกไม่ได้): ถ้าเชื่อ mark การติดดาวจากมือถือหรือ Exchange แตะเองจะนับเป็นการแก้ แล้ว draft แตกเป็นสองฉบับเอง. ยังบอกไม่ได้ (list ไม่ได้อ่านทั้งฉบับ)
    → เทียบ `Wording` (ผู้รับ หัวเรื่อง ต้นข้อความ) และจำ version ที่อ่านทั้งฉบับไว้ตามเดิม (`version_as_uploaded`) เพื่อถามให้แน่ก่อนลบ ([`LetGo`](requests.md))
    - draft ที่เขียนที่อื่นใช้ mark: พูดเหมือนเดิมแต่ mark ต่าง → `MessageId` เดิม แต่ body และไฟล์ที่เก็บไว้ถูกลืม (`forget_body` → `Changes::forgotten_bodies`)
      และไฟล์กลับไปเป็นตามที่ server บอก เพื่อให้ถูกอ่านใหม่เมื่อเปิด: ที่นี่ที่เดียวที่ body ของ id หนึ่งเปลี่ยนได้. อ่านซ้ำเกินจำเป็นได้ แต่ไม่มีทางแสดงไฟล์เก่า
  - Message-ID เก็บและส่งกลับ (In-Reply-To, References) ตามตัวอักษรที่ผู้ส่งเขียน เทียบกันแบบไม่สนตัวเล็กใหญ่ (`same_message_id`):
    บาง client จับ conversation ด้วยตัวอักษรตรงกันเท่านั้น; เมลที่เก็บไว้ก่อนนี้เรียนตัวเขียนจริงเมื่อ server list มันอีกครั้ง
  - conversation (`store/threading.rs`) — ตาม id ของ provider ก่อน (`thread_hint`) ไม่มีก็ตาม In-Reply-To แล้ว References จากฉบับใกล้สุด
    ขึ้นไป ใต้หัวเรื่องเดียวกัน. เมลที่ยังไม่มี id ของ provider (draft, ตัวแทนของเมลที่ส่ง) เอ่ยถึงเมลของสอง conversation ที่ provider แยกไว้ได้
    (Gmail ตัด conversation ที่ยาว): มันเข้า conversation แรกที่ยอมรับมัน แล้วถือ id ของ conversation นั้นกับที่เหลือ จึงไม่รวมสองอันเข้าด้วยกัน
  - mailbox ที่เนื้อหาตามส่วนที่เหลือ (Starred, All Mail) ใน header ถูกข้าม — flag บอกว่า Flagged มีอะไร
  - `flags`/`placements` ของชื่อที่ไม่อยู่ที่นี่ข้ามไป (มาทั้งฉบับทีหลัง); `vanished` ชนะทุก field
  - cursor `None` = คงเดิม (ทั้ง progress: ไม่มีอะไรเปลี่ยน); `reached_end` พบแล้วพบตลอดจน reset; มี cursor และ
    `Reading::On { more: false }` ครั้งแรก → `new_since` (คงอยู่จน reset);
    `Reading::Back` ย้ายแค่ cursor (ฉบับเก่าสุดที่อ่านถึง) และ `reached_end` — `new_since` คงเดิม, ไม่ reset
  - คืน `Applied { inserted, arrived }` — `inserted`: เมลที่เข้ามาทั้งฉบับตามลำดับที่ server ให้ ทั้งที่ใหม่สำหรับ Ore และที่แทนฉบับ
    ชื่อเดิม (ไม่นับที่มาแล้วหายในชุดเดียวกัน) สำหรับดึง body ล่วงหน้า; `arrived`: ฉบับที่ใหม่สำหรับ Ore เมื่อ change set อ่าน*ต่อ*จาก scope ที่
    `has_caught_up` อยู่แล้วและไม่ reset และ `came` ไม่บอกว่าอยู่มาก่อน — ฉบับที่ Ore ได้มาข้าง ๆ sync (`servers.beside`: เปิด conversation,
    ค้น) มาถึงเมื่อ sync บอกว่ามันมา ครั้งเดียว; ฉบับที่ [`Lacking`](in-doubt.md) sync ไม่เคยบอกและจะไม่บอกอีก จึงมาถึงตอนที่ถูกอ่านด้วยชื่อ (แม้การค้นนำมาก่อน) เมื่อ server
    ได้รับมันหลัง `new_since` (`Progress::is_new`) — ฉบับเก่าที่ติดดาวหรือที่ตกหล่นจากการอ่านครั้งแรกไม่มาถึง; การอ่านครั้งแรก (แม้ถูกตัดกลางคันแล้วอ่านต่อ pass หลัง), reset และการอ่านย้อน
    (`Reading::Back`, อยู่บน server มาตลอด) จึงไม่มีเมลมาถึง: สิ่งที่อาจเป็น new mail (`ore_core::new_mail`)
- **`older_mail(scope)`** — `(account, SyncScope)` ที่ list ของ `scope` แสดงซึ่ง server ยังมีเมลเก่ากว่าที่นี่ (มี cursor และยังไม่
  `reached_end`): Flagged ไม่มี (flag อยู่บนเมลที่อ่านมาแล้ว); All Inboxes/All Sent: mailbox ที่ role ตรง หรือ scope ทั้ง account;
  All Mail: ทุก scope ยกเว้น Trash/Junk; mailbox หนึ่ง: scope ของมัน หรือ scope ทั้ง account (mailbox role All Mail ไม่นับ
  Trash/Junk, role Flagged ไม่มี)
- **`ServerCopy { reference, mailboxes, flags, wording, version }`** — สิ่งที่ server บอกล่าสุด เก็บข้างเมล (`Servers`, เหมือน draft) ไม่อยู่ใน
  `Message` ที่ UI อ่าน; เมลแสดง = copy ⊕ สิ่งที่ยังขอ server อยู่ ([สิ่งที่ขอ server](requests.md)) — เปลี่ยนแค่ copy ไม่ขยับ `revision`
- **`sync_state(account, scope)`** — `SyncState { progress, known, let_go, stand_ins, drafts, mailboxes }`: known = ชื่อเมลของทั้ง account หรือที่ server
  file ใน mailbox นั้น ให้ provider บอกได้ว่าอะไรหายจาก server; let_go = ที่ลบถาวรที่นี่แล้ว server ยังอาจมี: `lacks` = ไม่มีที่นี่และไม่ใช่ที่ลบ,
  `wants` = ควร list เมื่อเจอ (`lacks` หรือเป็นตัวแทน); drafts = ที่ข้อความเปลี่ยนได้ในที่, mailboxes = แต่ละ mailbox อ่านถึงไหน (ให้ survey)
- เมลที่อยู่ที่นี่ที่เดียวไม่มีชื่อบน server จึงไม่มี change set ไหนแตะ ยกเว้นตัวแทนใน Sent ที่ให้ที่แก่สำเนาของ server (ข้างบน)

## สำเนา draft ที่ upload ทิ้งไว้ (`store/strays.rs`)

upload ที่แจกไปแล้วอาจถึง server ไม่ว่าคำตอบจะมาหรือไม่ (connection หลุด, server ล้มหลังเก็บ, Ore ปิด) และ draft อาจถูกส่งหรือทิ้งไป
แล้วเมื่อสำเนานั้นถูก list. `servers.strays` จึงจำ upload *แต่ละครั้ง* (`UploadTry`: account, draft id, Message-ID ที่ครั้งนั้นใช้คนเดียว: `DraftSave::stamp_of_try`)
ตั้งแต่ถูกแจก ลง disk ด้วย (`stray`):

- `Awaited { since }` — กำลังไป: `Saved` บอกชื่อสำเนาแล้ว หรือ `Refused` ว่าไม่มี → ลืม
- `InDoubt { since }` — ไม่เคยได้คำตอบ (`Later`, `lose_answers`, Ore ปิดก่อน): ครั้งถัดไปได้คำตอบก็ยังไม่ลืม เพราะแต่ละครั้งอาจ
  ทิ้งไว้ฉบับหนึ่ง. ลืมเมื่อ Drafts (หรือทั้ง account) ถูกอ่านถึงปัจจุบันหลังจากนั้นหนึ่งชั่วโมง (`settle_strays`, `Syncing::finished` เรียก): ถ้ามี
  สำเนามันถูก list ไปแล้ว. นับจากการอ่านไม่ใช่จากปฏิทินอย่างเดียว — ปิด Ore ไปสองเดือนสำเนาก็ยังถูกจำได้ และตารางไม่โตเพราะทุกแถวจบที่การอ่าน
- เลยจากนั้น สำเนาที่ถือ draft id เดียวกันคือฉบับที่แก้ที่อื่น ไม่ถูกลบ — เหตุที่ไม่จำไว้นาน ๆ เผื่อไว้: ลบงานของผู้ใช้แย่กว่ามี draft ซ้ำ.
  draft ของ Ore เครื่องอื่นไม่มีทางถูกนับเป็นของที่นี่: take up แล้วได้ draft id ใหม่ (`Draft::take_up`) id หนึ่งจึงเป็นของเครื่องเดียว
- รู้จักสำเนาจากอะไร (`strayed`) — server ที่ให้ชื่อใหม่เมื่อ draft เปลี่ยน: draft id. server ที่แก้ในที่ (Outlook): Message-ID ของครั้งที่สงสัยเท่านั้น เพราะ draft id
  ติดอยู่กับสำเนาที่ถูกเขียนต่อที่อื่นซึ่ง Ore ปล่อยไว้แล้วลืมชื่อ (`Elsewhere`) ถ้าดู draft id มันจะถูกลบในฐานะของตกค้างของ upload อื่น; และ Exchange อาจไม่เก็บ draft id เลย
  ([header `X-` ถูกจำเมื่อเมลถูกส่งถึงเท่านั้น](https://learn.microsoft.com/en-us/exchange/client-developer/exchange-web-services/how-to-provision-x-headers-by-using-ews-in-exchange)).
  ถ้า server เปลี่ยน Message-ID ด้วย → เหลือ draft ซ้ำหนึ่งฉบับ ไม่มีอะไรหาย. ที่ยังพลาดได้: สำเนาที่คำตอบหายแล้วถูกเขียนต่อที่อื่นก่อน Ore เห็นมันครั้งแรก ยังนับเป็นของ Ore
