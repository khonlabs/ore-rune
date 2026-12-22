---
sources:
  - crates/ore-core/src/search.rs
  - crates/ore-core/src/store/search.rs
  - features/message-list/src/search.rs
  - features/message-list/src/excerpts.rs
---

# ค้นหา (`message-list`)

เกี่ยวข้อง: [ค้นบน server](../sync/server-search.md), [เมลบน disk](../storage/database.md)

ช่องค้นหาอยู่บนสุดของ list (⌘F เข้า, Return ไปที่ผลลัพธ์โดยเปิดอันแรกถ้ายังไม่ได้เปิดอันไหน แล้ว ↑/↓ เลื่อนต่อ,
Escape ล้างช่อง ถ้าว่างแล้วก็ออกจากช่อง) รับ operator แบบ Gmail (`SearchQuery::parse`) และค้นขณะพิมพ์

- **สิ่งที่ store รู้เกินตัวเมล** — `category:` (`Categories`: set ของหมวด; `-` = หมวดที่เหลือ, `OR` ระหว่างหมวด = รวม, วางข้างกัน =
  ต้องอยู่ทั้งคู่ ซึ่งไม่มี), `is:important`, `is:muted` ตัดสินด้วย `MailStore::stands(query, message)` (`category_of` — ผู้ส่งที่จัดเองชนะ,
  `importance`, `is_muted`) ข้าง `Matcher` ที่เห็นแค่ตัวเมล; ทั้งการค้นและ filter ของ account ใช้สองตัวนี้ด้วยกัน; `in:snoozed` =
  `Location::Snoozed`, `in:important` = role Important; ชื่อหมวดที่ Ore ไม่มี (`category:purchases`) เป็นคำธรรมดา
- **`list:`** — `Field::List` หาใน `Message::list_id` (header `List-Id`: ชื่อ list + id); พิมพ์เป็น address ได้
  (`search::list_id`: `@` → `.` แบบที่ header เขียน); เมลที่เก็บก่อนมี column นี้ไม่รู้ list จนกว่า server จะ list มันอีกครั้ง
- **state machine** — `search::Search`: `Off` | `Finding { query, asked, shown }` | `Found(Found)`;
  event `Typed` / `Found` / `Changed`, effect `Find(BodySearch)` ที่ host ส่งให้ disk (`find_in_bodies`)
  - ระหว่างรอ list แสดงผลเดิม (หรือ scope) ต่อจนคำตอบของคำค้นล่าสุดมา: ไม่กระพริบเป็นว่างระหว่างพิมพ์
  - รับคำตอบเฉพาะ `answered == asked` (needles + `text_revision`) — คำตอบของคำค้นเก่าหรือ text เก่าทิ้งไป
  - คำค้นที่ไม่มีคำให้หาใน body (เช่น `is:unread`) เป็น `Found` ทันทีโดยไม่ถาม disk
- **text ของเมลเปลี่ยน** — `MailStore::text_revision()` ขยับเมื่อสิ่งที่ search อ่านเปลี่ยน (เมลใหม่, preview, body,
  `replace`) แต่ไม่ขยับกับ read/flag/การ file; `App::poll` เรียก `message_list::refresh` → หาใหม่เฉพาะเมื่อจำเป็น
- **disk** — `find_in_bodies` / `cut_excerpts` ส่ง `take_changes()` ไป save ก่อนเสมอ (disk ทำตามลำดับ จึงเห็นการเปลี่ยนล่าสุด);
  `Job::Find { nth }` ถูกข้ามถ้ามี find ใหม่กว่าถูกขอแล้วก่อนถึงคิว (`AtomicU64` ร่วมกับ thread) — พิมพ์เร็วไม่ทำให้คิวยาว
- **แถว** — `rows` เป็น `Selector` ที่ key ด้วย `Listing` (`Scope(scope, tab)` | `Search { query, found_at, area, servers }`) + `revision()`
  (`servers` = เลขการค้นบน server, จำนวน hit, frontier); ผลค้นหา = `MailStore::search(query, area, now, tz, hits, servers)`
  เรียงใหม่สุดก่อน (รวม hit ของ server: ดู ค้นบน server); หัว list เป็น "Search" และนับ "N results"
- **ค้นที่ไหน** — All Mail เป็นค่าเริ่ม; เปิด scope อื่นอยู่ก็เลือก "Search in" (SegmentedControl) เป็น scope นั้นได้; `in:` ใน
  คำค้นชนะเสมอ; เลือก scope ใน sidebar คือไปที่ scope นั้น จึงจบการค้นหา; ไม่เจอ → "No Results" (ค้นแค่ scope ก็บอกให้ลอง All Mail;
  ระหว่างที่ server ยังค้นอยู่เป็น "Searching…" แทน)
- **excerpt** — แถวที่อยู่บนจอ (`on_visible_rows`) ขอ excerpt รอบคำแรกที่เจอ (`ore_core::search::excerpt`: ย้อนไม่เกิน 24
  grapheme ไปต้นคำ, ยาวไม่เกิน 200, ขึ้นต้น "…" เมื่อเริ่มกลางข้อความ) แทน preview; `Excerpts` จำต่อชุดคำ ขอแต่ละเมลครั้งเดียว
  และทิ้งคำตอบของชุดคำเก่า; คำที่เจอเป็นตัวหนา (`widgets::marked_text`) ทั้งผู้ส่ง หัวเรื่อง และบรรทัด body
