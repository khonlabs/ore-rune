---
sources:
  - crates/ore-sync/src/imap/watch.rs
  - crates/ore-imap/src/client/idle.rs
---

# เฝ้าดู IMAP (`ImapWatch`)

เกี่ยวข้อง: [Session IMAP](imap.md), [อ่านเมลจาก IMAP](imap-reading.md), [Sync ในหน้าต่าง](in-the-app.md), [Sync ต่อ account](account-sync.md)

IDLE (RFC 2177) บอกข่าวของ mailbox เดียวต่อ connection. watch จึงมี connection ของตัวเองที่รอข่าวของ Inbox ที่ซึ่งเมลมาถึง
แล้วถามถึงที่อื่นเป็นระยะ. ข่าวบอกแค่ว่า scope ไหนเปลี่ยน; อะไรเปลี่ยนเป็นเรื่องของ pass ที่ตามมา

## Inbox ด้วย IDLE

- **เริ่ม**: ต่อบน thread ของ watch, ลงทะเบียน `HangUp` กับ `WatchHandle`, LIST หา Inbox (ชื่อตามที่ server สะกด ตรงกับ scope ของ session) แล้ว
  EXAMINE ซึ่งไม่แตะ `\Recent` และเปลี่ยนอะไรไม่ได้
- **ข่าวแรกไม่ต้องรอ**: บอกข่าวของ Inbox ทันทีหนึ่งครั้ง เพราะเมลที่มาระหว่าง pass อ่านกับ watch เริ่มอยู่ในนั้นแล้ว IDLE จะไม่บอก
- **รอ**: รอบละไม่เกิน 9 นาที ก่อน 30 นาทีที่ server รอ client ที่เงียบ และก่อน router ลืม connection. EXISTS, EXPUNGE, VANISHED (มีคนรายงานว่า iCloud บอกแบบนี้เมื่อเมลถูกลบ
  ทั้งที่ไม่มีใครเปิด QRESYNC), FETCH คือข่าว; อย่างอื่น
  (`OK Still here` ของ Dovecot, RECENT) แค่จบรอบ
- **จบ**: error → `Failed(failure(error))`; ถูกหยุดระหว่างรอ → `Stopped` ไม่ใช่ error ของ connection ที่ถูกวางสาย

## ที่อื่นด้วย STATUS

เมลที่ถูกย้ายออกจาก Inbox บนอุปกรณ์อื่นหายจาก Inbox ทันที แต่จะโผล่ที่ใหม่เมื่ออ่านที่นั่น ซึ่งถ้าไม่ดูต้องรอ full pass. `Others` จึงเทียบ STATUS ของแต่ละที่กับครั้งก่อน
และบอกข่าวของที่ที่ต่างไป:

| server | ดูที่ไหน | เมื่อไร |
|---|---|---|
| มี LIST-STATUS (Dovecot, iCloud, Fastmail) | ทุก mailbox ที่ sync อ่าน ด้วยคำสั่งเดียว | ทุกสองช่วงของ `Pace` (30/90 s), เมื่อเมลหายจาก Inbox และเมื่อผู้ใช้กลับมาที่ Ore |
| ไม่มี | เฉพาะที่มี role: ถามทีละที่ | หลังเมลหายจาก Inbox เท่านั้น |

- ดูครั้งแรกก่อน EXAMINE จึงไม่มีการเปลี่ยนไหนหล่นระหว่างสองอย่าง; ข่าวของ Inbox ที่แทรกมากับคำตอบ STATUS นับเป็นข่าวด้วย
- เวลาที่รอนับรวมข้ามข่าวของ Inbox (`idle_while` ทีละ 1 s): ทุกข่าวจบ IDLE หนึ่งรอบ ถ้านับใหม่ทุกครั้ง Inbox ที่เมลเข้าถี่จะทำให้ที่อื่นไม่ถูกดูเลย
- mailbox ที่ server ไม่บอกในครั้งนี้เทียบกับที่เคยเป็นในครั้งหน้า

ไม่มี IDLE → ถาม STATUS ของทุกที่รวม Inbox ตาม `Pace` (ไม่มี LIST-STATUS ด้วย → Inbox ที่เดียว). Gmail ผ่าน IMAP มี watch ของตัวเอง:
[Gmail ผ่าน IMAP](gmail-imap.md)
