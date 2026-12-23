---
sources:
  - crates/ore-net/src/stream.rs
  - crates/ore-imap/src
  - crates/ore-smtp/src
---

# คุยกับ mail server (`ore_net::stream`, `ore-imap`, `ore-smtp`)

ทุกอย่างในชั้นนี้ block และรันบน worker ของ account เท่านั้น; ไม่รู้เรื่องเมลของ Ore — session ใน `ore-sync` เป็นคนแปล

- **`ore_net::stream`** — `connect(host, port)` ลองทุก address (connect ไม่เกิน 15 s, อ่าน/เขียนไม่เกิน 60 s ต่อครั้ง);
  `Plain` (ก่อน STARTTLS) → `secure()` จับมือ TLS ทันที (ทุกขั้นรอเท่าการอ่าน: server ที่หยุดกลางทางหรือเงียบไปถูกปล่อยเป็น
  Unreachable พร้อมประโยคจาก `broke`), `connect_secure` (TLS ตั้งแต่ byte แรก); TLS เป็น rustls (aws-lc-rs,
  TLS 1.2+) ตรวจ cert แบบเดียวกับ browser ของ OS (platform verifier); ไม่มี connection ที่ไม่เข้ารหัสไปถึงการ sign in
  เพราะ `Private` (marker trait) มีแค่ `Secure`; `ConnectError`: Unreachable (ไปไม่ถึง/หลุด) | Untrusted (ทำให้เป็นส่วนตัวไม่ได้:
  cert ผิด, server ไม่พูด TLS) — คนละเรื่องกันสำหรับผู้ใช้; `Wait` ให้ protocol รอนานกว่า 60 s โดยตั้งใจ (IDLE และคำตอบหลัง
  ข้อความทั้งฉบับ `MESSAGE_TIMEOUT` 10 นาที ทั้ง DATA ของ SMTP (RFC 5321 §4.5.3.2.6) และ APPEND ของ IMAP: server ตรวจ virus
  ก่อนตอบ), `broke` คือประโยคที่บอกว่า connection หลุดหรือเงียบเพราะอะไร; `Hang::hang_up_handle()` →
  `HangUp` ที่ส่งไป thread อื่นได้: `hang_up()` ปิด connection ทั้งสองทาง (`shutdown`) — การรอบน connection นั้นจบทันที
- **`ore-imap`** — `Client<S: Read + Write>` ส่งทีละ command ด้วย tag ของมัน แล้วอ่านจนได้ผล เก็บ untagged data ที่มาระหว่างทาง;
  test ใช้ connection ที่ server พูดตาม script (`testing::Wire`) ไม่ออกเน็ต
  - **อ่าน** (`reader`) — ทีละ response ทั้งก้อน: บรรทัด + literal ทุกตัวที่บรรทัดประกาศ (`{n}`) ก่อน parse จึงไม่มีวันรอ
    connection กลาง parse; บรรทัดไม่เกิน 8 MiB, literal ไม่เกิน 256 MiB (เกิน = `TooLarge` ก่อนอ่าน). literal อ่านลง buffer ของตัวเอง
    แยกจากบรรทัด (`Received`) และ parser **ย้าย**มันออกมา: เมลทั้งฉบับจึงอยู่ใน memory ชุดเดียวจนถึง store
  - **parse** (`parse::Cursor`, `response`) — `Response`: Continue | Tagged | Untagged(`Data`); `Code` ที่ Ore ใช้มี type
    (UIDVALIDITY, HIGHESTMODSEQ, APPENDUID, COPYUID …, RFC 5530 → `SignInRefused`/`Unavailable`/`NonExistent`/`OverQuota`);
    ที่ไม่รู้จักข้ามทั้งก้อน (list ซ้อนไม่เกิน 32 ชั้น, ค่าใน list ติดกันได้ไม่ต้องมีช่องว่าง: address ใน envelope และ part ของ
    multipart เขียนแบบนั้น); ชื่อ mailbox เก็บเป็น bytes ตามที่ server เขียน (ใช้ส่งกลับ),
    `decode_name` (modified UTF-7) ไว้แสดงเท่านั้น; BODYSTRUCTURE → `Structure` (`structure`: Multipart | Single — ชนิด,
    parameter ที่ยัง encode อยู่, Content-ID, transfer encoding, ขนาด, `Disposition`; ซ้อนไม่เกิน 24 ชั้น, ข้ามโครงของเมลที่แนบมา
    และ extension data, ทนช่องว่างระหว่าง part และ encoding เป็น NIL); โครงที่อ่านไม่ออก = `FetchItem::Unreadable` และ response
    นั้นจบตรงนั้น (`Fetch::is_cut_short`: ไม่รู้ว่าโครงจบตรงไหน) — เสียแค่เมลฉบับนั้น ไม่ใช่ connection เพราะ response ถูกอ่านมาทั้งก้อนแล้ว
  - **ส่ง** (`command`) — argument ของ Ore เองส่งตามนั้น, string quote ได้ก็ quote ไม่งั้นเป็น literal; literal รอ server พร้อม
    (`+`) เว้นแต่ server รับเลย (LITERAL+, หรือ LITERAL- ไม่เกิน 4 KiB); server ปฏิเสธก่อน literal → ไม่ส่งต่อ (ข้อความไม่ไปเปล่า ๆ);
    literal ของ `Command` ยืมจากผู้เรียก ไม่ copy
  - **`append`** — ถามขีดจำกัดก่อน upload (RFC 7889): `APPENDLIMIT=<n>` ใน capability คือของทั้ง server, `APPENDLIMIT` เปล่า →
    `STATUS <mailbox> (APPENDLIMIT)` (NIL = ไม่จำกัด, 0 = ไม่รับเลย), ไม่มี → ไม่ถาม. ใหญ่เกิน = `MessageTooLarge { size, limit }` ที่บอกทั้งสอง
    ขนาด โดยไม่ส่ง byte ไหนของข้อความ และ connection ใช้ต่อได้
  - **ปลอดภัย** — greeting PREAUTH ไม่รับ (วิธีลอก STARTTLS); STARTTLS แล้วยังมี byte ค้างใน buffer = ผิด (ใครก็แทรกได้ก่อน
    เข้ารหัส); `sign_in` มีแค่บน `S: Private` (AUTHENTICATE PLAIN, SASL-IR ถ้ามี, ไม่งั้น LOGIN; LOGINDISABLED → Unsupported);
    `Command` ไม่มี `Debug` เพราะอาจมี password; capability ทิ้งแล้วถามใหม่หลัง STARTTLS และหลัง sign in (เว้นแต่ server บอกมา)
  - **UID** — `UidSet` เป็น range ขึ้นเสมอ; "ตั้งแต่ n" เขียน `n:4294967295` ไม่ใช่ `n:*` (ที่ได้เมลใหม่สุดแม้เก่ากว่า n);
    ชุดที่ยาวถูกแบ่งที่เดียว (`UidSet::per_command`: ไม่เกิน 300 range ต่อ command ให้บรรทัดไม่เกิน 8 KB ที่ทุก server อ่าน — RFC 7162
    §4) ทุก command ที่เอ่ยถึง UID; `uid_fetch` เก็บเฉพาะ UID ที่ขอ (ข่าวของเมลอื่นที่มาระหว่างทางข้ามไป) และรวม FETCH หลายก้อนของเมลเดียว;
    `uid_move` = MOVE หรือ COPY → `\Deleted` → UID EXPUNGE (ไม่มี UIDPLUS → EXPUNGE ทั้ง mailbox อย่าง client อื่น) คืน `Moved`
    ทุกก้อนที่ server บอก
  - **IDLE** (`client/idle`, RFC 2177) — `idle(renew)`: ไม่มี IDLE ใน capability → Unsupported; รอ `+` แล้วรอ untagged data
    ใด ๆ หรือความเงียบ `renew` (ดูด้วย `fill_buf` ใต้ read timeout ก่อนกิน byte ไหน จึงไม่ตัด response กลางทาง) → `DONE` → tagged
    OK; คืน data ที่ได้ยิน (capability ที่มาระหว่างทางเรียนรู้ด้วย); server จบ IDLE เองก็รับ; BYE ระหว่างรอ → Closed พร้อมเหตุผล
    ทันที (server ปล่อยแล้ว ไม่ส่ง DONE); `list_matching(pattern)`, `examine` (SELECT แบบดูอย่างเดียว)
  - **Gmail (X-GM-EXT-1)** — FETCH `X-GM-LABELS` (list ของ astring: label ของ Gmail เองเป็น atom เช่น `\Inbox` `\Important`
    `\Sent` `\Draft` `\Trash` `\Spam` `\Starred`, ของผู้ใช้เป็นชื่อ folder ตามที่ server เขียน), `X-GM-THRID`, `X-GM-MSGID` →
    `Fetch::gmail_labels/gmail_thread/gmail_message`; `uid_store_labels(set, ±, labels)` = `UID STORE ±X-GM-LABELS.SILENT (…)`
    (label ของ Gmail เองส่งเป็น atom, อื่นเป็น string; ชุดว่างหรือไม่มี label = ไม่ส่ง); `SearchKey::GmailRaw` (คำค้นของ Gmail:
    `X-GM-RAW`, ต้อง UTF-8 เมื่อมีอักษรนอก ASCII), `GmailThread`, `GmailMessage`, `GmailLabel`
  - **`Error`** — Closed (หลุด/เงียบนาน/BYE พร้อมเหตุผล) | Refused (NO) | Rejected (BAD) | Unsupported | Garbled | TooLarge
    (คำตอบของ server) | MessageTooLarge (ข้อความที่จะ APPEND)
- **`ore-smtp`** — `Client<S>` ส่งทีละ command รอ reply (`250-…` จนถึง `250 …`, บรรทัดไม่เกิน 4 KiB, ไม่เกิน 256 บรรทัด);
  EHLO ด้วย `[127.0.0.1]` (ไม่ใช่ `localhost` ที่บาง server นับเป็น spam); STARTTLS แบบเดียวกับ IMAP (ต้องมี, ไม่มี byte ค้าง,
  EHLO ใหม่หลัง TLS); `sign_in` เฉพาะ `S: Private` (AUTH PLAIN ไม่งั้น AUTH LOGIN)
  - **`send(from, recipients, message)`** — สิ่งที่รู้ว่าจะไม่ผ่านตรวจก่อนพูดอะไร: ไม่มีผู้รับ, address ที่จะทำให้ command ขาด
    (ช่องว่าง, control, `<` `>`), address นอก ASCII บน server ที่ไม่มี SMTPUTF8 (builder ทำโดเมนเป็น A-label แล้ว จึงเหลือแค่ local part), ใหญ่กว่า SIZE ของ server (`TooLarge`),
    ข้อความ 8-bit บน server ที่ไม่มี 8BITMIME (มี → `BODY=8BITMIME`, RFC 6152; `ore_sync::smtp` ส่ง `in_seven_bits()` แทนแต่แรก);
    ผู้รับคนหนึ่งถูกปฏิเสธ = ไม่ส่งถึงใครเลย (`RecipientRefused` บอกว่าใคร) แล้ว RSET ให้ connection พร้อมข้อความถัดไป;
    ผู้รับเกินที่ server รับต่อฉบับ (452 หรือ 552 หลังรับมาแล้วบางคน ที่ code หรือคำของมันบอกว่าเป็นเรื่องจำนวนผู้รับ:
    `is_too_many_recipients`) = `TooManyRecipients { most }` ไม่ใช่ "ลองใหม่ทีหลัง" ที่ไม่มีวันผ่าน;
    dot-stuffing + CRLF ทุกบรรทัด, SIZE นับตาม RFC 1870 (ไม่นับจุดที่เติม)
  - **คำตอบหลังข้อความทั้งฉบับ** — รอได้ 10 นาที (`Wait`); ไม่มาหรืออ่านไม่ออก = `Uncertain` (server อาจรับไปแล้ว: outbox
    ไม่ส่งซ้ำเอง); connection หลุดระหว่างส่งข้อความ = `Closed` (ข้อความไม่จบ server ทิ้ง ส่งใหม่ได้ปลอดภัย). ข้อความไปแล้ว
    `quit` รอคำลาไม่เกิน `QUIT_TIMEOUT` (3 s): server ที่ไม่ลาไม่ถ่วงฉบับถัดไป
  - **`Error`** — Closed | Refused(`Reply`: code บอกว่ารอแล้วอาจได้ `is_transient`, credential ไม่ผ่าน `refuses_sign_in`) |
    RecipientRefused | TooManyRecipients | Unsupported | Unsendable | TooLarge | Garbled | Uncertain
