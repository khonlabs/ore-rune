---
sources:
  - features/calendar/src/details.rs
  - features/calendar/src/actions.rs
  - features/calendar/src/asking.rs
  - features/calendar/src/event_menu.rs
  - features/calendar/src/dragging.rs
---

# Event ในหน้าต่าง: รายละเอียด เมนู และการลาก (`ore-feature-calendar`)

เกี่ยวข้อง: [หน้าของปฏิทิน](views.md), [Editor ของ event](editor.md)

- **รายละเอียดของ event** (`details`, key `calendar-details`) — กด event ที่ไหนก็ได้ (block, แถบ, เส้นในเดือน, แถวของ Schedule)
  เลือกมันและเปิดรายละเอียดใน popover ที่ห้อยจาก chip นั้น ไม่มี scrim: หน้ายังรับการกด — กด event อื่นเปิดของอันนั้นแทน กดชั่วโมง
  หรือวันว่างปล่อย event, Escape (`El::on_escape` ของ popover) ปิดรายละเอียดโดย event ยังเลือกอยู่ Escape อีกทีปล่อย
  - **ห้อยจากไหน** (`shown`) — ระหว่างวาด ทุก chip บอก `CalendarHalf::drew(id, key, Hang)` และ `Shown` จำที่แรกที่วาดแต่ละ
    event (`HashMap<EventId, Place>` ของหน้าที่วาด: `redraw(page)` ล้างต้น `view`, ระหว่างค้นหาเป็น None; `place(page, id)`
    ไม่ตอบเมื่อหน้าเปลี่ยนแล้วแต่ยังไม่ได้วาด) — รายละเอียดห้อยจากที่นั้น และคีย์บอร์ดเลือกได้เฉพาะ event เหล่านี้ (เดือนพับวันที่แน่นไว้,
    ปีวาดเฉพาะวันที่แสดงข้าง ๆ, editor ที่เปิดแทนที่วันข้างเดือน); `Hang::Beside` (block ใน Week, เส้นในเดือน,
    แถวของ aside) = `Placement::RightStart` กลับซ้ายเมื่อขวาไม่พอ, `Hang::Under` (แถบทั้งวัน/หลายวัน, แถวของ Schedule, block ใน
    Day ซึ่งห้อยใต้บรรทัดชื่อ `chips::title_key(key)` เพราะ block กว้างเต็มหน้า) = `Placement::BottomStart` กลับขึ้นเมื่อล่างไม่พอ;
    `popover::anchored` ของ rune-kit ดันให้อยู่ในหน้าต่างเหนือแถบล่างที่ notice อยู่ (`details::hang`, ช่องชื่อบนหน้าก็ใช้): เพิ่ม event
    ด้วยประโยคแล้วรายละเอียดเปิดพร้อม "Event added" — Undo ต้องไม่อยู่ใต้มัน. event ที่หน้าไม่ได้วาด (อยู่สัปดาห์อื่น, เดือนพับไว้ใน "N more") ไม่มี
    รายละเอียด — `Drawn::find(id)` หา occurrence จากที่หน้าจัดไว้ (`Occurrence::is(id)` เทียบโดยไม่สร้าง id ใหม่)
  - **ส่วนต่าง ๆ** (`details/sections.rs`) จากบนลงล่าง: สีและชื่อ (ขีดฆ่าเมื่อปฏิเสธ, เลือกข้อความได้), เมื่อไร (`words::when`:
    "Tuesday 8 December · 09:00 – 09:15", เติมปีเมื่อไม่ใช่ปีนี้ — หลายวันด้วย: "3 – 5 Mar 2027"; `words::range` ของ chip และ
    การเตือนไม่เติม เพราะวันอยู่ในบริบทแล้ว), ซ้ำอย่างไร (`describe::repeats` ใน zone ของ series), zone ของ
    มันเองเมื่อ offset ต่างจากของผู้ใช้; callout "Not saved to {ปฏิทิน}" (`{KEY}-unsaved`) พร้อมเหตุผล Try Again และ Discard ตราบที่
    service ปฏิเสธการแก้ของมัน — ที่แสดงอยู่มีแค่ที่นี่ จึงต้องบอกแม้ปิด notice ไปแล้ว; แล้วเฉพาะเมื่ออ่านได้ (`Look::readable`: ปฏิทินให้มากกว่าว่าง/ไม่ว่าง — กฎเดียวกับที่
    block เขียน "Busy" และไม่เขียนที่): ปุ่ม Join (เป็นปุ่มหลักตั้งแต่ 10 นาทีก่อนเริ่มจนจบ) + ที่อยู่ของ call + เบอร์ dial-in
    เป็นลิงก์ที่โทร (PIN ต่อท้ายเป็นข้อความจาง ไม่ใช่ส่วนของลิงก์), ที่ (ลิงก์เมื่อทั้งหมดเป็นที่อยู่ web, mail หรือ tel: web แสดง host,
    mail และ tel แสดงที่อยู่ — `words::address`; ไม่งั้นข้อความทั้งหมด ที่อยู่ในนั้นเป็นลิงก์ กับปุ่มแผนที่ Apple Maps บน Mac / Google Maps
    ที่อื่น ซึ่งหาจากส่วนที่ไม่ใช่ที่อยู่ — `words::to_look_for`: "ห้อง 5 https://…" ต้องบอกห้องด้วย), แขก (สรุปคำตอบ, 8 คนแรกกับปุ่ม "Show N More"
    ที่กางให้ครบ — `CalendarHalf::unfolded_guests` จำว่ากางของ event ไหน; ชี้ที่คนบอกที่อยู่ของเขา, ห้องไม่นับเป็นแขก, ผู้จัดและ optional มีป้าย,
    เครื่องหมายคำตอบสีของ Scheme), notes (`notes::read` จำต่อข้อความด้วย `Selector`,
    ลิงก์ใน rich text, web address และเบอร์โทรที่เขียนเป็นข้อความ; ที่อยู่ที่ยาวกว่าบรรทัดตัดขึ้นบรรทัดใหม่ ไม่ล้นขอบ), ไฟล์แนบ; แล้วปฏิทิน ("Also on …", "Organized by …") และการเตือนแบบ popup ไม่ซ้ำ
  - **ท้าย** (`{KEY}-footer`, มีเมื่อมีอะไรให้ทำ) — "Going?" + `SegmentedControl` Yes / Maybe / No (`{KEY}-going`, เฉพาะคำเชิญที่
    ปฏิทินนี้ตอบได้; ยังไม่ตอบ = ไม่มีอันไหนเลือก) แล้วแถวปุ่มไอคอน: Email Guests (`{KEY}-email`: ปิดรายละเอียดแล้ว
    `CalendarHost::write(Prefill)` ถึงแขกยกเว้นตัวเองและห้อง หัวเรื่องเป็นชื่อ event จาก account ของปฏิทิน) — ก่อนหน้านั้น
    Edit Event (`{KEY}-edit`) และ Duplicate Event (`{KEY}-duplicate`) ซึ่งปิดรายละเอียดให้ editor — Delete Event
    (`{KEY}-delete`) และ Open in Google Calendar (`{KEY}-open`, `event.link`) ชิดขวา
  - **ลิงก์** — ทุกลิงก์ (Join, ที่, notes, ไฟล์) ผ่าน `details::press`: `LinkCheck::of(href, ข้อความที่ลิงก์เขียน)` ของ ore-core
    ตัวเดียวกับในเมล — ไม่มีอะไรน่าสงสัยเปิดทันทีด้วย `CalendarHost::open_link` (mailto → composer ของ Ore, tel → แอปโทร), ไม่งั้น
    `CalendarHalf::link_check` ถือไว้และ `overlays` วาง `LinkCheckDialog` (`calendar-link-check-dialog`, `-open`, `-cancel`)
    ระหว่างนั้น `is_asking`; ไปเมล (`dismiss`) ปิดทั้งรายละเอียดและคำถาม
  - **เข้ามาในจอ** — ตัวรายละเอียดมี key ตาม event (`calendar-details-body-{event_key}`) จึง mount ใหม่ทุกครั้งที่เปิดกับ event
    อื่น: เริ่มที่บนสุดเสมอ และ `on_mount` ขอ `scroll_into_view(place.key)` ให้ event ที่มันห้อยอยู่เข้ามาในจอแค่พอ (การแจ้งเตือน
    ของ event ในสัปดาห์ที่แสดงอยู่แต่เลื่อนไปที่อื่น); ถ้า grid ชั่วโมง mount ใน frame เดียวกัน (มาจากผลค้น เดือน หรือปี) grid จัดกลาง
    เอง — rune ทำคำขอ reveal ตามลำดับ tree ก่อนคำขอ offset ทั้งหมด `scroll_to_y` ของ grid จึงจะทับ reveal ของรายละเอียด
  - scene `calendar-details` (design review ของ demo ห้อยข้าง block ในสัปดาห์ของมัน), `calendar-details-invitation` (planning ที่
    ยังไม่ตอบ: Going? ท้ายรายละเอียด), `calendar-details-unsaved` (การแก้ที่ service ปฏิเสธ)
- **สิ่งที่ทำกับ event ได้** (`actions`) — `Actions::new(occurrence, calendar)` / `Actions::of(store, id)` ตัดสินครั้งเดียวจาก
  `Permissions::of` ว่าทำอะไรได้: `call` (ที่อยู่ของ video call ที่อ่านได้), `email` (`Prefill` ถึงแขก), `answer` (คำตอบตอนนี้
  เมื่อปฏิทินนี้ตอบได้), `may_delete`, `may_edit` (แก้รายละเอียด หรือแค่สีและการเตือนของตัวเอง), `may_duplicate` (อ่านได้และมี
  ปฏิทินให้ใส่สำเนา), `may_move` (แก้รายละเอียดได้: ลากและ ⌥ + ลูกศรได้ — `actions::may_move(occurrence, store)` ให้ view ถาม
  ทีละ chip), ซ้ำหรือไม่ และ `hosting` (ผู้ใช้จัดและมีแขก) — รายละเอียด, ตารางคีย์ และเมนูของ event อ่านจากที่เดียวกัน.
  `new_event` (วันที่หน้าไป), `quick_event_from` / `quick_event_at` (เวลาที่กดหรือวาดบนหน้า: เปิดใน quick editor), `edit` (ไม่เปิดซ้ำเมื่อ editor แก้ event นั้น
  อยู่แล้ว) และ `duplicate` สร้าง `Draft` แล้วเปิด editor (id ของ event ใหม่และ call มาจาก `CalendarHost::random`: app สุ่มจาก
  ระบบ, test นับขึ้น); `respond` / `delete` / `reschedule` (เวลาใหม่ของการลากและ `nudge`) เริ่มคำถาม (`asking`), `join` เปิด
  ลิงก์ผ่าน `details::press` (ตรวจลิงก์ก่อน), `email_guests` ปิดรายละเอียดให้ composer
- **ถามก่อนเปลี่ยน** (`asking`) — `Pending::{Delete, Respond, Save(Save)}`: การบันทึกจาก editor ถามแบบเดียวกับการลบ — event
  ใหม่ถามแค่ "Send invitations to the guests?" เมื่อมีแขก, แก้ instance ของ series ถาม This / This and Following / All Events
  (เปลี่ยนการซ้ำ: This and Following / All Events), ย้ายปฏิทินย้ายทั้ง series จึงถาม "Move every event in the series to the
  other calendar?" ที่มีแค่ All Events: คนที่เปิด instance เดียวต้องรู้ก่อนว่าทั้ง series ไป; แขกถูกถามเมื่อ `Draft::concerns_guests`.
  state machine `Asking` (`Nothing` / `Scope { pending, then_notify }` / `Notify { pending, scope }`)
  กับ `step(&mut Asking, Event) -> Option<CalendarIntent>`: `Start { pending, repeats, guests }` → event ซ้ำถาม scope ก่อน
  (ลบ: This / This and Following / All Events; ตอบ: This / All Events ซึ่งตอบทั้ง series ภายใต้ `EventId::whole`), ลบ event ที่
  ผู้ใช้จัดและมีแขกถามว่าจะบอกแขกไหม (Cancel / Don't Send / Send); ไม่มีอะไรต้องถามได้ intent ทันที (event เดี่ยว = All Events).
  คำตอบที่ไม่ได้ถาม (`Notify` ระหว่างถาม scope) ไม่ทำอะไร, การเปลี่ยนใหม่แทนอันที่รอ, Cancel / Escape / ไปเมล (`dismiss`)
  ทิ้ง; intent ไปที่ `CalendarHost::change_calendars` — ทำแล้ว event ที่เพิ่มถูกเลือกเมื่อหน้าแสดงวันของมัน (ไม่ว่ามาจาก editor,
  paste, duplicate หรือการลาก), การลบปล่อย event ที่เลือก และ event ที่เปลี่ยนยังถูกเลือก รายละเอียดเปิดอยู่อย่างเดิม (`Held`): instance
  ชื่อตามเวลาเริ่ม, series ที่ตัดได้ id ใหม่ และการย้ายปฏิทินเปลี่ยนปฏิทินใน id จึงหามันใหม่จากชื่อและเวลาหลังการเปลี่ยน — ⌥ + ลูกศร
  ซ้ำ ๆ บน series จึงไปต่อได้; ถูกปฏิเสธ ทุกอย่างอยู่อย่างเดิม. dialog `calendar-asking-scope-dialog` /
  `calendar-asking-notify-dialog` (ปุ่ม `calendar-asking-{this,following,all,cancel,send,dont-send}`; Cancel เป็นปุ่ม default
  ของคำถาม scope, Send ของคำถามแขก). scene `calendar-delete-series` (ลบ 1:1 รายสัปดาห์ของ demo)
- **เมนูของ event** (`event_menu`) — คลิกขวา chip ใดก็ได้เลือก event นั้น (ปิดรายละเอียดของมัน) แล้ววาง `context_menu` ที่จุดกด
  (`EventMenu { id, at }` ใน `CalendarHalf`, overlay เท่านั้น): Open, Edit, Duplicate, Join Video Call, Email Guests…, Accept /
  Maybe / Decline (ติ๊กคำตอบตอนนี้), Delete Event (danger) — เฉพาะที่ `Actions` บอกว่าทำได้ (วันหยุดที่อ่านอย่างเดียวมี Open
  กับ Duplicate ซึ่งสำเนาไปอยู่บนปฏิทินของผู้ใช้); key
  `calendar-event-menu-{open,edit,duplicate,join,email,accept,maybe,decline,delete}`. `calendar::follow` (แอปเรียกหลังทุก
  การเปลี่ยนปฏิทิน: ของผู้ใช้, Undo, sync, account ที่ลบ) ปล่อยสิ่งที่หายไปจากสายตา — event ที่เลือก พร้อมรายละเอียดและเมนูของมัน
  เมื่อ event หายหรือปฏิทินของมันซ่อน event (`Calendar::is_shown`), เมนูของปฏิทินที่ไม่อยู่ในรายชื่อแล้ว, คำถามเรื่องการลบหรือคำตอบของ
  event ที่หายไป (`asking::follow`; คำถามของการบันทึกอยู่ต่อ เพราะที่เขียนไว้ต้องไม่หายเงียบ: การบันทึกบอกเองว่า event ไม่อยู่แล้ว) —
  จึงไม่มีเมนูที่วาดไม่ได้ค้าง `is_asking` และไม่มีคีย์ไปถึง event ที่มองไม่เห็น
- **ลาก** (`dragging`) — event ที่ย้ายได้ (`may_move`) ลากใน Day/Week ข้ามวันและลงชั่วโมงทีละ 15 นาที, แถบทั้งวันและใน Month
  ข้ามวันโดยคงเวลาของวัน; กด ⌥ ค้างตอนกดพาสำเนาไปแทน; ขอบบนและล่างของ block เปลี่ยนเวลาเริ่มและจบ. ข้ามเลน: จากชั่วโมงขึ้นเลน
  ทั้งวันเป็น event ของวันนั้นทั้งวัน และกลับลงมาได้เวลาที่ 15 นาทีใต้ pointer. ที่ว่าง: ลากบนชั่วโมงหรือข้ามวันวาด event ใหม่,
  กดเฉย ๆ วางมันตรงนั้น — ทั้งคู่เปิดใน quick editor ([Editor](editor.md)); การกดที่ปิดสิ่งที่เปิดอยู่บนหน้า (รายละเอียด เมนู
  quick editor) ปิดอย่างเดียว เว้นแต่เป็นครั้งที่สองของดับเบิลคลิก
  - **state machine** — `Dragging::{Still, Pressed { grip, closed }, Moving { id, copy, days, minutes, crossing }, Resizing { id,
    edge, minutes }, Drawing, DrawingDays}` กับ `step(&mut Dragging, Event) -> Option<Effect>`; `Grip` บอกว่ากดอะไร และ `Drop`
    ที่ได้ไปทาง `actions::reschedule` / `copy_to` ผ่านคำถามเดียวกับ editor. ระหว่าง editor เปิดข้างหน้า การกดปิดรายละเอียดและ
    ปล่อย event ที่เลือกได้ แต่ไม่จับอะไร: event ที่กำลังแก้ต้องอยู่อย่างที่ editor แสดง
  - **วันใต้ pointer** — จำนวนวันที่ย้าย = วันของช่องที่ pointer อยู่ − วันของช่องที่กด (`DayCells::day_at` จาก layout ล่าสุดใน
    `Seen`) ไม่ใช่ระยะทางหารความกว้าง: สิ่งที่จับจึงอยู่ใต้ pointer เสมอ ทริปที่จับที่วันที่สองวางวันที่สองตรงนั้น และช่องที่ pointer อยู่คือ
    ช่องที่ลง. `Lanes` อ่านนาทีและการข้ามเลนจาก rect ของชั่วโมงและเลนทั้งวัน. มือที่สั่นไม่ถึง `SLOP` (4 pt) ยังเป็นการกด แม้อยู่ริมช่อง
  - **เลื่อนหน้าเอง** — พา event หรือวาดถึงขอบของชั่วโมงแล้วหน้าเลื่อนต่อ (`scroll_drag_auto_scroll` เฉพาะตอน `is_carrying`): Rune
    ส่งการลากซ้ำหลังเลื่อนทุกครั้งด้วยจุดเดิมในหน้าต่างแต่จุดใหม่ใน element นาทีจึงวัดจาก `drag.y − drag.start_y`
  - `Travel` ที่จะพา event ออกนอกหน้าทั้งตัวไม่ถูกรับ (`stays_on_page`) — ghost หยุดที่ที่สุดท้ายที่หน้าแสดง ไม่ใช่ไปวางที่มองไม่เห็น.
    เวลาที่ลงคิดจาก event ใน store ตอนปล่อย: sync ที่เปลี่ยนมันระหว่างลากไม่ถูกทับ และ event ที่ถูกลบไม่กลับมา. Rune ส่ง drag ให้
    element ลึกสุดที่มี handler เท่านั้น: block ที่ย้ายไม่ได้จึงไม่ส่งการลากต่อให้คอลัมน์
  - **ghost** (`Dragging::ghost`: สำเนาที่เวลาใหม่ หรือ event ไม่มีชื่อบนปฏิทินที่ event ใหม่ไป) ลอยขึ้น (`chips::lifted`, key
    `lifted-{day}`, `lifted-all-day`, `lifted-{วันแรกของสัปดาห์}`) โดยตัวเดิมจาง (`dragging::held`): ในชั่วโมงอยู่ที่ช่องของตัวเดิม
    เมื่อเริ่มที่เดิม (ยืด/หด) ไม่งั้นเต็มวัน, ในเดือนอยู่แถวแรกที่ว่างทุกวันของมัน (`MonthRow::free_row`) ไม่งั้นแถว "N more" —
    ไม่บัง event อื่น. `chips::{block_shape, bar_shape, line_shape}` วาดรูปร่างอย่างเดียว `chips::presses` ใส่การกด (เปิด, เมนู)
    ให้ chip และขอบ. scene `calendar-drag-*` (design review ของ demo)
- **screen reader** — chip ทุกแบบ (`chips::picks`) เสนอ action ของมันเองนอกจากเปิด (`chips/spoken`, `El::a11y_action`): Edit
  เมื่อ `actions::edits`, Move 15 Minutes Earlier/Later และ Move to the Day Before/After เฉพาะที่ย้ายมันได้จริง
  (`actions::nudged_from`: event ทั้งวันย้ายได้แค่ทีละวัน), Delete เมื่อลบได้ — แต่ละอันเลือก event ก่อนแล้วไปทางเดียวกับเมนู
  Event และ ⌥ + ลูกศร (`actions::{edit, nudge, delete}` ผ่านคำถาม); ขอบที่ลากของ block เป็นของ pointer อย่างเดียว
  (`a11y_hidden`): ไม่งั้นทุก event ถูกอ่านเป็นปุ่มไม่มีชื่ออีกสองปุ่ม; test กดผ่าน `Runtime::accessibility_action`
- **Escape** — ระหว่างลากวางคืนที่เดิม; ไม่งั้นปิด editor (ถามก่อนเมื่อมีการแก้), ปิด list ข้างหน้า (`El::on_escape` บน aside: ทำงานไม่ว่า focus อยู่ตรงไหน
  ในนั้น), ปิดรายละเอียด, แล้วปล่อย event ที่เลือก (Deselect Event ในตารางคีย์)
- **key** — event ทุกที่ใช้ `when::event_key`; view ที่วาด event เดียวหลายครั้ง (เดือน: ทุกสัปดาห์ที่แถบไปถึง, Schedule: ทุกวัน,
  Day/Week: ทุกวันที่ event ข้ามเที่ยงคืนไปถึง) ใช้ `when::event_key_on(id, day)`; บรรทัดแรกของ block = `chips::title_key(key)`
