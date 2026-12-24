---
sources:
  - crates/ore-sync/src/gmail.rs
  - crates/ore-sync/src/gmail/api.rs
  - crates/ore-sync/src/gmail/changing.rs
  - crates/ore-sync/src/gmail/senders.rs
---

# ส่งผ่าน Gmail

เกี่ยวข้อง: [Gmail API](gmail.md), [การถาม Gmail API](gmail-api.md), [ส่งเมล](../writing/sending.md), [สำเนาของ draft บน server](draft-copies.md), [ส่งผ่าน Outlook](outlook-sending.md)

Gmail เก็บสิ่งที่ส่งใน Sent เอง ส่งในนาม address ที่มันยอมให้ และให้ Message-ID ของมันแทนของ Ore. เมลที่ Ore ให้ Gmail ไปเป็น RFC 5322 ทั้งฉบับทาง `/upload/` เสมอ

## ส่ง (`GmailTransport`)

- `senders::confirm` ก่อน แล้ว upload `/messages/send` เป็นสำเนาของผู้ส่ง (`Built::senders_copy`: มี Bcc). `file_sent` ไม่มีอะไรต้องทำ: คำตอบมี `id` ของสำเนาใน Sent
  (คำตอบอ่านไม่ออก = ไปแล้วแต่ไม่รู้ชื่อ)
- ไม่มีคำตอบหลังส่ง (`FetchError::Unanswered`) หรือ Gmail ล้มกลางทาง (5xx ที่ไม่ใช่ 503 หรือการจำกัดจำนวน) → `SendError::Uncertain` เพราะเมลอาจไปแล้ว, ต่อไม่ติดหรือ 503 → `TurnedBack(Unavailable)`

## draft

- draft = upload `/drafts` เป็น draft ใหม่ทุก save ไม่ใช้ `drafts.update`: Gmail ให้ message id ใหม่ทุกครั้งอยู่ดี, ต้องรู้ id ของ draft ซึ่งได้จาก `drafts.list` เท่านั้น, และมันเขียนทับสิ่งที่ผู้ใช้แก้จากที่อื่น.
  draft เดิมลบด้วย `DeleteForever`
- Gmail ไม่รับ flag พร้อม draft (`Provider::flags_kept`: อ่านแล้ว ไม่ติดดาว) ดาวจึงขอทีหลังแบบการเปลี่ยนอื่น

## อยู่ conversation ไหน

reply (draft และที่ส่ง) ได้ `threadId` ของเมลที่ตอบ: ค้น `rfc822msgid:` ของ In-Reply-To, หาไม่เจอ → ของ References ก่อนหน้าทีเดียว `{…}` ไม่เกิน 20 อัน (เมลที่ตอบอาจถูกลบไปแล้ว)

- Message-ID ที่มีช่องว่าง วงเล็บ หรือปีกกา (Outlook บางรุ่นให้ `<{GUID}@…>`) อยู่ใน `"…"`: [ปีกกาและวงเล็บเป็นคำสั่งของการค้น](https://developers.google.com/workspace/gmail/api/guides/filtering)
  ไม่อย่างนั้นได้เมลของ domain เดียวกันแทน. ที่มี `"` ข้างใน Gmail ค้นไม่ได้ จึงข้าม
- conversation อาจถูกลบระหว่างที่หาเจอกับที่ส่ง: Gmail ปฏิเสธทั้งฉบับ (404 แบบเดียวกับที่หาอะไรไม่เจอ) จึงขออีกครั้งโดยไม่มี `threadId` ผู้ส่งเห็นเป็น conversation ใหม่ ส่วนผู้รับเห็นตาม
  In-Reply-To เหมือนเดิม. ที่ถูกปฏิเสธคือไม่ได้ทำ จึงไม่ไปสองครั้ง

## ส่งในนามใคร (`senders`)

- `GET /settings/sendAs` (ได้ด้วย `gmail.modify`) อ่านทุก `List`: ไม่มี entry หลัก → `Garbled`; alias = ที่ไม่ใช่ address หลักและ Gmail verify แล้ว (`verificationStatus` ไม่ใช่ `pending`), ชื่อจาก
  `displayName` (trim), `replyToAddress`, `treatAsAlias` (ไม่มี = จริง) → `is_own`
- `confirm(api, from)` ก่อนส่งจาก address ที่ไม่ใช่ของ account เอง (address หลัก Gmail ส่งได้เสมอ จึงไม่ถาม) อ่านรายการทุกครั้ง เพราะเปลี่ยนได้ใน settings ของ Gmail: address ที่ไม่อยู่ในรายการหรือรอ verify → `Refused`
  พร้อมเหตุผลที่บอกว่าแก้ที่ไหน (Gmail จะส่งในนาม address หลักแทนเงียบ ๆ), รายการที่หยุดทุกอย่าง → error นั้น, ที่อ่านไม่ได้ด้วยเหตุอื่น → ส่งต่อ (ให้ Gmail ตัดสิน)
