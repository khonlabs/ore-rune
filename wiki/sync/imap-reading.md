---
sources:
  - crates/ore-sync/src/imap/reading.rs
  - crates/ore-sync/src/imap/pass.rs
  - crates/ore-sync/src/imap/names.rs
  - crates/ore-sync/src/imap/outline.rs
  - crates/ore-sync/src/imap/surveying.rs
---

# อ่านเมลจาก IMAP (`imap::reading`, `imap::pass`)

เกี่ยวข้อง: [Session IMAP](imap.md), [เปลี่ยนและเก็บเมลบน IMAP](imap-changing.md), [เมลที่อาจไม่ตรงกับ server](in-doubt.md), [สิ่งที่ server มี](server-copy.md), [เมลที่ยังไม่รู้ชื่อ](names.md)

แต่ละ mailbox อ่านด้วย UID ที่เมลมีอยู่ที่นั่น ตั้งแต่ที่ cursor บอกว่าอ่านถึง แล้วเทียบรายชื่อทั้งสองทางกับที่ Ore มี

## cursor (`names::Cursor`)

`imap1 <validity> <next> <modseq> <oldest> <unlisted|->`: UIDVALIDITY ที่อ่าน, UID ถัดจากเมล
ใหม่สุดที่เจอ, mod-sequence (`ModSeqs`), UID เก่าสุดที่อ่านย้อนถึง, UID ที่เจอแล้วแต่ยังไม่ list (เขียนเป็น range); cursor ที่อ่าน
ไม่ออกหรือ UIDVALIDITY เปลี่ยน → `reset` แล้วอ่านใหม่. cursor ไปไม่เกินสิ่งที่อ่านมาจริง ไม่ใช่เลขที่ SELECT บอก: Gmail นับการเปลี่ยน
ใน UIDNEXT/HIGHESTMODSEQ ก่อนที่ SEARCH/FETCH จะเห็น ตั้งตามเลขนั้นคือข้ามเมลหรือ flag นั้นไปตลอด. `next` จึงไม่ดู UIDNEXT และ
mod-sequence ตามหลังหนึ่ง pass: `<read>/<said>` = อ่านครบถึงไหน / mailbox บอกว่าอยู่ไหนเมื่อ pass ก่อน (เท่ากันเขียนเลขเดียว,
ไม่มี = `-`) การเปลี่ยนหนึ่งจึงถูกอ่านสอง pass แล้ว mailbox ที่บอกเลขเดิมสองครั้งไม่ถูกอ่านอีก

## `\Deleted` = ไม่มีแล้ว

client จำนวนมาก (Thunderbird, Outlook, script) ลบด้วยการติด `\Deleted` แล้ว EXPUNGE ทีหลังหรือไม่เลย และ
iCloud เองย้ายแบบ COPY + `\Deleted`: ทุก SEARCH จึงมี `UNDELETED` และ FETCH ที่ติดมาถูกข้าม; เอา `\Deleted` ออก = เมลกลับมา

## pass หนึ่ง (`reading`, `pass`)

ครั้งแรก `UID SEARCH UNDELETED` เอา 200 ฉบับใหม่สุด บวกเท่าที่[ค้นอยู่](names.md) (ที่เก่ากว่ารอ Load Older; `reached_end` เมื่ออ่านถึง UID 1);
อ่านย้อน (`older`): `UID SEARCH UID <oldest−1001>:<oldest−1> UNDELETED` (เจอไม่เกิน 50 จึงถามตั้งแต่ 1: เลขของเมลแสนฉบับยาวเกือบล้านตัวอักษรต่อการกดครั้งหนึ่ง) เอา 50 ฉบับใหม่สุด, `oldest` ลงไปที่ UID ต่ำสุดที่ list (หรือ 1 เมื่อไม่เหลือ
ข้างล่าง); UIDVALIDITY เปลี่ยนหรือ cursor อ่านไม่ออก → ชุดว่าง;
ครั้งต่อไปถามครั้งเดียวว่า mailbox มีอะไร (`Pass::begin`: `UID SEARCH UID <ที่มีซึ่งเก่ากว่า oldest>,<oldest>:4294967295 UNDELETED`) แล้วใช้คำตอบ
เดียวนั้นสองทาง: ที่ใหม่ตั้งแต่ `next` list ใหม่สุดก่อนครั้งละ 50 (`more` จนหมด) และเมื่อจบ pass เทียบกับที่ Ore มี (`Pass::recheck`): ที่ Ore มีแต่ไม่อยู่ใน
คำตอบ → vanished, ที่อยู่แต่ Ore ไม่มี → list 50 ฉบับใหม่สุดใน pass นั้นเอง (ที่เหลือ pass ถัดไป; ค้นอยู่ → ทั้งหมด). คำตอบนั้นถูกสอบกับ
mailbox เองก่อน ([ข้างล่าง](#search-ที่ไม่ตรงกับ-mailbox-passcheck)).
ทางหลังจำเป็นเพราะ cursor เดินหน้าผ่าน UID ไปแล้ว: เมลที่ตอนนั้น server ยังไม่แสดง,
ไม่ยอมบอก, หรือติด `\Deleted` อยู่ จะไม่มีวันถูกถามอีก. ฉบับที่เจอทางนี้ UID ไม่ใหม่ จึงไม่ใช่ทุกฉบับที่เพิ่งมา: `came` ระบุเฉพาะที่ server ได้รับหลัง
`new_since` (`add_missing`) เมลเก่าที่ถูกเอา `\Deleted` ออกจึงไม่ถูกแจ้งเป็นเมลใหม่; flag:
CONDSTORE อ่านเฉพาะที่เปลี่ยนตั้งแต่ `ModSeqs::read` (`CHANGEDSINCE`; mailbox ไม่เปลี่ยน = ไม่อ่าน; ยังไม่มี หรือเลขถอยหลังอย่าง server
ที่กู้จาก backup หรือที่ไม่ยอมบอกเฉพาะที่เปลี่ยน = อ่านทั้งหมด), ไม่มี CONDSTORE อ่านทั้งหมด; mailbox ที่ไม่มีแล้ว → เมลของมัน vanished

mailbox ใหญ่ของ Yahoo กับ AOL แสดงผ่าน IMAP แค่ฉบับใหม่สุดจำนวนหนึ่ง (Limited View ของ
[คู่มือ](https://senders.yahooinc.com/static/Yahoo_Aol%20IMAP%20Pagination%20and%20Mail%20Sync-7564bd8d996168f4b38eee1440784515.pdf); คนใช้เจอที่ 10,000) เก่ากว่านั้น Ore ไม่เห็นและ
ฉบับที่ถูกเมลใหม่ดันพ้นไปก็หายจาก Ore เหมือนที่ถูกลบ เพราะ server บอกเหมือนกันทุกอย่าง

## SEARCH ที่ไม่ตรงกับ mailbox (`Pass::check`)

SEARCH ของบาง server มาจาก index ที่ตามหลัง mailbox. ของ iCloud มีคนรายงานว่ายังเจอเมลที่ลบจากมือถือไปแล้ว (ไม่ได้ลองกับ iCloud จริง): ถ้าเชื่อมันอย่างเดียว เมลนั้นค้างอยู่ใน Ore ตลอดไป และฉบับที่ Ore ไม่มีทำให้ mailbox
ดูเหมือนยังอ่านไม่หมดทุก pass; ที่ตกหล่นก็ทำให้เมลที่ยังอยู่หายจาก Ore. ผู้ตัดสินจึงเป็น `FETCH (UID FLAGS)` ซึ่ง server ตอบจากตัว mailbox (`there`): ฉบับที่มันไม่บอก flag คือไม่มีแล้ว

- ฉบับที่ Ore มีแต่ SEARCH ไม่เจอ → ถามก่อนนับว่า vanished
- SEARCH เจอมากกว่าที่ mailbox มี (EXISTS ลบด้วยจำนวนที่อยู่ก่อนฉบับเก่าสุดที่อ่านถึง ซึ่งเลขลำดับของฉบับนั้นบอก) → ถามทุกฉบับที่เจอ แล้วตัดที่ไม่มีออก. ตรงกันอยู่แล้วไม่ถาม:
  mailbox ปกติเสียแค่ FETCH ฉบับเดียว หรือไม่เสียเลยเมื่ออ่านครบถึงฉบับแรก

Gmail ผ่าน IMAP ไม่ผ่านทางนี้ ([Gmail ผ่าน IMAP](gmail-imap.md))

## mailbox ที่ไม่มีอะไรเปลี่ยน (`pass::Settled`)

mailbox ที่ pass ก่อนไม่เหลืออะไรให้อ่าน (mod-sequence เดิมสองครั้ง, ไม่ขาดฉบับไหน, UIDNEXT ไม่เลย
`next`) และ SELECT ครั้งนี้ตอบเหมือนเดิมทุกข้อ ถูกข้ามโดยไม่ค้น: pass ที่เงียบจึงเป็น LIST หนึ่งกับ SELECT mailbox ละหนึ่ง ไม่ว่ามีเมลเท่าไร. UIDNEXT ที่เลย
`next` คือเมลใหม่ที่ server นับแล้วแต่ยังไม่แสดง หรือฉบับใหม่สุดที่ถูกลบก่อน Ore เห็น ซึ่งแยกกันไม่ออก → ค้นทุก pass จนเจอฉบับที่ใหม่กว่า. ไม่มี CONDSTORE →
ไม่ข้าม เพราะไม่มีอะไรบอกว่า flag เปลี่ยน. มีเมลที่ค้นอยู่ → ไม่ข้าม: ถ้ามันถูกลบหรือย้ายมาจากที่อื่นก่อนแล้ว
server ไม่ได้ย้ายอะไร SELECT จึงตอบเหมือนเดิม และมีแต่การอ่านที่บอกได้. server ที่ลบเมลโดยไม่นับเป็นการเปลี่ยนยังบอกด้วยจำนวนเมล
(EXISTS); ที่นับผิด หรือแสดงการเปลี่ยนอย่างอื่นช้ากว่าที่นับเกินสอง pass ไม่มีเลขไหนบอก → ข้ามติดกันได้ไม่เกิน `PASSED_OVER` (11 pass ราวหนึ่งชั่วโมง) และจำไว้แค่ใน
session: เปิด Ore ใหม่หรือ worker เริ่มใหม่ = อ่านเต็มทุก mailbox. Gmail ผ่าน IMAP ไม่ข้าม: ที่นั่นนับก่อนแสดงเป็นเรื่องปกติ และมีแค่สาม folder

LIST-STATUS บอกตัวเลขเดียวกันของทุก mailbox ในคำตอบเดียว แต่ pass ไม่ใช้แทน SELECT: คำตอบนั้นเป็นของตอนเริ่ม pass ส่วน SELECT เป็นของตอนที่อ่านถึง mailbox นั้น. ข่าวจาก
watch ที่มาระหว่างนั้นไม่ทำให้ mailbox ที่รออ่านอยู่แล้วถูกอ่านซ้ำ (`read_again` ใน `ore-core/src/sync/mail.rs`) จึงจะหล่นไปถึง full pass หน้า เช่นเมลที่ย้ายจากมือถือไม่โผล่ที่ไหนห้านาที. ที่ได้คืนคือ round trip ละ
mailbox ทุกห้านาทีซึ่งไม่มีใครรอ

## อ่านใหม่ (`refetch`)

mailbox ที่หายไป → เมลของมัน vanished; ชื่อใต้ UIDVALIDITY เก่า → `reset`; ที่ server ไม่ยอมเปิด → `Refused` ให้เมลที่นี่คงไว้; ฉบับที่ FETCH ไม่บอก
ถูกถามเฉพาะ flag ก่อนว่ายังอยู่ไหม (`gone`; server ปฏิเสธ → ถามด้วย SEARCH): ไม่บอก ≠ ไม่มี — server ที่อ่านฉบับหนึ่งไม่ออกเคยทำให้ฉบับนั้นหายจาก Ore

ทั้งฉบับ (`source`) ที่ server ให้มาศูนย์ byte ไม่ใช่เมลเปล่า: RFC 2180 §4.1.3 ให้ตอบอย่างนั้นกับฉบับที่ session อื่นเพิ่งลบ และ server ที่ทำไฟล์ของเมลหายก็เหลือแค่นั้น → `Refused`
ไม่เก็บทับเนื้อความกับไฟล์ที่ list ไว้

## list โดยไม่อ่านทั้งฉบับ

FETCH `UID FLAGS INTERNALDATE BODYSTRUCTURE` + header field ที่แถวใช้ (รวม `LIST-ID LIST-POST
LIST-UNSUBSCRIBE PRECEDENCE AUTO-SUBMITTED` ที่บอกหมวดของเมล) → `ore_mime::listing::listed`
(ไฟล์แนบจาก BODYSTRUCTURE, ขนาด base64 นับแบบที่ decode แล้ว); preview จาก `BODY.PEEK[<part>]<0.4096>` (HTML 16384)
command เดียวต่อ part ที่อยู่ตำแหน่งเดียวกัน (server ไม่ยอม → ไม่มี preview); received = INTERNALDATE (ไม่มี → Date → epoch);
FETCH ที่ถูกปฏิเสธทั้ง command ถามใหม่ทีละครึ่งจนเหลือฉบับที่ server อ่านไม่ได้จริง ซึ่งข้ามไป (`fetch_each`; ปฏิเสธทุกฉบับ = `Refused`); เมลที่ BODYSTRUCTURE อ่านไม่ออก → FETCH
ซ้ำเฉพาะฉบับที่ยังไม่มี header (คำตอบที่ขาดอาจเป็นครึ่งหนึ่งของฉบับที่อีก response พูดถึงแล้ว) โดยไม่ขอโครง แล้ว list จาก header: ไม่มี preview, `Attachments::Unlisted` (มีไฟล์ไหมดูจาก Content-Type)
จนอ่านทั้งฉบับ — ฉบับอื่นใน batch ไม่เสียอะไร

## ทั้ง account เป็นอย่างไร (`surveying`)

ต่อ mailbox: `UNSEEN UNDELETED`, `FLAGGED UNDELETED`, `UNDELETED` → `Standing` ของทุกฉบับ
(IMAP ไม่จัดหมวด: `category: None`); ให้ flag ที่ server เปลี่ยนแต่ไม่เคยบอกผ่าน mod-sequence ไม่ผิดค้าง; `lacking` = ที่ติด flag แต่
Ore ไม่มี (เก่ากว่าที่อ่านย้อนถึง) เว้น Junk/Trash ให้ Flagged ครบ; mailbox ที่ server ไม่ยอมเปิด → เมลของมันอยู่ใน `unsaid`
