---
sources:
  - crates/ore-sync/src/imap.rs
---

# Session IMAP (`ore_sync::imap`)

เกี่ยวข้อง: [Sync ต่อ account](account-sync.md), [คุยกับ mail server](../accounts/connections.md)

`ImapSession<D: Dial>` คือ `Session` ของ account ที่เก็บเมลบน IMAP: อ่านทีละ mailbox (`SyncScope::Mailbox`; `Account` =
Refused), ชื่อเมลบน server = `<mailbox>:<uidvalidity>:<uid>` (`names::Name`, อ่านจากขวาเพราะชื่อ mailbox มี `:` ได้) —
เมลที่ย้ายจึงได้ชื่อใหม่

- **connection (`link`)** — `Dial` ทำ connection ที่เข้ารหัสและ sign in แล้ว (`ImapServer`: TLS หรือ STARTTLS ตาม `Server`,
  รหัสผ่านอ่านจาก keychain ผ่าน `Credentials` ก่อนต่อทุกครั้ง ไม่ค้างใน memory); ทำเมื่อใช้ครั้งแรกแล้วเก็บไว้; ตัวที่เก็บไว้หลุด
  (server ตัด connection ที่นิ่ง) → ทำใหม่แล้วทำ call ซ้ำ *ครั้งเดียว* บอก call ว่าเป็นครั้งที่สอง (connection ใหม่ที่หลุดไม่ลองซ้ำ);
  Closed/LetGo (BYE)/Garbled/TooLarge ทิ้ง connection (ไม่รู้ว่าคำตอบถัดไปเริ่มตรงไหน); mailbox ที่เลือกอยู่จำไว้ (`Choose::AsItWas` ไม่
  SELECT ซ้ำ, sync ใช้ `Afresh` เพื่อได้ HIGHESTMODSEQ ของตอนนี้); mailbox ที่เมลถูกเอ่ยชื่ออยู่เลือกด้วย `Link::open` ที่เดียว
  (`perform`, การลบ, `refetch`, `source`): SELECT ที่ถูกปฏิเสธแปลว่าหายไป (`None`) เฉพาะเมื่อ LIST ไม่มี mailbox นั้นแล้ว; ยังมีอยู่ →
  `Refused` เพราะไม่รู้ว่าในนั้นเป็นอย่างไร จึงไม่มีการเปลี่ยนไหนถูกนับว่าทำแล้วทั้งที่ server ไม่ได้ทำ
- **error (`failure`)** — ที่เดียวที่บอกว่า NO/BAD/BYE แปลว่าอะไร ใช้ทั้งตอน sign in (`sign_in_failure`) และทุก command (`failure`)
  เพราะ `Refused` ย้อนการเปลี่ยนของผู้ใช้ และ `SignInRefused` ขอรหัสผ่านใหม่ จึงห้ามพูดกับ server ที่แค่ไม่ว่าง: ดู code ก่อน
  (`AUTHENTICATIONFAILED`… → `SignInRefused`, `UNAVAILABLE`/`INUSE`/`LIMIT` → `Unavailable`, `THROTTLED` → `RateLimited`)
  ไม่บอก → ดูคำ เพราะ Gmail ตอบ `NO [ALERT] Too many simultaneous connections`/`System Error` (→ `Unavailable`) และ
  `Account exceeded command or bandwidth limits` (→ `RateLimited`) ไม่มี code ที่ตรง; BYE และตอน sign in: `[OVERQUOTA]` =
  `RateLimited`, `[SERVERBUG]` = `Unavailable`; ที่เหลือ: BYE/หลุด → `Unavailable`, NO ตอน sign in → `SignInRefused`, NO/BAD ของ
  command (รวม `[OVERQUOTA]` ของ APPEND และ `[SERVERBUG]` ของ SELECT) → `Refused`; ไม่มีรหัสผ่าน → `NoCredentials`; อ่านไม่ออก →
  `Garbled`
- **mailbox (`folders`)** — SPECIAL-USE ก่อน (`\Sent \Drafts \Archive \Junk \Trash \All \Flagged`), INBOX ตามชื่อ, แล้วชื่อที่ใช้กัน
  ทั่วไปที่ชั้นบนสุด (Sent Messages, Deleted Items, Spam …); role ละไม่เกินหนึ่ง mailbox; `\Noselect`/`\NonExistent`/ชื่อที่
  ไม่ใช่ UTF-8 ข้าม; ไม่มี INBOX = Garbled; อ่านตามลำดับ Inbox, Sent, Drafts, Archive, ของผู้ใช้, Junk, Trash (All Mail กับ
  Flagged ไม่อ่าน: เป็นสำเนาของที่อื่น)
- **cursor (`names::Cursor`)** — `imap1 <validity> <next> <modseq> <oldest> <unlisted|->`: UIDVALIDITY ที่อ่าน, UID ถัดจากเมล
  ใหม่สุดที่เจอ, mod-sequence (`ModSeqs`), UID เก่าสุดที่อ่านย้อนถึง, UID ที่เจอแล้วแต่ยังไม่ list (เขียนเป็น range); cursor ที่อ่าน
  ไม่ออกหรือ UIDVALIDITY เปลี่ยน → `reset` แล้วอ่านใหม่. cursor ไปไม่เกินสิ่งที่อ่านมาจริง ไม่ใช่เลขที่ SELECT บอก: Gmail นับการเปลี่ยน
  ใน UIDNEXT/HIGHESTMODSEQ ก่อนที่ SEARCH/FETCH จะเห็น ตั้งตามเลขนั้นคือข้ามเมลหรือ flag นั้นไปตลอด. `next` จึงไม่ดู UIDNEXT และ
  mod-sequence ตามหลังหนึ่ง pass: `<read>/<said>` = อ่านครบถึงไหน / mailbox บอกว่าอยู่ไหนเมื่อ pass ก่อน (เท่ากันเขียนเลขเดียว,
  ไม่มี = `-`) การเปลี่ยนหนึ่งจึงถูกอ่านสอง pass แล้ว mailbox ที่บอกเลขเดิมสองครั้งไม่ถูกอ่านอีก
- **sync (`reading`)** — ครั้งแรก `UID SEARCH ALL` เอา 200 ฉบับใหม่สุด (ที่เก่ากว่ารอ Load Older; `reached_end` เมื่ออ่านถึง UID 1);
  อ่านย้อน (`older`): `UID SEARCH UID 1:<oldest−1>` เอา 50 ฉบับใหม่สุด, `oldest` ลงไปที่ UID ต่ำสุดที่ list (หรือ 1 เมื่อไม่เหลือ
  ข้างล่าง); UIDVALIDITY เปลี่ยนหรือ cursor อ่านไม่ออก → ชุดว่าง;
  ครั้งต่อไป `UID SEARCH UID <next>:4294967295`; ที่เจอ list ใหม่สุดก่อนครั้งละ 50 (`more` จนหมด); จบ pass: ชื่อที่ store มีแต่อยู่
  mailbox/UIDVALIDITY อื่น → vanished, `UID SEARCH UID <ที่มี>` อันที่ไม่อยู่ → vanished, flag:
  CONDSTORE อ่านเฉพาะที่เปลี่ยนตั้งแต่ `ModSeqs::read` (`CHANGEDSINCE`; mailbox ไม่เปลี่ยน = ไม่อ่าน; ยังไม่มี = อ่านทั้งหมด),
  ไม่มี CONDSTORE อ่านทั้งหมด
- **อ่านใหม่ (`refetch`)** — mailbox ที่หายไป → เมลของมัน vanished; ที่ server ไม่ยอมเปิด → `Refused` ให้เมลที่นี่คงไว้
- **list โดยไม่อ่านทั้งฉบับ** — FETCH `UID FLAGS INTERNALDATE BODYSTRUCTURE` + header field ที่แถวใช้ (รวม `LIST-ID LIST-POST
  LIST-UNSUBSCRIBE PRECEDENCE AUTO-SUBMITTED` ที่บอกหมวดของเมล) → `ore_mime::listing::listed`
  (ไฟล์แนบจาก BODYSTRUCTURE, ขนาด base64 นับแบบที่ decode แล้ว); preview จาก `BODY.PEEK[<part>]<0.4096>` (HTML 16384)
  command เดียวต่อ part ที่อยู่ตำแหน่งเดียวกัน; received = INTERNALDATE (ไม่มี → Date); เมลที่ BODYSTRUCTURE อ่านไม่ออก → FETCH
  ซ้ำเฉพาะฉบับที่ยังไม่ได้อ่านโดยไม่ขอโครง แล้ว list จาก header: ไม่มี preview, `Attachments::Unlisted` (มีไฟล์ไหมดูจาก Content-Type)
  จนอ่านทั้งฉบับ — ฉบับอื่นใน batch ไม่เสียอะไร
- **ทำ call (`changing`)** — ทีละ mailbox; ชื่อใต้ UIDVALIDITY เก่าหรือใน mailbox ที่หายไปข้าม (sync ครั้งหน้าบอกเอง); STORE
  +/− flag แล้วย้ายเมื่อ `Refile::To` มีที่เดียว (labels/หลายที่ = Refused); ชื่อใหม่จาก COPYUID (UIDPLUS), ไม่มี = sync เห็นเมล
  ออกจากที่หนึ่งเข้าอีกที่; ไม่มี MOVE = COPY แล้วลบ — ลองซ้ำ (`tries > 1` หรือ connection หลุดกลางทาง) หาสำเนาที่ครั้งก่อนทำไว้
  ด้วย Message-ID และขนาด (SEARCH HEADER หาแค่ text ข้างใน จึงตรวจ id ทั้งตัวของทุกอันที่เจอ; ขนาดแยกสำเนาจากเมลอื่นที่ id เดียวกัน
  เช่นเมลที่ส่งถึงตัวเองใน Inbox กับใน Sent; สำเนาหนึ่งคู่กับต้นฉบับเดียวตลอด call ไม่ว่าต้นฉบับอยู่ mailbox ไหน: `Copies`) จึงไม่ copy
  ซ้ำและไม่ลบต้นฉบับที่ไม่มีสำเนาจริง; DeleteForever = `\Deleted` + UID EXPUNGE เฉพาะที่ขอ
- **ค้น (`searching`)** — ทีละ mailbox ตามลำดับที่ sync อ่าน (All Mail/Flagged ไม่ค้น: เป็นสำเนาของที่อื่น; `AllMail` ไม่รวม
  Junk/Trash), ด้วย key ที่ query กลายเป็น (`UID SEARCH`): กลุ่มคำละ key (OR ระหว่างคำในกลุ่ม), คำ → `TEXT`/`FROM`/`TO`/`CC`/
  `SUBJECT`, คำที่เอาออก → `NOT`, วันที่ → `SINCE`/`BEFORE` เป็นวันใน `tz` (ใกล้สุดที่ IMAP ทำได้), `UNSEEN`/`SEEN`,
  `FLAGGED`/`UNFLAGGED`; ไฟล์ → `Refused` (IMAP ไม่มี key ให้); หน้าละไม่เกิน `limit` hit ใหม่ต่อ mailbox ใหม่สุดก่อนตาม UID,
  hit ที่ Ore มีมาด้วยฟรี; hit ที่เลย UID ที่ sync อ่านถึงซึ่ง Ore ไม่มีปล่อยให้ sync, mailbox ที่ UIDVALIDITY ไม่ตรงกับที่ sync อ่าน
  ข้ามจน sync อ่านใหม่; mailbox ที่ server ไม่ยอมค้นข้ามไป เว้นแต่ไม่ยอมเลยสักที่ (→ `Refused`); token = `imap-search1` แล้ว
  บรรทัดละ mailbox ที่ยังมีอีก `<validity> <below> <mailbox>`
- **draft** — APPEND ลง Drafts พร้อม flag + `\Draft` ลงวันที่ที่ save; ชื่อจาก APPENDUID, ไม่มี → เมลใหม่สุดที่ Message-ID ตรงกัน;
  แล้วลบสำเนาที่มันแทน (ที่หายไปแล้วข้าม; mailbox ของสำเนานั้น server ไม่ยอมเปิด → `Refused` ก่อน APPEND ไม่ให้มีสองฉบับ);
  ลองซ้ำ (connection หลุดหลัง APPEND หรือ `tries > 1`) → หาด้วย Message-ID ใน Drafts ก่อน: เก็บไว้แล้วก็ไม่ APPEND อีก
- **ส่งเมล (`ImapTransport<S: Submission, D: Dial>`)** — `send` ผ่าน SMTP (`smtp::submit`): connection ใหม่ต่อฉบับ (Ore ส่งไม่
  บ่อย, connection ที่เก็บไว้มีแต่จะเจอ server ที่ตัดทิ้ง) TLS หรือ STARTTLS ตาม `Servers.smtp` (`SmtpServer`), sign in ด้วย
  `Credentials`, QUIT เมื่อ connection ยังคุยกันรู้เรื่อง (server ตอบรับ/ปฏิเสธ, ตรวจไม่ผ่านก่อนพูด); คำตอบ → `ServerError`:
  หลุด → `Unavailable`, 530/534/535 → `SignInRefused`, 4xx (MAIL/RCPT/หลังข้อความ/AUTH 454) → `Unavailable`, 5xx/
  Unsupported/Unsendable/TooLarge → `Refused`, อ่านไม่ออก → `Garbled`, ไม่มีคำตอบหลังข้อความ → `SendError::Uncertain`;
  `file_sent` ผ่าน IMAP `Link` ของตัวเอง (ทำเมื่อ file ครั้งแรกแล้วเก็บไว้, หลุดทำใหม่ครั้งเดียว): SELECT Sent → หา Message-ID
  (ตรวจ id ทั้งตัว) → ไม่มีจึง APPEND สำเนา `adding_bcc` พร้อม `\Seen` ลงวันที่จาก Date
- **watch (`ImapWatch<D: Dial>`)** — connection ของตัวเอง (dial เมื่อเริ่ม บน thread ของ watch), ลงทะเบียน `HangUp` กับ
  `WatchHandle`, ไม่มี IDLE → `Unsupported`; หา Inbox ด้วย `LIST "" INBOX` (ชื่อตามที่ server สะกด — ตรงกับ scope ของ session) →
  EXAMINE → บอกข่าวของ scope หนึ่งครั้ง (เมลที่มาระหว่าง pass อ่าน mailbox กับ watch เริ่มอยู่ในนั้นแล้ว IDLE ไม่บอก) →
  `idle(9 นาที)` วนจนถูกหยุด (ต่ออายุก่อน 30 นาทีที่ server รอ และก่อน router ลืม connection ที่เงียบ); EXISTS/EXPUNGE/
  FETCH = ข่าวของ `SyncScope::Mailbox(INBOX)`; error → `Failed(failure(error))`; ถูกหยุดระหว่างรอ → `Stopped` ไม่ใช่ error ของ
  connection ที่ถูกวางสาย. watch แค่ Inbox: connection หนึ่งรอได้ mailbox เดียว และเมลมาที่นั่น — ที่อื่นรอ full pass
- **Gmail ผ่าน IMAP (`imap::gmail`, `GmailImapSession<D: Dial>`)** — account Gmail ที่ sign in ด้วย app password
  (`Provider::GmailImap`) อ่านเหมือน Gmail API: scope เดียว `SyncScope::Account`, `Organization::Labels`, เมลฉบับเดียวต่อข้อความ
  (ไม่ซ้ำใน Inbox/Important/label) และ Archive = เอา `\Inbox` ออก. server ที่ไม่มี X-GM-EXT-1 → `Refused` ("isn’t Gmail’s")
  - ที่ (`places::Places`) — folder ตาม SPECIAL-USE เท่านั้น (ไม่เดาจากชื่อ: label ชื่อ "Archive" ของผู้ใช้เป็น Custom) +
    `\Important`; folder ที่เก็บเมลจริงคือ All Mail, Trash, Spam (`Folder`) ไม่มี All Mail (ปิด Show in IMAP) → `Refused`
    ที่บอกให้เปิด; label ของเมล → mailbox ที่ file (`filed`: `\Inbox` → INBOX, `\Important`, `\Sent`, `\Draft`, label
    ของผู้ใช้ตามชื่อ folder; `\Starred` เป็น flag; Trash/Spam file ใน folder ของมันเอง); label ที่ไม่รู้จัก → LIST ใหม่ครั้งเดียว
    ยังไม่รู้จักก็จำไว้ว่าซ่อนจาก IMAP (`hidden`) ไม่ถามอีก; mailbox → สิ่งที่พูดกับ Gmail (`said`: label, folder Trash/Spam,
    หรือ `Fixed` ที่ Gmail file เองเช่น Sent/Drafts/All Mail/Starred)
  - cursor (`cursor::AccountCursor`) — `gmail-imap2` แล้วบรรทัดละ label ที่ Gmail แสดงตอนที่อ่าน (`label <folder>`) และบรรทัดละ
    folder `<all|trash|spam> <cursor ของ IMAP> <ชื่อ folder>`; folder ที่ชื่อเปลี่ยนหรือ UIDVALIDITY เปลี่ยน → อ่าน folder นั้นใหม่
    (ชื่อเก่า vanished) ที่เหลือคงไว้. เมล file ตามชื่อ label และ Gmail ไม่นับว่าเมลเปลี่ยนเมื่อ label ถูกเปลี่ยนชื่อหรือเปิด Show in
    IMAP กลับ → มี label ที่ไม่เคยเห็น (`see_labels`) = อ่าน flag/label ของทุกฉบับที่มีอีกรอบเดียว ไม่ใช่ reset; cursor `gmail-imap1`
    ยังอ่านได้ ถือว่าไม่เคยเห็น label ไหน. label ที่เปลี่ยนชื่อเป็น mailbox ใหม่ที่นี่ (LIST ไม่มี id ให้รู้ว่าเป็นอันเดิม)
  - อ่าน (`reading`) — แต่ละ pass SELECT ทุก folder ใหม่ (HIGHESTMODSEQ ของตอนนี้) แล้ว list ครั้งละ folder ละ batch
    (All Mail ก่อน) พร้อม `X-GM-LABELS X-GM-THRID`; `thread_hint` = X-GM-THRID เป็นเลขฐาน 16 (ตัวเดียวกับ `threadId` ของ
    Gmail API); จบ pass ตรวจ label/flag ที่เปลี่ยน (CHANGEDSINCE) → `placements` + `flags`; `older` อ่านย้อน folder แรกที่ยังไม่ถึงต้น;
    Trash/Spam ที่ Gmail ไม่ยอมเปิดหรือเปิดไม่ได้ตอนนี้ทั้งที่ connection ยังอยู่ (`Closed`) → อ่านที่เหลือต่อ cursor ของมันคงเดิมและ
    เมลของมันไม่ vanished; All Mail เปิดไม่ได้ = sync ล้ม
  - ทั้ง account เป็นอย่างไร (`surveying`) — FETCH `(UID FLAGS X-GM-LABELS)` ของแต่ละ folder เฉพาะที่ Ore อ่านย้อนถึง (`oldest`
    ถึง `next` ครั้งละ 5,000 UID) + ฉบับเก่ากว่านั้นที่มีอยู่แล้วหรือติดดาว: ราวร้อยกว่า byte ต่อฉบับ ไม่ใช่ทั้ง account; `lacking` =
    ที่ควรมีแต่ไม่มี นอกจากที่เจอแล้วรอ list; Gmail ไม่บอกหมวดผ่าน IMAP (`category: None` ไม่ใช่ความต่าง); เปิดทุก folder ให้ได้ก่อน
    ถามอะไร folder ไหนเปิดไม่ได้ = ไม่บอกอะไรเลย เพราะฉบับที่ไม่ถูกเอ่ยถึงแปลว่าหายไป
  - เปลี่ยน (`changing`) — `Steps::of(work)`: flag, label ที่ใส่/เอาออก, folder ที่ย้ายเข้า (Trash/Spam), ออกจาก Trash/Spam;
    ทีละ folder: label → `uid_store_labels`; เข้า Trash/Spam → MOVE (COPYUID ให้ชื่อใหม่); ออก → MOVE ไป INBOX แล้วหาชื่อใหม่ใน
    All Mail จาก UIDNEXT เดิมด้วย X-GM-MSGID (ไม่ค้น: index ของ Gmail ช้า) แล้วใส่ label ที่ขอ และเอา `\Inbox` ออกถ้าไม่ได้ขอ;
    `DeleteForever` = MOVE ไป Trash แล้วหาด้วย X-GM-MSGID แบบเดียวกันและ EXPUNGE ที่นั่น (ใน Trash/Spam EXPUNGE เลย);
    connection หลุดหลัง MOVE หรือ Gmail ย้ายแล้วแต่ปลายทางยังไม่แสดง (`moving::Underway`): session จำ X-GM-MSGID และ UIDNEXT ของ
    ปลายทางไว้ตั้งแต่ก่อนย้ายจน call เสร็จ ลองซ้ำจึงหาเมลเจอที่ปลายทางแล้วทำต่อจนจบ. ที่ไม่เจอบอกเหตุ (`Astray`): `Unseen` (ย้ายแล้ว
    ยังไม่เคยเห็นที่นั่น) → `Unavailable` ให้ลองใหม่จนครบ `LOOKS` (5) ครั้งแล้วจึง `Refused`; `Left` (เคยเห็นแล้วหายไป) → ลบถาวรคือเสร็จ;
    `Unknown` (เปิด Ore ใหม่ ไม่มีอะไรให้จำ และชื่อเดิมไม่บอกอะไรแล้ว) → `Refused` ไม่ใช่ "ทำแล้ว" ให้ sync ถัดไปบอกว่าเมลอยู่ไหน
  - draft (`filing`) — APPEND ลง Drafts แล้วหาชื่อใน All Mail จาก UIDNEXT เดิมด้วย Message-ID, ลบสำเนาที่มันแทนถาวร; ยังไม่เห็น →
    `Unavailable` และ session จำว่า Gmail รับไปแล้ว (`Filing::Taken`) ครั้งหน้าจึงหาอย่างเดียวไม่ APPEND ซ้ำ; ไม่รู้ว่าถึง Gmail ไหม
    (`Asked`) → หาก่อน ไม่เจอจึง APPEND อีก; session ใหม่มีแต่ SEARCH ของ Gmail ซึ่ง index ตามหลัง
  - ค้น (`searching`) — `X-GM-RAW` ด้วยคำค้นแบบ Gmail API (`gmail::query::words`) ใน All Mail (+ Trash/Spam เมื่อค้นทุกที่),
    mailbox ที่เลือก = `X-GM-LABELS` ของมันใน All Mail; conversation = `X-GM-THRID` จาก hint (ไม่มี → Message-ID)
  - `GmailImapTransport` — ส่งผ่าน `smtp.gmail.com` ซึ่ง file ใน Sent เอง (`keeps_sent`, `file_sent` ไม่ทำอะไร)
  - watch (`watching`, `GmailImapWatch`) — IDLE บน All Mail (เมลที่เข้าและที่ส่ง) ได้ข่าวทันที แต่ที่นั่น Gmail ไม่บอกถึงเมลที่ลง
    Trash/Spam และบางครั้งไม่บอก flag/label ที่เปลี่ยนที่อื่น จึงถามด้วยบน connection เดียวกันตาม `Pace`: STATUS ของ Trash และ Spam
    แล้ว EXAMINE All Mail ใหม่ (จำนวนเมล, UIDNEXT, HIGHESTMODSEQ) อะไรขยับ = ข่าวของ `SyncScope::Account`; รอทีละช่วง 1 s เพื่อให้
    `set_pace` ที่ถี่ขึ้นถามได้เลยโดยไม่ต่อใหม่. สิ่งที่ IDLE บอกแล้วเป็นข่าวอีกครั้งตอนถาม (ตั้งใจ: อ่านรอบสองเก็บสิ่งที่ Gmail นับ
    ก่อนแสดง); Trash/Spam ที่ปิด Show in IMAP หรือไม่ยอมตอบถูกข้าม, บอกว่าถามถี่ไป (`RateLimited`) = watch จบ รอ full pass ถัดไป
- **test** — `testing::TestServer`: IMAP server ใน memory ที่เก็บ mailbox, UID, flag, mod-sequence จริง และพูดกับ `Client`
  ตัวเดียวกับของจริงผ่าน connection ใน memory (เอา capability ออกได้ทีละตัว, ตัด connection ที่ command ถัดไปหรือหลังทำ command
  ที่ระบุเสร็จ (`hang_up_after`), ปฏิเสธ command ที่ระบุด้วยคำที่ให้ รวม BYE (`turn_down`), ให้ mailbox นับการเปลี่ยนก่อนที่จะแสดง
  (`fall_behind`/`catch_up`), ไม่ยอมเปิด mailbox, ปฏิเสธบรรทัดที่ยาวเกิน 8 KB, เขียน BODYSTRUCTURE ซ้อนจริงรวมเมลที่แนบมาหรือแบบที่
  อ่านไม่ออก (`garble_structure`), เปลี่ยนรหัสผ่าน, ให้เลขใหม่,
  `TestServer::gmail()` เป็นของ Gmail (All Mail/Trash/Spam เก็บเมลพร้อม label, folder ของ label แสดง All Mail ใต้ label
  นั้น และสิ่งที่ย้ายหรือ APPEND เข้าไปลง All Mail พร้อม label; FETCH/STORE/SEARCH ของ X-GM-EXT-1; `rename_label` ไม่ขยับ
  mod-sequence อย่าง Gmail);
  สิ่งที่เกิดระหว่าง IDLE ตาม script: `while_idle([Idle::Deliver/Flag/Expunge/Label/Quiet/Bye])` ทีละ IDLE, หมด script = วางสาย);
  มี test รอบเต็มกับ `MailStore` จริง (archive ที่นี่ → call → ชื่อใหม่ → sync: เมลเดิมอยู่ใน Archive ฉบับเดียว);
  `smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้แทนครั้งเดียว,
  วางสายหลังข้อความ) พูดกับ `ore_smtp::Client` ตัวจริง
