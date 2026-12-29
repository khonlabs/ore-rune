---
sources:
  - apps/desktop/src/shell/menus.rs
---

# Menu bar (`shell/menus`)

เกี่ยวข้อง: [คีย์ลัด](shortcuts.md)

- **รายการมาจากตารางคีย์** — แต่ละเจ้าของบอกสิ่งที่ตัวเองทำได้ตอนนี้เป็น `Offer<C> { command, title, keys, enabled }`:
  `reader::offers(host)` (สี่กลุ่ม: ตอบ, ย้าย, mark, เปิด/ยุบ; สั่งด้วย `reader::act`), `composer::offers(host)` (Send, Attach,
  Discard, ไปที่ field; `composer::run`), หน้าต่าง `keys::offer(s, action)` (Settings…, Check for Updates… / Restart to
  Update (`Action::Updates` ไม่มีคีย์), sidebar, New Message, Search,
  Choose All, Bigger/Smaller Text เมื่อยังมีขั้นให้ไป, Actual Size เมื่อไม่ได้อยู่ที่ 100 %)
  — ชื่อตามสิ่งที่จะทำ (Unflag เมื่อทุกข้อความติดธงแล้ว, Not Junk ใน Junk, Delete Forever… ใน Trash, Show/Hide Sidebar) และเปิด
  เฉพาะเมื่อจะทำอะไรจริง (Mark as Read เมื่อมีข้อความที่ยังไม่อ่าน, Move to… เมื่อมีที่ให้ย้าย). Send เป็นข้อยกเว้น: เปิดเมื่อมี composer อยู่ข้างหน้า แล้ว[บอกว่าทำไมยังส่งไม่ได้](../writing/leaving.md)
- **`menus::bar(s) -> Vec<Menu>`** — function ละเมนู หยิบรายการจาก `Offered` (สิ่งที่ทำได้ตอนนี้ แยกตามเจ้าของ) จัดเป็นเมนูตามลำดับของ Mac และตามครึ่งที่แสดง (แบบ `WindowCommands` ของ Swift) คีย์ที่
  มีความหมายต่างกันในสองครึ่ง (⌘+, ⌘R, ⌘N) จึงมีรายการเดียวให้สั่ง: เมนู Ore (ต่อจาก About: Check for Updates… หรือ
  Restart to Update เมื่อมีตัวใหม่ที่ดาวน์โหลดแล้ว เฉพาะ copy ที่อัปเดตตัวเอง, ─, Settings…), File (ครึ่งปฏิทิน:
  New Event ⌘N, New Message ไม่มีคีย์ — `keys::offer` เหลือเฉพาะคีย์ที่ปฏิทินไม่ได้ใช้ (`calendar::keys::left_of`) — ─, Save Event;
  แล้ว Attach / Discard ของ composer), Edit (ต่อจาก
  "selectAll:"), View (Show Mail, Show Calendar, เส้นคั่น, [ครึ่งปฏิทิน: Day…Schedule, เส้นคั่น], sidebar, ผู้ช่วย (เฉพาะครึ่งเมล), เส้นคั่น,
  Bigger/Smaller Text/Actual Size หรือ Zoom In/Zoom Out/Actual Size ของชั่วโมง, เส้นคั่น, Next Tab, Previous Tab), แล้วครึ่งเมล: Mailbox (Get All New Mail) +
  Message (Send และของ reader); ครึ่งปฏิทิน: Calendar (Go to Today, Go to Date…, ─, Previous/Next ตาม view เช่น "Next Week",
  ─, Refresh Calendars) + Event (Open Event, Edit Event, Duplicate Event, Join, Email Guests…, คำตอบ, ย้าย 15 นาที / หนึ่งวัน, Delete) + Message ที่มีแค่ Send เพราะ composer ลอยอยู่เหนือทั้งสองครึ่ง (Swift เป็น
  หน้าต่างของมันเอง); File มี New Tab และ Close Tab (จางเมื่อ[ไม่มีอะไรเหลือให้ปิด](workspace.md); Close Window เมื่อหน้าต่างไม่มีแท็บ);
  Window เป็นของระบบ; รายการ `Does { Window | Reader | Calendar | Composer }` สั่งผ่าน `menus::run`;
  ระหว่าง `keys::asking` เปิดเฉพาะของ sidebar เหมือนคีย์
- **`MenuBar`** — `App::poll` ให้ `menus::follow` คำนวณ bar ทุกครั้งที่มี handle (รายการอ่านแทบทุก state ของ app จึงไม่มี revision ไหนบอกว่าไม่ต้อง)
  แล้ว `set_menu` เฉพาะเมื่อเปลี่ยน. บน Mac มันจึงเป็นงานก้อนใหญ่สุดของ poll และการวัดบน Linux ไม่เห็นมันใน frame: บรรทัด "the menu bar"
  ใน[ชุดวัดความเร็ว](../tooling/speed.md)วัดแยก; รายการใหม่ที่ไล่ดูเมลที่เลือกจ่ายราคานี้ทุก frame. ไม่มี handle = ไม่คำนวณเลย; `Unsupported` (Linux) เลิกถือ handle,
  `NotRunning` ลองใหม่ครั้งหน้า; ไม่ attach บน Windows ที่จะกลายเป็นแถบเมนูใต้ title bar
- **คีย์ของรายการ** — `Keys::menu_key()` คือ chord แรก (ไม่ใช่คีย์เดี่ยว ที่ปิดได้) แปลงด้วย `Chord` → `rune::Shortcut`;
  `MenuItem::keys_first`: หน้าต่างเห็นคีย์ก่อน (field ที่พิมพ์, composer, `shell::on_key`) รายการทำงานเมื่อไม่มีใครรับ หรือเมื่อถูกเลือก
- **ทดสอบ** — headless Rune ตรวจและ dispatch เมนูทุก platform: id ของรายการคือ `Debug` ของ `Does` จึงไม่ซ้ำ และ script สั่งได้
  (`{"t":0.5,"menu":"Reader(Run(ToggleFlag))"}`); test ตรวจ layout, enabled, ชื่อตาม state, การเลือก และว่าคีย์ในเมนูคือคีย์ที่
  Settings แสดงและไม่ซ้ำกัน
