---
sources:
  - crates/ore-core/src/search.rs
  - crates/ore-core/src/store/search.rs
  - features/message-list/src/search.rs
  - features/message-list/src/excerpts.rs
  - features/message-list/src/row.rs
---

# ค้นหา (`message-list`)

เกี่ยวข้อง: [ค้นบน server](../sync/server-search.md), [เมลบน disk](../storage/database.md)

ช่องค้นหาอยู่บนสุดของ list (⌘F เข้า, Return ไปที่ผลลัพธ์โดยเปิดอันแรกถ้ายังไม่ได้เปิดอันไหน แล้ว ↑/↓ เลื่อนต่อ,
Escape ล้างช่อง ถ้าว่างแล้วก็ออกจากช่อง) รับ operator แบบ Gmail (`SearchQuery::parse`) และค้นขณะพิมพ์

- **คำธรรมดา** — หาในหัวเรื่อง คน (From/To/Cc/Bcc) body และชื่อไฟล์แนบ (`Field::Any`) เพราะคนจำเมลได้จากไฟล์ที่มากับมันพอ ๆ กับคำในเมล
  และ Gmail หาแบบนี้ (ค้นในชื่อไฟล์มาก่อน แล้วเพิ่มเนื้อหาของไฟล์ในปี [2012](https://9to5google.com/2012/10/02/gmail-users-can-now-search-inside-attachments/));
  Ore ไม่อ่านข้างในไฟล์ จึงมี hit ของ Gmail ที่แถวบอกไม่ได้ว่าเจอตรงไหน. คำเริ่มที่ต้นคำของชื่อ (`4021` เจอ `IMG_4021.jpg` ไม่เจอ `IMG4021.jpg`)
  ส่วน `filename:` หาตรงไหนของชื่อก็ได้. รูปที่แสดงในหน้าไม่ใช่ไฟล์ให้ค้น (`Message::files`)
- **`from:me`** (`MailStore::read_search`) — `me` หลัง `from:`/`to:`/`cc:`/`bcc:` คือทุก address ของคนในทุก account แบบ Gmail: แทนด้วย address จริงก่อนค้น
  การค้นในเครื่อง, บน server ทุกเจ้า และคำที่แถวทำตัวหนาจึงเห็นคำค้นเดียวกัน. ในเครื่องหมายคำพูดเป็นคำธรรมดา
- **ขนาด** — `larger:`/`smaller:` ตัดสินจาก `Message::size`; เมลที่ไม่รู้ขนาด (draft, ที่เพิ่งส่ง, ที่ server ไม่บอก) ใหญ่**อย่างน้อย**เท่าไฟล์ของมันรวมกัน
  จึงผ่าน `larger:` เมื่อไฟล์อย่างเดียวก็ใหญ่กว่า แต่ไม่ผ่าน `smaller:` (`Matcher::weighs_enough`)
- **สิ่งที่ store รู้เกินตัวเมล** — `category:` (`Categories`: set ของหมวด; `-` = หมวดที่เหลือ, `OR` ระหว่างหมวด = รวม, วางข้างกัน =
  ต้องอยู่ทั้งคู่ ซึ่งไม่มี), `is:important`, `is:muted` ตัดสินด้วย `MailStore::stands(query, message)` (`category_of` — ผู้ส่งที่จัดเองชนะ,
  `importance`, `is_muted`) ข้าง `Matcher` ที่เห็นแค่ตัวเมล; ทั้งการค้นและ filter ของ account ใช้สองตัวนี้ด้วยกัน; `in:snoozed` =
  `Location::Snoozed`, `in:important` = role Important; `-in:`/`-label:` กันเมลที่อยู่ที่นั่นออก (`SearchQuery::outside`) และไม่ถูกถาม server: hit ของมันตัดสินที่นี่; ชื่อหมวดที่ Ore ไม่มี (`category:purchases`) เป็นคำธรรมดา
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
  เรียงใหม่สุดก่อน (รวม hit ของ server: ดู ค้นบน server) และอ่านทุกเมลที่มันหา (`looked_in`) จึงแบ่งให้ทุก core อ่านคนละส่วน (`those_that`; [ความเร็ว](../tooling/speed.md)); หัว list เป็น "Search" และนับ "N results"
- **พิมพ์ต่อ (`search::Trail`)** — คำค้นที่พิมพ์ต่อจากอันก่อนมักหาได้แค่บางส่วนของที่อันก่อนเจอ จึงหาแค่ในนั้น ไม่อ่านเมลทั้งหมดใหม่; ลบตัวอักษรกลับก็หาในสิ่งที่คำค้นก่อนหน้านั้นเจอ. `SearchQuery::narrows` ตัดสินจากคำค้นสองอันเท่านั้นและตอบว่าได้
  ก็ต่อเมื่อแน่: ทุกคำของอันก่อนยังถูกหาอยู่ในที่เดิม (คำเดิมหรือยาวขึ้น) และตัวกรองเดิมยังอยู่. ที่ไม่ได้: ตัวอักษรเดียว (`b` คือคำว่า b ไม่ใช่ต้นของ `bu`), คำที่ตัดออก (`-pla` → `-plan` ตัดน้อยลง),
  ในเครื่องหมายคำพูด (คำต้องครบ), `OR` ที่เพิ่ม, `in:` ที่เปลี่ยน, `older_than:` (เมลแก่ขึ้นระหว่างพิมพ์). และเมลต้องไม่เปลี่ยนตั้งแต่นั้น กับยังไม่มี hit ของ server
- **ค้นที่ไหน** — All Mail เป็นค่าเริ่ม; เปิด scope อื่นอยู่ก็เลือก "Search in" (SegmentedControl) เป็น scope นั้นได้; `in:` ใน
  คำค้นชนะเสมอ; เลือก scope ใน sidebar คือไปที่ scope นั้น จึงจบการค้นหา; ไม่เจอ → "No Results" (ค้นแค่ scope ก็บอกให้ลอง All Mail;
  ระหว่างที่ server ยังค้นอยู่เป็น "Searching…" แทน)
- **excerpt** — แถวที่อยู่บนจอ (`message_list::scrolled`) ขอ excerpt รอบคำแรกที่เจอ (`ore_core::search::excerpt`: ย้อนไม่เกิน 24
  grapheme ไปต้นคำ, ยาวไม่เกิน 200, ขึ้นต้น "…" เมื่อเริ่มกลางข้อความ) แทน preview; `Excerpts` จำต่อชุดคำ ขอแต่ละเมลครั้งเดียว
  (body ที่ไม่มีคำนั้น หาอีกครั้งเมื่อ text ของเมลเปลี่ยน: ตอนถามครั้งแรก body อาจยังไม่มา) และทิ้งคำตอบของชุดคำเก่า; คำที่เจอเป็นตัวหนา (`widgets::marked_text`) ทั้งผู้ส่ง หัวเรื่อง และบรรทัดสุดท้าย ด้วย `Needle` ตัวเดียวกับที่ใช้หา
  (`SearchQuery::shown_words`) สิ่งที่หนาจึงคือสิ่งที่เจอ
- **ไฟล์ที่เจอ** (`row/found.rs`) — คำที่แถวไม่แสดงที่อื่นแต่อยู่ในชื่อไฟล์: บรรทัดสุดท้ายเป็นคลิปกับชื่อไฟล์นั้นแทน preview (แทนคลิปท้ายบรรทัดแรก)
  ไม่อย่างนั้นแถวไม่บอกว่ามันอยู่ในผลลัพธ์เพราะอะไร. รอ excerpt มาก่อนจึงตัดสิน (`Round`) เพราะ body อาจมีคำนั้น; แถว compact ให้ชื่อไฟล์ได้
  ถึงครึ่งหนึ่งของที่ของหัวเรื่อง
