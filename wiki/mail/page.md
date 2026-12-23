---
sources:
  - crates/ore-page/src
  - apps/desktop/src/app/bodies.rs
  - features/reader/src/body.rs
  - crates/ore-net/src
---

# หน้าเมลที่วาด (`ore-page`, `app/bodies`)

เกี่ยวข้อง: [Document](document.md)

- **หน้าเมล (`crates/ore-page`, ใช้โดย `reader/body.rs` และ `composer/enclosed.rs`)** — `lib.rs` วาด `Document` เป็น selection เดียวทั้งหน้า (copy เป็น plain text
  ย่อหน้าห่างกัน, list copy พร้อม marker; ข้อความทุกชิ้นเลือกได้ผ่าน `ore_ui::widgets::selectable` ด้วย Kit ของหน้าที่มันวาดอยู่ —
  แถบคลุมจึงเห็นบนหน้าขาวของเมลดีไซน์แม้หน้าต่างมืด): `boxes.rs` (กล่องและแถว), `tables.rs` (grid; `Columns`
  บอกว่า column ได้ความกว้างจากไหน), `text.rs`, `lists.rs`, `pictures.rs`. สิ่งที่หน้ากำหนดวาดตามนั้น (สี ขนาดตัวอักษร ความหนา ระยะ ความกว้าง —
  heading ได้ขนาดและระยะบรรทัดของ heading แต่ความหนาตามคำของมัน: heading และ `th` หนาตามค่า default ของ browser ใน cascade
  ซึ่งหน้าเปลี่ยนได้)
  — ขนาดตัวอักษรของหน้าโตตาม `TextScale` ด้วย; สิ่งที่หน้าไม่กำหนดเป็นรูปของ Ore. หน้าวาดตามที่หน้าต่างอ่าน (`body::shown` =
  `Document::in_window` ของ appearance ปัจจุบัน — เปลี่ยน appearance ก็เปลี่ยนทันที ไม่อ่านใหม่) บนหน้าของ scheme ที่มันออกแบบไว้
  (`Scheme::pages`: หน้าสว่างหรือหน้ามืด); หน้าที่ไม่มีสีใช้ Kit ของ theme. ลิงก์ (`links::press`) และ Copy ใช้ที่หน้าต่างนั้นอ่าน
  ส่วน transcript ใช้ที่หน้าต่างสว่างอ่าน (คำเดียวกัน). ระยะและตัวอักษรจาก `ore_ui::prose` ที่ขนาดซึ่งผู้ใช้อ่าน
  (`ReaderHost::text_scale` — preview ที่แสดงแทน body ก็ใหญ่ตาม, ความกว้างของ marker โตตามตัวอักษร); `Case` วาดด้วย
  `El::text_case_ranges` และ `Tracking` ด้วย `SpanStyle::letter_spacing` (px โตตาม `TextScale`, em ตามขนาดที่ run วาด) — สิ่งที่ copy
  อ่านออกเสียง และค้นเจอยังเป็นคำที่หน้าเขียน; ช่วง `unbroken` → `El::no_wrap_ranges` (ไม่แก้ข้อความ ไม่แทนช่องว่างด้วย nbsp);
  ลิงก์สี ink ขีดเส้นใต้จาง ๆ
  (ไม่ใช้ signal); ลิงก์ที่เสี่ยงขึ้น dialog บอกเหตุผล และแสดง address โดยเน้น host แบบ address bar ก่อนเปิด
  (`links.rs`; Cancel เป็นปุ่ม default ที่ Return/Space/Escape ไปถึง, เปิดลิงก์ได้ต้องกด Open Link เท่านั้น); รูปจากเว็บซ่อนไว้จนผู้ใช้กด
  Load Images ทีละข้อความ (ระหว่างนั้นแสดง alt text ในกรอบ ตรงกลาง: ไม่เกินกรอบเหมือน browser ที่เก็บคำของรูปไว้ในกล่องของมัน —
  คำที่กว้างกว่าบรรทัดหรือบรรทัดที่เกินความสูงที่หน้าให้รูปลงท้ายด้วย "…" และ hover เห็นคำทั้งหมด (`help_when_truncated`); ช่องใน
  กรอบครึ่ง step ให้คำได้ที่มากที่สุดในช่องขนาด icon) เว้นแต่เลือกใน Settings ให้โหลดเอง — `RemoteContent::loads_unasked(in_junk)`:
  เมลใน Junk (`MailStore::is_junk`) ไม่โหลดเองเด็ดขาด; `reader::loads_remote_images` เป็นที่เดียวที่ตัดสิน ทั้ง reader และ app ใช้
  - ความกว้าง (`boxes.rs::Sizing`: `Fill` | `Share` | `Content`): กล่องไม่กว้างเกินที่ที่มันอยู่ — ความกว้างเป็น point ของหน้าเป็นความกว้างสูงสุด ไม่ใช่ความกว้างตายตัว;
    `min-width` ของกล่องที่เต็มคอลัมน์แค่ยกความกว้างสูงสุดเมื่อกว้างกว่า (min ชนะ max แบบ CSS) จึงไม่ดันกล่องเลยขอบตอนหน้าต่างแคบ
    (การ์ด `min-width:320px` ของ Google ในเนื้อเมลกว้าง 217 pt); กล่องที่กว้างตามเนื้อหาหรือเป็นสัดส่วนยังใช้ `min-width` เป็นพื้น
    เพราะ Rune ตั้งพื้นที่ "ไม่เกินที่" ไม่ได้
  - ที่ที่หน้าออกแบบ (`Setting::room`): ความกว้างเป็น point ที่หน้าตั้งรอบ block (กล่อง `max-width:600px`, ตาราง `width=600`)
    ไหลลงลูก หักด้วย padding และเส้นขอบ (`boxes::room_inside`) และระยะที่ quote กับ list เยื้อง — `None` ที่ไม่มีอะไรบอก
  - ตาราง (`tables.rs`): ความกว้างที่หน้าตั้งวาดตามนั้น ความกว้างที่หน้าไม่ตั้งเป็นของเนื้อหา แบบ browser — reader ไม่เดาและ
    ไม่วัดเนื้อหาเอง ปล่อยให้ layout engine ซึ่งเป็นคนวางเนื้อหาทำ (เดิมเดาจาก column ที่ตั้ง: ตารางไม่มี width ที่มี gutter 8 pt
    สองข้างกลายเป็นสามส่วนเท่ากัน การ์ดจึงเหลือหนึ่งในสามของ reader และข้อความในนั้นล้นออก)
    - ตัวตาราง ใช้ `Sizing` เดียวกับกล่อง: `width` เป็น point → เต็มที่จนถึงเท่านั้น, เป็น % → ส่วนนั้น, ไม่ตั้ง → กว้างตามเนื้อหา
      (`w_fit`) ภายใน `max-width`/`min-width` แล้ววางตาม margin หรือ alignment ของกล่องรอบมัน. ตารางที่ไม่ตั้ง width ได้ความกว้าง
      จาก column ก่อน (`set_by_columns`): ทุก column เป็น point → ผลรวม + spacing + padding/เส้นขอบ, มี column เป็น % → 100%
    - column (`Columns::of`) จาก `Table::column_widths`: ทุก column ตั้ง → แบ่งตารางตามสัดส่วน; มี column เดียวที่ไม่ตั้ง → ได้ที่
      ที่เหลือ (ตัวที่มีเนื้อหา ไม่มีก็ตัวที่ว่างแบ่งกัน — column ว่างข้าง column ที่มีเนื้อหากว้าง 0); ของความกว้างที่รู้ ทุก column
      เป็น `fr` ตามส่วน จึงย่อพร้อมกันเมื่อ reader แคบ (gutter 72 สองข้างในหน้า 600 เหลือ 456 ให้ข้อความ ไม่ใช่สามส่วนเท่ากัน),
      ของความกว้างที่ไม่รู้ column ที่เป็น point กว้างเท่านั้น (`GridTrack::fixed`) — Rune ไม่มี track "เป็น point แต่ไม่เกินที่"
    - กว้างตามเนื้อหา (`Columns::Content`): ตารางที่กว้างตามเนื้อหา และตารางที่มี column ไม่ตั้งซึ่งมีเนื้อหามากกว่าหนึ่ง ไม่ประกาศ
      track เลย — grid ของ Rune เพิ่ม track แบบ auto ให้ cell ที่วางลงไป: แต่ละ column กว้างเท่าที่เนื้อหาต้องการ, ต้องการมากกว่าที่มีก็
      แบ่งที่กัน ไม่ล้นตาราง; column ที่หน้าตั้งเป็น point cell ของมันถือความกว้างนั้นเอง (`El::w`). Rune ประกาศ track แบบ auto
      ตรง ๆ ไม่ได้ และ track `fr` ทำให้ `w_fit` ไม่ถูกจำกัดด้วยที่ที่มี จึงใช้ track ที่ grid เพิ่มเองทั้งแถว
    - ที่ยังไม่เหมือน browser: เนื้อหาสั้นกว่าตารางในโหมดนี้ (ตารางที่ตั้ง width หรือ `min-width` กว้างกว่าเนื้อหา) grid ยืดทุก
      track เท่ากัน รวม track ของ column ที่เป็น point หรือว่าง — browser แบ่งส่วนเกินให้ column ที่ไม่ตั้งตามเนื้อหาของมัน; และ
      column ที่เป็น % ในโหมดนี้กว้างตามเนื้อหา. column ที่แคบกว่าเนื้อหา (หน้าตั้งไว้แคบเอง) ทำให้ข้อความวาดเลยกล่อง — กดลิงก์
      ตรงส่วนที่เลยไม่ถึง ลากเลือกก็เลยไปถึง cell ข้าง ๆ
  - รูปในบรรทัด (`pictures.rs::Standing`: `In([w, h])` | `Apart` | `Nothing`): รูปที่ยืนในบรรทัดวาดเป็น `El::inline` —
    `InlineBox` ขนาดตายตัวรวม margin ซ้ายขวาและกรอบที่หน้าวาด, `InlineAlign` ตาม `Image::vertical`, กดเป็นลิงก์ได้, select และ copy
    ข้ามมัน; ยังไม่มา ช่องของมันถูกเก็บไว้ถ้ารู้ขนาด, มาไม่ได้ก็เป็นคำของมันบนบรรทัดเดียว, ไม่มีอะไรแสดง (รูปจากเว็บที่ยังไม่โหลด
    ไม่มี alt ไม่รู้สูง) ก็ยังเก็บที่ที่หน้าตั้งไว้ขวางมัน (margin ซ้ายขวาและความกว้าง) ให้คำสองข้างห่างกันแบบ browser — จุดคั่นลิงก์
    ท้ายเมลที่ยังไม่โหลดไม่ทำให้ลิงก์ติดกัน. `InlineBox` กว้างคงที่แต่ reader ไม่รู้
    ความกว้างของตัวเองตอนสร้าง จึงเทียบกับ `Setting::room` หรือ `NARROWEST_LINE` (25 × grid = 200 pt: บรรทัดใน chat bubble ที่ reader
    แคบสุด) — กว้างกว่านั้นหรือกว้างเป็น % เป็น `Apart`: `Page::apart` แยกย่อหน้าเป็นคำก่อน, แถวของรูป, คำหลัง (แบบ browser ที่รูปกว้าง
    กว่าบรรทัดขึ้นบรรทัดของมัน ไม่เกินที่) ก่อน `stacked` วาง block; margin บนล่างของรูปในบรรทัดไม่นับ (`Look` มีแค่ซ้ายขวา)
- **ภาษาที่ไม่เว้นวรรคระหว่างคำ (ไทย, ลาว, เขมร, พม่า)** ตัดบรรทัดระหว่างคำตามพจนานุกรม ไม่ใช่แค่ที่ช่องว่าง: Rune เอาขอบคำจาก ICU
  ของระบบบน macOS (`libicucore`), จากพจนานุกรมตัดบรรทัดของ ICU4X ที่ฝังไว้บน Windows และจากพจนานุกรม ICU4X บน Linux. ใน debug build
  บน macOS จะเห็น `ICU4X data error: No segmentation model for complex script: Thai` ทุกครั้งที่วาดข้อความไทย — มาจากรอบแรกของ ICU4X
  ที่ตั้งใจไม่มีพจนานุกรมก่อน Rune เติมขอบคำจากระบบ, release build ไม่พิมพ์, การตัดบรรทัดถูกต้อง (test
  `thai_written_without_spaces_wraps_between_its_words` ใน `reader/body`); ที่ควรแก้คือ Rune ไม่ส่ง run ของภาษาเหล่านี้ผ่านรอบนั้น
  เมื่อมีพจนานุกรมของระบบ — ไม่ใช่ link พจนานุกรม ICU4X (~3.8 MB) เข้า Ore บน macOS
- **app (`app/bodies`)** — ผ่าน `ReaderHost::{reading, picture}`:
  - body ขอจาก disk thread ตอนข้อความถูกแสดง; ไม่มีบน disk → `App::body_missing` ขอจาก server ของมัน (`app/sync`)
    (`Stage`: Fetching → [Downloading →] Parsing → Read | Unavailable | Failed(`ServerError`); draft ที่ถูกแก้บน server → Outdated คือแสดง
    ของเดิมระหว่างอ่านใหม่ [| Stale เมื่ออ่านใหม่ไม่ได้]: [ดาวน์โหลด](../sync/downloads.md)); reader เห็นเป็น `Reading`: Pending
    (ไม่แสดงอะไรช่วงที่ปกติใช้ — ไม่ให้หน้ากระโดดจาก preview เป็น body — แล้วเป็น `Loader` เมื่อนานถึง 0.5 s), Read (Document),
    Unavailable (ไม่มี body และไม่อยู่บน server ที่ Ore ไปถึง หรืออ่านไม่ได้ — แสดง preview แทน), Failed (server ให้ไม่ได้:
    callout เตือนบอกเหตุผล + Try Again เหนือ preview; Try Again = `Bodies::forget` ให้อ่านใหม่ disk ก่อนแล้ว server;
    `Refused` (หายไปแล้ว, ใหญ่กว่าที่ Ore อ่าน) ไม่มีปุ่ม เพราะขอกี่ครั้งก็ได้คำตอบเดิม;
    server ไม่ให้ account เข้าแล้ว (`wants_sign_in`) และ account มี `Reconnection` → ปุ่ม Reconnect… (`reader-reconnect-{id}`,
    `ReaderHost::reconnect` → `accounts::renew`) แทน Try Again เพราะขอซ้ำไม่ช่วย; sign in ใหม่สำเร็จ (`end_sign_in` →
    `App::reconnected`) → `Bodies::forget_failed` ของ account นั้น body จึงมาเองโดยไม่ต้องกดอะไรอีก; ที่ล้มเพราะไม่มี connection มาเองเช่นกัน
    เมื่อ sync ไปถึง server อีกครั้ง: ดู [ดาวน์โหลด](../sync/downloads.md))
  - body ที่ server ให้ไม่ได้ถูกปล่อยเมื่อไม่ได้แสดง (แม้อยู่ใน 8 ล่าสุด) เปิดอีกครั้งจึงลองใหม่
  - body ไม่เกิน 64 KB แปลงเป็น Document ใน frame ที่มาถึง (~1 ms); ยาวกว่านั้นแปลงบน worker (`rune::task::spawn`)
  - รูป `cid:` มาจาก `InlineImage` ที่มากับ body ซึ่งเก็บไว้คู่กับ Document
  - รูป decode บน image worker ของ Rune (`Loader::decode`): ไม่เกิน 4096 px ต่อด้าน / 16 Mpx ตามขนาดจริง (ภาพเคลื่อนไหวจึงเคลื่อนไหว); ใหญ่กว่านั้น
    เช่นรูปจากกล้อง ย่อระหว่าง decode เหลือด้านละไม่เกิน 2048 px จนถึง 120 Mpx, เกินนั้นแสดงคำของมัน;
    แต่ละรูปเป็น state machine `Slot` (Fetching → Decoding → Decoded | Missing)
  - รูปจากเว็บในเมลที่ได้รับ fetch เฉพาะข้อความที่ผู้ใช้อนุญาต (รูปที่ผู้ใช้วางเองมากับคำที่ copy: [รูปในเนื้อความ](../writing/pictures.md)) ผ่าน `ore_net::Fetch` ที่ inject ได้ (test ไม่ออกเน็ต) ทีละไม่เกิน
    4 request (`Workers`, `app/workers.rs`); job ที่ยังรอของข้อความที่ปิดไปแล้วถูกทิ้ง
  - เก็บ Document + รูปของข้อความที่แสดงอยู่ และ 8 ข้อความล่าสุด; ที่เหลือปล่อย
  - เมลดีไซน์ end to end (`app/bodies/designed_tests.rs`): หน้าตัวอย่างใน `app/bodies/designed/` (แต่งขึ้นเอง ไม่ใช่เมลของใคร —
    รายงานแบบการ์ด, จดหมายจาก Outlook, newsletter ที่มี dark styles, ใบแจ้งค่าบริการภาษาไทย, แบนเนอร์บนรูปพื้นหลัง, รหัสเข้าระบบบนตารางที่มี
    gutter เป็น point แถวที่ปล่อยให้ browser เริ่มเอง และลิงก์ท้ายเมลตัวพิมพ์ใหญ่เว้นระยะตัวอักษรที่มีจุดคั่นในบรรทัด, แจ้งเตือน
    ความปลอดภัยของบัญชีบนตารางที่หน้าไม่ตั้ง width — กว้างตามเนื้อหาภายใน `max-width` ระหว่าง gutter 8 pt) อ่านผ่าน
    `ore_mime` แล้ววาดโดย reader ในหน้าต่างของ Ore ทั้งสว่างและมืด ที่ขนาดเปิดและแคบสุด; วัดจากที่วาดจริง: ตำแหน่ง, ไม่มีอะไรเลยขอบ
    body, และตำแหน่งกับสีของตัวอักษรจากพิกเซล (`Runtime::capture_subtree_pixels` — กล่องของข้อความกว้างเท่ากล่องเสมอ ไม่ว่าบรรทัดชิดด้านไหน
    และสีของ run ไม่อยู่ใน `ElementInfo`); ลากเลือก, Copy และกดลิงก์ด้วย pointer ตรงที่ตัวอักษรวาดอยู่ และแถบคลุมของสิ่งที่เลือก
    เห็นบนหน้าที่มันอยู่ (พื้นใต้คำเป็นสี selection ของ Kit หน้านั้น). เมลดีไซน์แบบใหม่ที่วาดผิดควรได้หน้าตัวอย่างที่นี่
- **`ore-net`** — `Web` (ureq agent ของรูปกับของ API): HTTPS เท่านั้นรวม redirect (ไม่เกิน 5), cert ตรวจแบบเดียวกับ browser
  ของ OS (platform verifier), ไม่ส่ง cookie หรือ referrer, user agent กลาง ๆ; รูป: timeout 30 s, ไม่เกิน 8 MB; API (`Http`):
  status ใดก็ได้เป็นคำตอบ (body ของ 4xx บอกเหตุผล; ขาดกลางทางก็ยังเป็นการปฏิเสธ), ยาวไม่เกินที่ request รับ (`Request::takes`: `ANSWER`
  32 MB ตามปกติ; source ของเมลทั้งฉบับขอถึง `LONGEST_SOURCE` 256 MB เพราะ Outlook ให้เมลหนึ่งมีไฟล์ได้ 150 MB = 205 MB เป็น base64
  และ Gmail ห่อ source เป็น base64 อีกชั้น; ที่บอกความยาวเกินไม่ถูกอ่านเลย). เวลานับจากที่ไม่มีอะไรขยับ ไม่ใช่จากต้น request: ส่งไม่ออกเลย
  `STUCK` (60 s) หรือเงียบนานกว่าที่สิ่งที่ขอควรใช้ (`Request::quiet`: `QUIET` 45 s ตามปกติ, `TAKING_IN` 2 นาที เมื่อ body ใหญ่กว่า
  `LIGHT` 256 KB หรือ request ที่ทำซ้ำไม่ได้, `THINKING` 5 นาที: model ที่คิดก่อนตอบ) — เมลใหญ่บน connection ช้าจึงไปจนจบ และ
  connection ที่ตายแล้วไม่ถ่วง account ห้านาที. `Http::let_go` ทิ้ง connection ที่เก็บไว้ใช้ซ้ำ (agent ใหม่). ไม่มีคำตอบ
  แยกสองแบบ: `Unreachable` (ยังไม่ได้ถาม: หาชื่อ server ไม่เจอ, ต่อไม่ติด, cert ไม่ผ่าน, ขาดก่อน request ออกครบ — ลองใหม่เองได้) /
  `Unanswered` (ขาดหรือเงียบหลัง request ออกครบ: server อาจได้ไปทั้งก้อน — เมลที่ส่งอาจไปแล้ว). แยกด้วย *เมื่อไหร่* ที่ล้ม ไม่ใช่ด้วยชนิดของ
  error (`reaching.rs`): resolver, connector และ connection ที่เขียนไม่ออกติดเครื่องหมาย `NotAsked` — byte ที่ระบบไม่รับไปส่งไม่มีทางถึง
  server และ `Content-Length` บอก server เองว่าที่ได้ไปไม่ครบ
  - **server ที่ตอบก่อนได้ request ครบ** (413 ของไฟล์ที่ใหญ่เกิน) — ureq เขียน body จนจบก่อนอ่าน และเขียนไม่ออก = ล้มทั้งคำขอ คำตอบที่มาถึงแล้วจึงหาย.
    `Lasting` อยู่ *ใต้* TLS (rustls ส่งของค้างก่อนอ่านเสมอ เขียนไม่ออกจึงอ่านไม่ได้): เขียน request ไม่ออกแล้วกลืนที่เหลือ อ่านคำตอบที่มาถึงก่อนขาด
    ไม่มี → `NotAsked`; TLS เขียนเองระหว่างอ่านคำตอบได้ (KeyUpdate) ล้มตอนนั้นไม่นับ เพราะ request ออกครบแล้ว (`Going`) — นับผิดคือเมลไปสองฉบับ. `Listening` อยู่ *เหนือ* TLS: ฟังทุกครั้งที่ส่งไปเป็นสองเท่าของครั้งก่อน เริ่มที่ 1 MB (Windows ฟังทีละ 0.5 s จึงฟังน้อยครั้ง) ถูกปฏิเสธ
    (4xx/5xx) → ไม่ส่งต่อ และไม่ใช้ connection นั้นซ้ำ; ตอบรับหรือชี้ไปที่อื่นก่อนครบ → ส่งต่อจนจบ
