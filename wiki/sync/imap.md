---
sources:
  - crates/ore-sync/src/imap.rs
  - crates/ore-sync/src/imap/link.rs
  - crates/ore-sync/src/imap/dial.rs
  - crates/ore-sync/src/imap/failure.rs
  - crates/ore-sync/src/imap/folders.rs
  - crates/ore-sync/src/imap/testing.rs
---

# Session IMAP (`ore_sync::imap`)

เกี่ยวข้อง: [อ่านเมลจาก IMAP](imap-reading.md), [เปลี่ยนและเก็บเมลบน IMAP](imap-changing.md), [ค้นบน IMAP](imap-search.md), [เฝ้าดู IMAP](imap-watching.md),
[Gmail ผ่าน IMAP](gmail-imap.md), [Sync ต่อ account](account-sync.md), [คุยกับ mail server](../accounts/connections.md)

`ImapSession<D: Dial>` คือ `Session` ของ account ที่เก็บเมลบน IMAP: อ่านทีละ mailbox (`SyncScope::Mailbox`; `Account` =
Refused), ชื่อเมลบน server = `<mailbox>:<uidvalidity>:<uid>` (`names::Name`, อ่านจากขวาเพราะชื่อ mailbox มี `:` ได้) —
เมลที่ย้ายจึงได้ชื่อใหม่. หน้านี้คือสิ่งที่ทุก call ใช้ร่วม: connection, ความหมายของ error และ mailbox ไหนเป็นอะไร

## connection (`link`, `dial`)

`Dial` ทำ connection ที่เข้ารหัสและ sign in แล้ว (`ImapServer`: TLS หรือ STARTTLS ตาม `Server`,
รหัสผ่านอ่านจาก keychain ผ่าน `Credentials` ก่อนต่อทุกครั้ง ไม่ค้างใน memory); ทำเมื่อใช้ครั้งแรกแล้วเก็บไว้; ตัวที่เก็บไว้หลุด
(server ตัด connection ที่นิ่ง) → ทำใหม่แล้วทำ call ซ้ำ *ครั้งเดียว* บอก call ว่าเป็นครั้งที่สอง (connection ใหม่ที่หลุดไม่ลองซ้ำ);
เครื่องตื่นหรือเปลี่ยน network → `Way::reopened()` (ใช้ร่วมกันทุก connection ของ account) ให้ call ถัดไปปล่อย connection ที่ทำไว้
ก่อนหน้าโดยไม่ลอง: ของที่ตายไปขณะหลับดูเหมือนยังอยู่ และจะเงียบไปหนึ่งนาทีเต็มก่อนรู้;
Closed/LetGo (BYE)/Garbled/TooLarge ทิ้ง connection (ไม่รู้ว่าคำตอบถัดไปเริ่มตรงไหน); mailbox ที่เลือกอยู่จำไว้ (`Choose::AsItWas` ไม่
SELECT ซ้ำ, sync ใช้ `Afresh` เพื่อได้ HIGHESTMODSEQ ของตอนนี้); mailbox ที่เมลถูกเอ่ยชื่ออยู่เลือกด้วย `Link::open` ที่เดียว
(`perform`, การลบ, `refetch`, `source`): SELECT ที่ถูกปฏิเสธแปลว่าหายไป (`None`) เฉพาะเมื่อ LIST ไม่มี mailbox นั้นแล้ว; ยังมีอยู่ →
`Refused` เพราะไม่รู้ว่าในนั้นเป็นอย่างไร จึงไม่มีการเปลี่ยนไหนถูกนับว่าทำแล้วทั้งที่ server ไม่ได้ทำ

## error (`failure`)

ที่เดียวที่บอกว่า NO/BAD/BYE แปลว่าอะไร ใช้ทั้งตอน sign in (`sign_in_failure`) และทุก command (`failure`)
เพราะ `Refused` ย้อนการเปลี่ยนของผู้ใช้ และ `SignInRefused` ขอรหัสผ่านใหม่ จึงห้ามพูดกับ server ที่แค่ไม่ว่าง: ดู code ก่อน
(`AUTHENTICATIONFAILED`… → `SignInRefused`, `UNAVAILABLE`/`INUSE` → `Unavailable`, `LIMIT`/`THROTTLED` → `RateLimited`)
ไม่บอก → ดูคำ เพราะ Gmail ตอบ `NO [ALERT] Too many simultaneous connections`/`System Error` (→ `Unavailable`) และ
`Account exceeded command or bandwidth limits` (→ `RateLimited`) ไม่มี code ที่ตรง; BYE และตอน sign in: `[OVERQUOTA]` =
`RateLimited`, `[SERVERBUG]` = `Unavailable`; ตอน sign in คำว่าลองใหม่ทีหลัง/connection มากไปก็ `Unavailable` (หลาย server ตอบแค่คำ);
ที่เหลือ: BYE/หลุด → `Unavailable`, NO ตอน sign in → `SignInRefused`, NO/BAD ของ
command (รวม `[OVERQUOTA]` ของ APPEND และ `[SERVERBUG]` ของ SELECT) → `Refused`; ไม่มีรหัสผ่าน → `NoCredentials`; อ่านไม่ออก →
`Garbled`

## mailbox (`folders`)

SPECIAL-USE ก่อน (`\Sent \Drafts \Archive \Junk \Trash \All \Flagged`), INBOX ตามชื่อ, แล้วชื่อที่ใช้กัน
ทั่วไปที่ชั้นบนสุด (Sent Messages, Deleted Items, Spam …) ชื่อที่น่าจะใช่ที่สุดก่อน ไม่ใช่ที่ server list ก่อน: iCloud ไม่บอก SPECIAL-USE
และ client อื่นมักทิ้ง "Sent" ของตัวเองไว้ข้าง "Sent Messages" จริง (iCloud รู้จาก `XAPPLELITERAL`: `Naming`); role ละไม่เกินหนึ่ง mailbox; `\Noselect`/`\NonExistent`/ชื่อที่
ไม่ใช่ UTF-8 ข้าม; ไม่มี INBOX = Garbled; อ่านตามลำดับ Inbox, Sent, Drafts, Archive, ของผู้ใช้, Junk, Trash (All Mail กับ
Flagged ไม่อ่าน: เป็นสำเนาของที่อื่น)

## mailbox ที่ account ยังไม่มี

เซิร์ฟเวอร์จำนวนมากให้ account ใหม่มาแค่ Inbox แล้วรอให้ client สร้างที่เหลือ. `Session::mailboxes` จึงคืน
Archive, Drafts, Junk, Sent, Trash ที่ไม่มีมาด้วย (`folders::missing`: ชื่อแบบ iCloud เมื่อเป็น iCloud, นำหน้าด้วย prefix ที่ NAMESPACE บอก
เช่น `INBOX.` ซึ่งถามเฉพาะ account ที่ขาด; ชื่อที่ mailbox อื่นใช้อยู่ไม่เสนอ) แล้ว server ได้มันจริงตอนมีเมลจะไปอยู่: `Link::filing_in` ทำก่อนแล้วค่อยสร้างเมื่อถูกปฏิเสธ
เพราะไม่ใช่ทุก server ที่ตอบ `[TRYCREATE]`. **สร้างเฉพาะที่เสนอไว้เท่านั้น**: folder ของผู้ใช้ที่หายไปถูกลบจากที่อื่น สร้างใหม่ = ขัดสิ่งที่ผู้ใช้สั่ง

## server ใน memory ของเทสต์ (`testing`)

`testing::TestServer` (`bare(prefix)` = account ใหม่ที่มีแค่ Inbox): IMAP server ใน memory ที่เก็บ mailbox, UID, flag, mod-sequence จริง และพูดกับ `Client`
ตัวเดียวกับของจริงผ่าน connection ใน memory (เอา capability ออกได้ทีละตัว, ตัด connection ที่ command ถัดไปหรือหลังทำ command
ที่ระบุเสร็จ (`hang_up_after`), ปฏิเสธ command ที่ระบุด้วยคำที่ให้ รวม BYE (`turn_down`), ให้ mailbox นับการเปลี่ยนก่อนที่จะแสดง
(`fall_behind`/`catch_up`) หรือลบเมลโดยไม่นับ (`expunge_uncounted`), ไม่ยอมเปิด mailbox, ปฏิเสธบรรทัดที่ยาวเกิน 8 KB, เขียน BODYSTRUCTURE ซ้อนจริงรวมเมลที่แนบมาหรือแบบที่
อ่านไม่ออก (`garble_structure`), มีปัญหากับเมลฉบับเดียว (`trouble`), นับ mod-sequence ถอยหลัง (`count_from`), เปลี่ยนรหัสผ่าน,
ให้เลขใหม่, เป็นของ Gmail (`TestServer::gmail()`));
สิ่งที่เกิดระหว่าง IDLE ตาม script: `while_idle([Idle::Deliver/Flag/Expunge/Label/Move/Quiet/Bye])` ทีละ IDLE, หมด script = วางสาย);
มี test รอบเต็มกับ `MailStore` จริง (archive ที่นี่ → call → ชื่อใหม่ → sync: เมลเดิมอยู่ใน Archive ฉบับเดียว);
`smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้แทนครั้งเดียว,
วางสายหลังข้อความ) พูดกับ `ore_smtp::Client` ตัวจริง
