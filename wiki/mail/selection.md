---
sources:
  - crates/ore-core/src/selection.rs
  - apps/desktop/src/app/choosing.rs
  - features/reader/src/several.rs
  - features/reader/src/chosen.rs
  - features/reader/src/menu.rs
---

# เลือกเมล (`ore_core::selection`, `message-list`, `reader/several`, `reader/menu`)

แถวที่เลือกเป็น state machine ใน `ore-core` (ไม่รู้จัก UI): `Selection` = `None` | `Closed(id)` (ไม่มีอะไรเลือก แต่จำที่ของ
ข้อความที่เพิ่งปิด) | `One(id)` (เปิดใน reader) | `Several { messages, anchor, focus }`; `step(&mut Selection, Event, &Rows) -> Effect` อ่าน event เทียบกับแถวที่ list แสดง
(`message_list::chosen_rows`) แบบ list ของระบบ

- **Event** — `Choose` (คลิก) · `Toggle` (⌘-คลิก: เพิ่มหรือเอาออก แล้วเป็น anchor) · `ExtendTo` (⇧-คลิก: วาดช่วงจาก anchor
  ใหม่แทนช่วงเดิม แต่คงแถวที่ ⌘ เลือกไว้) · `Step(±1)` (↑/↓; จากหลายแถวไปใต้แถวล่างสุดหรือเหนือแถวบนสุด) · `ExtendBy(±1)`
  (⇧↑/⇧↓ ขยับปลายช่วง) · `All` (⌘A) · `These` (undo เลือกสิ่งที่เอาคืนมา) · `Changed { stood, cause }` (หลังเมลเปลี่ยน: ทิ้งที่ออกจาก
  list; ไม่เหลือเลยก็ดูข้อถัดไป) · `Relisted` (list แสดงชุดใหม่ เช่นค้นหา: หลายแถวเหลือเฉพาะที่แสดง แต่ข้อความที่เปิดคงเปิด; ส่งโดย
  `message_list::keep_to_rows` เฉพาะเมื่อแถวหรือสิ่งที่เลือกเปลี่ยน) ·
  `Close` (Escape: ปิดข้อความที่เปิด หรือปล่อยหลายแถวโดยจำปลายช่วงที่ ⇧ วาดล่าสุด) · `Clear` (เปิด scope อื่น)
- **คีย์ของ Gmail ที่ check แถวโดยไม่เปิด** — `Check` (x: แถวที่ keyboard อยู่เข้าหรือออก, ข้อความที่เปิดเป็นอันแรก; เอาอันสุดท้ายออก →
  `Closed` ที่แถวนั้น) · `Cursor(±1)` (j/k: ขณะ `Several` ขยับ `focus` โดยคงที่ check ไว้ ไม่งั้นเป็น `Step`) · `Pick(ids)` (* ตามด้วย
  a/n/r/u/s/t: check เฉพาะ id ที่ list แสดง ไม่มีเลย → `Closed`); สามอย่างนี้เป็น `Several` ได้แม้มีอันเดียว และ `listed` (Relisted,
  Changed) ก็คง `Several` ที่เหลืออันเดียวไว้ ไม่เปิด (และ mark read) เพราะ list เปลี่ยน; `Selection::cursor` = แถวที่ keyboard อยู่ขณะ
  `Several` ซึ่ง list ขีดขอบ 1 pt (`row.rs`, `CURSOR_OUTLINE`); `message_list::{check, move_on, open, pick}` (`checking.rs`)
- **ที่ที่ปิดไว้** — `Closed(id)` เป็นสถานะของตัวเอง ไม่ใช่ `None` + `Option`: ไม่มีอะไรเลือก (`is_empty`, `open`, `contains`
  ตอบแบบ `None`, reader ไม่แสดง) แต่ ↑/↓ ไปต่อจากที่นั้นเหมือนข้อความยังเปิด (⇧↑/⇧↓ เริ่มช่วงใหม่ที่แถวถัดไป), ⌘-คลิกข้อความที่เปิด
  ก็ปิดแบบเดียวกัน; `Changed` คงที่ไว้ถ้าแถวยังอยู่ ไม่งั้นย้ายไปแถวถัดไป (ยังปิดอยู่ ไม่เปิดให้เอง), `Clear` ลืมมัน
- **ที่ของข้อความที่ list ไม่แสดงแล้ว** — ข้อความที่เปิดคงเปิดแม้แถวของมันหายไป (ค้น `is:unread` แล้วเปิด = อ่าน จึงไม่ตรงคำค้นอีก;
  ย้ายจากเครื่องอื่น) และ ↑/↓/j/k, แถวที่ไปต่อเมื่อเก็บมัน, ด้านที่ข้อความใหม่เข้ามา และการดึงล่วงหน้าข้าง ๆ ไปต่อจากที่ที่แถวของมันควรอยู่:
  `Rows { rows, gap }` ถือ `gap` = จำนวนแถวเหนือที่นั้น. ที่นั้นคำนวณใหม่ทุกครั้งจากวันที่ของข้อความ (`Gathering::gap_for`; ทุก list
  เรียงใหม่สุดก่อน, conversation ใช้ฉบับใหม่สุดที่ scope แสดง) ไม่ได้จำไว้ จึงถูกแม้มีเมลใหม่แทรกหรือเปิด Ore ใหม่; ข้อความที่หายจาก store
  ไม่มีที่
- **Effect** — `None` (ข้อความชุดเดิม แม้ anchor หรือ focus ขยับ) | `Left` | `Opened(id)`; `App::choose_quietly`
  (`app/choosing`) เป็นที่เดียวที่รัน `step`: `Left` → `Reader::leave`, `Opened` → `Reader::open(Arrival::between(…))`;
  `App::choose` ใช้มันแล้ว mark read เมลที่เปิด (เลือกฉบับที่เปิดอยู่ซ้ำก็อ่านอีกครั้ง; ที่เข้ามาหลังเปิดอ่านเมื่อผู้ใช้เห็น ดู
  [Conversation](conversation.md)) — undo ใช้ `choose_quietly` จึงไม่ mark read, ⌘-คลิกข้อความที่สองไม่เปิด
  อะไร (`Left`) จึงไม่ mark read
- **ไปต่อที่ไหน** — `Selection::stood(&rows) -> Stood { listed, next }`: `next` = แถวแรกที่ไม่ได้เลือกใต้แถวที่เลือกตัวล่างสุด ไม่มีก็แถวใกล้สุด
  ด้านบน. `App::stood()` หาไว้ก่อนเมลเปลี่ยน แล้ว `App::follow_change(stood, cause)` ส่ง `Changed`; ถ้า list ยังแสดงที่เหลือของ
  conversation ที่เปิด (ทิ้งข้อความที่เปิดฉบับเดียวจาก ⋮ ของมัน) ก็ไปแถวนั้นแทน (`message_list::row_of`)
- **เปิดต่อให้เองเมื่อไร** — เปิด = อ่าน และเมลที่อ่านแล้วหายจากสิ่งที่รอผู้ใช้ทุกเครื่อง Ore จึงเปิดฉบับถัดไปเฉพาะเมื่อผู้ใช้จบกับฉบับที่เปิดอยู่
  ด้วยมือในหน้าต่าง (`Cause`):
  - `Filed` (เก็บหรือลบฉบับที่เปิด) → เปิด `next` แม้ list ไม่ได้แสดงมันอยู่ก่อน
  - `Marked` (ทำอย่างอื่นกับ conversation ที่เปิด: ธง, label, อ่าน) → เปิด `next` เฉพาะเมื่อมันทำให้แถวออกจาก list (เอาธงออกใน Flagged);
    ฉบับที่ list ไม่ได้แสดงอยู่ก่อนคงเปิด
  - `Elsewhere` (ปุ่มของ notification, snooze ถึงเวลา, filter ที่สั่งจาก Settings, account ที่เอาออก, draft ที่ส่งหรือทิ้งจาก composer,
    ปุ่มของแถวอื่น) → `Closed(next)`: จำที่ไว้ ไม่เปิดอะไร
  - `Several` → `Closed(next)` เสมอ แบบ Gmail ที่กลับไปที่ list เมื่อทำกับแถวที่ check ไว้: ผู้ใช้ไม่ได้เปิดอ่านอะไรอยู่ จึงไม่มีอะไรให้อ่านต่อ
- **ไม่มีอะไรเลือก** — ไม่มีหน้าของข้อความเลย: ไม่มี "No message selected" และไม่มีหน้าสรุปแทน list ได้ทั้งหน้าต่าง
  ([แท็บและ pane](../app/workspace.md)). เลือกแล้วหน้าเลื่อนเข้ามาข้าง list และเลิกเลือก (Escape, ⌘-คลิกข้อความที่เปิด, เปิด scope อื่น,
  ข้อความสุดท้ายออกจาก list) มันก็เลื่อนออก; list คงอยู่ที่เดิม เปลี่ยนแค่ความกว้าง และคง scroll กับ focus ของช่องค้นหา. scene: `browsing`,
  test ใน `shell/view/tests.rs`
- **list** — listbox `multiselectable` แถวเป็น option ที่ `checked`; `virtual_selected_row` ตาม `Selection::focus` (ข้อความที่เปิด
  หรือปลายช่วงที่ ⇧ วาดล่าสุด) จึงเลื่อนมาให้เห็นเสมอ; ⌘A ของหน้าต่างเลือกทุกแถว เว้นแต่ช่องพิมพ์หรือข้อความที่ลากเลือกใช้มันอยู่
- **หลายข้อความ (`reader/several`)** — reader แสดงกองการ์ด (ใหม่สุดบน อีกไม่เกินสองแผ่นข้างใต้), "N messages selected"
  และปุ่มหลักสองแถว (ทางเข้าหรือกลับ + Trash หรือลบถาวร / Read + Flag) ที่ reader แคบสุดก็พอดี; แถบของ pane มีครบรวม Move to…
- **context menu (`reader/menu`)** — คลิกขวา, ⌃-คลิก หรือปุ่ม Menu บนแถว → `MessageListHost::open_menu` → `reader::open_menu`:
  ทำกับทุกข้อความที่เลือกถ้าแถวนั้นถูกเลือกอยู่ ไม่งั้นทำกับแถวนั้นแถวเดียว (`Selection::menu_targets`) โดยไม่เปลี่ยนสิ่งที่เลือก
  — ข้อความที่เปิดยังเปิด เมลที่ยังไม่อ่านก็ยังไม่อ่าน; แถวที่เมนูทำกับมันมีกรอบ (`Reader::menu_messages`); รายการเหมือนแถบของ reader
  (filing, Move to ▸ เป็น submenu, Read, Flag) พร้อมคีย์ของมัน, Move to Tab ▸ เมื่อทุกข้อความอยู่ใน Inbox (ดู [แท็บของ Inbox](inbox-tabs.md)); เมนูวางที่จุดที่กด ไม่มี trigger ของตัวเอง ปิดแล้ว focus
  กลับไปที่เดิม ไม่ตกไปที่ช่องค้นหา
