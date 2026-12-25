---
sources:
  - crates/ore-net/src/stream.rs
  - crates/ore-imap/src
  - crates/ore-smtp/src
---

# คุยกับ mail server (`ore_net::stream`, `ore-imap`, `ore-smtp`)

ทุกอย่างในชั้นนี้ block และรันบน worker ของ account เท่านั้น; ไม่รู้เรื่องเมลของ Ore — session ใน `ore-sync` เป็นคนแปล

- **`ore_net::stream`** — `connect(host, port)` ใช้ address แรกที่ตอบ (ไม่เกิน 15 s ต่อ address, อ่าน/เขียนไม่เกิน 60 s ต่อครั้ง):
  ลองตามลำดับที่ระบบให้ address ถัดไปเริ่มเมื่อตัวก่อนล้มหรือเงียบครบ 250 ms (`HEAD_START`, RFC 8305 §5) — IPv6 ที่มีชื่อแต่ไปไม่ถึงจึงไม่
  ทำให้ทุก connection ช้าไป 15 s;
  `Plain` (ก่อน STARTTLS) → `secure()` จับมือ TLS ทันที (ทุกขั้นรอเท่าการอ่าน: server ที่หยุดกลางทางหรือเงียบไปถูกปล่อยเป็น
  Unreachable พร้อมประโยคจาก `broke`), `connect_secure` (TLS ตั้งแต่ byte แรก); TLS เป็น rustls (aws-lc-rs,
  TLS 1.2+) ตรวจ cert แบบเดียวกับ browser ของ OS (platform verifier); ไม่มี connection ที่ไม่เข้ารหัสไปถึงการ sign in
  เพราะ `Private` (marker trait) มีแค่ `Secure`; `ConnectError`: Unreachable (ไปไม่ถึง/หลุด) | Untrusted (ทำให้เป็นส่วนตัวไม่ได้:
  cert ผิด, server ไม่พูด TLS) — คนละเรื่องกันสำหรับผู้ใช้; `Wait` ให้ protocol รอนานกว่า 60 s โดยตั้งใจ (IDLE และคำตอบหลัง
  ข้อความทั้งฉบับ `MESSAGE_TIMEOUT` 10 นาที ทั้ง DATA ของ SMTP (RFC 5321 §4.5.3.2.6) และ APPEND ของ IMAP: server ตรวจ virus
  ก่อนตอบ), `broke` คือประโยคที่บอกว่า connection หลุดหรือเงียบเพราะอะไร; `Hang::hang_up_handle()` →
  `HangUp` ที่ส่งไป thread อื่นได้: `hang_up()` ปิด connection ทั้งสองทาง (`shutdown`) — การรอบน connection นั้นจบทันที.
  ทุก connection มี TCP keepalive (`KEEPALIVE`: เงียบ 60 s แล้วถามทุก 10 s, 4 ครั้ง) เพราะ IDLE รอเงียบได้เก้านาที:
  connection ที่ตายไปโดยไม่มีใครบอก (Wi-Fi เปลี่ยน, router ลืม) จึงจบในราวสองนาที ไม่ใช่ตอนต่ออายุ
- **`ore-imap`** — `Client<S: Read + Write>` ส่งทีละ command ด้วย tag ของมัน แล้วอ่านจนได้ผล เก็บ untagged data ที่มาระหว่างทาง;
  test ใช้ connection ที่ server พูดตาม script (`testing::Wire`) ไม่ออกเน็ต
  - **อ่าน** (`reader`) — ทีละ response ทั้งก้อน: บรรทัด + literal ทุกตัวที่บรรทัดประกาศ (`{n}`) ก่อน parse จึงไม่มีวันรอ
    connection กลาง parse; บรรทัดไม่เกิน 8 MiB, literal ไม่เกิน 256 MiB (เกิน = `TooLarge` ก่อนอ่าน). literal อ่านลง buffer ของตัวเอง
    แยกจากบรรทัด (`Received`) และ parser **ย้าย**มันออกมา: เมลทั้งฉบับจึงอยู่ใน memory ชุดเดียวจนถึง store
  - **parse** (`parse::Cursor`, `response`) — `Response`: Continue | Tagged | Untagged(`Data`); `Code` ที่ Ore ใช้มี type
    (UIDVALIDITY, HIGHESTMODSEQ, PERMANENTFLAGS, APPENDUID, COPYUID …, RFC 5530 → `SignInRefused`/`Unavailable`/`Limit`/
    `NonExistent`/`OverQuota`/`ServerBug`, ของ Gmail เอง `Throttled`; `[LIMIT]` คือที่ Yahoo ตอบเมื่อถามถี่ไป); ที่ไม่รู้จัก หรือรู้จักแต่ค่าข้างในอ่านไม่ออก = `Other(ชื่อ)`
    เพราะ code เป็นแค่คำอธิบาย คำตอบที่ตามมายังใช้ได้ และวงเล็บที่ไม่ได้เปิด code เป็นข้อความธรรมดา;
    list ซ้อนไม่เกิน 32 ชั้น, ค่าใน list ติดกันได้หรือห่างกันหลายช่องว่างได้ (address ใน envelope และ part ของ multipart ติดกัน,
    บาง server เว้นเกิน; ช่องว่างเกินระหว่างเลขของ SEARCH หรือท้ายบรรทัดก็ข้าม); ชื่อ mailbox เก็บเป็น bytes ตามที่ server เขียน (ใช้ส่งกลับ),
    `decode_name` (modified UTF-7) ไว้แสดงเท่านั้น; BODYSTRUCTURE → `Structure` (`structure`: Multipart | Single — ชนิด,
    parameter เป็น bytes ตามที่ส่งมา, Content-ID, transfer encoding, ขนาด, `Disposition`; ซ้อนไม่เกิน 24 ชั้น, ข้ามโครงของเมลที่แนบมา
    และ extension data, ทนช่องว่างระหว่าง part และ encoding เป็น NIL); item ใดก็ตามของ FETCH ที่อ่านไม่ออก = `FetchItem::Unreadable`
    และ response นั้นจบตรงนั้น (`Fetch::is_cut_short`: ไม่รู้ว่ามันจบตรงไหน) — เสียแค่เมลฉบับนั้น ไม่ใช่ connection เพราะ response ถูกอ่าน
    มาทั้งก้อนแล้ว: ถ้าถือว่าทั้งคำตอบ Garbled เมลฉบับเดียวจะทำให้ mailbox นั้น sync ไม่ผ่านตลอดไป; INTERNALDATE ที่ผิดรูปข้ามไปเฉย ๆ
  - **ส่ง** (`command`) — argument ของ Ore เองส่งตามนั้น, string quote ได้ก็ quote ไม่งั้นเป็น literal; literal รอ server พร้อม
    (`+`) เว้นแต่ไม่เกิน 4 KiB และ server รับเลย (LITERAL+ หรือ LITERAL-); ที่ใหญ่กว่ารอเสมอ เพราะ server ที่ไม่เอาต้องอ่านจนจบก่อนปฏิเสธ หรือตัด
    connection โดยไม่บอกเหตุ (RFC 7888 §4); server ปฏิเสธก่อน literal → ไม่ส่งต่อ (ข้อความไม่ไปเปล่า ๆ);
    literal ของ `Command` ยืมจากผู้เรียก ไม่ copy
  - **`append`** — ถามขีดจำกัดก่อน upload (RFC 7889): `APPENDLIMIT=<n>` ใน capability คือของทั้ง server, `APPENDLIMIT` เปล่า →
    `STATUS <mailbox> (APPENDLIMIT)` (NIL = ไม่จำกัด, 0 = ไม่รับเลย), ไม่มี → ไม่ถาม. ใหญ่เกิน = `MessageTooLarge { size, limit }` ที่บอกทั้งสอง
    ขนาด โดยไม่ส่ง byte ไหนของข้อความ และ connection ใช้ต่อได้
  - **ปลอดภัย** — greeting PREAUTH ไม่รับ (วิธีลอก STARTTLS); STARTTLS แล้วยังมี byte ค้างใน buffer = ผิด (ใครก็แทรกได้ก่อน
    เข้ารหัส); `sign_in` มีแค่บน `S: Private` (AUTHENTICATE PLAIN, SASL-IR ถ้ามี, ไม่งั้น LOGIN; LOGINDISABLED → Unsupported);
    `Command` ไม่มี `Debug` เพราะอาจมี password; capability ทิ้งแล้วถามใหม่หลัง STARTTLS และหลัง sign in เสมอ แม้ server
    บอกมากับคำตอบของ sign in: proxy หน้า iCloud อ่าน literal ผิดจนกว่าจะถูกถาม CAPABILITY หลัง sign in
  - **BYE** — server ลาก่อนปิด connection, ใน greeting หรือก่อนผล NO/BAD ของ command → `Error::LetGo(State)` ที่เก็บ code และคำของ
    BYE ไว้ (คำใน NO หลังมันไม่บอกอะไร เช่น Gmail `* BYE Temporary System Error` → `NO System Error`) เว้นแต่ผลนั้นบอกว่าไม่รับรหัส
  - **UID** — `UidSet` เป็น range ขึ้นเสมอ; "ตั้งแต่ n" เขียน `n:4294967295` ไม่ใช่ `n:*` (ที่ได้เมลใหม่สุดแม้เก่ากว่า n);
    ชุดที่ยาวถูกแบ่งที่เดียว (`UidSet::per_command`: ไม่เกิน 300 range ต่อ command ให้บรรทัดไม่เกิน 8 KB ที่ทุก server อ่าน — RFC 7162
    §4) ทุก command ที่เอ่ยถึง UID; `uid_fetch` เก็บเฉพาะ UID ที่ขอ (ข่าวของเมลอื่นที่มาระหว่างทางข้ามไป) และรวม FETCH หลายก้อนของเมลเดียว;
    `uid_move` (MOVE) และ `uid_copy` คืน `Moved` ทุกก้อนที่ server บอก; `uid_expunge` = `\Deleted` → UID EXPUNGE. ไม่มี UIDPLUS → EXPUNGE ได้แต่ทั้ง
    mailbox จึงปลด `\Deleted` ของฉบับที่เครื่องอื่นทำไว้ก่อน แล้วใส่คืนทีหลัง (RFC 4549 §4.2.4): ไม่งั้นลบฉบับเดียวแล้วของคนอื่นหายถาวรไปด้วย
  - **IDLE** (`client/idle`, RFC 2177) — `idle(renew)` หรือ `idle_while(stretch)` ที่รอทีละช่วงและถามก่อนแต่ละช่วงว่าจะ
    รอต่อไหม: ไม่มี IDLE ใน capability → Unsupported; รอ `+` แล้วรอ untagged data ใด ๆ หรือความเงียบจนครบเวลา (ดูด้วย `fill_buf`
    ใต้ read timeout ก่อนกิน byte ไหน จึงไม่ตัด response กลางทาง) → `DONE` → tagged OK; คืน data ที่ได้ยิน (capability ที่มา
    ระหว่างทางเรียนรู้ด้วย); server จบ IDLE เองก็รับ; BYE ระหว่างรอ → `LetGo` พร้อมเหตุผลทันที (server ปล่อยแล้ว ไม่ส่ง DONE)
  - **mailbox** (`mailbox`) — `list`, `select`, `examine` (SELECT แบบดูอย่างเดียว)
  - **server ที่ทำให้ครั้งละกี่ฉบับ** (MESSAGELIMIT, [RFC 9738](https://www.rfc-editor.org/rfc/rfc9738.html);
    [Yahoo กับ AOL](https://senders.yahooinc.com/static/Yahoo_Aol%20IMAP%20Pagination%20and%20Mail%20Sync-7564bd8d996168f4b38eee1440784515.pdf) ครั้งละพัน)
    — ตอบ `OK` ทั้งที่ทำแค่ฉบับใหม่สุดเท่านั้น แล้วบอกใน `[MESSAGELIMIT 1000 23221]` ว่าลงไปถึง UID ไหน ไม่ว่า client จะรู้จัก code นี้หรือไม่. อ่านข้ามไป = เมลที่มันไม่ได้ดูหายจาก Ore
    และ flag ที่มันไม่ได้ติดถูกนับว่าติดแล้ว. `Client::run_on` ซึ่งทุก command ที่เอ่ยถึง UID กับทุก SEARCH ผ่าน จึงขอส่วนที่เหลือซ้ำจนครบ และให้ผลแต่ละก้อนพร้อม UID ที่ก้อนนั้นเป็นของ
    (COPY ที่ได้บางฉบับจึงลบต้นฉบับเฉพาะที่ copy แล้ว); ไม่บอกว่าถึงไหน หรือไม่คืบหน้า → `Refused`
  - **mailbox เป็นอย่างไรโดยไม่เลือก** — `Status` (จำนวน, ยังไม่อ่าน, UIDNEXT, UIDVALIDITY, HIGHESTMODSEQ ถ้ามี CONDSTORE;
    0 = mailbox นั้นไม่เก็บ mod-sequence, RFC 7162 §3.1.7): `status(mailbox)`
    ถามที่เดียวด้วย STATUS, `statuses(mailboxes)` ถามหลายที่: LIST-STATUS (RFC 5819) = command เดียวได้ทุก mailbox, server ที่ไม่มีหรือ
    ไม่ยอมถูกถาม STATUS ทีละอัน และคำตอบใช้ชื่อที่ถามไป เพราะ server อาจสะกดคืนเป็นของมันเอง (`INBOX` เป็นตัวใหญ่เล็กอย่างไรก็ได้ —
    Yahoo ให้ `Inbox` ใน LIST); ที่ไม่ยอมบอกข้ามไป. ข่าวของ mailbox ที่เลือกอยู่ซึ่งมาระหว่างนั้น server บอกครั้งเดียว จึงคืนมาด้วย
    (`Statuses::meanwhile`); mailbox ที่เลือกอยู่เองถามด้วยการเลือกใหม่ เพราะ RFC 3501 ไม่ให้หวังข่าวจาก STATUS ของมัน
  - **mailbox ใหม่** — `prefix()` ถาม NAMESPACE (RFC 2342) ว่าชื่อของ account ขึ้นต้นด้วยอะไร (Courier และ Dovecot บางเครื่องรับแค่ `INBOX.…`);
    ไม่มี ไม่ยอมบอก หรืออ่านไม่ออก = ไม่มี prefix. `create` = CREATE แล้ว SUBSCRIBE เพราะ client อื่นมักแสดงเฉพาะที่ subscribe ไว้
    (SUBSCRIBE ไม่ผ่านไม่นับว่าล้ม: mailbox มีแล้ว)
  - **Gmail (X-GM-EXT-1)** — FETCH `X-GM-LABELS` (list ของ astring: label ของ Gmail เองเป็น atom เช่น `\Inbox` `\Important`
    `\Sent` `\Draft` `\Trash` `\Spam` `\Starred`, ของผู้ใช้เป็นชื่อ folder ตามที่ server เขียน), `X-GM-THRID`, `X-GM-MSGID` →
    `Fetch::gmail_labels/gmail_thread/gmail_message`; `uid_store_labels(set, ±, labels)` = `UID STORE ±X-GM-LABELS.SILENT (…)`
    (label ของ Gmail เองส่งเป็น atom, อื่นเป็น string; ชุดว่างหรือไม่มี label = ไม่ส่ง); `SearchKey::GmailRaw` (คำค้นของ Gmail:
    `X-GM-RAW`, ต้อง UTF-8 เมื่อมีอักษรนอก ASCII), `GmailThread`, `GmailMessage`, `GmailLabel`
  - **`Error`** — Closed (หลุด/เงียบนาน) | LetGo (BYE พร้อมเหตุผล) | Refused (NO) | Rejected (BAD) | Unsupported | Garbled | TooLarge
    (คำตอบของ server) | MessageTooLarge (ข้อความที่จะ APPEND)
- **`ore-smtp`** — `Client<S>` ส่งทีละ command รอ reply (`250-…` จนถึง `250 …`, บรรทัดไม่เกิน 4 KiB, ไม่เกิน 256 บรรทัด)
  แล้วทำตาม**หลักแรก**ของ code (`Wanted`, RFC 5321 §4.3.2: server ใช้ code ที่ไม่อยู่ในรายการได้): 2yz ผ่าน, 3yz รอส่วนที่เหลือ,
  4yz/5yz ไม่ = `Refused`, ตอบรับผิดจังหวะ (250 ให้ DATA) = `Garbled`; EHLO ด้วย `[127.0.0.1]` (ไม่ใช่ `localhost` ที่บาง server นับเป็น spam); STARTTLS แบบเดียวกับ IMAP (ต้องมี, ไม่มี byte ค้าง,
  EHLO ใหม่หลัง TLS); `sign_in` เฉพาะ `S: Private` (AUTH PLAIN ไม่งั้น AUTH LOGIN)
  - **`send(from, recipients, message)`** — สิ่งที่รู้ว่าจะไม่ผ่านตรวจก่อนพูดอะไร: ไม่มีผู้รับ, address ที่จะทำให้ command ขาด
    (ช่องว่าง, control, `<` `>`), address นอก ASCII บน server ที่ไม่มี SMTPUTF8 (builder ทำโดเมนเป็น A-label แล้ว จึงเหลือแค่ local part), ใหญ่กว่า SIZE ของ server (`TooLarge`),
    ข้อความ 8-bit บน server ที่ไม่มี 8BITMIME (มี → `BODY=8BITMIME`, RFC 6152; `ore_sync::smtp` ส่ง `in_seven_bits()` แทนแต่แรก);
    ผู้รับคนหนึ่งถูกปฏิเสธ = ไม่ส่งถึงใครเลย (`RecipientRefused` บอกว่าใคร) แล้ว RSET ให้ connection พร้อมข้อความถัดไป;
    ผู้รับเกินที่ server รับต่อฉบับ (452 หรือ 552 หลังรับมาแล้วบางคน ที่ code หรือคำของมันบอกว่าเป็นเรื่องจำนวนผู้รับ:
    `is_too_many_recipients`) = `TooManyRecipients { most }` ไม่ใช่ "ลองใหม่ทีหลัง" ที่ไม่มีวันผ่าน;
    dot-stuffing + CRLF ทุกบรรทัด, SIZE นับตาม RFC 1870 (ไม่นับจุดที่เติม)
  - **ซอง** (`envelope`) — server ที่มี PIPELINING (RFC 2920) ได้ MAIL และ RCPT ไปพร้อมกันกลุ่มละ `PIPELINED` (50: คำตอบทั้งกลุ่ม
    ค้างใน connection ได้โดยไม่มีฝ่ายไหนรออีกฝ่าย) — ผู้รับ 300 คนใช้ไม่กี่รอบ ไม่ใช่ 300 รอบ; อ่านคำตอบครบทั้งกลุ่มก่อนทำตามคำว่าไม่คำแรก
    แม้ server วางสายหลังมัน. DATA ไม่ไปพร้อม RCPT: server ที่รับผู้รับแค่บางคนจะตอบ 354 แล้วต้องได้ข้อความไป
  - **รอ** — ผู้ส่งและผู้รับรอคำตอบได้คนละ 5 นาที (`ENVELOPE_TIMEOUT`, RFC 5321 §4.5.3.2: server อาจถาม DNS หรือ server อื่นก่อน)
  - **คำตอบหลังข้อความทั้งฉบับ** — รอได้ 10 นาที (`Wait`); 2yz ใด ๆ คือรับแล้ว; ไม่มาหรืออ่านไม่ออก = `Uncertain` (server อาจรับไปแล้ว: outbox
    ไม่ส่งซ้ำเอง); connection หลุดระหว่างส่งข้อความ = `Closed` (ข้อความไม่จบ server ทิ้ง ส่งใหม่ได้ปลอดภัย). ข้อความไปแล้ว
    `quit` รอคำลาไม่เกิน `QUIT_TIMEOUT` (3 s): server ที่ไม่ลาไม่ถ่วงฉบับถัดไป
  - **`Error`** — Closed | Refused(`Reply`: code บอกว่ารอแล้วอาจได้ `is_transient`, credential ไม่ผ่าน `refuses_sign_in`) |
    RecipientRefused | TooManyRecipients | Unsupported | Unsendable | TooLarge | Garbled | Uncertain
