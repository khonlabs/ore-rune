---
sources:
  - crates/ore-sync/src/imap.rs
---

# Session IMAP (`ore_sync::imap`)

เกี่ยวข้อง: [Sync ต่อ account](account-sync.md), [Gmail ผ่าน IMAP](gmail-imap.md), [คุยกับ mail server](../accounts/connections.md)

`ImapSession<D: Dial>` คือ `Session` ของ account ที่เก็บเมลบน IMAP: อ่านทีละ mailbox (`SyncScope::Mailbox`; `Account` =
Refused), ชื่อเมลบน server = `<mailbox>:<uidvalidity>:<uid>` (`names::Name`, อ่านจากขวาเพราะชื่อ mailbox มี `:` ได้) —
เมลที่ย้ายจึงได้[ชื่อใหม่](names.md)

- **connection (`link`)** — `Dial` ทำ connection ที่เข้ารหัสและ sign in แล้ว (`ImapServer`: TLS หรือ STARTTLS ตาม `Server`,
  รหัสผ่านอ่านจาก keychain ผ่าน `Credentials` ก่อนต่อทุกครั้ง ไม่ค้างใน memory); ทำเมื่อใช้ครั้งแรกแล้วเก็บไว้; ตัวที่เก็บไว้หลุด
  (server ตัด connection ที่นิ่ง) → ทำใหม่แล้วทำ call ซ้ำ *ครั้งเดียว* บอก call ว่าเป็นครั้งที่สอง (connection ใหม่ที่หลุดไม่ลองซ้ำ);
  เครื่องตื่นหรือเปลี่ยน network → `Way::reopened()` (ใช้ร่วมกันทุก connection ของ account) ให้ call ถัดไปปล่อย connection ที่ทำไว้
  ก่อนหน้าโดยไม่ลอง: ของที่ตายไปขณะหลับดูเหมือนยังอยู่ และจะเงียบไปหนึ่งนาทีเต็มก่อนรู้;
  Closed/LetGo (BYE)/Garbled/TooLarge ทิ้ง connection (ไม่รู้ว่าคำตอบถัดไปเริ่มตรงไหน); mailbox ที่เลือกอยู่จำไว้ (`Choose::AsItWas` ไม่
  SELECT ซ้ำ, sync ใช้ `Afresh` เพื่อได้ HIGHESTMODSEQ ของตอนนี้); mailbox ที่เมลถูกเอ่ยชื่ออยู่เลือกด้วย `Link::open` ที่เดียว
  (`perform`, การลบ, `refetch`, `source`): SELECT ที่ถูกปฏิเสธแปลว่าหายไป (`None`) เฉพาะเมื่อ LIST ไม่มี mailbox นั้นแล้ว; ยังมีอยู่ →
  `Refused` เพราะไม่รู้ว่าในนั้นเป็นอย่างไร จึงไม่มีการเปลี่ยนไหนถูกนับว่าทำแล้วทั้งที่ server ไม่ได้ทำ
- **error (`failure`)** — ที่เดียวที่บอกว่า NO/BAD/BYE แปลว่าอะไร ใช้ทั้งตอน sign in (`sign_in_failure`) และทุก command (`failure`)
  เพราะ `Refused` ย้อนการเปลี่ยนของผู้ใช้ และ `SignInRefused` ขอรหัสผ่านใหม่ จึงห้ามพูดกับ server ที่แค่ไม่ว่าง: ดู code ก่อน
  (`AUTHENTICATIONFAILED`… → `SignInRefused`, `UNAVAILABLE`/`INUSE` → `Unavailable`, `LIMIT`/`THROTTLED` → `RateLimited`)
  ไม่บอก → ดูคำ เพราะ Gmail ตอบ `NO [ALERT] Too many simultaneous connections`/`System Error` (→ `Unavailable`) และ
  `Account exceeded command or bandwidth limits` (→ `RateLimited`) ไม่มี code ที่ตรง; BYE และตอน sign in: `[OVERQUOTA]` =
  `RateLimited`, `[SERVERBUG]` = `Unavailable`; ตอน sign in คำว่าลองใหม่ทีหลัง/connection มากไปก็ `Unavailable` (หลาย server ตอบแค่คำ);
  ที่เหลือ: BYE/หลุด → `Unavailable`, NO ตอน sign in → `SignInRefused`, NO/BAD ของ
  command (รวม `[OVERQUOTA]` ของ APPEND และ `[SERVERBUG]` ของ SELECT) → `Refused`; ไม่มีรหัสผ่าน → `NoCredentials`; อ่านไม่ออก →
  `Garbled`
- **mailbox (`folders`)** — SPECIAL-USE ก่อน (`\Sent \Drafts \Archive \Junk \Trash \All \Flagged`), INBOX ตามชื่อ, แล้วชื่อที่ใช้กัน
  ทั่วไปที่ชั้นบนสุด (Sent Messages, Deleted Items, Spam …) ชื่อที่น่าจะใช่ที่สุดก่อน ไม่ใช่ที่ server list ก่อน: iCloud ไม่บอก SPECIAL-USE
  และ client อื่นมักทิ้ง "Sent" ของตัวเองไว้ข้าง "Sent Messages" จริง (iCloud รู้จาก `XAPPLELITERAL`: `Naming`); role ละไม่เกินหนึ่ง mailbox; `\Noselect`/`\NonExistent`/ชื่อที่
  ไม่ใช่ UTF-8 ข้าม; ไม่มี INBOX = Garbled; อ่านตามลำดับ Inbox, Sent, Drafts, Archive, ของผู้ใช้, Junk, Trash (All Mail กับ
  Flagged ไม่อ่าน: เป็นสำเนาของที่อื่น)
- **mailbox ที่ account ยังไม่มี** — เซิร์ฟเวอร์จำนวนมากให้ account ใหม่มาแค่ Inbox แล้วรอให้ client สร้างที่เหลือ. `Session::mailboxes` จึงคืน
  Archive, Drafts, Junk, Sent, Trash ที่ไม่มีมาด้วย (`folders::missing`: ชื่อแบบ iCloud เมื่อเป็น iCloud, นำหน้าด้วย prefix ที่ NAMESPACE บอก
  เช่น `INBOX.` ซึ่งถามเฉพาะ account ที่ขาด; ชื่อที่ mailbox อื่นใช้อยู่ไม่เสนอ) แล้ว server ได้มันจริงตอนมีเมลจะไปอยู่: `Link::filing_in` ทำก่อนแล้วค่อยสร้างเมื่อถูกปฏิเสธ
  เพราะไม่ใช่ทุก server ที่ตอบ `[TRYCREATE]`. **สร้างเฉพาะที่เสนอไว้เท่านั้น**: folder ของผู้ใช้ที่หายไปถูกลบจากที่อื่น สร้างใหม่ = ขัดสิ่งที่ผู้ใช้สั่ง
- **cursor (`names::Cursor`)** — `imap1 <validity> <next> <modseq> <oldest> <unlisted|->`: UIDVALIDITY ที่อ่าน, UID ถัดจากเมล
  ใหม่สุดที่เจอ, mod-sequence (`ModSeqs`), UID เก่าสุดที่อ่านย้อนถึง, UID ที่เจอแล้วแต่ยังไม่ list (เขียนเป็น range); cursor ที่อ่าน
  ไม่ออกหรือ UIDVALIDITY เปลี่ยน → `reset` แล้วอ่านใหม่. cursor ไปไม่เกินสิ่งที่อ่านมาจริง ไม่ใช่เลขที่ SELECT บอก: Gmail นับการเปลี่ยน
  ใน UIDNEXT/HIGHESTMODSEQ ก่อนที่ SEARCH/FETCH จะเห็น ตั้งตามเลขนั้นคือข้ามเมลหรือ flag นั้นไปตลอด. `next` จึงไม่ดู UIDNEXT และ
  mod-sequence ตามหลังหนึ่ง pass: `<read>/<said>` = อ่านครบถึงไหน / mailbox บอกว่าอยู่ไหนเมื่อ pass ก่อน (เท่ากันเขียนเลขเดียว,
  ไม่มี = `-`) การเปลี่ยนหนึ่งจึงถูกอ่านสอง pass แล้ว mailbox ที่บอกเลขเดิมสองครั้งไม่ถูกอ่านอีก
- **`\Deleted` = ไม่มีแล้ว** — client จำนวนมาก (Thunderbird, Outlook, script) ลบด้วยการติด `\Deleted` แล้ว EXPUNGE ทีหลังหรือไม่เลย และ
  iCloud เองย้ายแบบ COPY + `\Deleted`: ทุก SEARCH จึงมี `UNDELETED` และ FETCH ที่ติดมาถูกข้าม; เอา `\Deleted` ออก = เมลกลับมา
- **sync (`reading`, `pass`)** — ครั้งแรก `UID SEARCH UNDELETED` เอา 200 ฉบับใหม่สุด บวกเท่าที่[ค้นอยู่](names.md) (ที่เก่ากว่ารอ Load Older; `reached_end` เมื่ออ่านถึง UID 1);
  อ่านย้อน (`older`): `UID SEARCH UID 1:<oldest−1> UNDELETED` เอา 50 ฉบับใหม่สุด, `oldest` ลงไปที่ UID ต่ำสุดที่ list (หรือ 1 เมื่อไม่เหลือ
  ข้างล่าง); UIDVALIDITY เปลี่ยนหรือ cursor อ่านไม่ออก → ชุดว่าง;
  ครั้งต่อไปถามครั้งเดียวว่า mailbox มีอะไร (`Pass::begin`: `UID SEARCH UID <ที่มีซึ่งเก่ากว่า oldest>,<oldest>:4294967295 UNDELETED`) แล้วใช้คำตอบ
  เดียวนั้นสองทาง: ที่ใหม่ตั้งแต่ `next` list ใหม่สุดก่อนครั้งละ 50 (`more` จนหมด) และเมื่อจบ pass เทียบกับที่ Ore มี (`Pass::recheck`): ที่ Ore มีแต่ไม่อยู่ใน
  คำตอบ → vanished, ที่อยู่แต่ Ore ไม่มี → list 50 ฉบับใหม่สุดใน pass นั้นเอง (ที่เหลือ pass ถัดไป; ค้นอยู่ → ทั้งหมด).
  ทางหลังจำเป็นเพราะ cursor เดินหน้าผ่าน UID ไปแล้ว: เมลที่ตอนนั้น server ยังไม่แสดง,
  ไม่ยอมบอก, หรือติด `\Deleted` อยู่ จะไม่มีวันถูกถามอีก. ฉบับที่เจอทางนี้ UID ไม่ใหม่ จึงไม่ใช่ทุกฉบับที่เพิ่งมา: `came` ระบุเฉพาะที่ server ได้รับหลัง
  `new_since` (`add_missing`) เมลเก่าที่ถูกเอา `\Deleted` ออกจึงไม่ถูกแจ้งเป็นเมลใหม่; flag:
  CONDSTORE อ่านเฉพาะที่เปลี่ยนตั้งแต่ `ModSeqs::read` (`CHANGEDSINCE`; mailbox ไม่เปลี่ยน = ไม่อ่าน; ยังไม่มี หรือเลขถอยหลังอย่าง server
  ที่กู้จาก backup = อ่านทั้งหมด), ไม่มี CONDSTORE อ่านทั้งหมด; mailbox ที่ไม่มีแล้ว → เมลของมัน vanished
- **mailbox ที่ไม่มีอะไรเปลี่ยน (`pass::Settled`)** — mailbox ที่ pass ก่อนไม่เหลืออะไรให้อ่าน (mod-sequence เดิมสองครั้ง, ไม่ขาดฉบับไหน, UIDNEXT ไม่เลย
  `next`) และ SELECT ครั้งนี้ตอบเหมือนเดิมทุกข้อ ถูกข้ามโดยไม่ค้น: pass ที่เงียบจึงเป็น LIST หนึ่งกับ SELECT mailbox ละหนึ่ง ไม่ว่ามีเมลเท่าไร. UIDNEXT ที่เลย
  `next` คือเมลใหม่ที่ server นับแล้วแต่ยังไม่แสดง หรือฉบับใหม่สุดที่ถูกลบก่อน Ore เห็น ซึ่งแยกกันไม่ออก → ค้นทุก pass จนเจอฉบับที่ใหม่กว่า. ไม่มี CONDSTORE →
  ไม่ข้าม เพราะไม่มีอะไรบอกว่า flag เปลี่ยน. มีเมลที่ค้นอยู่ → ไม่ข้าม: ถ้ามันถูกลบหรือย้ายมาจากที่อื่นก่อนแล้ว
  server ไม่ได้ย้ายอะไร SELECT จึงตอบเหมือนเดิม และมีแต่การอ่านที่บอกได้. server ที่ลบเมลโดยไม่นับเป็นการเปลี่ยนยังบอกด้วยจำนวนเมล
  (EXISTS); ที่นับผิด หรือแสดงการเปลี่ยนอย่างอื่นช้ากว่าที่นับเกินสอง pass ไม่มีเลขไหนบอก → ข้ามติดกันได้ไม่เกิน `PASSED_OVER` (11 pass ราวหนึ่งชั่วโมง) และจำไว้แค่ใน
  session: เปิด Ore ใหม่หรือ worker เริ่มใหม่ = อ่านเต็มทุก mailbox. Gmail ผ่าน IMAP ไม่ข้าม: ที่นั่นนับก่อนแสดงเป็นเรื่องปกติ และมีแค่สาม folder
- **อ่านใหม่ (`refetch`)** — mailbox ที่หายไป → เมลของมัน vanished; ชื่อใต้ UIDVALIDITY เก่า → `reset`; ที่ server ไม่ยอมเปิด → `Refused` ให้เมลที่นี่คงไว้; ฉบับที่ FETCH ไม่บอก
  ถูกถามด้วย `UID SEARCH` ก่อนว่ายังอยู่ไหม (`gone`): ไม่บอก ≠ ไม่มี — server ที่อ่านฉบับหนึ่งไม่ออกเคยทำให้ฉบับนั้นหายจาก Ore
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
- **ทำ call (`changing`)** — ทีละ mailbox; mailbox ที่หายไป → `Gone`; ชื่อใต้ UIDVALIDITY เก่า → `Elsewhere` ทำเมื่อรู้ชื่อใหม่ เว้นการลบ ซึ่งเลิก (RFC 4549 §4.1: เลขเดิมอาจเป็นเมลอื่น); server ปฏิเสธ
  ทั้ง command เพราะเมลบางฉบับถูกลบหรือย้ายจากที่อื่นไปแล้ว (Dovecot, iCloud: "no longer exist") → ดูว่าฉบับไหนยังอยู่แล้วทำเฉพาะนั้น
  (`on_those_there`; อยู่ครบ = ปฏิเสธจริง, ไม่เหลือ = เสร็จแล้ว): ไม่งั้นหนึ่งฉบับที่หายทำให้ทุกฉบับที่เลือกเด้งกลับ; keyword ที่ mailbox
  ไม่เก็บ (`PERMANENTFLAGS`: `$Forwarded` บน iCloud) ไม่ขอ; STORE +/− flag แล้วย้ายเมื่อ `Refile::To` มีที่เดียว (labels/หลายที่ = Refused); ชื่อใหม่จาก COPYUID (UIDPLUS), ไม่มี = ค้น; ไม่มี MOVE = COPY แล้วลบ (`copy_over`): server ไม่ยอมลบต้นฉบับ → ลบสำเนาคืนแล้วปฏิเสธ (RFC 6851 §3.3: อยู่ที่เดียว ไม่ใช่สองที่); ติด `\Deleted` แล้วแต่ยังไม่ EXPUNGE = ย้ายแล้ว. ลองซ้ำ (`tries > 1` หรือ connection หลุดกลางทาง) หาสำเนาที่ครั้งก่อนทำไว้
  ด้วย Message-ID และขนาด (SEARCH HEADER หาแค่ text ข้างใน จึงตรวจ id ทั้งตัวของทุกอันที่เจอ; ขนาดแยกสำเนาจากเมลอื่นที่ id เดียวกัน
  เช่นเมลที่ส่งถึงตัวเองใน Inbox กับใน Sent; สำเนาหนึ่งคู่กับต้นฉบับเดียวตลอด call ไม่ว่าต้นฉบับอยู่ mailbox ไหน: `Copies`) จึงไม่ copy
  ซ้ำและไม่ลบต้นฉบับที่ไม่มีสำเนาจริง; DeleteForever = `\Deleted` + UID EXPUNGE เฉพาะที่ขอ
- **ค้น (`searching`)** — ทีละ mailbox ตามลำดับที่ sync อ่าน (All Mail/Flagged ไม่ค้น: เป็นสำเนาของที่อื่น; `AllMail` ไม่รวม
  Junk/Trash), ด้วย key ที่ query กลายเป็น (`UID SEARCH`): กลุ่มคำละ key (OR ระหว่างคำในกลุ่ม), คำ → `TEXT`/`FROM`/`TO`/`CC`/
  `SUBJECT`, คำที่เอาออก → `NOT`, วันที่ → `SINCE`/`BEFORE` เป็นวันใน `tz` (ใกล้สุดที่ IMAP ทำได้), `UNSEEN`/`SEEN`,
  `FLAGGED`/`UNFLAGGED`; หน้าละไม่เกิน `limit` hit ใหม่ต่อ mailbox ใหม่สุดก่อนตาม UID,
  hit ที่ Ore มีมาด้วยฟรี; hit ที่เลย UID ที่ sync อ่านถึงซึ่ง Ore ไม่มีปล่อยให้ sync, mailbox ที่ UIDVALIDITY ไม่ตรงกับที่ sync อ่าน
  ข้ามจน sync อ่านใหม่; mailbox ที่ server ไม่ยอมค้นข้ามไป เว้นแต่ไม่ยอมเลยสักที่ (→ `Refused`); token บอก
  UIDVALIDITY และ UID ที่หน้าถัดไปอยู่ต่ำกว่า ของแต่ละ mailbox ที่ยังมีอีก
  - ไฟล์ (`searching/files`): IMAP ไม่มี key สำหรับ `has:attachment` และ `filename:` จึงถาม server ด้วยส่วนที่เหลือของ query แล้วขอ
    `BODYSTRUCTURE` ของที่เจอทีละ 100 ฉบับ ใหม่สุดก่อน ตัดสินด้วยไฟล์ที่เมลจะถูก list ด้วย (`listing::attachments`; รูปในเนื้อความไม่นับ) และชื่อแบบเดียวกับที่
    store เทียบ (`Matcher`) — list ต่อเฉพาะที่ผ่าน. หน้าหนึ่งดูไม่เกิน 500 ฉบับต่อ mailbox จึงจบโดยไม่มี hit ได้: frontier เป็นเวลาของฉบับสุดท้ายที่ดู
    (`Reached::Mail`) และหน้าถัดไปดูต่อใต้นั้น. ถามแค่ไฟล์ล้วน → ไล่ทั้ง mailbox ทีละหน้า ข้ามฉบับที่ Ore มี เพราะ store ตัดสินเองแล้ว; มีคำด้วย → ฉบับที่ Ore มีก็ถูก
    ดู เพราะคำอาจอยู่ใน body ที่ยังไม่ได้ดาวน์โหลด. โครงอ่านไม่ออก → ไม่เจอด้วยชื่อ แต่ `has:attachment` ปล่อยให้ store ตัดสินจาก Content-Type.
    `filename:a OR คำ` → `Refused`: ฝั่งหนึ่ง server รู้ อีกฝั่งโครงรู้ ไม่มีใครตอบได้ทั้งสอง. กล่องใหญ่ที่หาชื่อซึ่งไม่มีอยู่ถูกไล่จนหมดตราบที่ผู้ใช้ยังรอผล (หน้าละ
    ~5 command) — ไม่มีทางลัด: key ที่ใกล้สุด (`HEADER Content-Type multipart/mixed`) พลาดเมลที่เป็นไฟล์ล้วน
- **draft** — APPEND ลง Drafts (ไม่มีก็สร้าง) พร้อม flag + `\Draft` ลงวันที่ที่ save; ชื่อจาก APPENDUID, ไม่มี → เมลใหม่สุดที่ Message-ID ตรงกัน;
  ลองซ้ำ (connection หลุดหลัง APPEND หรือ `tries > 1`) → หาด้วย Message-ID ใน Drafts ก่อน: เก็บไว้แล้วก็ไม่ APPEND อีก; สำเนาที่มันแทนถูกลบทีหลังด้วย `perform`
  ของมันเอง ไม่ได้ลบในการเก็บ ลบไม่ได้จึงไม่ทำให้การเก็บล้ม; ใหญ่กว่าที่ server รับ (APPENDLIMIT, ดู
  [คุยกับ mail server](../accounts/connections.md)) → `Refused` ก่อน upload เหมือนสำเนาใน Sent
- **ส่งเมล (`ImapTransport<S: Submission, D: Dial>`)** — `send` ผ่าน SMTP (`smtp::submit`): connection ใหม่ต่อฉบับ (Ore ส่งไม่
  บ่อย, connection ที่เก็บไว้มีแต่จะเจอ server ที่ตัดทิ้ง) TLS หรือ STARTTLS ตาม `Servers.smtp` (`SmtpServer`), sign in ด้วย
  `Credentials`, QUIT เมื่อ connection ยังคุยกันรู้เรื่อง (server ตอบรับ/ปฏิเสธ, ตรวจไม่ผ่านก่อนพูด); คำตอบ → `ServerError`:
  หลุด → `Unavailable`, 530/534/535 → `SignInRefused`, 4xx (MAIL/RCPT/หลังข้อความ/AUTH 454) → `Unavailable`, 5xx/
  Unsupported/Unsendable/TooLarge → `Refused`, อ่านไม่ออก → `Garbled`, ไม่มีคำตอบหลังข้อความ → `SendError::Uncertain`;
  `file_sent` ผ่าน IMAP `Link` ของตัวเอง (ทำเมื่อ file ครั้งแรกแล้วเก็บไว้, หลุดทำใหม่ครั้งเดียว): SELECT Sent → หา Message-ID
  (ตรวจ id ทั้งตัว) → ไม่มีจึง APPEND (ไม่มี Sent ก็สร้าง) สำเนาของผู้ส่ง (`Built::senders_copy`: มี Bcc) พร้อม `\Seen` ลงวันที่จาก Date
- **watch (`ImapWatch<D: Dial>`)** — connection ของตัวเอง (dial เมื่อเริ่ม บน thread ของ watch), ลงทะเบียน `HangUp` กับ
  `WatchHandle`; LIST หา Inbox (ชื่อตามที่ server สะกด — ตรงกับ scope ของ session) และ mailbox อื่นที่ sync อ่าน →
  EXAMINE → บอกข่าวของ scope หนึ่งครั้ง (เมลที่มาระหว่าง pass อ่าน mailbox กับ watch เริ่มอยู่ในนั้นแล้ว IDLE ไม่บอก) →
  `idle(9 นาที)` วนจนถูกหยุด (ต่ออายุก่อน 30 นาทีที่ server รอ และก่อน router ลืม connection ที่เงียบ); EXISTS/EXPUNGE/
  FETCH = ข่าวของ `SyncScope::Mailbox(INBOX)`; error → `Failed(failure(error))`; ถูกหยุดระหว่างรอ → `Stopped` ไม่ใช่ error ของ
  connection ที่ถูกวางสาย. connection หนึ่งรอได้ mailbox เดียว: ที่อื่น (`Others`) ดูด้วย STATUS เทียบกับครั้งก่อน เพราะเมลที่ถูกย้ายออกจาก
  Inbox บนอุปกรณ์อื่นหายไปทันทีแต่จะโผล่ที่ใหม่เมื่ออ่านที่นั่น (เดิมรอ full pass ห้านาที) — มี LIST-STATUS (iCloud, Dovecot, Fastmail) →
  ดูทุก mailbox ทุกสองช่วงของ `Pace` (30/90 s) และทันทีที่มี EXPUNGE หรือผู้ใช้กลับมาที่ Ore; ไม่มี → เฉพาะหลัง EXPUNGE และเฉพาะ mailbox ที่มี role.
  นับเวลารอรวมข้ามข่าวของ Inbox (`idle_while` ทีละ 1 s): ทุกข่าวจบ IDLE หนึ่งรอบ ถ้าเริ่มนับใหม่ทุกครั้ง Inbox ที่มีเมลเข้าถี่จะทำให้ที่อื่นไม่ถูกดูเลย.
  ดูครั้งแรกก่อน EXAMINE จึงไม่มีข่าวไหนหล่น; ข่าวของ Inbox ที่มากับคำตอบ STATUS นับด้วย. ไม่มี IDLE → ถาม STATUS ตาม `Pace` แทน (Gmail
  ผ่าน IMAP ที่ไม่มี IDLE → `Unsupported`)
- **test** — `testing::TestServer` (`bare(prefix)` = account ใหม่ที่มีแค่ Inbox): IMAP server ใน memory ที่เก็บ mailbox, UID, flag, mod-sequence จริง และพูดกับ `Client`
  ตัวเดียวกับของจริงผ่าน connection ใน memory (เอา capability ออกได้ทีละตัว, ตัด connection ที่ command ถัดไปหรือหลังทำ command
  ที่ระบุเสร็จ (`hang_up_after`), ปฏิเสธ command ที่ระบุด้วยคำที่ให้ รวม BYE (`turn_down`), ให้ mailbox นับการเปลี่ยนก่อนที่จะแสดง
  (`fall_behind`/`catch_up`) หรือลบเมลโดยไม่นับ (`expunge_uncounted`), ไม่ยอมเปิด mailbox, ปฏิเสธบรรทัดที่ยาวเกิน 8 KB, เขียน BODYSTRUCTURE ซ้อนจริงรวมเมลที่แนบมาหรือแบบที่
  อ่านไม่ออก (`garble_structure`), มีปัญหากับเมลฉบับเดียว (`trouble`), นับ mod-sequence ถอยหลัง (`count_from`), เปลี่ยนรหัสผ่าน,
  ให้เลขใหม่, เป็นของ Gmail (`TestServer::gmail()`));
  สิ่งที่เกิดระหว่าง IDLE ตาม script: `while_idle([Idle::Deliver/Flag/Expunge/Label/Move/Quiet/Bye])` ทีละ IDLE, หมด script = วางสาย);
  มี test รอบเต็มกับ `MailStore` จริง (archive ที่นี่ → call → ชื่อใหม่ → sync: เมลเดิมอยู่ใน Archive ฉบับเดียว);
  `smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้แทนครั้งเดียว,
  วางสายหลังข้อความ) พูดกับ `ore_smtp::Client` ตัวจริง
