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
เมลที่ย้ายจึงได้[ชื่อใหม่](names.md). หน้านี้คือสิ่งที่ทุก call ใช้ร่วม: connection, ความหมายของ error และ mailbox ไหนเป็นอะไร

## connection (`link`, `dial`)

sign in แล้วถาม CAPABILITY ใหม่ แล้วบอก server ว่าเป็นโปรแกรมอะไร (`ID`, RFC 2971: ชื่อกับ version เท่านั้น) ถ้ามันรับ คำตอบไม่มีผลอะไร: Gmail
[ขอให้ทำ](https://developers.google.com/workspace/gmail/imap/imap-extensions) และ NetEase (163.com, 126.com) ไม่ยอมเปิด mailbox ให้ connection ที่ไม่บอก
([`NO SELECT Unsafe Login`](https://sourceforge.net/p/isync/bugs/73)) ทั้งที่ RFC ห้าม server ทำอย่างนั้น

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

ที่เดียวที่บอกว่า NO/BAD/BYE แปลว่าอะไร ใช้ทั้งตอน sign in (`sign_in_failure`) และทุก command (`failure`) เพราะ `Refused` ย้อนการเปลี่ยนของผู้ใช้ และ
`SignInRefused` ขอรหัสผ่านใหม่ จึงห้ามพูดกับ server ที่แค่ไม่ว่าง. ดู code ก่อน (RFC 5530) ไม่บอกจึงดูคำ:

| server บอก | แปลว่า |
|---|---|
| `[AUTHENTICATIONFAILED]` `[AUTHORIZATIONFAILED]` `[EXPIRED]` | `SignInRefused` |
| `[UNAVAILABLE]` `[INUSE]`; คำ "too many simultaneous connections", "system error" (Gmail), "temporary failure" กับ "temporarily" (Yahoo), "server unavailable" (Exchange) … | `Unavailable` |
| `[THROTTLED]`; คำ "bandwidth limits" (Gmail), "rate limit" (Yahoo: [`NO [LIMIT] CAPABILITY Rate limit hit.`](https://bugzilla.mozilla.org/show_bug.cgi?id=1727971)), "throttled" (Exchange Online) | `RateLimited` |
| `* NO [LIMIT] Rate limit hit.` กลางคำตอบที่จบด้วย OK (Yahoo: [ให้มาแค่บางส่วน](https://sourceforge.net/p/isync/bugs/87/)) | เหมือน command ถูกปฏิเสธด้วยคำนั้น: สิ่งที่ได้มาไม่ใช่ทั้งหมดที่มี |
| `[OVERQUOTA]` `[LIMIT]` `[SERVERBUG]` ใน BYE หรือตอน sign in | สองอันแรก `RateLimited`, อันหลัง `Unavailable`: ตอนนั้นยังไม่ได้ขออะไรให้เกินพื้นที่ |
| BYE อื่น หรือหลุด | `Unavailable` |
| NO อื่นตอน sign in | `SignInRefused` เว้นแต่คำว่าลองใหม่ทีหลัง หรือคนมากไป (หลาย server ตอบแค่คำ) |
| NO/BAD อื่นของ command รวม `[OVERQUOTA]` ของ APPEND, `[SERVERBUG]` ของ SELECT และ `[LIMIT]` | `Refused` |
| อ่านไม่ออก | `Garbled` |

`[LIMIT]` ของ RFC คือขีดจำกัดของสิ่งที่ server เก็บได้ ("At most 32 flags in one mailbox") ถามอีกกี่ครั้งก็เท่าเดิม จึงไม่ใช่ `RateLimited` เว้นแต่คำของมันบอก.
Exchange ที่ sign in ผ่านแต่ต่อถึงกล่องไม่ได้ตอบทุกอย่างว่า `BAD User is authenticated but not connected`: ไม่ได้ว่าอะไรสิ่งที่ขอ จึงเป็น `Unavailable` และ connection นั้น
ถูกทิ้ง (`is_the_end`) เหมือนตัวที่หลุด. ไม่มีรหัสผ่านในเครื่อง → `NoCredentials` โดยไม่ต่อ

## mailbox (`folders`)

SPECIAL-USE ก่อน (`\Sent \Drafts \Archive \Junk \Trash \All \Flagged`), INBOX ตามชื่อ, แล้วชื่อที่ใช้กัน
ทั่วไปที่ชั้นบนสุด (Sent Messages, Deleted Items, Spam …) ชื่อที่น่าจะใช่ที่สุดก่อน ไม่ใช่ที่ server list ก่อน: iCloud ไม่บอก SPECIAL-USE
และ client อื่นมักทิ้ง "Sent" ของตัวเองไว้ข้าง "Sent Messages" จริง (iCloud รู้จาก `XAPPLELITERAL`: `Naming`); role ละไม่เกินหนึ่ง mailbox; `\Noselect`/`\NonExistent`/ชื่อที่
ไม่ใช่ UTF-8/ชื่อที่มีแต่ตัวคั่น ข้าม; ที่ server list ซ้ำ (`INBOX` กับ `Inbox` คือที่เดียวกัน) นับครั้งแรก: store ไม่รับรายชื่อที่มีซ้ำ
ทั้ง account จึงจะหยุดเพราะบรรทัดเดียว; ไม่มี INBOX = Garbled; อ่านตามลำดับ Inbox, Sent, Drafts, Archive, ของผู้ใช้, Junk, Trash (All Mail กับ
Flagged ไม่อ่าน: เป็นสำเนาของที่อื่น)

## mailbox ที่ account ยังไม่มี

เซิร์ฟเวอร์จำนวนมากให้ account ใหม่มาแค่ Inbox แล้วรอให้ client สร้างที่เหลือ. `Session::mailboxes` จึงคืน
Archive, Drafts, Junk, Sent, Trash ที่ไม่มีมาด้วย (`folders::missing`: ชื่อแบบ iCloud เมื่อเป็น iCloud, นำหน้าด้วย prefix ที่ NAMESPACE บอก
เช่น `INBOX.` ซึ่งถามเฉพาะ account ที่ขาด; ชื่อที่ mailbox อื่นใช้อยู่ไม่เสนอ) แล้ว server ได้มันจริงตอนมีเมลจะไปอยู่: `Link::filing_in` ทำก่อนแล้วค่อยสร้างเมื่อถูกปฏิเสธ
เพราะไม่ใช่ทุก server ที่ตอบ `[TRYCREATE]`. **สร้างเฉพาะที่เสนอไว้เท่านั้น**: folder ของผู้ใช้ที่หายไปถูกลบจากที่อื่น สร้างใหม่ = ขัดสิ่งที่ผู้ใช้สั่ง

## server ใน memory ของเทสต์ (`testing`)

`TestServer::icloud()` (`testing/icloud.rs`) ตอบอย่างที่คนรายงานว่า iCloud ตอบ เพราะไม่มี iCloud จริงให้ลอง: ชื่อ mailbox ของมัน, ไม่มี MOVE กับ SPECIAL-USE,
VANISHED แทน EXPUNGE, SEARCH ที่ยังเจอเมลที่ลบไปแล้ว หรือไม่ตอบ `* SEARCH` เลยเมื่อไม่เจอ และ BODYSTRUCTURE ที่มี `"` โดยไม่ escape
([ที่คนเจอใน ENVELOPE ของมัน](https://developer.apple.com/forums/thread/731802)) หรือขาด parameter; มีรอบสุ่มของตัวเอง (`in_step/imap`).

`testing::TestServer` (`bare(prefix)` = account ใหม่ที่มีแค่ Inbox): IMAP server ใน memory ที่เก็บ mailbox, UID, flag, mod-sequence จริง และพูดกับ `Client`
ตัวเดียวกับของจริงผ่าน connection ใน memory (เอา capability ออกได้ทีละตัว, ตัด connection ที่ command ถัดไปหรือหลังทำ command
ที่ระบุเสร็จ (`hang_up_after`), ปฏิเสธ command ที่ระบุด้วยคำที่ให้ รวม BYE (`turn_down`), ให้ mailbox นับการเปลี่ยนก่อนที่จะแสดง
(`fall_behind`/`catch_up`) หรือลบเมลโดยไม่นับ (`expunge_uncounted`), ไม่ยอมเปิด mailbox, ปฏิเสธบรรทัดที่ยาวเกิน 8 KB, เขียน BODYSTRUCTURE ซ้อนจริงรวมเมลที่แนบมาหรือแบบที่
อ่านไม่ออก (`garble_structure`), มีปัญหากับเมลฉบับเดียว (`trouble`), นับ mod-sequence ถอยหลัง (`count_from`), ทำให้ครั้งละไม่กี่ฉบับ (`taking_at_a_time`), เปลี่ยนรหัสผ่าน,
ให้เลขใหม่, เป็นของ Gmail (`TestServer::gmail()`)). คำตอบเดียวกันพูดเป็นคำของ server อื่นได้ (`speaking_freely`, `testing/manner.rs`): ตัวพิมพ์เล็ก, string เป็น literal,
FETCH ฉบับเดียวแบ่งเป็นสอง response, item, เมล และ mailbox สลับลำดับ, ข่าวที่ไม่ได้ถามแทรก — ทั้งหมดที่ RFC 3501 §7 และ §9 ให้ทำได้; รอบสุ่มและเมลพิลึกทั้งชุดต้องจบเหมือนกันทั้งสองแบบ.
สิ่งที่เกิดระหว่าง IDLE ตาม script: `while_idle([Idle::Deliver/Flag/Expunge/Label/Move/Quiet/Bye])` ทีละ IDLE, หมด script = วางสาย;
มี test รอบเต็มกับ `MailStore` จริง (archive ที่นี่ → call → ชื่อใหม่ → sync: เมลเดิมอยู่ใน Archive ฉบับเดียว);
`smtp::testing::TestSmtp`: SMTP server ใน memory (AUTH PLAIN, MAIL/RCPT/DATA, เก็บสิ่งที่รับ, ตอบขั้นไหนก็ได้แทนครั้งเดียว,
วางสายหลังข้อความ) พูดกับ `ore_smtp::Client` ตัวจริง
