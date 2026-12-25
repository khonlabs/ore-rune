---
sources:
  - crates/ore-sync/src/gmail.rs
  - crates/ore-sync/src/gmail/api.rs
  - crates/ore-sync/src/gmail/changing.rs
  - crates/ore-sync/src/gmail/uploading.rs
  - crates/ore-sync/src/gmail/senders.rs
---

# ส่งผ่าน Gmail

เกี่ยวข้อง: [Gmail API](gmail.md), [การถาม Gmail API](gmail-api.md), [ส่งเมล](../writing/sending.md), [สำเนาของ draft บน server](draft-copies.md), [ส่งผ่าน Outlook](outlook-sending.md)

Gmail เก็บสิ่งที่ส่งใน Sent เอง ส่งในนาม address ที่มันยอมให้ และให้ Message-ID ของมันแทนของ Ore. เมลที่ Ore ให้ Gmail ไปเป็น RFC 5322 ทั้งฉบับทาง `/upload/` เสมอ
และทางเดียวกันทั้งที่ส่งและ draft (ข้างล่าง)

## ส่ง (`GmailTransport`)

- `senders::confirm` ก่อน แล้ว upload `/messages/send` เป็นสำเนาของผู้ส่ง (`Built::senders_copy`: มี Bcc). `file_sent` ไม่มีอะไรต้องทำ: คำตอบมี `id` ของสำเนาใน Sent
  (คำตอบอ่านไม่ออก = ไปแล้วแต่ไม่รู้ชื่อ)

## ให้ทั้งฉบับกับ Gmail (`uploading`)

[resumable upload](https://developers.google.com/workspace/gmail/api/guides/uploads#resumable) ทุกฉบับ แม้เล็ก: request แรกบอกว่าจะทำอะไรกับเมลและยาวเท่าไร Gmail ให้ที่ (`Location`) ของฉบับนั้นมา แล้ว
request ที่สองส่งทั้งฉบับไปที่นั่น. แลก request เพิ่มหนึ่งครั้งกับสิ่งที่ upload ในครั้งเดียวไม่มี: ที่นั้น **ทำเมลหนึ่งฉบับไม่ว่าถูกขอกี่ครั้ง และตอบได้ว่าฉบับนั้นเป็นอย่างไรแล้ว** คำตอบที่หายไปกลางทางจึงถามใหม่ได้
แทนที่จะให้ผู้ใช้เดาว่าเมลไปหรือยัง

- เปิดที่ไม่สำเร็จ ไม่ว่าอย่างไร = ยังไม่ไปแน่นอน (`TurnedBack`)
- ส่งแล้วไม่มีคำตอบ หรือ Gmail ล้ม (5xx ใดก็ได้ รวม 503) → รอ 1, 2, 4, 8, 16 s แล้วถามที่เดิมว่าได้ถึงไหน (`Content-Range: bytes */N`): 2xx = ไปแล้ว, 308 = ส่งต่อจาก byte ที่บอก (ได้เพิ่มเมื่อไร การรอเริ่มนับใหม่)
- ถามครบแล้วยังไม่รู้ → ตามที่รู้ครั้งสุดท้าย: Gmail อาจได้ครบ = `Uncertain` ([ผู้ใช้ตัดสิน](../writing/sending.md)), ไม่ครบแน่ = `TurnedBack(Unavailable)` แล้ว outbox เริ่มใหม่ทั้งฉบับทีหลัง. ที่ของ upload ไม่ถูกเก็บไว้: ปิด Ore
  หรือครบเวลาแล้วถามต่อไม่ได้
- 4xx ของการส่ง = ปฏิเสธ ไม่ได้ทำ. 4xx ของการถามไม่ได้พูดถึงเมล จึงไม่เปลี่ยนสิ่งที่รู้
- server ที่รับ upload ของ Google ตอบทุกอย่างใน header และติดป้าย `text/html` ให้คำตอบที่ว่างเปล่า จึงไม่นับเป็น[หน้าเว็บที่มาแทนคำตอบ](gmail-api.md) (`google::is_of_an_upload`)

## draft

- draft = upload `/drafts` เป็น draft ใหม่ทุก save (ไม่รู้ผล = save อีกครั้งทีหลัง: [สำเนาที่เกินถูกเก็บกวาด](draft-copies.md)) ไม่ใช้ `drafts.update`: Gmail ให้ message id ใหม่ทุกครั้งอยู่ดี, ต้องรู้ id ของ draft ซึ่งได้จาก `drafts.list` เท่านั้น, และมันเขียนทับสิ่งที่ผู้ใช้แก้จากที่อื่น.
  draft เดิมลบด้วย `DeleteForever`
- Gmail ไม่รับ flag พร้อม draft (`Provider::flags_kept`: อ่านแล้ว ไม่ติดดาว) ดาวจึงขอทีหลังแบบการเปลี่ยนอื่น

## อยู่ conversation ไหน

reply และ forward (draft และที่ส่ง) ได้ `threadId` ของเมลต้นทาง: ค้น `rfc822msgid:` ของ In-Reply-To หรือตัวท้ายของ References, หาไม่เจอ → ของ References ก่อนหน้าทีเดียว `{…}` ไม่เกิน 20 อัน (เมลที่ตอบอาจถูกลบไปแล้ว)

- Message-ID ที่มีช่องว่าง วงเล็บ หรือปีกกา (Outlook บางรุ่นให้ `<{GUID}@…>`) อยู่ใน `"…"`: [ปีกกาและวงเล็บเป็นคำสั่งของการค้น](https://developers.google.com/workspace/gmail/api/guides/filtering)
  ไม่อย่างนั้นได้เมลของ domain เดียวกันแทน. ที่มี `"` ข้างใน Gmail ค้นไม่ได้ จึงข้าม
- conversation อาจถูกลบระหว่างที่หาเจอกับที่ส่ง: Gmail ปฏิเสธทั้งฉบับ (404 แบบเดียวกับที่หาอะไรไม่เจอ) จึงขออีกครั้งโดยไม่มี `threadId` ผู้ส่งเห็นเป็น conversation ใหม่ ส่วนผู้รับเห็นตาม
  In-Reply-To เหมือนเดิม. ที่ถูกปฏิเสธคือไม่ได้ทำ จึงไม่ไปสองครั้ง

## ส่งในนามใคร (`senders`)

- `GET /settings/sendAs` (ได้ด้วย `gmail.modify`) อ่านทุก `List`: ไม่มี entry หลัก → `Garbled`; ให้ทุก address ที่ Gmail verify แล้ว (`verificationStatus` ไม่ใช่ `pending`) โดย address
  ที่เมลใหม่ส่งจาก (`isDefault`) มาก่อน รวม address หลักด้วยเพราะมันมี `replyToAddress` ของตัวเองได้; ชื่อจาก `displayName` (trim) ยกเว้น address หลักที่ใช้ชื่อซึ่งผู้ใช้ตั้งให้ account ใน Ore, `treatAsAlias` (ไม่มี = จริง) → `is_own`
- `confirm(api, from)` ก่อนส่งจาก address ที่ไม่ใช่ของ account เอง (address หลัก Gmail ส่งได้เสมอ จึงไม่ถาม) อ่านรายการทุกครั้ง เพราะเปลี่ยนได้ใน settings ของ Gmail: address ที่ไม่อยู่ในรายการหรือรอ verify → `Refused`
  พร้อมเหตุผลที่บอกว่าแก้ที่ไหน (Gmail จะส่งในนาม address หลักแทนเงียบ ๆ), รายการที่หยุดทุกอย่าง → error นั้น, ที่อ่านไม่ได้ด้วยเหตุอื่น → ส่งต่อ (ให้ Gmail ตัดสิน)
