---
sources:
  - crates/ore-smtp/src
  - crates/ore-sync/src/smtp.rs
---

# ส่งผ่าน SMTP (`ore-smtp`, `ore_sync::smtp`)

เกี่ยวข้อง: [คุยกับ mail server](../accounts/connections.md), [ส่งเมล](../writing/sending.md), [เมลที่อาจไปแล้ว](../writing/outbox-phases.md), [สำเนาใน Sent](../writing/sent-copies.md), [เปลี่ยนและเก็บเมลบน IMAP](imap-changing.md),
[Gmail ผ่าน IMAP](gmail-imap.md), [Mail format](../mail/format.md)

server SMTP รับข้อความทั้งฉบับแล้วไม่มีใครถามมันได้อีกว่าไปหรือยัง ทุกอย่างในหน้านี้จึงมีไว้ให้รู้แน่ว่า **ไปแล้ว** หรือ **ไม่ได้ไป** และให้เหลือ "ไม่รู้"
น้อยที่สุด. account IMAP ส่งด้วย `ImapTransport<S: Submission, D: Dial>`: SMTP ส่ง, IMAP เก็บสำเนาใน Sent. Gmail ที่ใช้ app password พูด SMTP เหมือนกัน แต่[เก็บสำเนาเอง](gmail-imap.md) จึงยังมีที่ให้หา

## บทสนทนา (`Client::send`)

- **connection หนึ่งส่งข้อความเดียว** — `send(self, …)` กิน client จึงไม่มีทางพูดข้อความใหม่ต่อท้ายข้อความที่ค้าง และไม่มี RSET. Ore ส่งไม่บ่อย connection
  ที่เก็บไว้มีแต่จะเจอ server ที่ตัดทิ้ง. TLS หรือ STARTTLS ตาม `Servers.smtp` (`SmtpServer`), sign in ด้วย `Credentials` ที่อ่านก่อนต่อ
- **reply อ่านด้วยเลขตัวแรกเท่านั้น** (`Kind`: `Done` | `GoOn` | `NotNow` | `Never`, RFC 5321 §4.2.1): 2xx ที่ไม่คุ้นหลังข้อความคือรับแล้ว ถ้านับเป็น
  ปฏิเสธ เมลจะไปสองครั้ง; ชนิดที่ไม่ตรงคำถาม (2xx ต่อ DATA) = `Garbled`. คำที่ server พูดโดยไม่ได้ถามก็ `Garbled` ก่อนพูดประโยคถัดไป
  (`expect_nothing`): ถ้าอ่านเป็นคำตอบของคำถามถัดไป คำตอบทุกอันหลังจากนั้นเลื่อนไปหนึ่ง และเมลที่ไม่ได้ไปจะถูกนับว่าไปแล้ว
- **สิ่งที่รู้ว่าจะไม่ผ่านตรวจก่อนพูดอะไร** — ไม่มีผู้รับ, address ที่จะทำให้ command ขาด (ช่องว่าง, control, `<` `>`), address นอก ASCII ไม่ว่าใน envelope หรือ
  header (`Reply-To`) บน server ที่ไม่มี SMTPUTF8 (builder ทำโดเมนเป็น A-label แล้ว จึงเหลือแค่ local part; `SMTPUTF8` บอกเฉพาะข้อความที่ต้องใช้), ใหญ่กว่า SIZE
  ของ server (`TooLarge`: บอกทั้งสองขนาด), 8-bit บน server ที่ไม่มี 8BITMIME (มี → `BODY=8BITMIME`, RFC 6152; ไม่มี → `submit` ส่ง `in_seven_bits()`)
- **ไปถึงทุกคนหรือไม่ถึงใคร** (`envelope`) — server ที่มี PIPELINING (RFC 2920) ได้ MAIL และ RCPT ไปพร้อมกันกลุ่มละ `PIPELINED` (50: คำตอบทั้งกลุ่มค้างใน connection
  ได้โดยไม่มีฝ่ายไหนรออีกฝ่าย) ผู้รับ 300 คนจึงใช้ไม่กี่รอบ; DATA ไม่ไปพร้อม RCPT เพราะ server ที่รับผู้รับแค่บางคนจะตอบ 354 แล้วต้องได้ข้อความไป. ถามผู้รับครบทุกคนก่อน แล้วถ้ามีใครถูกปฏิเสธก็ไม่ส่งเลย. `RecipientsRefused` บอกทุกคนพร้อมคำของ server ในครั้งเดียว ผู้ใช้จึงไม่ต้องแก้
  ทีละคน. 421 และ 530 ต่อ RCPT เป็นเรื่องของ connection ไม่ใช่ของผู้รับ; server ที่วางสายหลังปฏิเสธบางคนไปแล้ว → คนเหล่านั้นคือเหตุผล. ผู้รับเกินที่ server รับ
  ต่อฉบับ (452 หรือ 552 หลังรับมาแล้วบางคน ที่ code หรือคำของมันบอกว่าเป็นเรื่องจำนวน: `is_too_many_recipients`) = `TooManyRecipients { most }`
  ไม่ใช่ "ลองใหม่ทีหลัง" ที่ไม่มีวันผ่าน
- **บรรทัดที่จบข้อความ (`.`) ไปแยกจากเนื้อหา** — เส้นแบ่งเดียวระหว่าง "ไม่ได้ไปแน่นอน" กับ "อาจไปแล้ว"
  - ก่อนจุด: เนื้อหา (dot-stuffing + CRLF ทุกบรรทัด; SIZE นับตาม RFC 1870 ไม่นับจุดที่เติม) เขียนและ flush จนหมด. พังตรงไหน = `Closed` และ connection ถูกปิดโดยไม่
    พูดอะไรอีก: สิ่งที่ค้างใน buffer ถูกทิ้ง (`BufWriter` ที่ถูก drop จะลองเขียนอีกครั้ง) server จึงไม่มีวันเห็นจุดจบของข้อความที่ Ore บอกว่าไม่ได้ไปและจะส่งใหม่
  - ก่อนปิดอ่านคำสุดท้ายของ server (`last_words`, 3 s): `552`/`421` บอกเหตุผลที่ดีกว่า "connection หลุด". `Secure` ใน `ore-net` อ่านได้แม้เขียนไม่ได้แล้ว
  - ตั้งแต่ส่งจุด มีแต่คำตอบของ server ที่บอกได้: ไม่มา อ่านไม่ออก หรือไม่ใช่คำตอบ = `Uncertain` ([outbox ไม่ส่งซ้ำเอง](../writing/outbox-phases.md): ผู้ใช้ตัดสิน หรือ Gmail ถูกหาใน Sent)
- **รอ** — greeting ถึง sign in 60 s ต่อคำตอบ (ยังไม่มีข้อความไหนเสียอะไร และผู้ใช้ที่เพิ่ม account ด้วย port ผิดกำลังรออยู่), MAIL/RCPT/DATA 5 นาที
  (`ENVELOPE_TIMEOUT`: server อาจไปถาม server อื่นก่อน), เขียน 3 นาทีต่อครั้ง (`SEND_TIMEOUT`), หลังจุด 10 นาที (`MESSAGE_TIMEOUT`: ตรวจ virus ก่อนตอบ) —
  ตาม RFC 5321 §4.5.3.2. ผลของการส่งคือคำตอบหลังจุด: QUIT ส่งไปโดยไม่รอคำลา

## คำตอบแปลว่าอะไร (`ore_sync::smtp`)

แบ่งตามว่า server พูดถึงอะไร:

- **ก่อนเอ่ยถึงข้อความ** (greeting, EHLO, STARTTLS, ไม่มีวิธี sign in, อ่านไม่ออก) → `Unavailable` เสมอ แม้ตอบ 5xx: server ไม่รับ Ore ไม่ใช่ไม่รับเมล จึงลองใหม่เอง.
  AUTH: 5xx ใดก็ตาม → `SignInRefused` (RFC 4954) ซึ่ง outbox [ลองห่างกว่าอย่างอื่น](../writing/sending.md) ไม่ให้ server ล็อก account, 4xx → `Unavailable`
- **ผู้รับ** → `RecipientsRefused` หรือ `RecipientsPutOff` (4xx ทุกคน เช่น greylisting: ลองใหม่เฉพาะฉบับนี้ ไม่หยุดทั้ง account) ถือชื่อผู้รับกับคำของ server เป็น
  ข้อมูล (`TurnedDown`) ไม่ใช่แค่ประโยค; มีทั้งสองแบบ → `RecipientsRefused` ของคนที่ 5xx เพราะต้องแก้เขาก่อนถึงจะไปได้
- **ที่เหลือ** — หลุดหรืออ่านไม่ออกก่อนข้อความจบ และ 4xx → `Unavailable`, 530/534/535 → `SignInRefused`, 5xx/Unsendable/TooLarge/ผู้รับมากไป → `Refused`,
  ไม่มีคำตอบหลังข้อความ → `SendError::Uncertain`

## สำเนาใน Sent (`file_sent`, `find_sent`)

ผ่าน IMAP `Link` ของตัวเอง (ทำเมื่อ file ครั้งแรกแล้วเก็บไว้, หลุดทำใหม่ครั้งเดียว): SELECT Sent → หา Message-ID (ตรวจ id ทั้งตัว) → ไม่มีจึง APPEND
(ไม่มี Sent ก็สร้าง) สำเนาของผู้ส่ง (`Built::senders_copy`: มี Bcc) พร้อม `\Seen` ลงวันที่จาก Date → หา Message-ID อีกครั้ง.
server บางแห่ง file เมลที่ส่งเองโดยไม่บอกก่อน (Yahoo, AOL, Exchange) และอาจทำขณะที่ของ Ore กำลังขึ้นไป (ไฟล์แนบใหญ่ใช้เวลาเป็นนาที): เจอฉบับอื่นด้วย →
ลบของ Ore ตามชื่อที่ APPENDUID บอก (server ที่ไม่บอกชื่อไม่ถูกลบอะไร: ไม่มีทางรู้แน่ว่าฉบับไหนเป็นของ Ore). ฉบับที่ server เพิ่ง file หลังจากนั้นอยู่ด้วยกันสองฉบับ

ฉบับที่อาจไปแล้วซึ่งผู้ใช้สั่งส่งอีกครั้งถูกหาใน Sent ด้วย Message-ID ก่อน (`find_sent`): พบ = ไปแล้ว ไม่ส่งซ้ำ. ไม่พบไม่ได้แปลว่าไม่ไป (server ส่วนใหญ่ไม่ file ให้) แต่ผู้ใช้ตัดสินไปแล้ว จึงส่ง.
หาไม่ได้ตอนนี้ = [รอจนหาได้](../writing/sending.md) ไม่ส่งโดยไม่ดู. ฉบับที่ค้างจากการเปิด Ore ครั้งก่อนเป็นแบบเดียวกัน

## Test

`smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้รวม greeting แทนครั้งเดียว, วางสายหลังข้อความ) พูดกับ
`ore_smtp::Client` ตัวจริง. ใน `ore-smtp` เอง `testing::Wire` พูดตาม script และหยุดรับหรือพูดหลายคำพร้อมกันตรงไหนก็ได้
