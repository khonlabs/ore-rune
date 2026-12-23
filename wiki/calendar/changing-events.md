---
sources:
  - crates/ore-calendar/src/store.rs
  - crates/ore-calendar/src/request.rs
  - crates/ore-calendar/src/intent.rs
---

# แก้ปฏิทิน (`CalendarStore`, `CalendarIntent`)

เกี่ยวข้อง: [Event](events.md), [แก้ทั้ง series](series-changes.md), [Event ที่กำลังเขียน](drafts.md), [Sync ปฏิทิน](sync.md)

- **Store** (`CalendarStore`) — ที่เดียวที่ UI อ่านปฏิทินและ event และที่เดียวที่เปลี่ยนมัน. เก็บ**สำเนาของ service แยกจาก
  คำขอที่กำลังไป**: สิ่งที่แสดง = สำเนาของ service + คำขอที่ยังไม่จบทำทับตามลำดับที่ทำ คำนวณใหม่ทีละ *family* (event เดี่ยว
  หรือ series กับ instance ที่แก้แยก ภายใต้ `EventId::whole`) ที่ถูกแตะ พร้อม family อื่นที่คำขอเดียวกันแตะ (ย้ายปฏิทิน:
  ต้นทาง + ปลายทาง; split: series + series ที่ต่อ). ผลคือไม่มีตัวนับ pending, recheck หรือ snapshot: sync เขียนสำเนาได้
  เสมอโดยการแก้ที่รออยู่ยังแสดงทับ; Undo ก่อนส่ง = ทิ้งคำขอ; service ปฏิเสธ = สำเนาของมันกลับมาแสดงเอง. การเปลี่ยนรายชื่อ
  ปฏิทินทำทับ `Calendar` แบบเดียวกัน
  - หน้า event จาก service (`apply_events`): สำเนาที่เก่ากว่า (`updated`) ไม่แทนที่ใหม่กว่า, สำเนาเดิม (etag + เนื้อหาเท่า)
    ไม่ลง journal; event เดี่ยวหรือ series ที่ยกเลิก = ลบทั้ง family, instance ที่ยกเลิกเก็บเป็น tombstone ตราบที่ series ยังอยู่
    และ tombstone ที่ไม่มี series ถูกเก็บกวาดตอนจบ listing; อ่านใหม่ทั้งหมด (`Listing::Rereading { since }`) ลบแถวที่ไม่ถูก
    list ซ้ำ ยกเว้นที่จบก่อน `since`: แต่ละครั้งที่ลอง (`begin_rereading`) จดแถวที่ list ใหม่ตั้งแต่ต้น และการอ่านใหม่ที่ค้าง
    ตอนปิด Ore ไม่มีอะไรจดไว้จึงไม่ลบอะไรจนกว่าครั้งใหม่จะจบ. แถวที่ service รับไประหว่างอ่าน (คำขอที่เสร็จ: `note_kept` และ
    สำเนาในคำตอบ) ก็ถูกจด (`note_listed`) — หน้าที่ list ไปก่อนมันถูกสร้างหรือย้ายมาไม่มีมัน แต่มันอยู่ที่ service แล้ว; แถวที่
    service ตอบว่าไม่มีไม่ถูกจด. แถวที่ยกเลิกไม่แสดง (`event`, `occurrence`, `copies` ไม่ให้มัน)
  - แถวของ instance ที่เกิดจากการแก้ที่นี่**ไม่มี `remote`, etag และ `updated`** (`Event::unnamed`) จนกว่า service จะบอกแถว
    ของมันเอง: เวอร์ชันของ series ไม่ใช่ของ instance — ถือไว้แล้วแถวจริงของ instance (เช่นการลบ) ที่เก่ากว่าการแก้ series จะถูก
    ทิ้งว่าเก่า. แถวที่ยังไม่มีชื่อเมื่อ listing จบ (`sweep_unnamed`) คือแถวที่ service ไม่มี จึงไป: ถ้าค้างไว้ มันจะบังหรือซ้อน
    instance ที่ series วางตรงนั้นทีหลัง
  - `occurrence(id)` ของ instance ที่ยังไม่มีแถวของตัวเองให้เฉพาะเมื่อ series สร้างมันจริง (ตามกฎใน zone ของ series): id ที่ชี้
    เลยจุดจบของ series ที่ split แล้ว หรือวันที่ series ไม่ได้ลง เป็น `NotFound` ไม่ใช่ occurrence ที่ไม่มีอยู่
  - `to_read(account)` — ปฏิทินที่ full pass อ่าน ตามลำดับ: ที่แสดงก่อน แล้วที่ซ่อนแต่เคยอ่าน (ให้ทันกับที่มีอยู่แล้ว);
    ที่ซ่อนและไม่เคยอ่านไม่ถูกอ่าน จนกว่าผู้ใช้จะเลือกแสดงมัน
  - `journal` + `take_changes` ให้ disk thread เขียนเฉพาะสิ่งที่คำนวณใหม่ไม่ได้ (account, ปฏิทินที่ list + ระยะที่อ่าน, สำเนา
    ของ service, คำขอ); `load` คืน store และคำขอที่ถามค้างตอนปิดกลับเป็น due. สิ่งที่ store เก็บของ account (palette,
    settings, token ของ list) เปลี่ยนผ่าน `change_account` เท่านั้น: ทุก pass อ่านมันซ้ำ ค่าเดิมจึงไม่ลง journal และไม่ขยับ
    revision — ปฏิทินที่ sync อยู่ไม่ถูกวาดใหม่ หรือเขียนลง disk ทุก pass
- **คำขอ** (`request`) — `Work` ต่อ service (create, update, delete, respond, move, split, restore, เปลี่ยนรายชื่อปฏิทิน,
  เอาปฏิทินออกจากรายชื่อ — `Unsubscribe`) พร้อม `Stage` (state machine `Due → Asked → Due/Failed`)
  - รอ `HOLD` 5 วินาทีก่อนถาม ให้ Undo ทัน. `hurry` (ทางไป service อาจเปิดแล้ว) เร่งเฉพาะคำขอที่เคยถามแล้ว ไม่ตัด hold ทิ้ง —
    แขกได้เมลแล้วเอาคืนไม่ได้; `end_hold` จบทุก hold ตอนปิด Ore
  - ติดต่อไม่ได้ = ถามใหม่นานขึ้นทุกครั้ง (15 วินาทีคูณสองถึง 1 ชั่วโมง, ไม่มีที่สิ้นสุด), trouble นับ (ครั้งที่ 8 = ปฏิเสธ)
  - `reached` = service อาจเคยได้ยินมันแล้ว. ใน `Call` หมายถึงก่อนการถามครั้งนี้ (ครั้งแรกเป็น false) → ค้นก่อนส่งซ้ำ; ใน
    `Request` เป็นจริงตั้งแต่ถูกยื่นไปถาม → Undo ต้องส่ง reversal; ไม่หายเมื่อ Try Again
  - คำขอที่แตะ `Key` เดียวกันไปทีละอัน (`claim` ให้เฉพาะหัวคิว). `Call` มีทุกอย่างที่ต้องใช้ถาม: id ของปฏิทินบน service และ
    แถวที่คำขอจะทำให้เป็น — ของ split มี instance ที่แก้แยกหลังจุดจบเป็น `Cancelled` ด้วย ให้ service ลบทีละอัน
  - `answer`: ทำแล้ว = สำเนารับงานนั้น แล้วสำเนาที่ service ตอบกลับทับ; ไม่พบ = ลบเสร็จแล้ว (สำหรับ delete) หรือ "ถูกลบที่อื่น"
    (event หายพร้อมคำขอ); ปฏิเสธ = create/update/split เก็บไว้ (`Setback::NotSaved`, ยังแสดง) ตราบที่ไม่กั้นการแก้ที่ตามมา
    (ข้อถัดไป) ส่วนอื่นทิ้ง (`Setback::Refused`). `Setback::let_go` บอกคำขอที่ทิ้งแล้ว ไม่เหลืออะไรให้ Undo
  - ที่เก็บไว้มีทางออกในรายละเอียดของ event (`unsaved(id)` → Try Again = `retry`, Discard = `discard`) และถูกถามใหม่เมื่อเปิด
    Ore (`Stage::reopened`): ที่ถูกปฏิเสธตอนปิดไม่มีใครได้ยิน
  - create ของ kind ที่ account ทำไม่ได้ จำ kind นั้นไว้ไม่เสนออีก (`Setback::UnsupportedKind`) — จึงต้องไม่ถูกปฏิเสธเพราะเหตุ
    อื่น: ดู *สิ่งที่ปฏิทินรับได้* ข้างล่าง
  - คำตอบใหม่ของคำเชิญเดียวกัน และการเปลี่ยนค่าเดียวกันของปฏิทิน แทนอันก่อนที่ยังไม่ถูกถาม
  - `Unsubscribe` ทำทับแบบเดียวกัน: ระหว่างที่มันรอ ปฏิทินไม่อยู่ใน `calendars` และ event ของมันไม่ถูกอ่านออก (`event`,
    `occurrence`, `copies` และหน้าที่วาดกรองด้วยปฏิทินที่ list อยู่ — ไม่ต้องคำนวณ family ใหม่); ทำแล้วหรือไม่พบ =
    `remove_calendar` ทิ้งปฏิทินพร้อม event และคำขออื่นที่ไปถึงมัน; ปฏิเสธ = ปฏิทินกลับมา (`Setback::Refused`)
- **คำขอที่พึ่งกัน** (`store/standing.rs`) — ไม่มีคำขอใดค้างตลอดไป และไม่มีการแก้ใดหายไปเงียบๆ:
  - event ที่สร้างแล้วลบก่อนส่ง (`unmade`): service ไม่เคยได้ยิน — create รอจนลบเอาคืนไม่ได้แล้ว จึงทิ้งทั้งสาย ไม่มีคำเชิญ
    ตามด้วยคำยกเลิกถึงแขก
  - create ที่ถึงเวลาถามไปพร้อมการแก้หลังจากนั้นที่ถึงเวลาแล้ว (`brought_up_to_date`): create ที่ถูกปฏิเสธเพราะค่าหนึ่ง สำเร็จได้
    เมื่อผู้ใช้แก้ค่านั้น. การแก้เหล่านั้นยังไปเองทีหลังด้วย เพราะ create ที่คำตอบหายอาจถูกทำไปแล้วโดยไม่มีมัน และนับว่า `reached`
    แล้ว (Undo ส่ง reversal ไม่ใช่ทิ้งเฉยๆ). เมื่อ instance หนึ่งถูกแก้แยกไปแล้ว การแก้เวลาหรือการซ้ำหลังจากนั้นไม่ไปพร้อม create:
    instance นั้นเป็นของ series แบบเดิม service จะหาไม่พบ แล้วผู้ใช้จะได้ยินว่ามันถูกลบที่อื่น
  - การแก้ที่ถูกปฏิเสธลองใหม่เองพร้อมการแก้ถัดไปของ event เดียวกัน (`try_again_with`); ถูกปฏิเสธซ้ำแล้วมีการแก้ตามหลังรออยู่
    = ทิ้งพร้อมบอก (`Setback::Refused`) ให้การแก้ถัดไปได้ส่ง และถ้าการแก้ถัดไปทับมันหมดแล้วก็ทิ้งเงียบๆ (`Standing::Overtaken`).
    create และ series ที่ต่อจาก split ไม่ถูกทิ้ง: ไม่มีสำเนาที่อื่น
  - การย้ายที่ถูกปฏิเสธ (`turn_back`): การแก้ที่ทำหลังย้ายไปถึง event ที่ปฏิทินต้นทาง ซึ่งมันยังอยู่
- **Intent** (`CalendarIntent` → `CalendarStore::apply`) — การแก้ในภาษาของผู้ใช้ กับ `Scope` ของ series. ปฏิทินที่อ่านได้อย่างเดียว
  ไม่รับการแก้ใดเลย (`IntentError::ReadOnly`) รวมถึงคำตอบคำเชิญ — ตอบผ่านสำเนาบนปฏิทินของตัวเอง ตรงกับ `Permissions::respond`
  - *This event*: instance ได้แถวของตัวเองทันที; การเปลี่ยนการซ้ำทำกับ instance ไม่ได้
  - *All events*: ทั้ง series ย้ายเหมือนที่ occurrence ถูกย้าย มาที่เวลาบนนาฬิกาที่มันได้ — ของ zone ใหม่เมื่อเปลี่ยน zone — และวัน
    กับการซ้ำไปตามกฎของ series: `SeriesMove` ใน [การซ้ำของ event](recurrence.md); การแก้ที่ไม่เปลี่ยนอะไรของ series เลยเป็น `Unchanged`
    ไม่มีคำขอ
  - *This and following* = split: series เดิมจบก่อน instance นั้น และ series ใหม่ (`following_series`: แขกถูกเชิญใหม่, call ใหม่)
    ต่อจากที่นั่น; ที่ instance แรก = ทั้ง series; split ไม่ได้ = `CantSplit` ไม่ขยายเป็นทั้ง series
  - instance ที่แก้หรือลบแยกไว้อยู่ต่อทั้งสองแบบ: [แก้ทั้ง series](series-changes.md)
  - ย้ายปฏิทินย้ายทั้ง series ภายใน account เดียว (+ การแก้ที่ปลายทางเป็นอีก step); คำเชิญของคนอื่นและ event ที่ไม่ใช่ชนิดธรรมดา
    อยู่กับที่ (`StaysOnCalendar` ตาม `Permissions::move_to_another_calendar`;
    [`events.move`](https://www.googleapis.com/discovery/v1/apis/calendar/v3/rest) รับเฉพาะ `default`)
  - `RemoveCalendar` เอาปฏิทินของคนอื่น (shared, public — `Calendar::is_removable`: ไม่ใช่ primary และ access ไม่ใช่ Owner) ออก
    จากรายชื่อของ account (`Notice::CalendarRemoved`; ของ account เองได้ `IntentError::OwnCalendar` "An account’s own
    calendars stay in its list."); Undo ได้ระหว่าง hold เท่านั้น — หลังจากนั้น service เอาออกไปแล้ว (`UndoError::AlreadySaved`)
- **Undo** — `apply` ได้ `Change`: `Notice` ให้ app เขียนข้อความ, `account` ที่มันแตะ (การเปลี่ยนหนึ่งถึง account เดียวเสมอ),
  `renamed` และ step พร้อม reversal
  - `renamed` = id ที่ occurrence ที่ผู้ใช้แก้เคยมี กับที่มันมีหลังแก้: id บอกตำแหน่งที่ series วางมัน จึงเปลี่ยนเมื่อย้ายทั้ง series, split
    หรือย้ายปฏิทิน และ id เดิมอาจกลายเป็นของ occurrence อื่น (รายวันที่เลื่อนหนึ่งวัน) — อะไรที่ถือ id ไว้ต้องตามไปที่ id ใหม่
  - `undo` ตัดสินทีละ step จากหลังสุด: ที่ service ยังไม่ได้ยินหรือปฏิเสธ และไม่มีการแก้ใหม่กว่าพึ่งอยู่ (`droppable`) ทิ้ง; ที่ส่งแล้ว
    ส่ง reversal (ไม่รอ hold) — ชุดที่ส่งไปครึ่งเดียวก็เอาคืนได้; step ที่ส่งแล้วไม่มี reversal = ไม่ทำอะไรเลยทั้งชุด
    (`UndoError::AlreadySaved` "That change has already been saved.")
  - reversal: create → delete, update → `reverting`, move → ย้ายกลับ, delete → restore (เฉพาะ event เดี่ยวของตัวเอง, กลับมา
    ทุกอย่างรวมสถานะ tentative); การแก้ที่แจ้งแขกทางเมลแล้วไม่มี
  - ปฏิทินที่หายไป (พร้อม account หรือออกจากรายชื่อ) ไม่ได้รับ reversal และการย้ายจากปฏิทินนั้นก็ไม่ย้ายกลับ (`Work::calendars`:
    move นับทั้งต้นทางและปลายทาง; `UndoError::NotFound`) — ไม่มีคำขอค้างถึงปฏิทินที่ไม่อยู่แล้ว และ event ไม่หายระหว่างทางกลับ
  - event ที่ถูกลบไปแล้วหลังจากนั้นไม่ได้รับ reversal (`overlay::finds`, ดูจากสิ่งที่จะแสดงเมื่อทิ้งคำขอที่ยังไม่ส่ง): หายทั้งหมด =
    `UndoError::NotFound`; การเปลี่ยน series ที่ instance บางตัวหายไป เอาคืนเฉพาะส่วนที่ยังอยู่. instance ที่ series ไม่สร้างแล้วนับว่าหาย
  - app เลิกเสนอ Undo สองทาง (`App::forget_saved`): `is_past_undo` — ไม่มีอะไรเอาคืนได้อีก ไม่ว่าผู้ใช้ทำอะไรต่อ — ทุกรายการ;
    `can_undo` เป็นเท็จ เฉพาะรายการใหม่สุด เพราะรายการเก่ากว่าอาจกลับมาเอาคืนได้เมื่อรายการที่ใหม่กว่า (เช่นการลบ) ถูกเอาคืนก่อน
- **สิ่งที่ปฏิทินรับได้** (`Event::counting_in`, ทำที่ `apply` ทุก create, update และแผนของ series) — event ที่ผู้ใช้เขียนถูกต้องต้อง
  ไม่ถูกปฏิเสธเพราะรูปแบบ:
  - event ที่ซ้ำและมีเวลาบอก zone ที่มันนับ instance เสมอ: [Google](google-calendar.md) ปฏิเสธ series ที่ไม่บอก แม้ปฏิทินมี zone
    ของตัวเอง
  - out of office และ focus time เป็นทั้งวันไม่ได้ และ working location ทั้งวันได้ทีละวัน
    ([calendar-status](https://developers.google.com/workspace/calendar/api/guides/calendar-status)): ทั้งวันของชนิดเหล่านี้จึง
    บันทึกเป็นเที่ยงคืนถึงเที่ยงคืนใน zone ของปฏิทิน และ `UNTIL` / `EXDATE` ถูกเขียนเป็นแบบมีเวลาตามไปด้วย
