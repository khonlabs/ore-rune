---
sources:
  - crates/ore-core/src/glance.rs
  - features/overview/src
---

# Overview (`ore_core::glance`, `features/overview`)

pane `Page` ตอนยังไม่เลือกเมล: แทนหน้าว่าง มันสรุป scope ที่เปิดอยู่และชี้เข้าไปใน list — ไม่ซ่อนและไม่เรียงเมลใหม่ list ข้าง ๆ
ยังแสดงทุกข้อความ

- **`Glance` (ore-core, ล้วน)** — `Glance::of(store, scope, days)` นับจากสิ่งที่ `messages_in(scope)` แสดง: `total`, `unread`,
  `flagged`, `with_files`, `by_day` (เมลต่อวันของ `DAYS` = 7 วัน: `days` คือเที่ยงคืนที่เริ่มแต่ละวัน ผู้เรียกให้มาเพราะ core ไม่อ่าน
  นาฬิกาหรือ zone), `writers` (`Writer { newest, unread }`: ผู้ส่งของเมล unread คนละหนึ่ง รู้จักด้วยฉบับใหม่สุด เทียบ address ด้วย
  `same_email`), `waiting` / `kept` / `carrying` (id ของ unread / flagged / มีไฟล์ ใหม่สุดก่อนตาม list); `today()`, `this_week()`,
  `is_caught_up()`; test ใน `glance/tests.rs`
- **`Overview` (state ของ feature)** — `Selector<Glance>` ที่ key ด้วย `(scope, revision(), days)`: นับครั้งเดียวต่อการเปลี่ยนของ
  store, scope หรือวัน ไม่ว่าหน้าจะถามกี่ส่วน (`overview::glance(host)`)
- **หน้า (`overview::view`)** — คอลัมน์กว้างไม่เกิน `MEASURE` (832 pt) กลาง pane เลื่อนได้: วันที่ (eyebrow) + "Good morning, {ชื่อแรก
  ของ account แรก}"; **hero** (`overview-hero`: ตัวเลข unread ขนาด hero สี `signal` + "from N people" หรือ "All caught up",
  กราฟแท่ง 7 วัน `overview-week` (role `img` อ่านออกเป็นประโยคเดียว; วันนี้เป็นสี `signal`, วันที่ไม่มีเมลเป็นจุด), แล้วตัวนับ Today ·
  Flagged · With files · Messages); **Waiting on you** (`overview-people`: การ์ดต่อคน `overview-person-{id}` บนสี `tint_of` ของคนนั้น (สีเรียบระดับเดียว 14 % ทับ `layer_01`),
  face `LARGE` มีวงแหวน, จำนวนเมื่อมากกว่าหนึ่ง, เรื่องของฉบับใหม่สุด — แถบเลื่อนแนวนอน ไม่เกิน 12 คน); **Flagged**
  (`overview-kept-{id}`) ข้าง **Recent files** (`overview-file-{id}`: tile นามสกุลไฟล์บนสี `tint_of(extension)`) อย่างละไม่เกิน 4 —
  สอง list ข้างกันเมื่อกว้างพอ (`LIST_LEAST` 288 ต่ออัน) ไม่งั้นซ้อนกัน; ส่วนไหนไม่มีของก็ไม่แสดง
- **กด** — การ์ดหรือแถวไหนก็ `OverviewHost::open(id)` = `App::choose(Event::Choose(id))` เหมือนกดแถวใน list (mark read, reader
  ขึ้นแทน overview); `overview::faces(host)` บอก address ของ face ที่แสดง ให้ `app/avatars` เตรียม logo (ตอนไม่มีเมลเปิดแทนของ
  reader)
- test ใน `features/overview/src/tests.rs` (headless: ตัวเลขตรงกับ sidebar, caught up, ตัวนับ, กราฟที่อ่านออก, กดแล้วเปิด, layout
  ที่ 360–1400 pt) และ `shell/view/tests.rs` (overview ใน pane, list ไม่ขยับเมื่อสลับกับ reader)
