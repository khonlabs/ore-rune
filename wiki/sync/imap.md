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
  เครื่องตื่นหรือเปลี่ยน network → `Way::reopened()` (ใช้ร่วมกันทุก connection ของ account) ให้ call ถัดไปปล่อย connection ที่ทำไว้
  ก่อนหน้าโดยไม่ลอง: ของที่ตายไปขณะหลับดูเหมือนยังอยู่ และจะเงียบไปหนึ่งนาทีเต็มก่อนรู้;
  Closed/Garbled/TooLarge ทิ้ง connection (ไม่รู้ว่าคำตอบถัดไปเริ่มตรงไหน); mailbox ที่เลือกอยู่จำไว้ (`Choose::AsItWas` ไม่
  SELECT ซ้ำ, sync ใช้ `Afresh` เพื่อได้ UIDNEXT/HIGHESTMODSEQ ของตอนนี้); mailbox ที่เมลถูกเอ่ยชื่ออยู่เลือกด้วย `Link::open` ที่เดียว
  (`perform`, การลบ, `refetch`, `source`): SELECT ที่ถูกปฏิเสธแปลว่าหายไป (`None`) เฉพาะเมื่อ LIST ไม่มี mailbox นั้นแล้ว; ยังมีอยู่ →
  `Refused` เพราะไม่รู้ว่าในนั้นเป็นอย่างไร จึงไม่มีการเปลี่ยนไหนถูกนับว่าทำแล้วทั้งที่ server ไม่ได้ทำ
- **error** — sign in ถูกปฏิเสธ → `SignInRefused` ที่ถามรหัสผ่านจากผู้ใช้ เฉพาะเมื่อเป็นเรื่องรหัสผ่านจริง: `[AUTHENTICATIONFAILED]` ฯลฯ ใช่
  เสมอ, `[UNAVAILABLE]`/`[INUSE]` หรือคำว่าลองใหม่ทีหลัง/connection มากไป (`dial::PASSING`; หลาย server ตอบแค่คำ) → `Unavailable`,
  NO อื่น = ใช่; ไม่มีรหัสผ่าน → `NoCredentials`; `[LIMIT]` → `RateLimited`; หลุด/`[UNAVAILABLE]` → `Unavailable`; NO/BAD อื่น →
  `Refused`; อ่านไม่ออก → `Garbled`
- **mailbox (`folders`)** — SPECIAL-USE ก่อน (`\Sent \Drafts \Archive \Junk \Trash \All \Flagged`), INBOX ตามชื่อ, แล้วชื่อที่ใช้กัน
  ทั่วไปที่ชั้นบนสุด (Sent Messages, Deleted Items, Spam …) ชื่อที่น่าจะใช่ที่สุดก่อน ไม่ใช่ที่ server list ก่อน: iCloud ไม่บอก SPECIAL-USE
  และ client อื่นมักทิ้ง "Sent" ของตัวเองไว้ข้าง "Sent Messages" จริง (iCloud รู้จาก `XAPPLELITERAL`: `Naming`); role ละไม่เกินหนึ่ง mailbox; `\Noselect`/`\NonExistent`/ชื่อที่
  ไม่ใช่ UTF-8 ข้าม; ไม่มี INBOX = Garbled; อ่านตามลำดับ Inbox, Sent, Drafts, Archive, ของผู้ใช้, Junk, Trash (All Mail กับ
  Flagged ไม่อ่าน: เป็นสำเนาของที่อื่น)
- **mailbox ที่ account ยังไม่มี** — เซิร์ฟเวอร์จำนวนมากให้ account ใหม่มาแค่ Inbox แล้วรอให้ client สร้างที่เหลือ. `Session::mailboxes` จึงคืน
  Archive, Drafts, Junk, Sent, Trash ที่ไม่มีมาด้วย (`folders::missing`: ชื่อแบบ iCloud เมื่อเป็น iCloud, นำหน้าด้วย prefix ที่ NAMESPACE บอก
  เช่น `INBOX.`; ชื่อที่ mailbox อื่นใช้อยู่ไม่เสนอ) แล้ว server ได้มันจริงตอนมีเมลจะไปอยู่: `Link::filing_in` ทำก่อนแล้วค่อยสร้างเมื่อถูกปฏิเสธ
  เพราะไม่ใช่ทุก server ที่ตอบ `[TRYCREATE]`. **สร้างเฉพาะที่เสนอไว้เท่านั้น**: folder ของผู้ใช้ที่หายไปถูกลบจากที่อื่น สร้างใหม่ = ขัดสิ่งที่ผู้ใช้สั่ง
- **cursor (`names::Cursor`)** — `imap1 <validity> <next> <modseq|-> <oldest> <unlisted|->`: UIDVALIDITY ที่อ่าน, UID ที่เมลใหม่
  เริ่ม, mod-sequence ที่อ่าน flag ล่าสุด, UID เก่าสุดที่อ่านย้อนถึง, UID ที่เจอแล้วแต่ยังไม่ list (เขียนเป็น range); cursor ที่อ่าน
  ไม่ออกหรือ UIDVALIDITY เปลี่ยน → `reset` แล้วอ่านใหม่
- **`\Deleted` = ไม่มีแล้ว** — client จำนวนมาก (Thunderbird, Outlook, script) ลบด้วยการติด `\Deleted` แล้ว EXPUNGE ทีหลังหรือไม่เลย และ
  iCloud เองย้ายแบบ COPY + `\Deleted`: ทุก SEARCH จึงมี `UNDELETED` และ FETCH ที่ติดมาถูกข้าม; เอา `\Deleted` ออก = เมลกลับมา
- **sync (`reading`)** — ครั้งแรก `UID SEARCH UNDELETED` เอา 200 ฉบับใหม่สุด (ที่เก่ากว่ารอ Load Older; `reached_end` เมื่ออ่านถึง UID 1);
  อ่านย้อน (`older`): `UID SEARCH UID 1:<oldest−1> UNDELETED` เอา 50 ฉบับใหม่สุด, `oldest` ลงไปที่ UID ต่ำสุดที่ list (หรือ 1 เมื่อไม่เหลือ
  ข้างล่าง); UIDVALIDITY เปลี่ยนหรือ cursor อ่านไม่ออก → ชุดว่าง;
  ครั้งต่อไป `UID SEARCH UID <next>:4294967295`; ที่เจอ list ใหม่สุดก่อนครั้งละ 50 (`more` จนหมด); จบ pass เทียบสองทาง (`recheck`): ชื่อที่ store มีแต่อยู่
  mailbox/UIDVALIDITY อื่น → vanished, `UID SEARCH UID <ที่มีซึ่งเก่ากว่า oldest>,<oldest>:*` อันที่ไม่อยู่ → vanished, ที่อยู่แต่ Ore ไม่มี →
  list 50 ฉบับใหม่สุดใน pass นั้นเอง (ที่เหลือ pass ถัดไป). ทางที่สองจำเป็นเพราะ cursor เดินหน้าผ่าน UID ไปแล้ว: เมลที่ตอนนั้น server ยังไม่แสดง,
  ไม่ยอมบอก, หรือติด `\Deleted` อยู่ จะไม่มีวันถูกถามอีก; flag:
  CONDSTORE อ่านเฉพาะที่เปลี่ยนตั้งแต่ mod-sequence ของ pass ก่อน (`CHANGEDSINCE`; mailbox ไม่เปลี่ยน = ไม่อ่าน; ถอยหลัง เช่น server
  ที่กู้จาก backup = อ่านทั้งหมด), ไม่มี CONDSTORE อ่านทั้งหมด; mailbox ที่ถูกลบหลัง LIST → ชุดว่าง ให้ LIST ครั้งถัดไปบอก
- **อ่านใหม่ (`refetch`)** — mailbox ที่หายไป → เมลของมัน vanished; ที่ server ไม่ยอมเปิด → `Refused` ให้เมลที่นี่คงไว้
- **list โดยไม่อ่านทั้งฉบับ** — FETCH `UID FLAGS INTERNALDATE BODYSTRUCTURE` + header field ที่แถวใช้ (รวม `LIST-ID LIST-POST
  LIST-UNSUBSCRIBE PRECEDENCE AUTO-SUBMITTED` ที่บอกหมวดของเมล) → `ore_mime::listing::listed`
  (ไฟล์แนบจาก BODYSTRUCTURE, ขนาด base64 นับแบบที่ decode แล้ว); preview จาก `BODY.PEEK[<part>]<0.4096>` (HTML 16384)
  command เดียวต่อ part ที่อยู่ตำแหน่งเดียวกัน (server ไม่ยอม → ไม่มี preview); received = INTERNALDATE (ไม่มี → Date → epoch);
  FETCH ที่ถูกปฏิเสธทั้ง command ถามใหม่ทีละครึ่งจนเหลือฉบับที่ server อ่านไม่ได้จริง ซึ่งข้ามไป (`fetch_each`; ปฏิเสธทุกฉบับ = `Refused`); เมลที่ BODYSTRUCTURE อ่านไม่ออก → FETCH
  ซ้ำเฉพาะฉบับที่ยังไม่ได้อ่านโดยไม่ขอโครง แล้ว list จาก header: ไม่มี preview, `Attachments::Unlisted` (มีไฟล์ไหมดูจาก Content-Type)
  จนอ่านทั้งฉบับ — ฉบับอื่นใน batch ไม่เสียอะไร
- **ทั้ง account เป็นอย่างไร (`surveying`)** — ต่อ mailbox: `UNSEEN UNDELETED`, `FLAGGED UNDELETED`, `UNDELETED` → `Standing` ของทุกฉบับ
  (IMAP ไม่จัดหมวด: `category: None`); ให้ flag ที่ server เปลี่ยนแต่ไม่เคยบอกผ่าน mod-sequence ไม่ผิดค้าง; `lacking` = ที่ติด flag แต่
  Ore ไม่มี (เก่ากว่าที่อ่านย้อนถึง) เว้น Junk/Trash ให้ Flagged ครบ; mailbox ที่ server ไม่ยอมเปิด → เมลของมันอยู่ใน `unsaid`
- **ทำ call (`changing`)** — ทีละ mailbox; ชื่อใต้ UIDVALIDITY เก่าหรือใน mailbox ที่หายไปข้าม (sync ครั้งหน้าบอกเอง); server ปฏิเสธ
  ทั้ง command เพราะเมลบางฉบับถูกลบหรือย้ายจากที่อื่นไปแล้ว (Dovecot, iCloud: "no longer exist") → ดูว่าฉบับไหนยังอยู่แล้วทำเฉพาะนั้น
  (`on_those_there`; อยู่ครบ = ปฏิเสธจริง, ไม่เหลือ = เสร็จแล้ว): ไม่งั้นหนึ่งฉบับที่หายทำให้ทุกฉบับที่เลือกเด้งกลับ; keyword ที่ mailbox
  ไม่เก็บ (`PERMANENTFLAGS`: `$Forwarded` บน iCloud) ไม่ขอ; STORE +/− flag แล้วย้ายเมื่อ `Refile::To` มีที่เดียว (labels/หลายที่ = Refused); ชื่อใหม่จาก COPYUID (UIDPLUS), ไม่มี = sync เห็นเมล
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
- **draft** — APPEND ลง Drafts (ไม่มีก็สร้าง) พร้อม flag + `\Draft` ลงวันที่ที่ save; ชื่อจาก APPENDUID, ไม่มี → เมลใหม่สุดที่ Message-ID ตรงกัน;
  แล้วลบสำเนาที่มันแทน (ที่หายไปแล้วข้าม; mailbox ของสำเนานั้น server ไม่ยอมเปิด → `Refused` ก่อน APPEND ไม่ให้มีสองฉบับ);
  ลองซ้ำ (connection หลุดหลัง APPEND หรือ `tries > 1`) → หาด้วย Message-ID ใน Drafts ก่อน: เก็บไว้แล้วก็ไม่ APPEND อีก;
  เก็บฉบับใหม่แล้วแต่ลบฉบับเก่าไม่ได้ = เก็บแล้ว (บอกว่าปฏิเสธจะทำให้ Ore เก็บซ้ำไม่จบ; ฉบับเก่า sync เห็นเอง)
- **ส่งเมล (`ImapTransport<S: Submission, D: Dial>`)** — `send` ผ่าน SMTP (`smtp::submit`): connection ใหม่ต่อฉบับ (Ore ส่งไม่
  บ่อย, connection ที่เก็บไว้มีแต่จะเจอ server ที่ตัดทิ้ง) TLS หรือ STARTTLS ตาม `Servers.smtp` (`SmtpServer`), sign in ด้วย
  `Credentials`, QUIT เมื่อ connection ยังคุยกันรู้เรื่อง (server ตอบรับ/ปฏิเสธ, ตรวจไม่ผ่านก่อนพูด); คำตอบ → `ServerError`:
  หลุด → `Unavailable`, 530/534/535 → `SignInRefused`, 4xx (MAIL/RCPT/หลังข้อความ/AUTH 454) → `Unavailable`, 5xx/
  Unsupported/Unsendable/TooLarge → `Refused`, อ่านไม่ออก → `Garbled`, ไม่มีคำตอบหลังข้อความ → `SendError::Uncertain`;
  `file_sent` ผ่าน IMAP `Link` ของตัวเอง (ทำเมื่อ file ครั้งแรกแล้วเก็บไว้, หลุดทำใหม่ครั้งเดียว): SELECT Sent → หา Message-ID
  (ตรวจ id ทั้งตัว) → ไม่มีจึง APPEND (ไม่มี Sent ก็สร้าง) สำเนา `adding_bcc` พร้อม `\Seen` ลงวันที่จาก Date
- **watch (`ImapWatch<D: Dial>`)** — connection ของตัวเอง (dial เมื่อเริ่ม บน thread ของ watch), ลงทะเบียน `HangUp` กับ
  `WatchHandle`; LIST หา Inbox (ชื่อตามที่ server สะกด — ตรงกับ scope ของ session) และ mailbox อื่นที่ sync อ่าน →
  EXAMINE → บอกข่าวของ scope หนึ่งครั้ง (เมลที่มาระหว่าง pass อ่าน mailbox กับ watch เริ่มอยู่ในนั้นแล้ว IDLE ไม่บอก) →
  `idle(9 นาที)` วนจนถูกหยุด (ต่ออายุก่อน 30 นาทีที่ server รอ และก่อน router ลืม connection ที่เงียบ); EXISTS/EXPUNGE/
  FETCH = ข่าวของ `SyncScope::Mailbox(INBOX)`; error → `Failed(failure(error))`; ถูกหยุดระหว่างรอ → `Stopped` ไม่ใช่ error ของ
  connection ที่ถูกวางสาย. connection หนึ่งรอได้ mailbox เดียว: ที่อื่น (`Others`) ดูด้วย STATUS เทียบกับครั้งก่อน เพราะเมลที่ถูกย้ายออกจาก
  Inbox บนอุปกรณ์อื่นหายไปทันทีแต่จะโผล่ที่ใหม่เมื่ออ่านที่นั่น (เดิมรอ full pass ห้านาที) — มี LIST-STATUS (iCloud, Dovecot, Fastmail) →
  ดูทุก mailbox ทุกสองช่วงของ `Pace` (30/90 s) และทันทีที่มี EXPUNGE; ไม่มี → เฉพาะหลัง EXPUNGE และเฉพาะ mailbox ที่มี role.
  ดูครั้งแรกก่อน EXAMINE จึงไม่มีข่าวไหนหล่น; ข่าวของ Inbox ที่มากับคำตอบ STATUS นับด้วย. ไม่มี IDLE → ถาม STATUS ตาม `Pace` แทน (Gmail
  ผ่าน IMAP ที่ไม่มี IDLE → `Unsupported`)
- **Gmail ผ่าน IMAP (`imap::gmail`, `GmailImapSession<D: Dial>`)** — account Gmail ที่ sign in ด้วย app password
  (`Provider::GmailImap`) อ่านเหมือน Gmail API: scope เดียว `SyncScope::Account`, `Organization::Labels`, เมลฉบับเดียวต่อข้อความ
  (ไม่ซ้ำใน Inbox/Important/label) และ Archive = เอา `\Inbox` ออก. server ที่ไม่มี X-GM-EXT-1 → `Refused` ("isn’t Gmail’s")
  - ที่ (`places::Places`) — folder ตาม SPECIAL-USE เท่านั้น (ไม่เดาจากชื่อ: label ชื่อ "Archive" ของผู้ใช้เป็น Custom) +
    `\Important`; folder ที่เก็บเมลจริงคือ All Mail, Trash, Spam (`Folder`) ไม่มี All Mail (ปิด Show in IMAP) → `Refused`
    ที่บอกให้เปิด; label ของเมล → mailbox ที่ file (`filed`: `\Inbox` → INBOX, `\Important`, `\Sent`, `\Draft`, label
    ของผู้ใช้ตามชื่อ folder; `\Starred` เป็น flag; Trash/Spam file ใน folder ของมันเอง); label ที่ไม่รู้จัก → LIST ใหม่ครั้งเดียว
    ยังไม่รู้จักก็จำไว้ว่าซ่อนจาก IMAP (`hidden`) ไม่ถามอีก; mailbox → สิ่งที่พูดกับ Gmail (`said`: label, folder Trash/Spam,
    หรือ `Fixed` ที่ Gmail file เองเช่น Sent/Drafts/All Mail/Starred)
  - cursor (`cursor::AccountCursor`) — `gmail-imap1` แล้วบรรทัดละ folder `<all|trash|spam> <cursor ของ IMAP> <ชื่อ folder>`;
    folder ที่ชื่อเปลี่ยนหรือ UIDVALIDITY เปลี่ยน → อ่าน folder นั้นใหม่ (ชื่อเก่า vanished) ที่เหลือคงไว้
  - อ่าน (`reading`) — แต่ละ pass SELECT ทุก folder ใหม่ (UIDNEXT/HIGHESTMODSEQ ของตอนนี้) แล้ว list ครั้งละ folder ละ batch
    (All Mail ก่อน) พร้อม `X-GM-LABELS X-GM-THRID`; `thread_hint` = X-GM-THRID เป็นเลขฐาน 16 (ตัวเดียวกับ `threadId` ของ
    Gmail API); จบ pass ตรวจ label/flag ที่เปลี่ยน (CHANGEDSINCE) → `placements` + `flags`; `older` อ่านย้อน folder แรกที่ยังไม่ถึงต้น;
    Trash/Spam ที่ Gmail ไม่ยอมเปิด (`Closed`) → อ่านที่เหลือต่อ cursor ของมันคงเดิมและเมลของมันไม่ vanished; All Mail เปิดไม่ได้ = sync ล้ม
  - เปลี่ยน (`changing`) — `Steps::of(work)`: flag, label ที่ใส่/เอาออก, folder ที่ย้ายเข้า (Trash/Spam), ออกจาก Trash/Spam;
    ทีละ folder: label → `uid_store_labels`; เข้า Trash/Spam → MOVE (COPYUID ให้ชื่อใหม่); ออก → MOVE ไป INBOX แล้วหาชื่อใหม่ใน
    All Mail จาก UIDNEXT เดิมด้วย X-GM-MSGID (ไม่ค้น: index ของ Gmail ช้า) แล้วใส่ label ที่ขอ และเอา `\Inbox` ออกถ้าไม่ได้ขอ;
    `DeleteForever` = MOVE ไป Trash แล้วหาด้วย X-GM-MSGID แบบเดียวกันและ EXPUNGE ที่นั่น (ใน Trash/Spam EXPUNGE เลย);
    connection หลุดหลัง MOVE (`moving::Underway`): session จำ X-GM-MSGID และ UIDNEXT ของที่ปลายทางไว้ตั้งแต่ก่อนย้ายจน call เสร็จ
    ลองซ้ำจึงหาเมลเจอที่ปลายทางแล้วทำต่อจนจบ; เปิด Ore ใหม่แล้วไม่มีอะไรให้จำ (ชื่อเดิมใน Trash ไม่บอกอะไรแล้ว) → `Refused`
    ไม่ใช่ "ทำแล้ว" ให้ sync ถัดไปบอกว่าเมลอยู่ไหน; draft = APPEND ลง Drafts แล้วหาชื่อใน
    All Mail จาก UIDNEXT ด้วย Message-ID, ลบสำเนาที่มันแทนถาวร
  - ค้น (`searching`) — `X-GM-RAW` ด้วยคำค้นแบบ Gmail API (`gmail::query::words`) ใน All Mail (+ Trash/Spam เมื่อค้นทุกที่),
    mailbox ที่เลือก = `X-GM-LABELS` ของมันใน All Mail; conversation = `X-GM-THRID` จาก hint (ไม่มี → Message-ID)
  - `GmailImapTransport` — ส่งผ่าน `smtp.gmail.com` ซึ่ง file ใน Sent เอง (`keeps_sent`, `file_sent` ไม่ทำอะไร);
    `ImapWatch::all_mail` — IDLE บน All Mail (`\All`) ซึ่งมีทั้งเมลที่เข้าและที่ส่ง → ข่าวของ `SyncScope::Account`
- **test** — `testing::TestServer` (`bare(prefix)` = account ใหม่ที่มีแค่ Inbox): IMAP server ใน memory ที่เก็บ mailbox, UID, flag, mod-sequence จริง และพูดกับ `Client`
  ตัวเดียวกับของจริงผ่าน connection ใน memory (เอา capability ออกได้ทีละตัว, ตัด connection ที่ command ถัดไปหรือหลังทำ command
  ที่ระบุเสร็จ (`hang_up_after`), ไม่ยอมเปิด mailbox, ปฏิเสธบรรทัดที่ยาวเกิน 8 KB, เขียน BODYSTRUCTURE ซ้อนจริงรวมเมลที่แนบมา
  หรือแบบที่อ่านไม่ออก (`garble_structure`), เปลี่ยนรหัสผ่าน, ให้เลขใหม่,
  `TestServer::gmail()` เป็นของ Gmail (All Mail/Trash/Spam เก็บเมลพร้อม label, folder ของ label แสดง All Mail ใต้ label
  นั้น และสิ่งที่ย้ายหรือ APPEND เข้าไปลง All Mail พร้อม label; FETCH/STORE/SEARCH ของ X-GM-EXT-1);
  สิ่งที่เกิดระหว่าง IDLE ตาม script: `while_idle([Idle::Deliver/Flag/Expunge/Quiet/Bye])` ทีละ IDLE, หมด script = วางสาย);
  มี test รอบเต็มกับ `MailStore` จริง (archive ที่นี่ → call → ชื่อใหม่ → sync: เมลเดิมอยู่ใน Archive ฉบับเดียว);
  `smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้แทนครั้งเดียว,
  วางสายหลังข้อความ) พูดกับ `ore_smtp::Client` ตัวจริง
