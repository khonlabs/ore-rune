---
sources:
  - features/calendar/src/editor.rs
---

# Editor ของ event (`features/calendar/src/editor`)

เกี่ยวข้อง: [Event ที่กำลังเขียน](drafts.md), [แก้ปฏิทิน](changing-events.md), [Event ในหน้าต่าง](event-details.md)

- **Editor** (`editor`, key `calendar-editor`) — panel กว้าง 43 grid ข้างหน้า (แทน list ข้างหน้า) ที่เพิ่มหรือแก้ event: แสดง
  `Draft` และส่งการแก้ของผู้ใช้ให้มัน กฎอยู่ใน domain ทั้งหมด. เปิดด้วย c / ⌘N, More Options ของช่องชื่อบนหน้า, ปุ่ม Edit / Duplicate ในรายละเอียด,
  เมนูของ event และเมนู Event (ปุ่ม + ใน toolbar คือ [Quick Event](quick-event.md)); เปิดแล้วรายละเอียดปิด. panel เลื่อนเข้าและออกทางขอบขวาพร้อมกับขอบของหน้า (`move_edge` ใน `lib.rs`: list ข้างหน้าด้วย) และหน้าอยู่ที่เดิม
  ใน tree ของ element ไม่ว่ามีอะไรอยู่ข้างหรือไม่ — ที่ที่เลื่อนไว้ (Schedule) จึงไม่กลับไปบนสุดเมื่อ editor เปิดหรือปิด
  - **เปิดอยู่ไหม** — state machine `Editing` (`Closed` / `Open(editor)` / `Discarding { editor, then }`) กับ `step`: เปิด event
    อื่นหรือปิดขณะมีการแก้ ถาม "Discard your changes to this event?" (Discard Changes / Keep Editing) ก่อน `then` (`Close` หรือ
    `Open(next)`); `Done` (intent ที่ทำแล้วบันทึกหรือลบ event ของมัน: `Panel::settle`) ปิด; ไปเมล (`dismiss`) คงการแก้ไว้
  - **ส่วนต่าง ๆ** (`editor/sections.rs`, `when.rs`, `guests.rs`, `reminders.rs`) จากบนลงล่าง: ชนิด (เฉพาะ event ใหม่บนปฏิทิน
    ที่รองรับ), ชื่อ (รับคีย์บอร์ดตั้งแต่เปิด: พิมพ์ได้ทันทีและไม่มีตัวอักษรไหนไปถึงคีย์ของปฏิทิน; ยาวแล้วขึ้นบรรทัดใต้ตัวเองให้อ่านได้ทั้งชื่อ แต่เป็น
    บรรทัดเดียวเสมอ: Return บันทึก), When (All day, Starts / Ends เป็น `DateField` ที่ยืดตามที่เหลือข้าง `TimeField` กว้างคงที่,
    Repeat, "Part of a repeating event", zone ที่เขียนเมื่อต่างจากของผู้ใช้), Calendar (ปฏิทิน + `ColorPicker`: สีของปฏิทินนำหน้าสี event 11 สีของ Google), Details
    (ที่, Google Meet, notes), Guests (ช่องพิมพ์ที่อยู่ — คำแนะนำและ error ใต้ช่อง, ลบ/optional ต่อคน, Find a Time, แล้ว "Guests can": Modify event / Invite others / See guest list เมื่อ `change_guest_permissions` — `Draft::set_guest_permissions` ให้คนที่แก้ได้ชวนและเห็นแขกได้ด้วยเสมอ สองช่องนั้นจึงติ๊กค้างและกดไม่ได้), Notifications, ว่าง/ไม่ว่างและใครเห็น;
    ป้ายหน้าแถวกว้าง `LABEL_WIDTH` ทุกแถวเท่ากัน. สิ่งที่สิทธิ์ไม่ให้แก้ปิดอยู่พร้อมบรรทัด `read_only_reason`
  - **วางหลายบรรทัดลงช่องบรรทัดเดียว** (`sections::paste`) — ช่องของ Rune ตัดการขึ้นบรรทัดทิ้งจนคำติดกัน: ชื่อ ที่ และข้อความตอบ
    ได้ช่องว่างแทน, ช่องแขกได้ `,` แทน (รายชื่อที่คัดลอกมาจากตาราง) จึงอ่านเป็นคนละคน
  - **zone ของผู้ใช้เปลี่ยนระหว่างเปิด** (`Panel::turn_clocks` จาก `keep_time`) — รับเวลาที่พิมพ์ค้างตามนาฬิกาเดิมก่อน แล้วแสดงใหม่บน
    นาฬิกาใหม่: event อยู่ที่เวลาเดิมของมัน และการบันทึกไม่ย้ายมัน
  - **ท้าย** — Delete (event ที่มีอยู่และลบได้; ถ้าถูกลบที่อื่นไปแล้วระหว่างนั้น editor ปิดเลย), Cancel, Add / Save (`editor::save`: คำที่ input
    method ยังประกอบอยู่ เวลาที่พิมพ์ค้าง และแขกที่พิมพ์ไว้เข้า draft ก่อน — ที่บันทึกคือที่เห็น; ที่อยู่ที่ผิดหยุดการบันทึก พาช่องแขกกับ
    เหตุผลเข้ามาในจอและให้คีย์บอร์ดกับมัน; แล้ว `asking` ถาม; editor ปิดเมื่อ intent ทำแล้วเท่านั้น — `CalendarHost::change_calendars`
    คืน false เมื่อถูกปฏิเสธ (เช่น event ถูกลบที่อื่นระหว่างแก้) editor จึงยังเปิดพร้อมที่เขียนไว้ขณะผู้ใช้ได้ยินเหตุผล; ยัง Cancel
    คำถามได้โดย editor ยังอยู่; เปิดเมื่อ
    `Editor::can_save` = ใหม่ มีการแก้ หรือมีแขกที่พิมพ์ค้าง — ปุ่มและ Save Event ในเมนูอ่านจากที่เดียวกัน)
  - **คีย์บอร์ด** — Escape (`El::on_escape` ของ panel) ปิด (ถามก่อนเมื่อมีการแก้); ปิดแล้ว focus กลับไปที่ปุ่ม + (`focus_return`)
    ไม่ใช่ช่องค้นข้าง ๆ คีย์ของปฏิทินจึงใช้ได้ทันที (⌘Z เอาการเพิ่มคืน). ช่องที่ได้คีย์บอร์ด (กด, Tab, แขกเพิ่มขึ้นจนดันมันลง)
    เข้ามาในจอทั้งช่องพร้อมกรอบ focus: Rune พาแค่บรรทัดที่พิมพ์เข้ามา (`reveal_caret_on_focus`) ส่วนที่เหลือของช่องได้จาก
    `scroll_margin` ของ panel; Return ที่ช่องแขกพาเหตุผลใต้ช่องเข้ามาด้วย (`guests::show_field`). handler ของช่องอ่านข้อความ**ก่อน** `change` เพราะ
    `edit` ยก editor ออกจาก host ระหว่างแก้ (`mem::take`)
  - **สิ่งที่วางเหนือหน้าต่าง** — `Over::{Nothing, Menu(menu), CustomRepeat(repeat), FindingTime(finding)}`: เมนูที่เปิด, sheet
    ที่สร้างการซ้ำ หรือ Find a Time อย่างใดอย่างหนึ่ง (ไม่ใช่ `Option` หลายตัว); ระหว่างนั้น `is_asking` และไปเมล (`dismiss`)
    ปิดเหมือน Cancel
  - **Custom Repeat** (`editor/custom_repeat.rs`, key `calendar-editor-custom-*`) — "Custom…" ท้ายเมนู Repeat (หรือ
    `ore_feature_calendar::custom_repeat`) เปิด dialog กว้าง 54 grid บน `CustomRepeat` ของ event: Repeats (segmented Daily /
    Weekly / Monthly / Yearly), Every (`NumberField` + stepper + หน่วยตามจำนวน), On (รายสัปดาห์: ปุ่ม toggle 7 วันเริ่มจากวันแรก
    ของสัปดาห์ที่ผู้ใช้ตั้ง ตัวอักษรเดียว ชื่อเต็มให้ assistive technology; รายเดือน: radio "On day 9" / "On the second
    Wednesday" ของวันแรก ป้ายตรงกับตัวเลือกแรก — `labelled_choices`), Ends (Never / On Date / After แล้ว `DateField` ตั้งแต่วันแรก
    หรือจำนวนครั้ง), และคำของการซ้ำใต้แถว. Done ให้ draft (`set_custom_repeat`), Cancel / Escape / ×  ไม่เปลี่ยนอะไร; picker ของวันที่
    วางเหนือ dialog (สร้างใส่ `over` แล้ว `layer.extend` หลัง dialog เหมือน Settings)
  - **คำแนะนำแขก** (`editor/suggestions.rs`, key `calendar-editor-guest-suggestions`) — แต่ละตัวอักษรในช่อง Guests ถาม
    `CalendarHost::people_matching(typed, limit)` (`ore_feature_calendar::type_guests` พิมพ์แทนผู้ใช้ใน scene) ได้คนที่อาจหมายถึง
    8 คน ไม่นับคนที่อยู่ในรายชื่อแล้ว (`Draft::lists`) เป็น `PopupList` ใต้ช่อง กว้างเท่าช่อง (ขึ้นเหนือเมื่อข้างล่างไม่พอ;
    `non_blocking_dismiss`: กดที่อื่นได้เลยโดยรายการปิดเอง). state `Suggesting::{Hidden, Shown { people, active }}` แยกจาก `Over`
    เพราะไม่ได้บังหน้าต่าง: menu bar และ `is_asking` ไม่เปลี่ยน. คีย์ของช่อง (`on_key`): ↓/↑ เลื่อนแถวที่เลือก (วน, แถวแรก
    เลือกไว้), Return เชิญคนนั้นทันทีด้วยชื่อ (`choosing_entry` แล้ว `add_typed`: ที่พิมพ์ไว้ก่อนหน้าเข้าด้วย ช่องว่าง), Escape
    ปิดรายการโดยกินคีย์ (editor ยังอยู่จนกด Escape อีกครั้ง), Tab ปิดแล้วปล่อยให้ focus ไปต่อ; ระหว่าง IME composing หรือกด
    ⌘/⌃/⌥ ไม่ยุ่ง. ช่องบอก assistive technology ด้วย `auto_complete(List)` + `active_descendant` ของแถวที่เลือก; แถวหาคนด้วย
    address ที่จับไว้ตอนวาด ไม่ใช่ลำดับ. ปิดเมื่อเลือก, ไปเมล (`dismiss`) หรือข้อความไม่มีส่วนที่กำลังพิมพ์
  - **Find a Time** (`editor/find_time.rs`, key `calendar-editor-find-*`) — ปุ่ม "Find a Time" (`icons::GUESTS`, key
    `calendar-editor-find-button`) ท้ายส่วน Guests เมื่อ event มีแขกและผู้ใช้แก้เวลาได้ (`account_to_ask`: account ของปฏิทิน
    ของ event) หรือ `ore_feature_calendar::find_time` เปิด dialog กว้าง 80 grid ที่วันของ event: ตัวเลื่อนวัน (Previous / Next
    Day, key `previous` / `next` / `day`), ชั่วโมงตามเวลาทำงานของผู้ใช้ (`CalendarChoices::working_hours` ขยายด้วย
    `hours_on`; เกิน 12 ชั่วโมงเขียนป้ายเป็นระยะ), แถวละคน — You (`my_busy`) แล้วแขกแต่ละคน (key `you`, `guest-{email}`) เป็น
    แถบของวัน (`{row}-day`): เวลาไม่ว่างเป็นสีเน้นจาง, ไม่ได้แชร์เป็นลายทาง (`look::striped`, tooltip "Their calendar isn’t
    shared with you"), ยังไม่รู้เป็นแถบว่าง, เวลาของ event ตีกรอบทับ; ป้ายของแถบบอก assistive technology เป็นคำ ("Ploy Srisuk:
    busy 09:00 – 10:00", "not shared", "free all day", "not known yet"). แขกมากกว่าที่หน้าต่างมีที่ให้: มีแต่แถวของคนที่เลื่อน ชั่วโมงข้างบนกับเวลาที่แนะนำ
    ข้างล่างอยู่ในจอเสมอ. ใต้แถว (`suggestions`, สูงคงที่): loader ระหว่างถาม,
    เหตุผลเมื่อถามไม่ได้ (`role alert`), ไม่งั้น "Everyone is free" กับช่องแรกที่ทุกคนว่าง 4 ช่อง (`free_slots`; วันนี้ไม่ก่อน
    ตอนนี้; แขกที่ไม่แชร์ปฏิทินอาจไม่ว่าง หัวข้อจึงบอกแค่ที่รู้: `who_is_free`) เป็นปุ่ม pill (key `slot-{วินาที}`, ช่องที่ event อยู่เป็นปุ่มหลักและ pressed) หรือ "No time everyone is free in these
    hours." (วันก่อนวันนี้: "This day has passed."); กดแล้ว event ย้ายไปที่นั่น (`move_to`) โดย sheet อยู่ต่อให้ลองวันอื่นจน Done / Escape / ×. ท้าย: "Times show as
    busy only for calendars shared with you."
    - state machine `FindingTime { account, day, guests: Guests::{Asking(query), Known(times), Failed(why)} }` กับ
      `step(&mut FindingTime, Event::{Show { day, query }, Answered { query, result }}) -> Effect::{None, Ask { account, query }}`:
      ทุกวันที่แสดงถาม service ของ account ใหม่ (`CalendarHost::find_busy`); คำตอบรับเฉพาะของคำถามที่กำลังถามและของ account
      ของ sheet (`busy_found`) — คำตอบของวันที่ผู้ใช้ไปแล้วถูกทิ้ง; ไม่มีใครให้ถาม = `Known` ว่างทันทีโดยไม่ถาม. เวลาที่บันทึก
      ของ event ถูกเอาออกจากเวลาของแขก (`FreeBusy::excluding`): ปฏิทินของเขานับมันเป็นไม่ว่างอยู่แล้ว
  - scene `calendar-editor-new` (event ใหม่วันนี้), `calendar-editor-edit` (design review ของ demo), `calendar-editor-custom-repeat`
    (sheet บน event ใหม่), `calendar-editor-guests` ("ore" ในช่องแขกของ event ใหม่), `calendar-find-a-time` (Find a Time บน design
    review: Ploy และ Mika จากปฏิทินที่แชร์, Anan ไม่ได้แชร์)
