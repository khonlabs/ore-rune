---
sources:
  - crates/ore-sync/src/gmail/reading.rs
  - crates/ore-sync/src/gmail/history.rs
  - crates/ore-sync/src/gmail/cursor.rs
  - crates/ore-sync/src/gmail/messages.rs
  - crates/ore-sync/src/gmail/surveying.rs
  - crates/ore-sync/src/gmail/watching.rs
  - crates/ore-sync/src/gmail/tests/in_step.rs
---

# อ่านเมลจาก Gmail

เกี่ยวข้อง: [Gmail API](gmail.md), [การถาม Gmail API](gmail-api.md), [สิ่งที่ server มี](server-copy.md), [เมลที่อาจไม่ตรงกับ server](in-doubt.md), [สิ่งที่ยังต้องถาม Gmail จริง](gmail-unknowns.md)

Gmail อ่านเป็น scope เดียว (`SyncScope::Account`) รวม Spam และ Trash. ทุกการเปลี่ยนของ account มีเลขใน history ที่เพิ่มขึ้นเรื่อย ๆ และ cursor จำว่าอ่านถึงเลขไหน

## history พูดแค่ไหน

- **record รับประกันแค่ id ของเมลกับ `labelIds` ที่เปลี่ยน** ไม่รับประกัน label ทั้งหมดของเมล จึงขอเฉพาะที่รับประกัน (`HISTORY_FIELDS`). record ที่เอ่ยแค่ชื่อเมล (`messages`) ไม่บอกว่าเกิดอะไร (`Record::untold`)
  → ดึงทั้งฉบับตามที่เป็นตอนนี้
- **ขอ `historyId` ของคำตอบด้วย ทั้งที่ไม่อ่าน** — เมื่อไม่มีอะไรเปลี่ยน คำตอบไม่มีทั้ง `history` และ `nextPageToken`. ขอแค่สองอย่างนั้นจึงไม่เหลือ field ไหนในคำตอบเลย ซึ่ง Ore อ่านไม่ออก: v0.37.1–v0.38.1
  ขึ้น ⚠ ที่ account ที่ไม่มีเมลใหม่ และกด Reconnect แล้วก็กลับมาอีก. request ที่ใช้ `fields` ต้องขอ field ที่มีทุกคำตอบไว้อย่างน้อยหนึ่งอย่างเสมอ; Gmail ใน memory ตอบว่างเปล่าเมื่อไม่ได้ขอ เทสต์จึงเจอ
- **เลขของ history วิ่งนำ record ที่มันแสดงได้** — `historyId` ของ profile และของคำตอบ `history.list` นับเมลที่ยังไม่มี record ไหนบอก อยู่ไม่กี่วินาที. Google ไม่ได้เขียนไว้ แต่ client อื่นเจอ:
  [gogcli](https://github.com/openclaw/gogcli/issues/379) ได้ history ว่าง 1–3 วินาทีหลังถูกบอกเลขใหม่ จึง[รอ 3 วินาทีก่อนอ่าน](https://gogcli.sh/watch.html),
  [lieer](https://github.com/gauteh/lieer/blob/master/lieer/gmailieer.py) เจอเลขที่ขยับแต่ history ว่าง. cursor จึงเป็น**เลขของ record สุดท้ายที่เห็น** ไม่ใช่เลขที่คำตอบบอก:
  คำตอบที่ไม่มี record ไม่ขยับ cursor และ record ที่มาช้าอยู่หลัง cursor เสมอ. เลขของ record ใช้เริ่มอ่านได้ เพราะ `historyId` ของเมลก็คือ[เลขของ record สุดท้ายที่เปลี่ยนมัน](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.messages#Message)
- **Google [ไม่รับประกันว่า record อยู่ครบ](https://developers.google.com/workspace/gmail/api/guides/sync)** และเก็บไว้ราวหนึ่งสัปดาห์หรือสั้นกว่านั้น: ที่หายไป survey ตามเจอ

## cursor (`cursor`)

`gmail2:<history>:<ms ที่อ่านย้อนถึง|->:<ที่เหลือ>[:<id ที่ Gmail บรรยายไม่ได้>,…]`

- **อ่านย้อนถึงไหน** คือเวลาของฉบับ*กลาง*ของชุดที่ list ล่าสุด ไม่ใช่ฉบับเก่าสุด (`read_to`): คู่มือของ Google ว่ารายการ[ใหม่สุดก่อน](https://developers.google.com/workspace/gmail/api/guides/list-messages) แต่มีคนได้
  [ฉบับเก่ามากแทรกอยู่กลางรายการ](https://github.com/googleapis/google-api-nodejs-client/discussions/3622) ซึ่งถ้าเชื่อ เมลหลายปีระหว่างนั้นจะไม่ถูกอ่านจน survey มาเจอ. ครึ่งหลังของชุดถูก list ซ้ำครั้งหน้าและข้ามไปเพราะมีแล้ว:
  ไม่เสีย quota เพิ่ม เพราะหน้าหนึ่งให้ 500 id ในราคาเดียว
- ที่เหลือ (`Left`): `0` = ไม่มี อ่าน history ต่อ, `<n>` = การอ่านครั้งแรกเหลืออีก n ฉบับ, `gap@<ms|->` = เมลที่มาระหว่างที่ Gmail ไม่เก็บ history เหลือตั้งแต่เวลานั้นลงไป
- `gmail1:` (จากก่อน Ore อ่านหมวดของ Gmail) → sync ครั้งถัดไปถามหมวดของเมลที่มีทั้งหมดครั้งเดียว (`categories::sorted`: list ทีละหมวดด้วย `labelIds`, ที่ไม่อยู่ในหมวดไหน = Primary) ไปพร้อม history แล้วเขียน `gmail2:`
- cursor ที่ session นี้ไม่ได้เขียน → reset แล้วอ่านใหม่ (ที่เดียวที่ Gmail reset)

## อ่าน (`reading`)

- **ครั้งแรก** จดเลขของ history จาก profile ก่อน แล้ว list ใหม่สุดก่อน (`includeSpamTrash`) จนครบ 200 (`Reading::On { more }`): 20 ฉบับแรกเท่าที่ batch เดียวบรรยายได้ เพราะหน้าต่างว่างอยู่จนกว่าจะมา แล้วต่อให้จบทีละ 50
  (`next_step`) ซึ่งโควตาให้ไปได้ในนาทีเดียว ที่เหลือรอนาทีถัดไป
- **ต่อจากนั้น** อ่าน history ทุกหน้าตั้งแต่ cursor แล้วพับรวมเป็นผลสุดท้ายทีเดียว (`history::Fold`) — เมลไม่เคยแสดงสถานะที่ history แค่ผ่านไป ซึ่งจะทิ้งการเปลี่ยนที่ผู้ใช้รอขออยู่หรือจบ snooze
  - `messagesAdded` → `came` และดึงถ้า Ore ต้องการ (`SyncState::wants`), `messagesDeleted` → `vanished`, `labelsAdded`/`labelsRemoved` ของเมลที่มี → `ChangeSet::changed` จาก `labelIds` ของ record นั้น
    (record สุดท้ายของแต่ละ label ชนะ), หมวดเปลี่ยนหรือหลุดจาก DRAFT (ส่งแล้ว) → ดึงทั้งฉบับด้วย, ของเมลที่ไม่มี → ดึงเมื่อถูก file ใหม่ ติดดาว หรือออกจาก Spam/Trash
  - `came` = ที่ history บอกว่ามา กับที่ดึงมาแล้วพบว่า Gmail ได้รับหลัง `Progress::new_since` (`new_to`; ไม่นับที่ลบถาวรที่นี่แล้วถูกเอากลับมา): history ที่ตกหล่นหรือบอกไม่ครบจึงไม่ทำให้เมลใหม่เงียบ
  - ต้องดึงเกิน 50 (`Fold::batch`) — ที่เพิ่งมาไปก่อน ใหม่สุดก่อน แล้วจึงที่เหลือตามลำดับ record: archive พันฉบับบนมือถือไม่กันเมลใหม่. ที่เพิ่งมายังเหลือ → cursor อยู่ที่เดิม, ไม่งั้นตัดที่ขอบ record แล้วอ่านต่อ (`more`);
    การเปลี่ยนของเมลที่มีลงทั้งหมดทันที. ที่เหลือใหม่แค่ไหนอยู่ใน `all_since` (`Cursor::all_since`; ไม่รู้เมื่อที่เพิ่งมายังเหลือ). ชุดที่ Gmail ไม่มีแล้วทุกฉบับไม่นับเป็นชุด ดึงชุดถัดไปแทน (`list_on`): cursor ที่อยู่ที่เดิมจะเจอชุดเดิมอีกไม่รู้จบ
- **history ที่ Gmail ไม่เก็บแล้ว** (ปิด Ore ไว้เกินราวสัปดาห์: Google ว่า[ตอบ 404 "typically"](https://developers.google.com/workspace/gmail/api/reference/rest/v1/users.history/list) การปฏิเสธเลขที่เริ่มจึงนับเหมือนกัน ไม่งั้น account นั้นไม่ถูกอ่านอีกเลย) → ตามให้ทัน (`catch_up`) ไม่ reset: จดเลขใหม่ก่อน แล้วถามว่าทั้ง account เป็นอย่างไร (`surveying::standings`) → ที่ file, flag, หมวดของทุกฉบับที่มี, ฉบับที่ไม่อยู่
  ในรายการ → `left_out` (หน้าของรายการเลื่อนได้ขณะเมลเปลี่ยน รายการเดียวจึงไม่พิสูจน์ว่าหาย: ถามด้วยชื่ออีกที), แล้วอ่าน history ต่อจากเลขที่จด. ที่มาระหว่างนั้น list ทีละ batch (`read_gap`: ถึงที่อ่านย้อนไว้)
  เฉพาะครั้งที่ history ไม่มีอะไรใหม่ ช่องว่างยาวแค่ไหนจึงไม่กันเมลใหม่. snooze, การปิดเสียง, เมลเก่าที่ Load Older มา และ body ที่ดาวน์โหลดแล้วอยู่ครบ. cursor เท่ากับเลขปัจจุบันของ account แล้ว Gmail ยังตอบ 404 = ไม่มีอะไรเปลี่ยน
  ไม่ใช่ขาดช่วงอีกรอบ
- **ฉบับที่ Gmail บรรยายไม่ได้** (5xx เฉพาะฉบับ, JSON ที่อ่านไม่ออก) ไม่กันฉบับอื่น: จำ id ไว้ใน cursor (`Failing { id, came }`) แล้วถามใหม่ทุก sync; ล้มทุกฉบับจากห้าขึ้นไป หรือค้างเกิน 50 = Gmail ล้มเอง → sync ล้มทั้งครั้ง.
  ในการอ่านครั้งแรกและ `older` ปล่อยให้ survey หา
- **`older`** = list `before:` วินาทีที่อ่านย้อนถึง (+1, ข้ามที่มีแล้ว) ทีละ 50 ของทั้ง account หรือของ label เดียว (`older_under`: `labelIds`, cursor ของมันเอง `gmail-label1:<ms>` ไม่แตะของ account:
  [ทำไม](older-mail.md))
- **ทุกอย่างที่ list ย้อน (ครั้งแรก, ช่องว่าง, `older`) อ่านแบบย่อ** (`listed_in_brief`): `format=metadata` 20 unit แทน `full` 60 จึงได้ราว 265 ฉบับต่อนาทีแทน 90. metadata ไม่บอกว่ามีไฟล์ไหม → ถามรวมครั้งเดียวต่อ batch
  ด้วย `has:attachment` ในช่วงเวลาของชุด และใน label ของชุดเมื่ออ่านทีละ label (5 unit ต่อหน้า) ได้ `Attachments::Unlisted` แบบเดียวกับ Outlook; ชื่อไฟล์มาเมื่ออ่านทั้งฉบับ จนกว่านั้น `filename:` เจอมันจากการค้นบน server เท่านั้น.
  เมลใหม่ยังอ่านด้วย `format=full` ที่ขอเฉพาะ field ที่ list ใช้ (payload ไม่มี body → `listing::listed` แบบเดียวกับเมลที่อ่านทั้งฉบับ)
- `source` = `format=raw`

## ทั้ง account เป็นอย่างไร (`surveying`)

id ของทุกเมล แล้ว id ใต้ label ที่บอกอะไร (place, flag, หมวด) ทีละ label (`messages::under`: `messages.list` + `labelIds`, 500 ต่อหน้า, 5 unit; ที่ใดที่ใช้แค่ id ขอแค่ id ด้วย `list_ids`: หน้าเต็มเหลือราว 4 KB หลัง gzip จาก 41) ประกอบเป็น label ของแต่ละฉบับ → `Survey`; `lacking` = ที่ไม่มีที่นี่ซึ่งใหม่กว่า
ที่อ่านย้อนถึง (`after:`) หรือติดดาว, ว่างขณะ cursor ยังมีที่เหลือให้ list. ไม่อ่านเมลสักฉบับ: 10,000 ฉบับใช้ไม่กี่ร้อย unit

ข้อความที่มี label `CHAT` (แชตเก่าของ Google) ไม่ใช่เมล: ที่ใดที่ list id ล้วน ขอรายการของ label นั้นมาตัดออก (`messages::chats`) และฉบับที่บรรยายมาแล้วมี label นั้นนับเป็นไม่มี (`Listed::missing`)

## รู้ว่าอะไรเปลี่ยน (`GmailWatch`)

Gmail บอกการเปลี่ยนผ่าน Pub/Sub เท่านั้น (desktop app ไม่มี address ให้มันส่งมา) จึงถามเอง: ตาม `Pace` (`ask_on`) อ่านเลขของ history จาก profile (request เล็กเดียว) ถ้าเลยที่ session อ่านถึงและที่บอกไปแล้ว → ข่าวของ
`SyncScope::Account` ครั้งเดียว. `Heard` ที่ session กับ watch ของ account ใช้ร่วมจำว่าข่าวที่บอกไปเป็นอย่างไรต่อ (`Told`):

- `sync` ล้ม → ลืมข่าวนั้น บอกใหม่ในการถามครั้งถัดไป แทนที่จะรอ full pass
- `sync` อ่านแล้วไม่เจอ record ของเลขนั้น → บอกอีกครั้งเดียว: record ที่มาช้าจึงถูกอ่านในไม่กี่วินาที ส่วนเลขที่ไม่มี record เลยไม่ทำให้ถามซ้ำไม่รู้จบ
