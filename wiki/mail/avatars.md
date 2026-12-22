---
sources:
  - crates/ore-core/src/avatar.rs
  - crates/ore-store/src/logos.rs
  - apps/desktop/src/app/avatars.rs
---

# Avatars (`ore_core::avatar`, `store/logos.rs`, `app/avatars`)

face ของผู้ส่ง (แถวใน list, header ของแต่ละข้อความใน conversation, การ์ดบนสุดของกองที่เลือกหลายฉบับ) เป็น initials เว้นแต่
domain ที่เขาเขียนมามี logo ที่ Ore แสดงได้

- **domain ของ logo** — `avatar::logo_domain`: สองป้ายท้ายของ host หรือสามป้ายใต้ second level ของประเทศ (`co.th`, `ac.uk`)
  โดยไม่ใช้ public suffix list: `notifications@mail.github.com` → `github.com`; ไม่มีสำหรับ mailbox provider ที่ใครก็มี
  address ได้ (gmail.com, icloud.com, outlook.com …, relay ที่ซ่อน address จริง) และสิ่งที่ไม่ใช่ domain ธรรมดา;
  `MailStore::logo_domain` ตัด domain ของ account และ alias ของผู้ใช้เองออกด้วย — logo ขององค์กรตัวเองไม่ได้บอกว่าใครเขียน
- **`Logos`** — state machine ต่อ domain: `Recalling` (อ่านสิ่งที่ run ก่อนรู้จาก disk) → `Fetching { stale }` (ถามเว็บ,
  แสดง logo เก่าระหว่างนั้น) → `Known(bytes)` | `Lacking` | `Unreached { at }`; `step(&mut Logos, Event, now) -> Vec<Effect>`:
  `Wanted` / `Recalled { kept }` / `Fetched { answer }` / `Forget` → `Recall` / `Fetch` / `Keep { kept }` / `Clear`
  - ถามเว็บเมื่อ disk ไม่มีอะไร, เมื่อ logo ที่เก็บอายุครบ `LOGO_MAX_AGE` (30 วัน เผื่อบริษัทเปลี่ยน logo), domain ที่ไม่มี
    logo ครบ `LACKING_MAX_AGE` (7 วัน), ถามไม่ถึงครบ `UNREACHED_RETRY` (10 นาที, เมื่อ face ยังแสดงอยู่)
  - `Lacking` ขณะมี logo เก่า → เก็บ logo เก่าต่ออีกรอบ (คำตอบแย่ครั้งเดียวไม่ทำให้เสีย logo ที่เคยใช้ได้); `Unreached`
    ไม่เก็บอะไร (ไม่ได้รู้อะไรเพิ่ม: run ถัดไปถามใหม่)
- **บน disk** — ตาราง `logo` (V11) ในไฟล์เมล: domain → รูปตามที่เว็บให้ (NULL = ไม่มีที่ใช้ได้) + `checked`; ไม่ใช่เมลจึงไม่ผ่าน
  `Changes`: `Disk::recall_logo` / `keep_logo` / `clear_logos` เป็น job ใน queue เดียวกับงานอื่นของ disk thread (ล้างแล้วถาม
  คืนจึงไม่เจอของเก่า, ลบ account แล้ว quit ทันทีก็ยังล้าง); อ่านไม่ได้ = ถามเว็บ, เขียนไม่ได้ = run ถัดไปถามใหม่ — ไม่บอกผู้ใช้
- **ที่มา (`app/avatars/sources.rs`)** — `LogoSource::logo(domain) -> Answer` (block จึงเรียกบน worker); `Outside` เลือก:
  - `WebLogos`: favicon service ของ Google (`https://www.google.com/s2/favicons?domain=…&sz=128`) ผ่าน `ore_net::Fetch` — ฟรี
    ไม่ต้องมี key และรู้แค่ domain ไม่เคยรู้ address ของใคร; ถามไม่ถึง, 429, 5xx → `Unreached`; status อื่น, ใหญ่เกิน, ไม่ใช่
    HTTPS → `Lacking`
  - `DemoLogos` (เมลใน memory: `--demo`, scene, test): mark SVG ของบริษัทใน demo, domain อื่น `Lacking` — ไม่ออกเน็ต
- **`Avatars` (`app/avatars.rs`)** — ทุก `poll` `App::refresh_faces` รวม email ของ face ที่อยู่บนจอ (`message_list::faces`:
  ผู้ส่งของแถวในช่วงที่มองเห็น; `reader::faces`: ทั้ง conversation หรือการ์ดบนสุดของกอง) → `logo_domain` → `Wanted`:
  domain ที่ไม่เคยแสดง face ไม่เคยถูกถาม
  - fetch บน `Workers` (4 พร้อมกัน): worker decode ด้วย `ImageCache` ที่ใช้ร่วมกับหน้าต่าง (ไม่เกิน 1024 px ต่อด้าน, frame แรก)
    แล้วรอขนาดจริง: เล็กกว่า `LEGIBLE_PIXELS` (32 px — favicon 16 px เลอะที่ขนาด face) หรือ decode ไม่ได้ → `Lacking`; image
    ที่ decode แล้วถือไว้จน UI โหลด bytes เดียวกัน (cache ตาม content) จึง decode ครั้งเดียว
  - worker เริ่มไม่ได้ → `Unreached` ทันที (ลองใหม่ตามเวลา) แทนการค้าง `Fetching`; `is_settled` รอ logo ที่กำลังอ่านหรือถาม
- **face (`ore_ui::face::Face`)** — logo ที่ decode เสร็จ: บนวงกลม `Scheme::logo_ground` (ขาวทั้งสอง theme เพราะ logo
  ส่วนใหญ่ทำมาบนพื้นขาว) ขอบ 1 pt `border_muted`, เว้นขอบใน 18 % ของขนาด face, `SurfaceFit::Fit`; ไม่งั้น initials บน gradient ของ `Tint` ของคนนั้น; ซ่อนจาก
  assistive technology ทั้งคู่ (ชื่ออยู่ข้าง ๆ); feature ขอ `logo(email)` จาก host (`MessageListHost` / `OverviewHost` / `ReaderHost`) จึงไม่รู้จัก
  เว็บหรือ disk
- **ปิด** — General › Reading › Show sender logos (`Choices::sender_logos`, default เปิด, `reading.sender-logos`): ปิด →
  `Forget` (ลืมทั้งใน memory และบน disk) ไม่มี domain ไหนถูกถามอีก face เป็น initials ทันที; เปิดอีกครั้ง → ถามใหม่ตั้งแต่ต้น
- **ลบ account** — `Forget` เช่นกัน: domain ที่ account นั้นได้ยินไม่ควรอยู่เกินมัน และ logo ไม่ได้เก็บตาม account จึงไปทั้งหมด
  (ที่ยังแสดงอยู่ถูกถามใหม่)
