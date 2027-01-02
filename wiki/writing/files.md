---
sources:
  - crates/ore-core/src/weight.rs
  - crates/ore-core/src/picture.rs
  - features/composer/src/files.rs
  - features/composer/src/dropping.rs
  - apps/desktop/src/app/compose.rs
---

# ไฟล์ในข้อความ (`ore_core::{weight, picture}`, `composer/{files,dropping}`, `app/compose`)

เกี่ยวข้อง: [รูปในเนื้อความ](pictures.md), [เขียนเมล: เนื้อหาและ draft](drafts.md), [Composer](composer.md), [ส่งเมล](sending.md), [ไฟล์แนบที่ได้รับ](../mail/attachments.md)

- **ข้อความหนึ่งฉบับหนักเท่าไร (`weight.rs`)** — ที่เดียวที่คิดเรื่องนี้. server วัดตัวข้อความ ไม่ใช่ไฟล์: ไฟล์และรูปไปเป็น base64 พร้อมขึ้นบรรทัดทุก
  76 ตัว (หนักขึ้นราว 37 %) เมลที่แนบ (`message/rfc822`) ไปตามที่เป็น, คำไปสองครั้ง (plain text และ HTML) และรูปที่ลบออกจากข้อความแล้วไม่ไป. แต่บริการบอกผู้ใช้เป็นขนาดไฟล์
  `MessageLimit` จึงมีสองเลข: `files` ไว้พูดกับผู้ใช้ `sent` ไว้เทียบกับ `sent_size()`. Composer ถามทุกตัวอักษรที่พิมพ์ (`Draft::past_limit`) คำจึงถูกอ่านเพื่อชั่ง
  เฉพาะเมื่อความยาวอย่างเดียวบอกไม่ได้ว่าไม่เกิน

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
  - **บน Mac คีย์ไม่ถึง composer เสมอไป**: Edit › Undo และ Redo เป็นรายการของ Rune ซึ่งเปิดตามประวัติของ field ที่พิมพ์อยู่เท่านั้น และ AppKit กลืนคีย์ของรายการที่ปิด
    ([#12684](https://github.com/anomalyco/rune/pull/12684), `rune-host/src/app/menu/undo.rs`). ⌘Z จึงเอาไฟล์คืนได้เมื่อ field นั้นมีคำให้เอาคืนอยู่ด้วย และ ⇧⌘Z แทบไม่ได้เลย.
    app บอก Rune ไม่ได้ว่ามีอย่างอื่นให้เอาคืน (`Tx::set_standard_undo_state` แพ้ field) จึงต้องแก้ที่ Rune. อ่านจากโค้ด ยังไม่ได้ลองบน Mac
- **ลากไฟล์มา (`dropping.rs`)** — composer บอกว่าปล่อยแล้วเกิดอะไร: Drop to Insert เมื่อทุกไฟล์เป็นรูปและอยู่เหนือข้อความ, Drop to Attach ที่อื่นทั้งหมด (`Held`: Rune บอกการเข้าออกของข้อความและ
  ของกรอบแยกกัน ไม่รับประกันลำดับ). ปล่อยแล้ว composer นั้นมาข้างหน้า เพราะสิ่งที่ต้องบอกแสดงเฉพาะเหนือตัวที่อยู่ข้างหน้า
- **ไฟล์ที่กำลังมา** — จาก file dialog ของระบบ (⇧⌘A, ปุ่ม), ลากมาวาง หรือ ⌘V → `files::expect` → `ComposerHost::read_files` → app อ่านบน worker
  (`compose/attaching.rs`) แล้วส่งกลับทีละไฟล์ (`composer::attach`). ระหว่างนั้นไฟล์อยู่ใน `Writing::coming` (`files/coming.rs`), แสดงชื่อพร้อม ×
  และ[การส่งรอมันแล้วไปเอง](leaving.md). composer ที่ยังรอสิ่งที่มันเริ่มจากถือไฟล์และรูปที่ได้มาก่อนไว้ (`Preparing::given`) แสดงให้เห็น แล้วรับเข้าไปเมื่อเริ่ม (`start::start`) — ถือเป็นของผู้ใช้
  จึงไม่หายไปกับ conversation
  - ไฟล์ที่เลือกพร้อมกันอ่าน **ทีละไฟล์** คนละ batch อ่านขนานกัน. ก่อนอ่านแต่ละไฟล์ app ถาม `Dock::takes(batch, index)`: อ่านได้กี่ byte (ที่เหลือจาก
    `MOST_FILES` 150 MB ของ **ทั้งข้อความ** ไม่ใช่ต่อไฟล์ memory จึงมีเพดาน) หรือไม่มีใครรอมันแล้ว
  - การอ่านที่ค้าง (server ที่เงียบไป) เรียกคืนไม่ได้: พอกด × หรือปิด composer คิวตกเป็นของไฟล์ถัดไป และสิ่งที่มันอ่านได้ทีหลังถูกทิ้ง
  - ที่แนบไม่ได้ (`Unattached`: อ่านไม่ได้, เป็น folder, เกินขนาด) บอกรวมครั้งเดียวเมื่อไฟล์สุดท้ายของ batch มาหรือถูกหยุด. metadata ถูกดูก่อนเปิด เพราะ pipe
    หรือ device ไม่มีวันจบ. Mac เก็บเอกสารบางชนิด (`.pages`, `.rtfd`, `.app`) เป็น folder จึงบอกทางไปต่อ (บีบเป็น .zip) แทนที่จะบอกว่าอ่านไม่ได้
  - ชนิดที่ส่งไปมาจากนามสกุล ยกเว้นรูป ซึ่งดูจาก byte แรก (`OutgoingAttachment::read`, `picture::picture_type`): HEIC ที่ชื่อ `.jpg` ไปเป็น
    `image/heic` และแนบเป็นไฟล์ ไม่ใช่รูปในข้อความที่ผู้รับเปิดไม่ได้
