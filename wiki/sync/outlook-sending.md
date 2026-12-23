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

เกี่ยวข้อง: [ส่งเมล](../writing/sending.md) (phase ของฉบับหนึ่ง และใครถามเมื่อไร), [Microsoft Graph](outlook.md), [การถาม Microsoft Graph](outlook-api.md),
[ไฟล์และรูปในข้อความ](../writing/files.md)

กฎที่ต้องจริงเสมอ: **เมลหนึ่งฉบับไปไม่เกินครั้งเดียว และ Ore รู้เองว่ามันไปหรือยัง**. สองข้อนี้ได้มาจากชื่อ: Outlook ส่ง draft ที่มันเก็บไว้ และสำเนาใน Sent ถือ
[id เดิมของ draft](https://learn.microsoft.com/en-us/graph/outlook-immutable-id) (immutable id). ทุกฉบับไม่ว่าเล็กหรือใหญ่จึงเป็น draft ก่อน จดชื่อลง disk แล้วค่อยส่ง
ชื่อนั้น. `sendMail` ส่งได้ใน request เดียวแต่ไม่บอกชื่ออะไรเลย: คำตอบหายครั้งเดียวก็ไม่มีใครรู้อีก Ore จึงไม่ใช้ และจ่าย request เพิ่มหนึ่งครั้งต่อฉบับแทน

## ขั้น (`Transport`)

- **`prepare(message, left)`** — ลบสิ่งที่ try ก่อนทิ้งไว้ (`left`) แล้วสร้าง draft ของผู้ส่ง (`Built::senders_copy`: มี Bcc) ใน Drafts. ก่อนสร้างใหม่ทุกครั้งที่อาจมีของค้าง ดูทั้งตามชื่อและตาม
  Message-ID ใน Drafts และหาใน Sent: พบว่าไปแล้ว → `Prepared::Went` ไม่สร้างอีก. ถามไม่ได้ระหว่างนี้ = ลองใหม่ทีหลังเสมอ ไม่ใช่ความผิดของข้อความ
- **`send_draft(ชื่อ)`** — `202 Accepted` เท่านั้นที่แปลว่า [Outlook รับไว้](https://learn.microsoft.com/en-us/graph/api/message-send) (`Api::entrust`); 2xx อื่น (หน้าเว็บของ proxy) = `Uncertain`.
  ปฏิเสธ → ดูชื่อนั้นก่อนเชื่อ: เป็นเมลแล้ว = try ก่อนส่งไปแล้ว นับว่าไปแล้ว; ยังเป็น draft = ไม่ได้ไปแน่ ลบมันแล้วจึงบอกว่าไม่ได้ส่ง; ไม่พบหรือกำลังไป = `Uncertain`
- **`settle(ชื่อ, Message-ID)`** — เมลแล้ว → `Went`; ยังเป็น draft → `Draft`; เป็น draft ที่มีเครื่องหมายว่ากำลังส่ง → `Going`; ไม่พบตามชื่อ → หาใน Sent ด้วย Message-ID ก่อนจึงบอก `Nothing`.
  Outlook ตอบว่ารับแล้วก่อนส่งจริง `Draft` และ `Nothing` ไม่นานหลังส่งจึงยังไม่แปลว่าอะไร: คนที่นับว่าพอหรือยังคือ [`Phase::Settling`](../writing/sending.md)
- **`clear(left, Message-ID)`** — ลบสิ่งที่ฉบับที่ออกจาก outbox ทิ้งไว้ (`Leftover`)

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
  (session จบ → 404) จึงถือว่าไม่ถึงและทำข้อความใหม่ ดีกว่าส่งเมลที่ขาดไฟล์

## สิ่งที่ยังต้องถาม Outlook จริง

เอกสารไม่บอกสิ่งเหล่านี้ Ore จึงต้องถูกทั้งสองทาง และ Outlook ใน memory (`testing/sending.rs`) เป็นได้ทั้งสองทาง: ส่งทันทีหรือทีหลัง (`Pace`), สำเนาเหมือนเดิม เปลี่ยน Message-ID หรือเปลี่ยน id (`Copy`),
ปฏิเสธหรือส่งซ้ำ (`send_twice`). `errand/tests.rs` เดินทุกขั้น × ทุกความล้มเหลว × ทุกแบบข้างต้น และปิด Ore ทุกจุด กับ `MailStore` จริง. ลองกับ account ที่ทิ้งได้ แล้วจดคำตอบที่นี่แทนข้อนั้น

| ถาม | ลองอย่างไร | Ore ทำอย่างไร |
|---|---|---|
| id ใน Sent เหมือน id ของ draft ไหม | สร้าง draft ด้วย `IdType="ImmutableId"`, `/send`, GET id เดิม | เหมือน → จบทันที; ไม่เหมือน → พบด้วย Message-ID ใน Sent |
| `/send` กับ id ที่ส่งไปแล้ว | `/send` สองครั้ง ห่างกัน 0, 5, 60 s | ปฏิเสธ → ดูแล้วรู้ว่าไปแล้ว; ส่งซ้ำ → ไม่เกิด ตราบที่ GET บอกว่าไม่ใช่ draft แล้วภายใน 65 s |
| GET ตอบอะไรในวินาทีแรก ๆ หลัง 202 | GET ทุกครึ่งวินาทีหลัง `/send` | draft, 404 หรือเมล ใช้ได้หมด: ถามซ้ำก่อนเชื่อ |
| `PidTagMessageFlags` (`Integer 0x0E07`) มี bit `0x4` ระหว่างกำลังส่งไหม | ขอ property นั้นใน GET ข้างบน กับเมลที่มีไฟล์ใหญ่ | มี → รอ ไม่ส่งซ้ำ; ไม่มี → เหลือแค่ 65 s เป็นหลักประกัน |
| Message-ID ใน Sent และที่ผู้รับเห็น | ส่งหาตัวเองที่บริการอื่น เทียบ header สามที่ | ใช้ของ Outlook เมื่อสำเนามาถึง |
| Message-ID ใน MIME ที่ใช้สร้าง draft อยู่ใน `internetMessageId` ของ draft ไหม | สร้างจาก MIME แล้ว `$filter=internetMessageId eq '<…>'` ใน Drafts | อยู่ → ลบ draft ที่คำตอบหายได้; ไม่อยู่ → draft นั้นค้างใน Drafts ให้ผู้ใช้ลบเอง (ไม่มีวันถูกส่ง) |

ที่บอกไม่ได้จริง ๆ เหลือกรณีเดียว: Outlook รับไว้แต่คำตอบหาย, ปล่อยให้ draft นั้นดูเหมือน draft ธรรมดาเกิน 65 s, แล้วยอมส่ง id เดิมซ้ำอีก. ต้องเกิดพร้อมกันทั้งสาม เมลจึงไปสองครั้ง
