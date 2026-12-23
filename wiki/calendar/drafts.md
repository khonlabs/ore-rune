---
sources:
  - crates/ore-calendar/src/draft.rs
  - crates/ore-calendar/src/repeat.rs
  - crates/ore-core/src/people.rs
  - crates/ore-core/src/address/typing.rs
---

# Event ที่กำลังเขียน (`Draft`, `CustomRepeat`, `People`)

เกี่ยวข้อง: [แก้ปฏิทิน](changing-events.md), [Editor ของ event](editor.md), [การซ้ำของ event](recurrence.md)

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
  notes (คงสไตล์และลิงก์ของส่วนที่ไม่ได้แก้: `notes::Notes`), สี, ปฏิทิน (`calendar_choices`: ใน account เดียวกันสำหรับ event ที่มีอยู่), ทั้งวัน
  (คลุมวันเดิมทุกวันทั้งไปและกลับ; กลับเป็นมีเวลาได้เวลาเดิมคืน — บนนาฬิกาของมันเอง เลื่อนกี่วันตามวันของมันบนนาฬิกาผู้ใช้ — ไม่เคยมี
  = 09:00 ของวันแรกถึง 10:00 ของวันสุดท้าย), เริ่ม (จบเลื่อนตามโดยยาวเท่าเดิม และการซ้ำรายสัปดาห์ย้ายวันตาม) / จบ (ก่อนเริ่มไม่ได้:
  เวลาจบที่มาก่อนเวลาเริ่มคือเวลานั้นครั้งแรกหลังเริ่ม — 22:00 ถึง 01:00 จบวันรุ่งขึ้น),
  การซ้ำ (`Repeating::{Never, Preset(Repeat), Custom(words)}`: แบบของ series เองคงไว้จนเลือกอื่น; `custom_repeat` /
  `set_custom_repeat` อ่านและเขียนแบบที่ผู้ใช้สร้างเอง — กฎเดิมได้ไม่เปลี่ยนอะไร วันที่ series เว้นไว้คงอยู่; เลื่อนวันแรกแล้ว
  การซ้ำที่เลือกใน editor ซึ่งตกวันเดียวคือวันแรก — รายสัปดาห์วันเดียว, รายเดือนหรือรายปีตามวันที่หรือวันในสัปดาห์ลำดับที่ — ย้ายตาม
  ไม่ว่าจะเป็น preset หรือแบบของผู้ใช้: `repeat::following`; วันสุดท้ายที่อยู่ก่อนวันแรกใหม่เลื่อนมาที่วันแรก:
  `repeat::ending_no_sooner_than` ซึ่งเขียน `UNTIL` ให้เป็นวันหรือ instant ตาม event ด้วย), ชนิด (`KindChoice`: event / out of office
  / focus time / working location — แต่ละชนิดตั้งสิ่งที่มันต้องการ; ชนิดพิเศษมีเฉพาะปฏิทิน primary จึงกลับเป็น event ธรรมดาเมื่อ
  ย้ายไปปฏิทินอื่น), แขก (`read_guests` อ่านรายชื่อแบบเดียวกับช่อง To ของ composer (`typed_entries`: คั่นด้วย , ; เว้นวรรค ขึ้น
  บรรทัด รายชื่อจาก Outlook คอลัมน์จาก sheet), `GuestError` บอกอันที่ไม่ใช่ที่อยู่; แขกคนแรกพาผู้ใช้เข้ารายชื่อเป็นผู้จัด — แม้
  เคยถูกพิมพ์เป็นแขกก่อน event มาอยู่บนปฏิทินของเขา; `lists` = อยู่ในรายชื่อแล้ว ทั้งแขกและผู้จัด — ไม่ถูกเชิญซ้ำ),
  การเตือน (ของปฏิทิน หรือของ event เอง),
  ว่าง/ไม่ว่าง, ใครเห็น, video call. `permissions(store)` / `read_only_reason` ตามสิทธิ์ของต้นฉบับ (คำเชิญแก้ชื่อไม่ได้ แต่สี
  และการเตือนเป็นของผู้ใช้). `has_changes` เทียบกับตอนเปิด, `can_save` = ใหม่ หรือมีการเปลี่ยน, `changes_a_series` (instance
  ของ series), `concerns_guests` (แขกจะได้ยินไหม รวมถึงคนที่ถูกเอาออก: แขกที่อยู่คนละ service ไม่รู้ถ้าไม่ได้เมล);
  `save()` → `Save::Create(event)` / `Update { occurrence, changes }` / `Move { occurrence, to, changes }`
  ให้ผู้เรียกถามก่อนแล้วส่งเป็น intent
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
