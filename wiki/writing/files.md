---
sources:
  - crates/ore-core/src/weight.rs
  - crates/ore-core/src/picture.rs
  - features/composer/src/files.rs
  - features/composer/src/dropping.rs
  - features/composer/src/pictures.rs
  - apps/desktop/src/app/compose.rs
---

# ไฟล์และรูปในข้อความ (`ore_core::{weight, picture}`, `composer/{files,dropping,pictures}`, `app/compose`)

เกี่ยวข้อง: [เขียนเมล: เนื้อหาและ draft](drafts.md), [Composer](composer.md), [ส่งเมล](sending.md), [ไฟล์แนบที่ได้รับ](../mail/attachments.md)

- **ข้อความหนึ่งฉบับหนักเท่าไร (`weight.rs`)** — ที่เดียวที่คิดเรื่องนี้. server วัดตัวข้อความ ไม่ใช่ไฟล์: ไฟล์และรูปไปเป็น base64 พร้อมขึ้นบรรทัดทุก
  76 ตัว (หนักขึ้นราว 37 %) เมลที่แนบ (`message/rfc822`) ไปตามที่เป็น และรูปที่ลบออกจากข้อความแล้วไม่ไป. แต่บริการบอกผู้ใช้เป็นขนาดไฟล์
  `MessageLimit` จึงมีสองเลข: `files` ไว้พูดกับผู้ใช้ `sent` ไว้เทียบกับ `sent_size()`

  | Service | `files` | `sent` (bytes) | มาจาก |
  |---|---|---|---|
  | Gmail (API) | 25 MB | 36,700,160 | `maxSize` ของ `messages.send` และ `drafts.*` ใน [discovery document](https://gmail.googleapis.com/$discovery/rest?version=v1); [25 MB](https://support.google.com/mail/answer/6584) |
  | Gmail (SMTP) | 25 MB | 35,882,577 | `SIZE` ที่ smtp.gmail.com ทักทาย |
  | iCloud | 20 MB | 28,319,744 | `SIZE` ที่ smtp.mail.me.com ทักทาย; [20 MB](https://support.apple.com/102198) |
  | Outlook.com | 25 MB | 25 MiB เป็น base64 | [sending limits](https://support.microsoft.com/en-us/outlook/sending-limits-in-outlook-com) |
  | Microsoft 365 | 26 MB | 35 MiB | [default ของ Exchange Online](https://learn.microsoft.com/en-us/office365/servicedescriptions/exchange-online-service-description/exchange-online-limits#message-limits) ผู้ดูแลตั้งได้ 1–150 MB (`LimitSetBy::Administrator`) |
  | IMAP/SMTP อื่น | – | – | ไม่รู้จนกว่า server บอกตอนส่ง (`SIZE`, [เชื่อมต่อ](../accounts/connections.md)) |

  - ข้อความที่เกินถูกถามก่อนส่ง (`Doubt::TooLarge`) และ draft ที่เกินไม่ถูก upload ซ้ำ ๆ ([Drafts](drafts.md)). ผู้ดูแล Google Workspace บางแผน
    อนุญาตถึง 50 MB; Ore ไม่รู้ว่า API ให้ตามนั้นไหม จึงถือขีดปกติและให้ Send Anyway
- **ชั้นวางไฟล์ (`files/shelf.rs`)** — อยู่ระหว่างข้อความกับปุ่ม: หนึ่งช่องต่อไฟล์ มีชนิด (`file_tile`) ชื่อ และขนาด. ชื่อที่ยาวตัด **ตรงกลาง** นามสกุลจึงอยู่เสมอ และชื่อเต็มอยู่ใน
  tooltip. ช่องแบ่งความกว้างกันเท่า ๆ กัน (`auto_fill_columns`): สองช่องที่มุมและใต้ conversation มากกว่านั้นเมื่อ composer เต็มหน้าต่าง
  - ไม่ว่ากี่ไฟล์ ข้อความและ Send อยู่ที่เดิม: เกินสองแถวครึ่ง (ครึ่งที่โผล่บอกว่ามีต่อ) ช่องเลื่อนในที่ของมันเอง. composer ที่เตี้ยกว่าทั้งหมด — ข้อความยอมหดก่อนจนเหลือ
    `LEAST_PAGE` แล้วชั้นวางจึงหดจนเหลือหนึ่งแถว (`panel::PAGE_YIELDS`); หน้าต่างเล็กสุดที่เปิดทั้งแถบรูปแบบและผู้ช่วยยังพอดี
  - บรรทัดเหนือช่องบอกจำนวนและขนาดรวมเมื่อมีมากกว่าหนึ่ง ("5 files · 6 MB"). นับไฟล์ที่กำลังมาด้วย ชั้นวางจึงสูงเท่าเดิมเมื่อมันมาถึง. เกินที่ account ใน From รับได้ → สัญญาณเตือนและ "…, more than the 20 MB iCloud takes"
    ("usually takes" เมื่อผู้ดูแลตั้งเองได้) แม้มีไฟล์เดียวหรือมีแต่รูป; เปลี่ยน From แล้วเปลี่ยนตาม. เป็นคำบอก ไม่ใช่การห้าม: ที่ถามคือตอนส่ง
  - ไฟล์ที่กำลังมาอยู่ในช่องที่มันจะอยู่ ("Attaching…" และ × ที่เลิกรอมัน) เลื่อนมาให้เห็นเอง; loader มาหลัง 0.5 วินาที ไฟล์ในเครื่องจึงไม่กะพริบ. key ของช่องคือ
    **ลำดับบนชั้น** (`file-{place}`) ไม่ว่าไฟล์กำลังมาหรือแนบแล้ว: ช่องเดิมถูกเติมเมื่อไฟล์มา และ keyboard ที่อยู่บน × อยู่ที่เดิม; × ที่เป็นตัวสุดท้ายส่ง keyboard ต่อ
    (`files::hand_on`). ไฟล์มาถึงใน `App::poll` ซึ่ง Rune ไม่เคลื่อนไหวให้ จึงขอ `tx.animated()` เอง. reply ที่เปลี่ยนเป็น Forward
    ขณะไฟล์ของต้นทางยังไม่มามี "Original message’s files" เป็นเหตุผลที่ Send ยังกดไม่ได้; × ของมันคือ forward ไปโดยไม่มีไฟล์เหล่านั้น (`answering::carry_none`)
- **เปิดไฟล์ที่แนบ (`files/opening.rs`)** — กดช่อง (หรือ Tab ไปแล้ว Return) เปิดสำเนาของ **byte ที่จะไปจริง** ไม่ใช่ไฟล์ต้นทางซึ่งอาจเปลี่ยนไปแล้ว
  (`ComposerHost::open_file` → `App::open_attached` → `app/files.rs`). ไฟล์ที่อาจเป็นอันตราย (`file_risk`) ถามก่อนแบบเดียวกับ reader เพราะ forward พาไฟล์ของคนอื่นมา;
  หน้าเว็บที่ผู้ใช้แนบเองไม่ถาม แต่ที่ forward พามาถาม
- **เอาออกแล้วเอาคืน (`files/removed.rs`)** — × เอาออกทันทีไม่ถาม และ ⌘Z เอาคืนที่เดิมในลำดับ, ⇧⌘Z เอาออกอีกครั้ง. undo ของคำเป็นของแต่ละ field ใน Rune ไม่ใช่ของ composer
  จึงใช้ข้อความตอนนั้นเป็นเวลา: ไฟล์กลับมาเมื่อทุก field อ่านเหมือนตอนที่เอาออก ไม่อย่างนั้น ⌘Z เป็นของ field (คำที่พิมพ์ทีหลังถูกเอาคืนก่อน). เก็บไว้ไม่เกินที่ข้อความหนึ่งฉบับแนบได้
- **ลากไฟล์มา (`dropping.rs`)** — composer บอกว่าปล่อยแล้วเกิดอะไร: Drop to Insert เมื่อทุกไฟล์เป็นรูปและอยู่เหนือข้อความ, Drop to Attach ที่อื่นทั้งหมด (`Held`: Rune บอกการเข้าออกของข้อความและ
  ของกรอบแยกกัน ไม่รับประกันลำดับ). ปล่อยแล้ว composer นั้นมาข้างหน้า เพราะสิ่งที่ต้องบอกแสดงเฉพาะเหนือตัวที่อยู่ข้างหน้า
- **ไฟล์ที่กำลังมา** — จาก file dialog ของระบบ (⇧⌘A, ปุ่ม), ลากมาวาง หรือ ⌘V → `files::expect` → `ComposerHost::read_files` → app อ่านบน worker
  (`compose/attaching.rs`) แล้วส่งกลับทีละไฟล์ (`composer::attach`). ระหว่างนั้นไฟล์อยู่ใน `Writing::coming` (`files/coming.rs`), แสดงชื่อพร้อม ×
  และการส่งรอมัน. composer ที่ยังรอสิ่งที่มันเริ่มจากถือไฟล์และรูปที่ได้มาก่อนไว้ (`Preparing::given`) แสดงให้เห็น แล้วรับเข้าไปเมื่อเริ่ม (`start::start`) — ถือเป็นของผู้ใช้
  จึงไม่หายไปกับ conversation
  - ไฟล์ที่เลือกพร้อมกันอ่าน **ทีละไฟล์** คนละ batch อ่านขนานกัน. ก่อนอ่านแต่ละไฟล์ app ถาม `Dock::takes(batch, index)`: อ่านได้กี่ byte (ที่เหลือจาก
    `MOST_FILES` 150 MB ของ **ทั้งข้อความ** ไม่ใช่ต่อไฟล์ memory จึงมีเพดาน) หรือไม่มีใครรอมันแล้ว
  - การอ่านที่ค้าง (server ที่เงียบไป) เรียกคืนไม่ได้: พอกด × หรือปิด composer คิวตกเป็นของไฟล์ถัดไป และสิ่งที่มันอ่านได้ทีหลังถูกทิ้ง
  - ที่แนบไม่ได้ (`Unattached`: อ่านไม่ได้, เป็น folder, เกินขนาด) บอกรวมครั้งเดียวเมื่อไฟล์สุดท้ายของ batch มาหรือถูกหยุด. metadata ถูกดูก่อนเปิด เพราะ pipe
    หรือ device ไม่มีวันจบ. Mac เก็บเอกสารบางชนิด (`.pages`, `.rtfd`, `.app`) เป็น folder จึงบอกทางไปต่อ (บีบเป็น .zip) แทนที่จะบอกว่าอ่านไม่ได้
  - ชนิดที่ส่งไปมาจากนามสกุล ยกเว้นรูป ซึ่งดูจาก byte แรก (`OutgoingAttachment::read`, `picture::picture_type`): HEIC ที่ชื่อ `.jpg` ไปเป็น
    `image/heic` และแนบเป็นไฟล์ ไม่ใช่รูปในข้อความที่ผู้รับเปิดไม่ได้
- **รูปในเนื้อความ (`Draft::pictures`, `Mark::Picture`, `composer/pictures.rs`, `app/bodies/drafted.rs`)** — แบบ Gmail:
  ปุ่ม Insert Photo (`composer-{n}-insert-photo`, dialog เลือกรูป) และไฟล์ที่ลากลงบนข้อความ (`Place::Text`) ที่เป็นรูปที่เมล
  แสดงได้ (`picture::shows_in_mail`: png, jpeg, gif, webp) ถูกวางตรง caret, ไฟล์อื่นแนบตามปกติ; ลากลงที่อื่นของ composer = แนบ (`Place::Files`)
  - รูปที่ลากมาลง **ตรงที่ caret อยู่ตอนวาง** แม้จะมาถึงทีหลัง: ตำแหน่งนั้นถูกเลื่อนตามที่ผู้ใช้เขียนระหว่างรอ (`Coming::follow`) สิ่งที่เลือกไว้และ caret ไม่ขยับจากคำเดิม
    และหลายรูปเรียงตามที่เลือก. รูปที่ ⌘V แทนสิ่งที่เลือก เพราะเกิดตอนที่ผู้ใช้สั่ง. ระหว่างผู้ช่วยเขียนทับข้อความ หรือ input method ยังประกอบคำอยู่ รูปรอใน `coming`
    (`Writing::take_in`): ข้อความที่เปลี่ยนระหว่างนั้นทำให้คำตอบของผู้ช่วยถูกทิ้ง
  - ⌘V (`pictures::pasted`, `on_input_paste` ของทุก field): รูปอย่างเดียวบน clipboard (เช่น screenshot) วางตรง caret ชื่อ `image.png`
    แบบ Gmail, ไฟล์ที่ copy มาไปทาง `Place::Text`; ใน To/Cc/Bcc/Subject ซึ่งถือได้แต่คำ ทั้งคู่แนบ. รูปที่มากับคำ (เช่นตารางที่ copy มา) วางเป็นคำตามปกติ —
    เว้นแต่คำนั้นเป็น address เว็บเดียว: Copy Image ของ Safari วาง address ของรูปไว้ข้างรูปเป็นข้อความ (ช่องในตารางที่มี address มากับ HTML ที่ไม่มี `<img`).
    คำที่ copy หรือ cut จาก composer หนึ่งไปวางในอีกอันพารูปของมันไปด้วย (`pictures::bring_along`: จาก composer ที่ยังเปิดอยู่ หรือ
    จาก Drafts: `MailStore::drafted_picture`); รูปที่ไม่มีใครถือแล้ววางเป็นคำของมัน ไม่ใช่รูปที่ผู้รับเปิดไม่ได้
  - รูปคือ `Mark::Picture(content_id)` ทับข้อความ `[image: ชื่อไฟล์]` (`picture_label`, แบบที่ Gmail เขียนรูปใน plain text) ซึ่ง
    ในกล่องพิมพ์เป็น pill ของ Rune (`picture:{id}`, caret ข้ามทั้งก้อน, ลบทั้งก้อน) วาดด้วย `pill_inline_image` ตามขนาดจริงไม่เกิน
    480 pt; ระหว่าง decode แสดงชื่อ. `Draft::new_picture_id` ไม่ซ้ำกับรูปของตัวเองหรือของเมลที่มันห่อ
  - app decode รูปบน image worker ของ Rune (`Bodies::refresh_drafted` จาก `Dock::pictures()`; รูปจากกล้องที่ใหญ่กว่า 16 Mpx ถูกย่อ — [หน้าเมล](../mail/page.md))
    แล้วปล่อยเมื่อไม่มี composer ถือ; ที่ส่งไปคือไฟล์เดิมทั้งไฟล์
  - ส่ง: `formatted::html` เขียน `<img src="cid:…">` แทนชื่อ (รูปที่อยู่ใต้ลิงก์กดได้), `builder` ใส่รูปที่ HTML อ้างจริงเป็น multipart/related (รูปที่ลบออก
    จากข้อความแล้วไม่ไป); drafts และ Outbox เก็บรูป (`draft_picture` / `outbox_picture`, V22, `ore-store/src/pictures.rs`: เขียน
    รูปใหม่ครั้งเดียวตาม Content-ID และลบที่ draft ไม่มีแล้ว)
