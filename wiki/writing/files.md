---
sources:
  - crates/ore-core/src/weight.rs
  - crates/ore-core/src/picture.rs
  - features/composer/src/files.rs
  - features/composer/src/pictures.rs
  - apps/desktop/src/app/compose.rs
---

# ไฟล์และรูปในข้อความ (`ore_core::{weight, picture}`, `composer/{files,pictures}`, `app/compose`)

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
- **ไฟล์ที่กำลังมา** — จาก file dialog ของระบบ (⇧⌘A, ปุ่ม) หรือลากมาวาง → `files::expect` → `ComposerHost::read_files` → app อ่านบน worker
  (`compose/attaching.rs`) แล้วส่งกลับทีละไฟล์ (`composer::attach`). ระหว่างนั้นไฟล์อยู่ใน `Writing::coming` (`files/coming.rs`), แสดงชื่อพร้อม ×
  และการส่งรอมัน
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
  - ⌘V (`pictures::pasted`, `on_input_paste` ของข้อความ): รูปอย่างเดียวบน clipboard (เช่น screenshot) วางตรง caret ชื่อ `image.png`
    แบบ Gmail, ไฟล์ที่ copy มาไปทาง `Place::Text`; รูปที่มากับคำ (เช่นตารางที่ copy มา) วางเป็นคำตามปกติ.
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
