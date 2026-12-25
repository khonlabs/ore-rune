---
sources:
  - crates/ore-sync/src/graph/sending.rs
  - crates/ore-sync/src/graph/making.rs
  - crates/ore-sync/src/graph/attaching.rs
  - crates/ore-sync/src/graph/uploading.rs
  - crates/ore-sync/src/graph/testing/sending.rs
  - crates/ore-sync/src/errand/tests.rs
---

# ส่งผ่าน Outlook (`graph::sending`, `graph::making`)

เกี่ยวข้อง: [ส่งเมล](../writing/sending.md), [เมลที่อาจไปแล้ว](../writing/outbox-phases.md) (phase ของฉบับหนึ่ง และใครถามเมื่อไร), [Microsoft Graph](outlook.md), [การถาม Microsoft Graph](outlook-api.md),
[ไฟล์ในข้อความ](../writing/files.md), [รูปในเนื้อความ](../writing/pictures.md)

กฎที่ต้องจริงเสมอ: **เมลหนึ่งฉบับไปไม่เกินครั้งเดียว และ Ore รู้เองว่ามันไปหรือยัง**. สองข้อนี้ได้มาจากชื่อ: Outlook ส่ง draft ที่มันเก็บไว้ และสำเนาใน Sent ถือ
[id เดิมของ draft](https://learn.microsoft.com/en-us/graph/outlook-immutable-id) (immutable id). ทุกฉบับไม่ว่าเล็กหรือใหญ่จึงเป็น draft ก่อน จดชื่อลง disk แล้วค่อยส่ง
ชื่อนั้น ([`Delivery::Named`](../writing/sending.md)). `sendMail` ส่งได้ใน request เดียวแต่ไม่บอกชื่ออะไรเลย: คำตอบหายครั้งเดียวก็ไม่มีใครรู้อีก Ore จึงไม่ใช้ และจ่าย request เพิ่มหนึ่งครั้งต่อฉบับแทน

## ขั้น (`Transport`)

- **`prepare(message, left, sought)`** — ลบสิ่งที่ try ก่อนทิ้งไว้ (`left`) แล้วสร้าง draft ของผู้ส่ง (`Built::senders_copy`: มี Bcc) ใน Drafts. ก่อนสร้างใหม่ทุกครั้งที่อาจมีของค้าง ดูทั้งตามชื่อและตาม
  Message-ID ใน Drafts และหาใน Sent: พบว่าไปแล้ว → `Prepared::Went` ไม่สร้างอีก; ยังมีฉบับที่ Outlook กำลังส่ง หรือ Outlook ปฏิเสธไม่ให้ดู → `Prepared::Untold` เว้นแต่ผู้ใช้กด Send Again ทั้งที่รู้ว่าอาจไปแล้ว (`Sought::goes_in_doubt`). ต่อไม่ติดระหว่างนี้ = ลองใหม่ทีหลัง ไม่ใช่ความผิดของข้อความ.
  ตั้งแต่ครั้งที่สองดูก่อนเสมอ ไม่ว่าครั้งก่อนถูกบอกว่าอย่างไร (`Errand::of_queued`): หนึ่งคำถามแลกกับการไม่ส่งซ้ำ
- **`send_ready(ชื่อ)`** — `202 Accepted` เท่านั้นที่แปลว่า [Outlook รับไว้](https://learn.microsoft.com/en-us/graph/api/message-send) (`Api::entrust`); 2xx อื่น (หน้าเว็บของ proxy) = `Uncertain`.
  ไม่มี draft ชื่อนั้น (404) ในครั้งแรกที่ขอส่งด้วยชื่อนั้น (`ReadyMessage::asked_before` เป็นเท็จ) = ถูกลบจากเครื่องอื่นและไม่ได้ไปแน่ → สร้างใหม่ในไม่กี่วินาที. นอกนั้น ปฏิเสธหรือ 404 → ดูชื่อนั้นก่อนเชื่อ:
  เป็นเมลแล้ว = try ก่อนส่งไปแล้ว นับว่าไปแล้ว; ยังเป็น draft = ไม่ได้ไปแน่ ลบมันแล้วบอกว่าไม่ได้ส่ง (ที่ตอบ 404 ไม่ใช่ความผิดของข้อความ: สร้างใหม่ทีหลัง); ไม่พบหรือกำลังไป = `Uncertain`
- **`settle(ชื่อ, Message-ID)`** — เมลแล้ว → `Went`; ยังเป็น draft → `Draft`; เป็น draft ที่มีเครื่องหมายว่ากำลังส่ง → `Going`; ไม่พบตามชื่อ → หาใน Sent ด้วย Message-ID ก่อนจึงบอก `Nothing`.
  202 มาก่อนส่งจริง: ฉบับนั้น[อยู่ใน Drafts จนระบบขนส่งรับไป แล้วจึงย้ายไป Sent](https://learn.microsoft.com/en-us/graph/outlook-things-to-know-about-send-mail) และการถามตาม id
  [อาจยังไม่พบ](https://learn.microsoft.com/en-us/graph/outlook-immutable-id#immutable-id-with-sending-mail)ในระหว่างนั้น. `Draft` และ `Nothing` ไม่นานหลังส่งจึงยังไม่แปลว่าอะไร:
  คนที่นับว่าพอหรือยังคือ [`Phase::Settling`](../writing/outbox-phases.md). เครื่องหมายว่ากำลังส่งคือ bit `mfSubmitted` ของ `PidTagMessageFlags` ซึ่ง Exchange
  [ตั้งเมื่อรับไว้ส่ง](https://learn.microsoft.com/en-us/openspecs/exchange_server_protocols/ms-oxcmsg/a0c52fe2-3014-43a7-942d-f43f6f91c366).
  ส่งไม่ถึงหลังจากนั้น (address ผิด, นโยบายขององค์กร) ไม่มีทางรู้จาก Graph: Outlook บอกเป็นเมลแจ้งใน Inbox ซึ่งมาถึงเหมือนเมลอื่น
- **`clear(left, Message-ID)`** — ลบสิ่งที่ฉบับที่ออกจาก outbox ทิ้งไว้ ([`Leftover`](../writing/sent-copies.md))

Message-ID ใน Sent อาจเป็นของ Ore หรือของ Outlook เอง: คำตอบ (`Receipt`) ใช้ตัวที่ Outlook เก็บเมื่อรู้ สิ่งที่ตอบฉบับนั้นต่อจึงอ้างชื่อที่ผู้รับเห็น; ตอน 202 ยังไม่รู้ จึงใช้ของ Ore
จนสำเนาของ server มาบอก (`store/renaming.rs`)

## draft ที่ Ore สร้าง (`making`)

ใช้ร่วมกันทั้งการส่งและการเก็บ draft ให้เขียนต่อจากเครื่องอื่น

- **ลบเฉพาะที่ยังเป็น draft** (`delete`, `discard`) — ดู `isDraft` ก่อนเสมอ: id เดียวกันอาจเป็นเมลใน Sent ไปแล้ว เพราะเครื่องอื่นหรือ try ก่อนส่งมัน. ลบด้วย `DELETE` ธรรมดา
  ไม่ใช่ `permanentDelete`: ถ้าพลาดผู้ใช้ยังเอาคืนได้
- **พอดีกับ request** (`fit`) — request หนึ่งรับไม่เกิน `MOST_INLINE` (3 MB, base64 แล้วราว 4 MB). ใหญ่กว่า → สร้างจากข้อความที่ไม่มีไฟล์ (`take_files`) และถ้ายังใหญ่เกินก็ไม่มีรูปที่ HTML
  แสดง (`take_pictures`, `cid:` ใน HTML คงเดิม) แล้วเพิ่มรูปแล้วไฟล์ทีละชิ้น; ไม่มีทั้งสองแล้วยังใหญ่เกิน → `Refused` โดยไม่ถาม Outlook. เพิ่มไม่ครบ → ลบ draft นั้น ลบไม่ได้ →
  `Left::Spoiled(ชื่อ)`; คำตอบของการสร้างหาย → `Left::Unnamed`: อาจมีอยู่ หาได้ด้วย Message-ID อย่างเดียว
- **เพิ่มทีละชิ้น** (`attaching::Part`) — รูปไปพร้อม `isInline` + `contentId`; ไม่เกิน 3 MB ใน request เดียว, ใหญ่กว่า → upload session; ระหว่าง 3 MB กับ `LEAST_UPLOAD` 3 MiB
  ซึ่งเอกสารของ Outlook ไม่บอกว่านับหน่วยไหน session ถูกปฏิเสธ → ส่งใน request เดียว
- **upload session** (`uploading`) — ทีละ 3.75 MiB ตามลำดับ ไป address ของมันเองโดยไม่มี token ของ account. state machine `Putting` ⇄ `Asking`: ชิ้นที่ขาด, 408, 5xx หรือ 416 (Outlook มีชิ้นนั้นแล้ว:
  คำตอบครั้งก่อนหาย) → รอ 1, 4, 16 s แล้ว GET address เดิมถามว่าถึงไหน (`nextExpectedRanges`) และส่งต่อจากตรงนั้น จึงเสียไม่เกินชิ้นเดียว; คืบหน้าเมื่อไหร่เริ่มนับการรอใหม่, ถอยหลังหรือไม่บอก = จบ
  ทุก upload จึงมีจุดจบ. เอกสารของ Outlook ไม่พูดถึง GET นี้ แต่ session ของ OneDrive มี และ SDK ของ Microsoft เอง (.NET, JS) ทำกับของ Outlook เหมือนกัน; Outlook เขียนชื่อ field ขึ้นต้นด้วยตัวเล็ก
  หรือใหญ่ก็ได้ และเลขมีหรือไม่มี `-` ก็ได้. 401/403/404 = session หมดอายุ → `Unavailable` ลองใหม่ทั้งฉบับทีหลัง. **คำตอบรับชิ้นสุดท้าย (201) เท่านั้นที่แปลว่าไฟล์อยู่ในข้อความ**: คำตอบนั้นหายแล้วถามไม่ได้อีก
  (session จบ → 404) จึงถือว่าไม่ถึงและทำข้อความใหม่ ดีกว่าส่งเมลที่ขาดไฟล์.
  ทุกชิ้นผ่าน[ประตูของ account](outlook-api.md): Outlook นับ[สิ่งที่ upload ไม่เกิน 150 MB ใน 5 นาที](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits)
  ต่อ app ต่อกล่อง ไฟล์ใหญ่ฉบับเดียวจึงถูกปัดกลางทางได้ แล้วรอเท่าที่มันบอกก่อนไปต่อจากที่ค้าง; บอกให้รอนานกว่าที่ใครรอ → `RateLimited` ทำใหม่ทั้งฉบับทีหลัง

## พิสูจน์อย่างไร

เอกสารไม่บอกว่า[หลายอย่าง](outlook-unknowns.md)ของการส่งเป็นอย่างไร Ore จึงต้องถูกทั้งสองทาง และ Outlook ใน memory (`testing/sending.rs`) เป็นได้ทั้งสองทาง: ส่งทันทีหรือทีหลัง (`Pace`),
สำเนาเหมือนเดิม เปลี่ยน Message-ID หรือเปลี่ยน id (`Copy`), ปฏิเสธหรือส่งซ้ำ (`send_twice`). `errand/tests.rs` เดินทุกขั้น × ทุกความล้มเหลว × ทุกแบบข้างต้น และปิด Ore ทุกจุด กับ `MailStore` จริง

draft ที่รอส่งอยู่บน server (try ก่อนต่อไม่ติด) และถูกเขียนต่อจากเครื่องอื่นระหว่างนั้น ไปตามที่เขียนล่าสุด หรือถูกลบเมื่อผู้ใช้กด Edit หรือ Discard ใน Ore (กู้ได้จาก Deleted Items):
ต่างจาก[สำเนาของ draft](draft-copies.md) ซึ่งดูก่อนว่ายังพูดเหมือนเดิม

ที่บอกไม่ได้จริง ๆ เหลือกรณีเดียว: Outlook รับไว้แต่คำตอบหาย, ปล่อยให้ draft นั้นดูเหมือน draft ธรรมดาเกิน 65 s, แล้วยอมส่ง id เดิมซ้ำอีก. ต้องเกิดพร้อมกันทั้งสาม เมลจึงไปสองครั้ง
