---
sources:
  - features/calendar/src/search.rs
  - features/calendar/src/keys.rs
  - features/calendar/src/sidebar.rs
  - features/calendar/src/go_to.rs
  - features/calendar/src/color_picker.rs
---

# ค้น คีย์ และตั้งค่าของปฏิทิน (`ore-feature-calendar`)

เกี่ยวข้อง: [หน้าของปฏิทิน](views.md), [Event ในหน้าต่าง](event-details.md)

- **Search Options** (`search::options`) — ปุ่มกรวยข้างช่องค้นเปิดฟอร์มแบบ search options ของ Google Calendar: Has the
  words, Who (ผู้จัดหรือแขก → `from:x OR to:x`), Doesn't have (`-คำ`), Date จาก–ถึง (`after:` วันแรก, `before:` วันหลังวันสุดท้าย).
  เปิดมาอ่านจากช่องค้น (`ore_calendar::search::Criteria::read`) — สิ่งที่ฟอร์มพูดไม่ได้ (`subject:`, `filename:`, OR อื่น,
  `newer_than:`) อยู่ใน Has the words ตามที่พิมพ์ — Search หรือ Return เขียนกลับเป็น operator (`Criteria::typed`) แล้วปิด, Reset ล้าง,
  Escape ปิดโดยไม่เขียน. เขียนแล้วอ่านกลับต้องค้นเรื่องเดิม: คำที่พิมพ์ค้าง (`"` ไม่ปิด, `OR` ท้าย) ถูกปิดก่อนต่อช่องอื่น.
  `Index::search` ใช้ `after:`/`before:` เป็นช่วงวันของ event (series ตามครั้งแรกในช่วง; วันอย่างเดียวไม่มีคำยังไม่หาอะไร)
- **ค้น** (`search`) — ช่องค้น ("Search Events") อยู่หัว sidebar ของปฏิทิน เหนือ mini month กว้างเต็ม sidebar แบบเดิม (key
  `calendar-search`) toolbar จึงเหลือที่ให้ชื่อหน้ากับ view ในหน้าต่างแคบ; ค้นขณะพิมพ์; ระหว่างค้นผลแทนหน้า (และ
  aside): หัว "Coming Up" / "Past" ค้างบนสุด, แต่ละช่วงของวันมีบรรทัดวันจาง ๆ (เติมปีเมื่อไม่ใช่ปีนี้), แถวเป็น
  `listing::event` (key `calendar-found-{event_key}`); กดแถวเปิด event นั้นใน view ที่วาดมัน (`header::reveal`: เดือนกับปี →
  Day) พร้อมรายละเอียด จบการค้น และเก็บ view ที่เปลี่ยนไว้ — ทางเดียวกับคลิกการแจ้งเตือน (`reveal_event`); ไม่เจอ →
  "No Events Match “คำ”" พร้อมบอกว่าค้นแค่ปฏิทินที่แสดง. Escape ล้างช่อง ถ้าว่างแล้วก็ออกจากช่อง, Return และ ↓ ไปที่ผล
  แรก (ไม่มีผล Return แค่ออกจากช่อง) แล้วลูกศรไปทีละแถว Return เปิด Escape กลับช่องค้น — คีย์เลือก event ของหน้าไม่ถึงผลค้น จึงเป็น
  ทางเดียวที่คีย์บอร์ดเปิดผลได้; เปิดแล้วคีย์บอร์ดกลับเป็นของปฏิทิน ไม่ใช่ของปุ่มข้าง ๆ รายการที่หายไป. ปุ่ม × ล้าง. เดินหน้า (ก่อน/วันนี้/ถัดไป, เปลี่ยน view, mini month, `reveal`) ผ่าน `header::move_page` ซึ่ง
  จบการค้นก่อนเสมอ ผู้ใช้จึงเห็นหน้าที่ไปทันที. `Search` จำ `Index` ต่อ revision ของ store และ `Found` ต่อ (revision, คำ,
  นาที, zone, declined) ด้วย `Selector` — frame ที่ไม่มีอะไรเปลี่ยนไม่ค้นใหม่; `CalendarHalf::search_for` / `focus_search` ให้ app
  (scene, ⌘F). คำเปลี่ยน = เริ่มอ่านจากบนสุดของผล (`show_from_top`)
  - ท้ายผล (`search::services`, key `calendar-search-services`, ในระยะอ่านของแถว; ใต้ข้อความเมื่อไม่เจอ) — event ก่อนที่ sync
    เก็บ: ยังไม่ถาม → ปุ่ม "Search Server for Older Events" (`calendar-search-older`) ที่ส่ง `service_searches` ให้
    `CalendarHost::search_services`; ระหว่างค้น → spinner + "Searching {account}…"; account ที่ล้ม → หนึ่งบรรทัดต่อ account
    ตามชนิด (ไปไม่ถึง, ขอถี่ไป, sign in ใหม่, ถูกปฏิเสธ, คำตอบอ่านไม่ได้) + "Try Again" (`calendar-search-again`); ครบ →
    "Searched {accounts} for older events.". ไม่แสดงเมื่อไม่มีคำที่ถามได้หรือไม่มี account ที่มีปฏิทิน; สถานะอ่านจาก
    `services_searched(words)` ทุก frame (คำใหม่ = ยังไม่ถาม). scene `calendar-search-older` (kickoff ของ demo)
- **คีย์และเมนู** (`keys`) — ตารางเดียว `[(Command, Keys)]` ที่หน้าต่างอ่านขณะครึ่งปฏิทินแสดง Settings แสดง และ menu bar
  เสนอ: view (d w m y a ของ Google Calendar หรือ ⌘1–⌘5 ตามแบบ Apple Calendar), Today (t; ⌘T เป็น New Tab ทุกที่), Go to Date… (g, ⇧⌘T), หน้าก่อน/
  ถัดไป (k / j, ⌥⌘← / ⌥⌘→ บน Mac, Ctrl+PgUp / Ctrl+PgDn ที่อื่น, ← / →), Refresh Calendars (⇧⌘N), ความสูงของชั่วโมง (⌘+
  หรือ ⌘=, ⌘-, ⌘0; ทำเฉพาะ view ที่มีชั่วโมง), New Event (c, ⌘N; เปิดเมื่อมีปฏิทินให้ใส่), Save Event (⌘S; ชื่อ "Add Event" สำหรับ
  event ใหม่, เปิดเมื่อ `Panel::can_save`), Next / Previous Event (↓ หรือ Tab / ↑ หรือ ⇧Tab; ไม่อยู่ในเมนู — เลือก event ถัดไป/
  ก่อนหน้าในบรรดาที่หน้าวาดไว้ (`Shown`) ตามลำดับ `Drawn::step_from`: วันต่อวัน ทั้งวันก่อน แล้วตามเวลาเริ่มและชื่อ แต่ละ event
  ครั้งเดียวในวันแรกที่มันอยู่, ยังไม่เลือก → ตัวแรก/ตัวสุดท้าย; `scroll_into_view` ที่ที่มันถูกวาดก่อน และรายละเอียดที่เปิดอยู่ตามไป
  (`Browsing::pick_in_turn`); เลยปลาย → false แล้ว rune ส่ง Tab ต่อให้ focus เดินผ่าน control ของหน้าต่าง), Open Event (e, ⌘O,
  Return; เปิดเมื่อเลือก event ไว้และรายละเอียดยังไม่เปิด, เลื่อน event เข้ามาให้รายละเอียดห้อย), Edit Event (⌘E),
  Duplicate Event (⌘D), Join Video Call (⇧⌘J), Email Guests…, Accept / Maybe / Decline (ไม่มีคีย์ของตัวเอง: อยู่ในเมนู Event,
  `NONE` ไม่ขึ้นใน Settings), ย้าย (`Nudge`: ⌥↑ / ⌥↓ เร็ว/ช้าลง 15 นาที, ⌥← / ⌥→ วันก่อน/วันถัดไป ผ่าน `actions::nudge`
  — เปิดเมื่อ `actions::nudged` ให้เวลาใหม่: event ทั้งวันไม่ย้ายด้วยนาที), Delete Event (Backspace, Delete, ⌘⌫), Deselect
  Event (Escape; ไม่อยู่ในเมนู) — คำสั่งของ event ทำกับ event ที่เลือกผ่าน `Actions::of` ตัวเดียวกับรายละเอียดและเมนูของ event
  จึงเปิด/ปิดตรงกันทุกที่. ระหว่างค้น event ที่เลือกไว้อยู่หลังผลค้น มองไม่เห็น จึงไม่มีคีย์หรือเมนูไหนทำอะไรกับมัน (`CalendarHalf::picked`)
  แต่ยังเลือกอยู่เมื่อหน้ากลับมา; view ที่แสดงอยู่เปิดในเมนูระหว่างค้น เพราะไปหามันคือจบการค้น. ระหว่าง editor เปิด สิ่งที่จะเปลี่ยน event ที่เลือกไว้ข้างหลัง (Open, คำตอบ, ย้าย, Delete) รอ — ⌫ บน
  switch ที่ focus อยู่จึงไม่ลบ event; chord (⌘S) ทำงานแม้กำลังพิมพ์ คีย์เดี่ยวไม่ ส่วนคีย์ที่ไม่ได้กด ⌘ ⌃ หรือ ⌥ (ลูกศร, Tab,
  Return, ⌫) เป็นของช่องที่กำลังพิมพ์ (`command_for` ไม่ตอบ) และ ⌥ + ลูกศรช่องก็เก็บไว้เลื่อน caret. `takes(keys)` บอกหน้าต่างว่าคีย์ไหนเป็นของปฏิทิน (⌘N ของ New Message เป็นของ New Event
  ขณะครึ่งปฏิทินแสดง). `command_for(press, tx)`, `run(host, command, tx)`,
  `offers(host)` (ชื่อตามที่จะทำ: `stepping(kind, ±1)` = "Next Week", "Previous Four Weeks" ซึ่งลูกศรใน header ใช้เป็น
  tooltip ด้วย; เปิดเฉพาะเมื่อจะทำอะไร; คำตอบที่ตอบอยู่ติ๊ก), `shortcuts()` (กลุ่ม "Calendar")
- **ตัวเลือกสี** (`color_picker::ColorPicker`) — ที่เดียวที่ editor ของ event และ Calendar Settings เลือกสี: จุดสี 16 pt ในเป้า
  24 pt (เท่าปุ่มเล็ก) ที่ขึ้นบรรทัดใหม่ตามความกว้าง (`flex_wrap`), วงสีหมึก 2 pt รอบจุดที่เลือกวาดในที่ที่เป้าเว้นไว้ทุกจุด การเลือก
  จึงไม่ขยับจุดไหน, ทุกจุดบอกชื่อทั้ง tooltip และ screen reader (`radio` ใน `radiogroup`) ตามที่ Google Calendar เรียก
  ("Graphite", "Tomato": `colors.get` ให้แต่ id กับ hex ชื่อจึงอยู่ใน `calendar.rs`, id ที่ Google เพิ่มทีหลังเป็น "Color 25"), และนำหน้าได้ด้วยสีของปฏิทิน
  เอง (`lead`, key `…-color-own`: ไม่มี id ใน palette). ทั้งแถวเป็นที่หยุดเดียวของ Tab (จุดที่เลือก) แล้วลูกศรเลือกไปตามจุด:
  เลือกผ่านได้เพราะทั้งสองที่บันทึกเมื่อกด Save เท่านั้น. ไม่มี `on_pick` = จุดจางและกดไม่ได้ (สิทธิ์ไม่ให้แก้สี)
- **Calendar Settings…** (`sidebar::calendar_settings`) — เมนูของแถวปฏิทินใน sidebar (หลังเส้นคั่น ก่อน Hide from List)
  เปิด sheet (rune-kit `Dialog`, key `calendar-settings`, ชื่อ = ชื่อของปฏิทินเอง) ที่แก้ค่าในรายชื่อ
  ของ account — ค่าเดียวกันบนเว็บและทุกเครื่อง: Name (ว่าง = ชื่อของมันเอง; Return บันทึก), Color (`ColorPicker` ด้วยสีของปฏิทินจาก
  palette ของ service; สีของมันเองที่ palette ไม่มีนำหน้า ให้กลับไปเลือกได้หลังเลือกสีอื่น; palette ว่าง = ไม่มีแถวนี้), Notifications (สำหรับ event ที่ใช้ notification ของปฏิทิน: เมนู `Select` ต่อหนึ่งอัน + ปุ่ม × และ Add
  Notification จนครบ 5 — อันใหม่ได้เวลาที่ยังไม่มีอันไหนใช้ `added_minutes`, email ที่ตั้งบนเว็บอยู่ครบ, อันที่ถูกตั้งให้ซ้ำวิธีและเวลากับอีกอันถูกบันทึก
  ครั้งเดียว (`Draft::edited` เหมือน alert ของปฏิทินใน `CalendarEdit::changes`); ไม่มีเมื่อเห็นแค่เวลาว่าง),
  คำอธิบายของปฏิทินท้ายสุด (Google ให้ยาวได้ 8192 ตัวอักษร: เลื่อนไปกับค่าอื่น ปุ่มค้างอยู่ในหน้าต่างเสมอ), แล้ว Remove Calendar… (เฉพาะปฏิทินของคนอื่น), Cancel, Save. กฎทั้งหมดอยู่ใน `CalendarEdit` (domain, test ได้โดยไม่มี UI):
  Save ส่ง `ChangeCalendar` หนึ่งอันต่อค่าที่เปลี่ยนจริง; Cancel, Escape และ × ไม่เปลี่ยนอะไร. สถานะของ sheet เป็น enum เดียว
  (`Stage`: Editing / Choosing(เมนูที่เปิด) / ConfirmingRemoval); Remove Calendar… ถามก่อน ("Remove “…”?", Cancel เป็น
  default) แล้วส่ง `RemoveCalendar`; ปฏิทินหรือ account ที่หายระหว่างเปิด sheet พา sheet ไปด้วย (`follow`); ออกจากครึ่งปฏิทินปิด sheet.
  scene `calendar-settings`, `calendar-settings-remove`
- **Add Calendar** (`sidebar::add_calendar`) — ปุ่ม (`icons::ADD_CALENDAR`, key `add-calendar-button`) ท้าย sidebar ข้างเฟือง
  Settings เปิด sheet (rune-kit `Dialog`, key `add-calendar`) ที่เพิ่มปฏิทินที่คนอื่นแชร์ให้ลงรายชื่อของ account ด้วย ID ที่ service
  รู้จัก (email ของเพื่อนร่วมงาน หรือ ID ในค่าตั้งของปฏิทินบนเว็บ; key `add-calendar-id`, Return เพิ่ม). ปุ่มปิดเมื่อไม่มี account
  ที่ Ore เก็บปฏิทินอยู่ (`calendar_status` เป็น `Some`); เมนู account (`add-calendar-account`) ขึ้นเมื่อมีมากกว่าหนึ่ง.
  ไม่ใช่ local-first โดยตั้งใจ: มีแต่ service ที่รู้ว่ามีปฏิทินนั้นและ account เห็นได้หรือไม่ — Add ส่ง `CalendarHost::add_calendar(account,
  id)` แล้วรอ ("Adding…" + loader, ช่องอ่านอย่างเดียว) จน app เรียก `calendar_added(account, id, result)`: ได้ → ปิด (ปฏิทินอยู่ใน
  รายชื่อแล้วและถูกอ่านต่อทันที), ไม่ได้ → `Callout` "The calendar wasn’t added" พร้อมเหตุผล (`add-calendar-refused`, ช่อง
  invalid) ลองใหม่ได้ และหายเมื่อพิมพ์. Cancel / Escape เลิกรอ ไม่ใช่เลิกขอ: ปฏิทินที่ service เพิ่มให้ภายหลังก็เข้ารายชื่อ; คำตอบที่
  ไม่ใช่ของสิ่งที่รออยู่ (account หรือ ID อื่น, มาหลังปิด) ไม่ทำอะไร. สถานะเป็น enum เดียว (`State::{Closed, Open { account, phase
  }}`, `Phase::{Typing { refused }, Choosing, Adding { remote }}`) กับ `step(&mut AddCalendar, Event) -> Effect`; ID ถูกตัดช่องว่าง
  หัวท้าย ว่าง = เพิ่มไม่ได้; account ที่หายพา sheet ไปด้วย (`follow`). scene `add-calendar`, `add-calendar-refused`
- **Go to Date…** (`go_to`) — กดชื่อหน้าใน toolbar (key `calendar-heading`, role button) g, ⇧⌘T หรือเมนู Calendar เปิดเดือนของ
  rune-kit `DatePicker` ใน `Popover` ใต้ชื่อ เปิดที่วันที่หน้าสร้างรอบ ซึ่งรับคีย์บอร์ด (`focus_when_shown`) ลูกศรจึงเดินจากวันนั้น
  และ Return เลือก; เลือกวัน → ปิดแล้ว `move_page(go_to(day))` ใน view เดิม; Escape หรือกดนอก popover ปิด. `GoToDate` ถือ
  `DatePickerState` ไว้แม้ปิด (picker ได้ยิน blur หลังปิดแล้วต้องหา state เดิมและคงปิด) + `open`; `CalendarHalf::open_go_to_date`
  เปิดโดยไม่ย้ายคีย์บอร์ดให้ scene `calendar-go-to-date`
