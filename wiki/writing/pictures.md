---
sources:
  - crates/ore-core/src/copied.rs
  - crates/ore-core/src/draft/pictures.rs
  - crates/ore-mime/src/document/copied.rs
  - features/composer/src/pictures.rs
  - features/composer/src/picked.rs
  - features/composer/src/writing/pictures.rs
  - features/composer/src/files/coming.rs
  - apps/desktop/src/app/compose/pasting.rs
  - apps/desktop/src/app/bodies/drafted.rs
---

# รูปในเนื้อความ (`composer/{pictures,picked,writing/pictures}`, `ore_core::copied`, `app/compose/pasting`)

เกี่ยวข้อง: [ไฟล์ในข้อความ](files.md), [เขียนเมล: เนื้อหาและ draft](drafts.md), [Composer](composer.md), [หน้าเมลที่วาด](../mail/page.md)

แบบอย่างคือ Gmail บนเว็บ: รูปอยู่ในบรรทัดเหมือนตัวอักษรตัวหนึ่ง วางจากไหนก็ได้ แล้วคลิกเพื่อเปลี่ยนขนาด

## รูปหนึ่งรูปคืออะไร

- draft ถือ bytes (`Draft::pictures`) แยกจากคำ และคำอ้างถึงมันด้วย `Mark::Picture { id, width }` ทับชื่อ `[image: ชื่อไฟล์]` (`picture_label`, แบบที่ Gmail
  เขียนรูปใน plain text). `width` เป็น point (1 point = 1 px ของ HTML), `None` = ขนาดของรูปเอง; ความสูงตามสัดส่วนเสมอ จึงไม่มีที่ไหนเก็บมัน
- ในกล่องพิมพ์มันเป็น pill ของ Rune ชื่อ `picture:{id}` หรือ `picture:{id}*{width}` (caret ข้ามทั้งก้อน ลบทั้งก้อน) วาดด้วย `pill_inline_image`. ขนาดอยู่ใน
  **ชื่อ pill** เพราะ undo ของ Rune จำแค่คำกับ mark: เปลี่ยนขนาดจึงเป็นการแก้หนึ่งครั้งที่ ⌘Z ถอยได้ และขนาดไปกับคำที่ copy เอง
- **draft ไม่เคยอ้างรูปที่มันไม่ถือ** (`Writing::take_formatting` ตัด mark แบบนั้นทิ้ง): ที่เก็บหรือส่งไปมีแต่รูปที่ผู้รับเปิดได้ รูปที่ยังไม่มาเป็นชื่อของมันไปก่อน
- Content-ID (`Draft::new_picture_ids`) ไม่ซ้ำกับรูปของตัวเอง ของเมลที่มันห่อ หรือของรูปที่เคยยืนรอแล้วไม่มา (`Coming::has_stood`: ⌘Z อาจเอาชื่อนั้นกลับมาได้)

## รูปมาจากไหน

ทุกทางวางรูปกว้างไม่เกิน `BEST_FIT` (480 pt ด้านที่ยาวกว่า) ซึ่งคือ Best fit ของ Gmail

- **Insert Photo และไฟล์ที่ลากลงหรือ ⌘V บนข้อความ (`Place::Text`)** — ที่เป็นรูปที่เมลแสดงได้ (`picture::shows_in_mail`: png, jpeg, gif, webp) วางตรง caret
  ไฟล์อื่นแนบตามปกติ; ลากลงที่อื่นของ composer = แนบ (`Place::Files`)
  - รูปลง **ตรงที่ caret อยู่ตอนวาง** แม้จะมาถึงทีหลัง: ตำแหน่งนั้นเลื่อนตามที่ผู้ใช้เขียนระหว่างรอ (`Coming::follow`) สิ่งที่เลือกไว้และ caret ไม่ขยับจากคำเดิม และหลายรูปเรียงตามที่เลือก
- **รูปอย่างเดียวบน clipboard** (screenshot, Copy Image) — วางทันทีแทนสิ่งที่เลือก ชื่อ `image.png` แบบ Gmail. Copy Image ของ Safari มี address ของรูปเป็นข้อความมาด้วย
  คำที่เป็น address เว็บเดียวจึงยังนับว่ารูปอย่างเดียว เว้นแต่มากับ HTML ที่ไม่มี `<img` (ช่องในตารางที่มี address)
- **คำที่มีรูปปน** (หน้าเว็บ, Google Docs: HTML ที่มี `<img`) — คำลงทันที และรูปแต่ละรูป *ยืน* อยู่ตรงที่ของมันตั้งแต่ตอนนั้น (`Goes::Standing`, `Stand`) เป็นช่องสีเรียบ
  ขนาดที่หน้านั้นบอก หรือเป็นชื่อเมื่อหน้านั้นไม่บอก แล้ว `Pasting` ไปเอามาทีละ 4 รูปนอก UI thread. ทั้งหมดเป็น ⌘Z เดียว และรูปที่มาทีหลังไม่ใช่ขั้นของ undo
  - `copied_pictures` อ่านว่าหน้านั้นแสดงอะไร: กว้างเท่าที่มันแสดง (style ก่อน attribute), emoji ที่หน้าเว็บวาดเป็นรูปกลับเป็นตัว emoji, และ spacer, tracking pixel (≤ 2 px)
    หรือรูปที่ซ่อนไว้ไม่มีอะไร — ไม่ถูกขอจากเว็บด้วย
  - ชนิดที่เมลไม่แสดง (SVG, AVIF ฯลฯ) ถูกวาดใหม่เป็น PNG; address เดียวกันหลายที่ขอครั้งเดียว
  - การส่งรอรูปที่ยังยืนอยู่ในคำ ไม่รอรูปที่ผู้ใช้ลบไปแล้ว (`Writing::awaits_files`). เอามาไม่ได้ → เหลือชื่อเป็นคำธรรมดา และบอกครั้งเดียวเมื่อครบชุด ("Couldn’t Paste Pictures")
- **คำจาก composer อื่นของ Ore** — พารูปไปด้วย (`bring_along`: จาก composer ที่ยังเปิดอยู่ หรือจาก Drafts: `MailStore::drafted_picture`); ที่ไม่มีใครถือแล้วเหลือชื่อเป็นคำ
- **To/Cc/Bcc/Subject** ถือได้แต่คำ: รูปและไฟล์ที่ ⌘V ที่นั่นแนบ

ระหว่างผู้ช่วยเขียนทับข้อความ หรือ input method ยังประกอบคำอยู่ ไม่มีรูปลงในคำ (`holds_still`): ข้อความที่เปลี่ยนตอนนั้นทำให้คำตอบของผู้ช่วยถูกทิ้ง หรือคำที่กำลังประกอบขาด

### ที่เอามาไม่ได้

- รูปที่ต้อง sign in ถึงจะเห็น: Ore ขอรูปโดยไม่มี cookie ของ browser รูปที่แนบในเมลซึ่ง copy จากหน้า Gmail จึงมาไม่ได้. Copy Image ทีละรูปได้เสมอ เพราะ browser ให้ตัวรูปมา
- `http:` (Ore ไม่ขออะไรผ่าน connection ที่ใครก็อ่านได้), `cid:` และ address ที่ไม่บอกว่าของเว็บไหน
- Rune ล้าง HTML จาก clipboard ก่อนส่งให้ (`rune-transfer/src/clipboard/html.rs`): รูปที่ชี้ `file:` (Word บน Windows), `blob:` หรือ `data:` ที่เป็น SVG หายไปทั้ง address Ore จึงไม่รู้ว่าเคยมีรูปตรงนั้น

## คลิกรูปเพื่อเปลี่ยนขนาด (`picked.rs`)

- "เลือกรูปอยู่" ไม่ใช่ state แยก: คือ selection ของข้อความเป็น pill รูปนั้นพอดี (`Writing::picked`) คลิกหรือ ⇧→ จึงได้ผลเดียวกัน และพิมพ์ ลบ copy ทำงานกับมันเหมือนตัวอักษรที่เลือก
- กรอบ มุมจับสี่มุม และแถบ `composer-{n}-picture-bar` (Small 160 pt, Best Fit, Original Size, Remove; ขนาดที่ใหญ่กว่ารูปเองไม่แสดง) วางทับข้อความตาม layout ของมัน จึงเลื่อนไปด้วยกัน
  - ขอบล่างของกรอบมาจากขอบล่างของบรรทัด: รูปห้อยใต้ baseline `HANGS` (6 pt) ซึ่งไม่น้อยกว่าหางตัวอักษรของ font ไหน ปลายบรรทัดกับปลายรูปจึงเป็นที่เดียวกันบนทุกระบบ
  - แถบอยู่ใต้รูปแบบ Gmail; เมื่อใต้รูปไม่มีที่ มันอยู่บนรูปตรงขอบล่างที่ยังเห็น และเหนือรูปที่เล็กเกินกว่านั้น (`Lies`) รูปที่สูงกว่าหน้าต่างจึงยังกดแถบได้
  - ปกติ Rune ให้สิ่งที่เปลี่ยนเพราะการกดเลื่อนไปหาที่ใหม่ แต่คำและรูปในกล่องพิมพ์เปลี่ยนทันที region นี้จึงเปลี่ยนทันทีด้วย (`instant_changes`) กรอบจะได้ไม่ตามรูปช้า
  - สิ่งที่ถาม layout ใน region นี้ต้องถามพร้อมกันก่อนเลิกกลางทาง: Rune ตอบคำถามที่เพิ่งถามครั้งแรกในรอบหลังช้าไปหนึ่งการเปลี่ยนแปลง
- ลากมุม = `Sizing` (`Still` | `Held`): รูปแสดงขนาดใหม่ขณะลาก แต่ขนาดเข้า draft ครั้งเดียวตอนปล่อย เป็น ⌘Z เดียว; Escape ยกเลิก. กว้างได้ไม่เกินข้อความ
- รูปที่กว้างกว่าข้อความ (Original Size ของรูปใหญ่) แสดงเท่าที่ข้อความกว้าง แต่ `width` ยังเป็นขนาดจริง

## แสดง เก็บ และส่ง

- app decode รูปบน image worker ของ Rune (`Bodies::refresh_drafted` จาก `Dock::pictures()`; รูปจากกล้องที่ใหญ่กว่า 16 Mpx ถูกย่อ — [หน้าเมล](../mail/page.md))
  แล้วปล่อยเมื่อไม่มี composer ถือ; ระหว่างนั้นเป็นช่องสีเรียบขนาดเดียวกับรูป (`own_size` อ่านแค่ header) คำรอบ ๆ จึงไม่ขยับ. ที่ส่งไปคือไฟล์เดิมทั้งไฟล์ ไม่ว่าแสดงเล็กแค่ไหน
- ส่ง: `formatted::html` เขียน `<img src="cid:…" width="…" style="max-width:100%">` แทนชื่อ (ใต้ลิงก์กดได้) — `width` เป็น attribute เพราะ Outlook บน Windows ไม่อ่านจาก style;
  `builder` ใส่รูปที่ HTML อ้างจริงเป็น multipart/related รูปที่ลบออกจากข้อความแล้วไม่ไป
- drafts และ Outbox เก็บรูปใน `draft_picture` / `outbox_picture` (`ore-store/src/pictures.rs`: เขียนรูปใหม่ครั้งเดียวตาม Content-ID และลบที่ draft ไม่มีแล้ว) ส่วนขนาดอยู่กับ mark ใน
  column `formatting` ([schema](../storage/schema.md))

## ที่ยังไม่มี

ลากรูปย้ายที่ในข้อความ, copy รูปจาก composer ออกไปเป็นรูปในโปรแกรมอื่น, และจัดรูปชิดซ้ายขวาให้คำล้อม. ⌘V ขณะ composer ยังรอเมลต้นทาง (`Preparing`) ได้แต่คำ
