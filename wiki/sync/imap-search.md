---
sources:
  - crates/ore-sync/src/imap/searching.rs
  - crates/ore-imap/src/search.rs
---

# ค้นบน IMAP (`imap::searching`)

เกี่ยวข้อง: [ค้นบน server](server-search.md), [Session IMAP](imap.md), [ค้นหา](../mail/search.md)

IMAP ค้นได้ทีละ mailbox ด้วย key ของมันเอง (`UID SEARCH`, RFC 3501 §6.4.4) ซึ่งไม่ตรงกับคำค้นของ Ore ทุกข้อ

## ที่ค้นและหน้าของผล

ทีละ mailbox ตามลำดับที่ sync อ่าน (All Mail/Flagged ไม่ค้น: เป็นสำเนาของที่อื่น; `AllMail` ไม่รวม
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
