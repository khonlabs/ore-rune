---
sources:
  - crates/ore-sync/src/imap/searching.rs
  - crates/ore-imap/src/search.rs
---

# ค้นบน IMAP (`imap::searching`)

เกี่ยวข้อง: [ค้นบน server](server-search.md), [Session IMAP](imap.md), [ค้นหา](../mail/search.md)

IMAP ค้นได้ทีละ mailbox ด้วย key ของมันเอง (`UID SEARCH`, RFC 3501 §6.4.4) ซึ่งไม่ตรงกับคำค้นของ Ore ทุกข้อ: ที่ server ตอบกว้างกว่า store ตัดสินซ้ำ
(`Matcher::admits`) ที่มันไม่มี key session ดูเอง

## คำค้นเป็น key

- กลุ่มคำละ key (OR ระหว่างคำในกลุ่ม): `FROM`/`CC`/`BCC`/`SUBJECT`, `list:` → `HEADER LIST-ID`, คำที่เอาออก → `NOT`; และ `UNSEEN`/`SEEN`,
  `FLAGGED`/`UNFLAGGED`, `LARGER`/`SMALLER`. ทุกครั้งมี `UNDELETED`. OR ของ IMAP รับทีละสอง จึงซ้อนแบบแบ่งครึ่ง (`SearchKey::any`): ซ้อนเรียงกันไปแล้วลึกเกินที่
  บาง server ยอม (Stalwart สิบชั้น) เมื่อหาหลายคำหรือหลาย Message-ID
- **หาในที่เดียวกับที่ store หา** — คำที่ไม่บอกที่ = OR ของ `SUBJECT FROM TO CC BCC BODY`, `to:` = ผู้รับทุกแบบ (`TO CC BCC`). ไม่ใช้ `TEXT`: มันดูทั้ง header รวม `Received`
  และลายเซ็น DKIM ที่ server ระหว่างทางเขียน ค้น "google" จึงได้ทุกฉบับที่ผ่าน Google และชื่อธนาคารสามตัวอักษรได้เมลที่ลายเซ็นบังเอิญมีสามตัวนั้น (และ `-คำ` ก็ซ่อนมันไป).
  ชื่อไฟล์เจอจากคำธรรมดาเฉพาะบน server ที่นับ header ของ part เป็น body (Cyrus นับ, Dovecot ไม่); `filename:` เจอทุกที่
- **คำ** — RFC ว่าเป็นข้อความย่อยไม่สนตัวพิมพ์ แต่ server ที่ค้นจาก index (Dovecot กับ Cyrus ที่เปิด full-text search) เจอเป็นคำ. คำของ server ไม่ถูกตัดสินซ้ำ: มันดูใน body
  ที่ Ore ยังไม่มี
- **ตัวอักษรนอก ASCII** ส่งเป็น `CHARSET UTF-8`. Exchange รับแค่ US-ASCII ([`NO [BADCHARSET (US-ASCII)]`](https://github.com/barbushin/php-imap/issues/128)) → บอกผู้ใช้ว่า
  server นี้หาได้แค่ตัวอักษรละติน เพราะไม่มีทางถามอย่างอื่นที่ได้คำตอบถูก
- **วัน** — `SINCE`/`BEFORE` เทียบวันที่ของ INTERNALDATE ในเขตเวลาที่ server ไม่บอก (มักเป็น UTC หรือของเครื่อง): เมลตีหนึ่งของวันที่ 1 ที่กรุงเทพฯ เป็นวันที่ 31 ที่นั่น.
  จึงขอทุกวันที่อาจมีเมลของช่วงนั้น (`SINCE` วันที่ UTC−12, `BEFORE` วันถัดจากวันที่ UTC+14) แล้ว store ตัดด้วยเวลาจริงที่เมลมา
- **เลขที่ server อ่านได้** — Cyrus ปิด connection เมื่อขนาดเกิน 2³¹−1 และไม่รับวันก่อนปี 1900 จึงไม่ส่งเลยจากนั้น: ไม่มีเมลไหนอยู่เลยไปอยู่แล้ว

## ที่ค้นและหน้าของผล

ทีละ mailbox ตามลำดับที่ sync อ่าน (All Mail/Flagged ไม่ค้น: เป็นสำเนาของที่อื่น; `AllMail` ไม่รวม Junk/Trash) หน้าละไม่เกิน `limit` hit ใหม่ต่อ mailbox
ใหม่สุดก่อนตาม UID; hit ที่ Ore มีมาด้วยฟรี. token บอก UIDVALIDITY และ UID ที่หน้าถัดไปอยู่ต่ำกว่า ของแต่ละ mailbox ที่ยังมีอีก. ที่ไม่แสดง:

- hit ที่เลย UID ที่ sync อ่านถึงซึ่ง Ore ไม่มี: เมลใหม่ ปล่อยให้ sync
- mailbox ที่ UIDVALIDITY ไม่ตรงกับที่ sync อ่าน: ข้ามจน sync อ่านใหม่
- mailbox ที่ server ไม่ยอมค้น: ข้าม เว้นแต่ไม่ยอมเลยสักที่ (→ `Refused`)

## ไฟล์ (`searching/files`)

IMAP ไม่มี key สำหรับ `has:attachment` และ `filename:` จึงถาม server ด้วยส่วนที่เหลือของ query แล้วขอ `BODYSTRUCTURE` ของที่เจอทีละ 100 ฉบับ ใหม่สุดก่อน
ตัดสินด้วยไฟล์ที่เมลจะถูก list ด้วย (`listing::attachments`; รูปในเนื้อความไม่นับ) และชื่อแบบเดียวกับที่ store เทียบ (`Matcher`) — list ต่อเฉพาะที่ผ่าน.

- หน้าหนึ่งดูไม่เกิน 500 ฉบับต่อ mailbox จึงจบโดยไม่มี hit ได้: frontier เป็นเวลาของฉบับสุดท้ายที่ดู (`Reached::Mail`) และหน้าถัดไปดูต่อใต้นั้น
- ถามแค่ไฟล์ล้วน → ไล่ทั้ง mailbox ทีละหน้า ข้ามฉบับที่ Ore มี เพราะ store ตัดสินเองแล้ว; มีคำด้วย → ฉบับที่ Ore มีก็ถูกดู เพราะคำอาจอยู่ใน body ที่ยังไม่ได้ดาวน์โหลด
- โครงอ่านไม่ออก → ไม่เจอด้วยชื่อ แต่ `has:attachment` ปล่อยให้ store ตัดสินจาก Content-Type
- `filename:a OR คำ` → `Refused`: ฝั่งหนึ่ง server รู้ อีกฝั่งโครงรู้ ไม่มีใครตอบได้ทั้งสอง
- กล่องใหญ่ที่หาชื่อซึ่งไม่มีอยู่ถูกไล่จนหมดตราบที่ผู้ใช้ยังรอผล (หน้าละ ~5 command) — ไม่มีทางลัด: key ที่ใกล้สุด (`HEADER Content-Type multipart/mixed`) พลาดเมลที่เป็น
  ไฟล์ล้วน
