---
sources:
  - crates/ore-sync/src/imap/watch.rs
  - crates/ore-imap/src/client/idle.rs
---

# เฝ้าดู IMAP (`ImapWatch`)

เกี่ยวข้อง: [Session IMAP](imap.md), [Sync ในหน้าต่าง](in-the-app.md), [Sync ต่อ account](account-sync.md)

server บอกข่าวของ mailbox เดียวต่อ connection (IDLE, RFC 2177) ที่เหลือต้องถาม

## Inbox ด้วย IDLE ที่อื่นด้วย STATUS

connection ของตัวเอง (dial เมื่อเริ่ม บน thread ของ watch), ลงทะเบียน `HangUp` กับ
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
