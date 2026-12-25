---
sources:
  - crates/ore-sync/src/gmail.rs
  - crates/ore-sync/src/gmail/labels.rs
  - crates/ore-sync/src/gmail/categories.rs
  - crates/ore-sync/src/gmail/changing.rs
  - crates/ore-sync/src/gmail/searching.rs
  - crates/ore-sync/src/gmail/query.rs
  - crates/ore-sync/src/gmail/testing.rs
  - scripts/gmail-api.sh
---

# Gmail ผ่าน Gmail API (`ore_sync::gmail`)

เกี่ยวข้อง: [อ่านเมลจาก Gmail](gmail-reading.md), [ส่งผ่าน Gmail](gmail-sending.md), [การถาม Gmail API](gmail-api.md), [สิ่งที่ยังต้องถาม Gmail จริง](gmail-unknowns.md),
[Sync ต่อ account](account-sync.md), [Gmail ผ่าน IMAP](gmail-imap.md)

`GmailAccount::new(http, tokens, timer, address)` → `session()` + `transport()` + `watch()` ที่ใช้ access token และ quota ชุดเดียวกัน. scope ที่ขอคือ `gmail.modify`: ทำได้ทุกอย่างที่นี่
นอกจากลบเมลถาวร

## label (`labels`)

- place ของ Gmail (Inbox, Important, Sent, Drafts, Spam, Trash) + label ของผู้ใช้ (ซ้อนด้วย `/`) เป็น mailbox ตาม id, Starred เป็น Flagged (ไม่อยู่ใน mailbox ของเมล: เป็น flag), All Mail ได้ id ของ Ore เอง
  (`ore:all-mail`, Gmail ไม่มี label นี้); Unread/Starred/Drafts → flag; mark อื่นของ Gmail ไม่นับ
- category (`CATEGORY_PERSONAL/PROMOTIONS/SOCIAL/UPDATES/FORUMS`) ไม่เป็น mailbox แต่เป็น `Header::category` ของเมลแทนที่ Ore เดา (`categories::of`; ไม่มี label หมวด = Primary, ไม่เดา)
- `Labels` ถือรายการ label ของ session: อ่านครั้งแรกที่ต้องใช้, ใหม่ทุก `mailboxes` และเมื่อเมลเอ่ยถึง label ที่ไม่เคยได้ยิน (`placing` → `Places`); ที่ยังไม่อยู่ในรายการหลังถามแล้ว = ถูกลบไปแล้ว: ไม่ file อะไร และไม่ถามถึงอีก
  (Gmail ยังเอ่ยชื่อ label ที่ลบแล้วใน history)

## เปลี่ยน (`changing`)

- `Call` หนึ่งเป็น `Relabel { add, remove }` (flag เป็น Unread/Starred, ที่เหลือ file เมล รวม Spam และ Trash ที่เป็น label ธรรมดา), Sent/Drafts/All Mail ไม่ส่ง: Gmail file เอง และ
  [ปฏิเสธคนที่ขอ](https://developers.google.com/workspace/gmail/api/guides/labels). `Refile::To` เอาออกจากทุก label ที่ file เมล นอกจากที่ย้ายไป
- `DeleteForever` → draft ลบจริงด้วย `drafts.delete` (id ของ draft จาก `drafts.list` ครั้งเดียวต่อ call; ที่อยู่ใน Trash แล้วก็หาเจอด้วย `includeSpamTrash`), เมลอื่นเข้า Trash ออกจาก Spam และ Inbox (Gmail ลบเองหลัง 30 วัน:
  `Deletion::Trashed`). สำเนาของ draft ที่ Ore ปล่อย (`LetGo`) ลบเฉพาะที่ยังเป็น draft: ที่ไม่ใช่แล้วคือเมลที่ถูกส่งไป ไม่ทิ้งลง Trash
- **request เดียวต่อ call**: เมลเดียว `messages/{id}/modify`, หลายฉบับ `messages/batchModify` (ไม่เกิน 1,000 ฉบับต่อครั้ง) — ห้ามแยกเป็น request ต่อฉบับใน batch: Gmail ติด label ที่ conversation ด้วย และเอาออกจาก conversation
  เมื่อเมลฉบับสุดท้ายที่มีมันเสียมันไป, request ที่ทำพร้อมกันแต่ละฉบับเห็นฉบับอื่นยังมี label อยู่ conversation จึงค้างใน Inbox ของ Gmail (ที่แสดงเป็น conversation) ทั้งที่ไม่มีเมลไหนอยู่ใน Inbox แล้ว
- เมลที่หาย: `modify` ได้ 404 → ข้าม, `batchModify` ถูกปฏิเสธ (404 / `Refused`) → ถามว่ายังมีฉบับไหน (`messages::held`, GET `minimal` ใน batch) แล้วขอใหม่กับฉบับที่ยังมี (ชุดเล็กลงทุกรอบ), ทุกฉบับยังอยู่ → คำปฏิเสธนั้น
- ถูกปฏิเสธเพราะ label ที่ถูกลบไปแล้ว → list label ใหม่ ตัดที่หายออกจาก `remove` แล้วขออีกครั้ง (label ที่จะ *ใส่* หายไป → ปฏิเสธตามเดิม)

## ค้น (`searching`)

`SearchQuery` เป็นคำค้นของ Gmail (กลุ่ม OR เป็น `{…}`, `-` = ไม่เอา, field, `is:unread`, `is:starred`, `has:attachment`). วันที่เป็นวินาทีใน time zone ของผู้ใช้ เพราะ
[วันที่ล้วนเป็นเที่ยงคืนของเวลาแปซิฟิก](https://developers.google.com/workspace/gmail/api/guides/filtering). AllMail ทั้ง account ไม่รวม Spam/Trash, Anywhere รวม, Mailboxes ค้นทีละ label (`labelIds`) เป็น part ของตัวเอง
([แบ่งหน้า](server-search.md)แบบเดียวกับ Outlook); เมลที่มาหลัง history ที่ sync อ่านถึงก็เป็น hit: sync บอกทีหลังว่ามันมา (`came`)

## Gmail ใน memory (`testing::Gmail`, test เท่านั้น)

- **สิ่งที่ Ore ขอ** ถูกตรวจทุก request ของทุก test กับเอกสารที่ Google ใช้บรรยาย API เอง (`testing/spec.rs`, `api.json`): method, parameter, ค่าที่รับ, body, scope, `fields` และจำนวนสูงสุดที่หน้าเอกสารบอกเป็นคำ
  ขอผิดคือ panic ไม่ใช่คำปฏิเสธที่ test อาจเข้าใจว่าตั้งใจ. คำตอบเหลือแค่ `fields` ที่ขอ อ่านสิ่งที่ไม่ได้ขอจึงไม่เจอ. จะใช้ method ใหม่ หรือดูว่า Google เปลี่ยนอะไร: `scripts/gmail-api.sh` (`revision` อยู่ใน `api.json`)
- **สิ่งที่ Gmail ตอบ** ทำตามเอกสารเท่าที่เอกสารรับประกัน และเลือกแบบที่แย่สุดเมื่อเอกสารไม่บอก: `batchModify` ที่ฉบับใดไม่มีถูกปฏิเสธทั้ง request, request ใน batch เห็นเมลอื่นอย่างก่อน batch, history บอกแค่ id กับ label
  ที่เปลี่ยน อาจเอ่ยแค่ชื่อเมล (`untold`) ไม่บอกเลย (`unsaid`) หรือบอกช้ากว่าเลขของมัน (`let_history_fall_behind`), upload ขาดได้ทุก byte และล้มได้ทั้งก่อนและหลังทำ (`break_uploads`), คำตอบที่ว่างติดป้าย `text/html` (`google::testing::nothing`, ใช้ร่วมกับปฏิทิน)
- `tests/in_step.rs` สุ่มลำดับการเปลี่ยนสองฝั่งกับสิ่งเหล่านี้ แล้วเทียบเมื่อทุกอย่างนิ่ง
