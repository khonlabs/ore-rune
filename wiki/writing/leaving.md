---
sources:
  - features/composer/src/leaving.rs
  - features/composer/src/ready.rs
  - features/composer/src/autosave.rs
  - features/composer/src/quitting.rs
  - features/composer/src/dock/sent.rs
---

# เก็บ ส่ง ปิด และเอากลับ (`composer/leaving`, `ready`, `autosave`, `dock/sent`)

เกี่ยวข้อง: [Composer](composer.md), [เขียนเมล: เนื้อหาและ draft](drafts.md), [ตั้งเวลาส่ง](scheduling.md), [ส่งเมล](sending.md)

สิ่งที่ผู้ใช้เขียนต้องไม่หายและไม่หยุดอยู่เงียบ ๆ: ทุกทางออกจาก composer เก็บมันก่อน หรือถามก่อนถ้าเก็บไม่ได้ และ Send ที่กดแล้วไม่ไปต้องบอกว่าเพราะอะไร

## autosave (`Saving`)

- เก็บ `PAUSE` (0.5 s) หลังหยุดพิมพ์ และทุก `LONGEST` (5 s) ระหว่างพิมพ์ต่อ งานเขียนยาว ๆ จึงไม่เสี่ยงทั้งก้อน; ปิด composer เก็บที่ยังไม่เก็บทันที
  และ draft ที่ไม่เหลืออะไรของผู้ใช้ถูกทิ้ง ไม่ค้างใน Drafts (`leaving::leave` ตัวเดียวทั้งตอนปิด composer และตอน Ore ปิด)
- **ทั้งสอง `Stage` มี `Saving`** — reply ที่ยัง `Preparing` เก็บสิ่งที่พิมพ์ล่วงหน้าด้วยกติกาเดียวกัน เพราะเมลที่มันตอบอาจอยู่บน server ที่ตอบช้าหรือไม่ตอบเลย.
  draft มี id ตั้งแต่เปิด (`Preparing::draft`) ที่เก็บไว้ระหว่างรอจึงเป็น draft ฉบับเดียวกับที่เขียนต่อเมื่อเริ่ม. `start::ahead` คือสิ่งที่เก็บ: ผู้รับ หัวเรื่อง
  และที่พิมพ์ **โดยไม่มี quote** — quote จาก preview เฉย ๆ จะดูเหมือนครบทั้งที่ไม่ครบ; เริ่มแล้วจึงเก็บใหม่พร้อม quote
  - Forward ไม่ถูกเก็บจนเริ่ม: draft ที่มีแค่ To ไม่บอกว่ามันจะพาอะไรไป ส่งต่อจากนั้นคือเมลเปล่า. ปิดระหว่างนั้นจึงถามแบบข้อความที่ไม่มีที่เก็บ.
    ไฟล์ที่วางไว้ก่อนเริ่ม (`Preparing::given`) ก็เก็บไม่ได้จนถูกอ่าน
- account ที่ยังไม่มี Drafts (เพิ่งเพิ่ม, server ยังไม่ list) → `Unkept`: ถือว่ายังไม่เก็บ, `follow_accounts` เก็บทันทีที่มี Drafts และการแก้ครั้งถัดไปลองเก็บใหม่
  (`Edited`) — เปลี่ยน From ไป account ที่มี Drafts จึงกลับมาเก็บเอง. draft ที่ไปจาก Drafts โดยไม่ใช่ composer ของมัน → `Left`:
  ไม่เก็บกลับเองจนผู้ใช้บอกว่าเขียนต่อ (`GoOn`) หรือมันกลับมาอยู่ใน Drafts เอง (`Back`)

## พร้อมส่งหรือยัง (`Composer::ready` → `Result<(), NotYet>`)

คำตอบเดียวที่ปุ่ม Send, Schedule Send, คีย์ และ menu bar ใช้ร่วมกัน. ปุ่มปิดอยู่พร้อม tooltip ที่บอกเหตุ; คีย์และเมนูไม่มีที่ให้เห็นว่าปิด จึงทำงานเสมอและบอกเหตุ
เป็น `Alert` ของ composer ตรงที่ผู้ใช้มองอยู่ ไม่ใช่ [notice](../app/notices.md) ที่ขอบล่าง

| `NotYet` | ทำอย่างไร |
|---|---|
| `Opening` | บอก: เมลที่ตอบหรือ draft ยังมาไม่ถึง |
| `NoRecipients` | บอก แล้ว caret ไปที่ To แบบ Gmail |
| `AssistantWriting` | บอก: ยังไม่มีใครอ่านสิ่งที่ผู้ช่วยเขียน |
| `VersionComing` | บอก: draft ถูกแก้ที่อื่นและ Ore กำลังอ่านฉบับนั้น ([Draft ที่เขียนที่อื่น](drafts-elsewhere.md)) |
| `FilesComing` | **รอแล้วไปเอง** ปุ่มจึงไม่ปิด |

- **ไฟล์ที่กำลังมาเป็นเหตุเดียวที่รอแทนได้** เพราะผู้ใช้เห็นทุกอย่างที่จะไปแล้ว. กด Send แล้วขึ้น "Attaching files…" (`Asking::OnceAttached { going }`) ที่มีแค่
  Cancel; ไฟล์มาครบ → `leaving::go_on_leaving` ส่งต่อ หรือตั้งเวลาต่อถ้ากดตั้งเวลา. มี dialog ทับไว้ข้อความจึงไม่ถูกแก้ระหว่างรอ และผู้ใช้ไม่เข้าใจว่ามันไปแล้ว.
  ไฟล์ที่แนบไม่ได้ → ไม่ส่ง และบอกแทน: ข้อความที่ขาดไฟล์ไม่ใช่ที่เขากดส่ง
- เหตุที่ผู้ใช้ต้องแก้เองมาก่อน `FilesComing` ไม่ให้รอไฟล์เสร็จแล้วเพิ่งรู้ว่าไม่มีผู้รับ
- ผู้รับนับทันทีที่พิมพ์: อ่านจากช่อง ไม่ใช่จาก draft จึงรวมคำที่ input method ยังประกอบอยู่. `leaving::go` ทำ `Writing::settle` ก่อนถามว่าพร้อมไหม
  ที่ตัดสินจึงเป็นสิ่งที่เห็น

`leaving::comes_first` คือลำดับที่ถามก่อนส่ง ทีละข้อ: draft ที่ไปจาก Drafts แล้ว (`Asking::Left` — อาจส่งไปแล้วจากโทรศัพท์) → `NotYet` → account, From และ
address ที่ส่งไม่ได้ → รอไฟล์ → Forward ที่ขาดของ (`SendIncomplete`) → [ข้อความที่อาจไม่ใช่ที่ตั้งใจ](drafts.md) (`SendAnyway`). แต่ละคำตอบเรียก `go` ใหม่ทั้งหมด.
เวลาที่ผ่านไประหว่างถามหรือรอไฟล์คือตอนนี้ (`Going::as_of`): เมลไปทันที และปุ่มเปลี่ยนจาก Schedule Anyway เป็น Send Anyway

## ปิด และออกจาก Ore

- `leaving::loses` ตอบที่เดียวว่าปิด composer แล้วอะไรหาย (ข้อความที่ไม่มีที่เก็บ → `Asking::Close`, ไฟล์ที่ยังมาไม่ถึง → `Asking::CloseWithoutFiles`)
  ทั้งตอนกดปิดและตอนออก. ที่รอไฟล์ปิดเองเมื่อมาครบ (`go_on_leaving` ตัวเดียวกับที่ส่งต่อ) เว้นแต่มีเรื่องที่ยังไม่ได้บอก
- **ออกจาก Ore (`quitting.rs`)** — `App::may_quit` ถาม `composer::may_quit` ก่อนสิ่งอื่น ([ออกจาก Ore](../app/quitting.md)): มีอะไรจะหาย → composer
  นั้นขึ้นหน้าแล้วถามคำถามเดียวกับตอนปิด, Settings ปิดไม่ให้บัง, `QuitResponse::Defer`; `App::follow_quit` → `composer::quit_answered`:
  `GoOn` → `Tx::request_quit` (ถาม composer ถัดไปต่อ), `Stay` → `Tx::cancel_quit`. composer อื่นหรือสิ่งที่ต้องบอก (`Composer::is_telling`) ขึ้นมาแทนคำถาม = `Stay`
  ไม่ให้ Ore ปิดตัวเองทีหลัง และไม่ทิ้งการปิดให้ค้างไร้คำตอบ. ปิดเครื่องบน Windows ไม่รอคำตอบ

## เอากลับมาเขียนต่อ (`composer::go_on(host, draft, was_for)`)

- Undo Send, Edit จาก Outbox และการส่งที่ถูกปฏิเสธ เปิด `Draft` ที่ถือไว้โดยตรง ไม่ผ่านเมลใน Drafts จึงไม่หายแม้ account ไม่มี Drafts
- **composer ที่ส่งไม่ได้ถูกทิ้ง แต่ถูกวางไว้ข้าง ๆ (`Dock::send_off` → `Sent`)** ทั้งตัวตามที่ผู้ใช้ทิ้งไว้ `take_back` จึงคืนทุกอย่างโดยไม่ต้องจำทีละเรื่อง: ที่ของมัน
  (ใต้ conversation หรือมุม, เต็มหน้าต่าง), caret, ชนิดคำตอบ, แถบที่เปิดอยู่ และประวัติของ ⌘Z. อยู่ใน dock โดยถือ id ของ draft เพราะทุกทางกลับมาถึง
  `go_on` เหมือนกันหมด. ถ้า reader ไม่แสดง conversation ของมันแล้วก็มาที่มุม; ไม่มีตัวไหนที่นี่ส่ง (Ore เปิดใหม่) → composer ใหม่ที่มุม
- `composer::poll` ปล่อยตัวที่ข้อความของมันไม่อยู่ใน outbox แล้ว: ไม่มีทางกลับมาอีก
- ดาว label snooze และการปิดเสียงของ draft กลับมากับมันใน Drafts ([Drafts ใน store](drafts.md))
- `was_for` คือเวลาที่มันรออยู่ → [ตั้งเวลาเดิมอีกครั้ง](scheduling.md)
