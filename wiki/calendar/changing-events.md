---
sources:
  - crates/ore-calendar/src/store.rs
  - crates/ore-calendar/src/request.rs
  - crates/ore-calendar/src/intent.rs
  - crates/ore-calendar/src/draft.rs
  - crates/ore-calendar/src/repeat.rs
  - crates/ore-core/src/people.rs
---

# แก้ปฏิทิน (`CalendarStore`, `CalendarIntent`, `Draft`)

เกี่ยวข้อง: [Event](events.md), [Editor ของ event](editor.md), [Sync ปฏิทิน](sync.md)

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
    ตอนปิด Ore ไม่มีอะไรจดไว้จึงไม่ลบอะไรจนกว่าครั้งใหม่จะจบ. แถวที่ service รับไประหว่างอ่าน (คำขอที่เสร็จ: `take_in` และ
    สำเนาในคำตอบ) ก็ถูกจด (`note_listed`) — หน้าที่ list ไปก่อนมันถูกสร้างหรือย้ายมาไม่มีมัน แต่มันอยู่ที่ service แล้ว. แถวที่ยกเลิกไม่แสดง (`event`, `occurrence`, `copies` ไม่ให้มัน)
  - `occurrence(id)` ของ instance ที่ยังไม่มีแถวของตัวเองให้เฉพาะเมื่อ series สร้างมันจริง (ตามกฎใน zone ของ series): id ที่ชี้
    เลยจุดจบของ series ที่ split แล้ว หรือวันที่ series ไม่ได้ลง เป็น `NotFound` ไม่ใช่ occurrence ที่ไม่มีอยู่
  - `to_read(account)` — ปฏิทินที่ full pass อ่าน ตามลำดับ: ที่แสดงก่อน แล้วที่ซ่อนแต่เคยอ่าน (ให้ทันกับที่มีอยู่แล้ว);
    ที่ซ่อนและไม่เคยอ่านไม่ถูกอ่าน จนกว่าผู้ใช้จะเลือกแสดงมัน
  - `journal` + `take_changes` ให้ disk thread เขียนเฉพาะสิ่งที่คำนวณใหม่ไม่ได้ (account, ปฏิทินที่ list + ระยะที่อ่าน, สำเนา
    ของ service, คำขอ); `load` คืน store และคำขอที่ถามค้างตอนปิดกลับเป็น due. สิ่งที่ store เก็บของ account (palette,
    settings, token ของ list) เปลี่ยนผ่าน `change_account` เท่านั้น: ทุก pass อ่านมันซ้ำ ค่าเดิมจึงไม่ลง journal และไม่ขยับ
    revision — ปฏิทินที่ sync อยู่ไม่ถูกวาดใหม่ หรือเขียนลง disk ทุก pass
- **คำขอ** (`request`) — `Work` ต่อ service (create, update, delete, respond, move, split, restore, เปลี่ยนรายชื่อปฏิทิน,
  เอาปฏิทินออกจากรายชื่อ — `Unsubscribe`)
  พร้อม `Stage` (state machine `Due → Asked → Due/Failed`): รอ `HOLD` 5 วินาทีก่อนถาม (Undo ทันได้), ติดต่อไม่ได้ = ถามใหม่
  นานขึ้นทุกครั้ง (15 วินาทีคูณสองถึง 1 ชั่วโมง, ไม่มีที่สิ้นสุด), trouble นับ (ครั้งที่ 8 = ปฏิเสธ), `reached` (อาจทำไปแล้ว
  → ค้นก่อนส่งซ้ำ) ไม่หายเมื่อ Try Again. คำขอที่แตะ `Key` เดียวกันไปทีละอัน (`claim` ให้เฉพาะหัวคิว; คำขอที่ล้มเหลวกั้นคิว
  ของมันจนกว่าจะ Try Again หรือ Discard). `Call` มีทุกอย่างที่ต้องใช้ถาม (id ของปฏิทินบน service, แถวที่คำขอจะทำให้เป็น).
  `answer`: ทำแล้ว = สำเนารับงานนั้น แล้วสำเนาที่ service ตอบกลับทับ; ไม่พบ = ลบเสร็จแล้ว (สำหรับ delete) หรือ "ถูกลบที่อื่น"
  (event หายพร้อมคำขอ); ปฏิเสธ = create/update/split เก็บไว้ (`Setback::NotSaved`, ยังแสดง) ส่วนอื่นทิ้ง (`Setback::Refused`);
  create ของ kind ที่ account ทำไม่ได้ จำ kind นั้นไว้ไม่เสนออีก (`Setback::UnsupportedKind`). คำตอบใหม่ของคำเชิญเดียวกัน
  และการเปลี่ยนค่าเดียวกันของปฏิทิน แทนอันก่อนที่ยังไม่ถูกถาม. `Unsubscribe` ทำทับแบบเดียวกัน: ระหว่างที่มันรอ ปฏิทินไม่อยู่ใน
  `calendars` และ event ของมันไม่ถูกอ่านออก (`event`, `occurrence`, `copies` และหน้าที่วาดกรองด้วยปฏิทินที่ list อยู่ —
  ไม่ต้องคำนวณ family ใหม่); ทำแล้วหรือไม่พบ = `remove_calendar` ทิ้งปฏิทินพร้อม event และคำขออื่นที่ไปถึงมัน; ปฏิเสธ =
  ปฏิทินกลับมา (`Setback::Refused`)
- **Intent** (`CalendarIntent` → `CalendarStore::apply`) — การแก้ในภาษาของผู้ใช้ กับ `Scope` ของ series: *This event*
  (instance ได้แถวของตัวเองทันที; การเปลี่ยนการซ้ำทำกับ instance ไม่ได้), *All events* (ทั้ง series ย้ายเหมือนที่ occurrence
  ถูกย้าย มาที่เวลาบนนาฬิกาที่มันได้ — ของ zone ใหม่เมื่อเปลี่ยน zone — และวันกับการซ้ำไปตามกฎของ series: `SeriesMove` ใน
  [Event](events.md); การย้ายที่ไม่เปลี่ยนอะไรของ series เลยเป็น `Unchanged` ไม่มีคำขอ), *This and following* (split: series เดิมจบก่อน instance นั้น
  และ series ใหม่ — `following_series`: แขกถูกเชิญใหม่, call ใหม่ — ต่อจากที่นั่น; ที่ instance แรก = ทั้ง series; split ไม่ได้
  = `CantSplit` ไม่ขยายเป็นทั้ง series). ย้ายปฏิทินย้ายทั้ง series ภายใน account เดียว (+ การแก้ที่ปลายทางเป็นอีก step).
  ได้ `Change` (`Notice` ให้ app เขียนข้อความ, `account` ที่มันแตะ — การเปลี่ยนหนึ่งถึง account เดียวเสมอ — + step พร้อม
  reversal); `undo` ทิ้งคำขอที่ยังไม่ถูกถามทั้งชุด หรือถ้าส่งไปแล้วและทุก step มี reversal ก็ส่ง reversal (ไม่รอ hold) จาก step
  หลังสุด: create → delete, update → `reverting`, move → ย้ายกลับ, delete → restore (เฉพาะ event เดี่ยวของตัวเอง); การแก้ที่
  แจ้งแขกทางเมลแล้วไม่มี reversal (`UndoError::AlreadySaved` "That change has already been saved."); ปฏิทินที่หายไป (พร้อม
  account หรือออกจากรายชื่อ) ไม่ได้รับ reversal และการย้ายจากปฏิทินนั้นก็ไม่ย้ายกลับ (`Work::calendars`: move นับทั้งต้นทางและ
  ปลายทาง; `UndoError::NotFound`) — ไม่มีคำขอค้างถึงปฏิทินที่ไม่อยู่แล้ว และ event ไม่หายระหว่างทางกลับ. `RemoveCalendar` เอาปฏิทินของ
  คนอื่น (shared, public — `Calendar::is_removable`: ไม่ใช่ primary และ access ไม่ใช่ Owner) ออกจากรายชื่อของ account
  (`Notice::CalendarRemoved`; ของ account เองได้ `IntentError::OwnCalendar` "An account’s own calendars stay in its list.");
  Undo ได้ระหว่าง hold เท่านั้น — หลังจากนั้น service เอาออกไปแล้ว (`UndoError::AlreadySaved`). ปฏิทินที่อ่านได้อย่างเดียว
  ไม่รับการแก้ใดเลย (`IntentError::ReadOnly`) รวมถึงคำตอบคำเชิญ — ตอบผ่านสำเนาบนปฏิทินของตัวเอง ตรงกับ `Permissions::respond`
- **การซ้ำแบบของผู้ใช้** (`repeat::CustomRepeat`) — สิ่งที่ sheet Custom… สร้าง: ทุก `every` วัน/สัปดาห์/เดือน/ปี (1–999),
  วันในสัปดาห์ของรายสัปดาห์ (อย่างน้อยหนึ่งวัน: วันสุดท้าย toggle ออกไม่ได้), รายเดือนตามวันที่หรือวันในสัปดาห์ลำดับที่ของวัน
  แรก (`MonthlyOn`), และหยุดเมื่อไร (`Stop::{Never, OnDate, AfterTimes}`; วันสุดท้ายและจำนวนครั้ง 1–999 จำไว้ระหว่างสลับ).
  `of(rule, start, week_start, zone)` อ่านจากกฎของ series (ไม่มีกฎ = รายสัปดาห์วันของวันแรก, จบสามเดือนหลัง, 10 ครั้ง),
  วันเริ่มสัปดาห์ (`WKST`) เป็นของ series ตามเดิม ส่วนการซ้ำใหม่ใช้ `week_start` = Week starts on ของผู้ใช้
  (`Draft::custom_repeat(week_start, zone)` ที่ sheet ส่ง `browsing().weeks().first`) — ทุก 2 สัปดาห์ขึ้นไปที่มีหลายวัน
  นับสัปดาห์จากวันนี้ (อาทิตย์+จันทร์ เริ่มอาทิตย์ = 6, 7, 20, 21 ไม่ใช่ 6, 14, 20, 28 แบบที่ WKST=MO ให้), วันในสัปดาห์เรียงจาก
  วันเริ่มสัปดาห์; กฎที่อ่านแล้วเขียนกลับโดยไม่ได้แตะคือกฎเดิม และส่วนที่ sheet แสดงไม่ได้ (BYSETPOS, วันสุดท้ายของ
  เดือน, UNTIL กลางวัน) อยู่ต่อจนผู้ใช้เลือกวันหรือวันจบใหม่ — เปิดดูแล้วกด Done ต้องไม่เปลี่ยน series; `rule(start, all_day,
  zone)` เขียนกฎสำหรับวันแรก — วันสุดท้ายก่อนวันแรกเป็นวันแรก; event ทั้งวันจบด้วยวันที่ มีเวลาจบด้วยวินาทีสุดท้ายของวันนั้น
  เป็น instant แบบที่ Google เขียน; `words(start)` คือคำที่ sheet แสดง ("Every 2 weeks on Monday and Wednesday, 6 times")
- **Draft** (`draft`) — event ระหว่างที่ผู้ใช้แก้ก่อนบันทึก กฎของ editor ทั้งหมดอยู่ที่นี่ไม่ใช่ใน view: `Draft::new_on(store, day,
  now, zone, random)` (event ใหม่บน `store.default_calendar()` — ปฏิทินหลักที่เขียนได้ ไม่งั้นอันแรกที่เขียนได้; ไม่มีก็ `None`
  — เริ่มที่ `new_event_start`: วันนี้ = ครึ่งชั่วโมงถัดไป วันอื่น = 09:00, ยาวตาม `default_event_minutes` ของ account),
  `Draft::new_from(store, start, zone, random)` (เหมือนกันแต่เริ่มที่ที่ให้: ดับเบิลคลิกบนชั่วโมงที่ว่าง),
  `Draft::of(&occurrence)` (event ที่มีอยู่ ณ เวลาของ occurrence นั้น), `Draft::duplicate(&occurrence, store, random)` (สำเนา
  บนปฏิทินเดิมเมื่อเพิ่มได้ ไม่งั้นบนปฏิทินที่ event ใหม่ไป: ผู้ใช้เป็นผู้จัด แขกถูกเชิญใหม่ call ใหม่ — `copy_of`). การแก้: ชื่อ ที่
  notes (notes ที่ไม่ได้แตะคง markup เดิม), สี, ปฏิทิน (`calendar_choices`: ใน account เดียวกันสำหรับ event ที่มีอยู่), ทั้งวัน
  (กลับเป็นมีเวลาได้เวลาเดิมคืน — บนนาฬิกาของมันเอง เลื่อนกี่วันตามวันของมันบนนาฬิกาผู้ใช้), เริ่ม (จบเลื่อนตามโดยยาวเท่าเดิม และการซ้ำรายสัปดาห์ย้ายวันตาม) / จบ (ก่อนเริ่มไม่ได้),
  การซ้ำ (`Repeating::{Never, Preset(Repeat), Custom(words)}`: แบบของ series เองคงไว้จนเลือกอื่น; `custom_repeat` /
  `set_custom_repeat` อ่านและเขียนแบบที่ผู้ใช้สร้างเอง — กฎเดิมได้ไม่เปลี่ยนอะไร วันที่ series เว้นไว้คงอยู่; เลื่อนวันแรกแล้ว
  การซ้ำที่เลือกใน editor ซึ่งตกวันเดียวคือวันแรก — รายสัปดาห์วันเดียว, รายเดือนหรือรายปีตามวันที่หรือวันในสัปดาห์ลำดับที่ — ย้ายตาม
  ไม่ว่าจะเป็น preset หรือแบบของผู้ใช้: `repeat::following`; วันสุดท้ายที่อยู่ก่อนวันแรกใหม่เลื่อนมาที่วันแรก:
  `repeat::ending_no_sooner_than`), ชนิด (`KindChoice`: event / out of office
  / focus time / working location — แต่ละชนิดตั้งสิ่งที่มันต้องการ), แขก (`read_guests` อ่านที่อยู่ที่พิมพ์คั่นด้วย , ; หรือขึ้น
  บรรทัด, `GuestError` บอกอันที่ไม่ใช่ที่อยู่; แขกคนแรกพาผู้ใช้เข้ารายชื่อเป็นผู้จัด; `lists` = อยู่ในรายชื่อแล้ว ทั้งแขกและผู้จัด
  — ไม่ถูกเชิญซ้ำ), การเตือน (ของปฏิทิน หรือของ event เอง),
  ว่าง/ไม่ว่าง, ใครเห็น, video call. `permissions(store)` / `read_only_reason` ตามสิทธิ์ของต้นฉบับ (คำเชิญแก้ชื่อไม่ได้ แต่สี
  และการเตือนเป็นของผู้ใช้). `has_changes` เทียบกับตอนเปิด, `can_save` = ใหม่ หรือมีการเปลี่ยน, `changes_a_series` (instance
  ของ series), `concerns_guests` (แขกจะได้ยินไหม); `save()` → `Save::Create(event)` / `Update { occurrence, changes }` /
  `Move { occurrence, to, changes }` ให้ผู้เรียกถามก่อนแล้วส่งเป็น intent
- **หาเวลาของ draft** (`draft/finding.rs`) — สิ่งที่ Find a Time ต้องรู้จาก event ที่กำลังแก้: `guests_to_ask()` (แขกที่ไม่ใช่
  ห้อง), `busy_query(day, zone)` (address ของพวกเขาตลอดวันนั้น), `saved_window` (เวลาที่บันทึกไว้, event ใหม่ไม่มี),
  `my_busy(store, window, zone)` — แถวของผู้ใช้เองจากปฏิทินในเครื่อง (`CalendarStore::own_occurrences`: ปฏิทินหลักของทุก
  account ไม่ว่าแสดงหรือซ่อน) ไม่นับ event ที่แก้อยู่และสำเนาของมัน (`is_edited`: id เดียวกัน หรือ UID เดียวกันที่ตำแหน่งเดียว
  กันใน series) — ไม่ต้องถาม service และ offline ก็เห็น; `length_to_find(store)` (ความยาวของ event, all-day ใช้
  `default_event_minutes` ของ account, อย่างน้อย 15 นาที), `hours_on(day, working, zone)` (เวลาทำงานที่ขยายให้คลุมส่วนของ
  event ในวันนั้น ถึง 0 หรือ 24 เมื่อข้ามเที่ยงคืน), `move_to(slot, zone)` (มีเวลา = คง zone เดิม, all-day = มีเวลาใน zone ของ
  ผู้ใช้; ผ่าน `set_time` ตัวเดียวกับ editor), `is_at(slot)`
- **คนที่แขกอาจเป็น** (`ore_core::people`, `MailStore::meet_correspondents`, `CalendarStore::meet_guests`,
  `ore_core::{typing_entry, choosing_entry, is_complete_address}`) — `People` จำคนตาม address (ไม่สนตัวพิมพ์, เขียนตามที่พบครั้งแรก): พบบน event
  กี่ครั้ง ผู้ใช้เขียนถึงกี่ครั้ง ในเมลกี่ครั้ง และชื่อที่ถูกเรียก (`Met::{OnEvent, WrittenTo, InMail}`; ชื่อหลายบรรทัดหรือเว้นวรรคหลายตัวเป็นชื่อเดียว, ชื่อที่เป็น
  address ไม่นับเป็นชื่อ, address ที่ส่งถึงไม่ได้ไม่นับ). `matching(typed, limit)`: ทุกคำที่พิมพ์ต้องเป็นต้นคำของชื่อหรือ
  address (`Needle` แบบ `Reach::Prefix` ของการค้น — ไม่สนเครื่องหมายเสียงและตัวพิมพ์, ภาษาไทยได้, domain เป็นคำหนึ่ง; ไม่มีคำ
  = ไม่มีใคร) เรียงคนที่พบบน event ก่อน แล้วคนที่ผู้ใช้เขียนถึงบ่อยกว่า (แบบ Gmail: newsletter ที่ส่งมาทุกวันไม่มาก่อนคนที่เคยเขียนถึง)
  แล้วที่พบในเมลบ่อยกว่า แล้วตาม address; ชื่อที่ให้คือชื่อที่ถูกเรียกบ่อยสุด (เท่ากัน =
  ชื่อที่ยาวกว่า แล้วตามตัวอักษร — ไม่ขึ้นกับลำดับที่พบ เพราะทั้งสอง store อ่านแบบไม่มีลำดับ). `meet_correspondents(people, newest)` = From/To/Cc ของเมล `newest` ฉบับล่าสุด (เมลของผู้ใช้เอง: To/Cc เป็น `WrittenTo`) (`select_nth_unstable` ไม่เรียง
  ทั้งหมด) ไม่นับเมลใน Junk และไม่เคยนับ Bcc; `meet_guests` = ผู้จัด (ยกเว้นผู้ใช้) และแขก (ยกเว้นผู้ใช้และห้อง) ของ event ที่
  ไม่ถูกยกเลิก. ข้อความในช่อง address (แขกของ event และ To/Cc/Bcc ของ composer ใช้ตัวเดียวกัน, `address/typing.rs`):
  `typing_entry` = ส่วนที่กำลังพิมพ์ (หลัง `,` `;` `>` หรือ address ที่ครบแล้ว, อย่างน้อย 2 ตัว;
  ไม่มีก็ `None`), `finished_entries` = แบ่งส่วนที่จบแล้ว (เป็นชิปของ composer ได้) กับส่วนที่กำลังพิมพ์,
  `choosing_entry(typed, person)` แทนส่วนนั้นด้วย `ชื่อ <address>` (ชื่อที่ต้อง quote ถูก quote — อ่านกลับด้วย
  `read_guests` ได้คนเดิม). app (`App::people_matching`) สร้าง `People` จากปฏิทินและเมล 2,000 ฉบับล่าสุดทุกครั้งที่ถาม แล้ว
  `forget` ทุก address ของผู้ใช้ (`senders()` ของทุก account ตอนนั้น) — งานในหน่วยความจำที่มีขอบเขต ทำทุกตัวอักษรได้
  ไม่ต้องหน่วง
