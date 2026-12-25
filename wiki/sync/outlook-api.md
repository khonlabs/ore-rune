---
sources:
  - crates/ore-sync/src/graph/api.rs
  - crates/ore-sync/src/graph/gate.rs
  - crates/ore-sync/src/graph/verdict.rs
  - crates/ore-sync/src/graph/batch.rs
  - crates/ore-sync/src/standing.rs
  - crates/ore-sync/src/web.rs
---

# การถาม Microsoft Graph

เกี่ยวข้อง: [Microsoft Graph](outlook.md), [ส่งผ่าน Outlook](outlook-sending.md), [Sync ต่อ account](account-sync.md), [การถาม Gmail API](gmail-api.md), [Sign in ผ่านเว็บ](../accounts/web-sign-in.md)

ทุกอย่างที่ Ore ขอ Outlook ไปทาง `Api` เดียว: access token, id ที่ไม่เปลี่ยนเมื่อเมลย้าย (`Prefer: IdType="ImmutableId"`,
[ยกเว้นการค้น](outlook-reading.md#survey-และการค้น)), ประตูที่จำกัดจำนวน request และการแปลคำตอบ. session, transport, watch, การดาวน์โหลด และการค้นของ account เดียวกันใช้ `Api` clone เดียวกัน จึงใช้ประตูเดียวกัน

## ประตู (`gate`)

- Exchange ทำให้ app หนึ่งต่อกล่องหนึ่ง [ทีละ 4 request และ 10,000 request ใน 10 นาที](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits)
  ที่เกินตอบ 429 พร้อม `Retry-After`. `Gate` จึงมี 4 ที่ต่อ account และแบ่งให้ผู้ใช้ก่อนงานที่ Ore ทำเอง (`Priority`)
- **batch คือหลาย request** ที่ Exchange นับแยกกัน: Graph ส่งต่อให้ Outlook [ทีละไม่เกินสี่](https://learn.microsoft.com/en-us/graph/throttling-limits#outlook-service-limits-for-json-batching)
  batch เดียวโดด ๆ จึงไม่ถูกปัด แต่ที่ไปพร้อม request อื่นถูกปัดบางส่วนได้. batch จองที่เท่าที่ว่างตอนถึงคิว (อย่างน้อยหนึ่ง) ไม่รอให้ว่างครบ เพราะการดาวน์โหลดเมลใหญ่ฉบับเดียว
  อาจถือที่ไว้หลายนาที; ส่วนที่ถูกปัดขอใหม่ใน batch ถัดไป ตราบที่แต่ละ batch ได้งานอย่างน้อยหนึ่งฉบับ
- **ปิดตามที่ Outlook บอก** — `Retry-After` หยุดทั้งประตู ไม่ใช่แค่ request ที่ถูกปัด เพราะ request ที่ส่งระหว่างนั้นนับเป็นการใช้เพิ่ม. ไม่บอก → 1, 2, 4 … 64 s;
  บอกแล้วแต่ยังถูกปัดซ้ำติดกัน → เวลาที่บอกสั้นไป จึงรอยาวขึ้นแบบเดียวกัน ไม่เกิน 16 s
  (`Standing`: การปัดของ request ที่ส่งไปก่อนประตูปิดไม่นับซ้ำ). นานกว่า 65 s ไม่มีใครรอ → `RateLimited` ให้ pass หยุดพักเอง และไม่มี request ไหนออกจนกว่าจะครบ

## คำตอบแปลว่าอะไร (`verdict`)

กฎที่ต้องจริงเสมอ: **ปฏิเสธ (`Refused`) คือคำของ Graph เองเท่านั้น** เพราะการปฏิเสธถอนสิ่งที่ผู้ใช้ทำ. คำตอบที่ไม่มี `error.code` ของ Graph, หน้าเว็บของ proxy หรือ Wi‑Fi
ที่ให้ sign in แม้ตอบ 200 = `Unavailable`

| คำตอบ | แปลว่า |
|---|---|
| 429, 509, 503 ที่มี `Retry-After` | เร็วเกินไป: ประตูปิด แล้วขอใหม่ |
| 408, 5xx | ล้ม: ขอใหม่หลัง 1 และ 3 s |
| 409, 412, 423 | มีใครกำลังเปลี่ยนสิ่งเดียวกัน: ขอใหม่แบบเดียวกัน |
| 404, `ErrorCannotDeleteObject` | ไม่มีแล้ว |
| 410, `syncState*` | link ที่ Graph ลืม: เริ่มรอบใหม่. 404 ของ link ที่ Graph ให้มา (ไม่ใช่ path ที่ Ore เขียนเอง) ก็เช่นกัน |
| 401 | token หมดก่อนเวลา: แลกใหม่แล้วขออีกครั้งเดียว |
| 403 อื่น ๆ ทุก code | ของเมลฉบับนั้น หรือของทั้ง account ซึ่งอาจถูกระงับด้วย code ที่ไม่มีเอกสาร (ดูข้างล่าง) |
| 507, `ErrorQuotaExceeded` | กล่องเต็ม: `Refused` ไม่ใช่ "server ล่ม" แม้เป็น 5xx |
| `MailboxNotEnabledForRESTAPI` ฯลฯ | account ไม่มีกล่องให้ Graph เปิดตอนนี้ (ไม่มี licence หรืออยู่ที่ server ขององค์กรเอง): `Unserved` หยุดทั้ง account แม้เป็น 404 |

- **code ตัวในสุดชนะ** — error ของ Graph ซ้อนกันได้ (`innerError`) และ[เอกสาร](https://learn.microsoft.com/en-us/graph/errors)ให้ใช้ตัวที่ละเอียดที่สุดที่รู้จัก
  Ore จึงไล่จากข้างในออกมา; code ที่ไม่รู้จักไม่บอกอะไรเกินกว่า status ของมัน. code ของ Exchange เอง (`Error…`) มีความหมายอยู่ใน
  [รายการของ EWS](https://learn.microsoft.com/en-us/exchange/client-developer/web-service-reference/responsecode)
- **ไม่มีกล่องไม่ใช่การปฏิเสธ** — Graph ตอบเช่นนั้นเมื่อ account [ไม่มี licence ของ Exchange หรือกล่องอยู่ที่ server ขององค์กรเอง](https://learn.microsoft.com/en-us/answers/questions/1803734/getting-mailboxnotenabledforrestapi-error-when-try):
  เรื่องของ account ไม่ใช่ของเมลที่ขอ และได้ licence คืนก็กลับมา. ถ้านับเป็น `Refused` ทุกอย่างที่ผู้ใช้ทำค้างไว้จะถูกถอนทีละอย่าง
- **ล้มที่ฉบับเดียวหรือทั้ง account** — Graph ใช้คำเดียวกันทั้งสองอย่าง (403 ของเมลที่ถูกล็อกกับ 403 ของ account ที่ไม่เคยให้สิทธิ์, 500 ของเมลที่เสียกับ 500 ตอนระบบล่ม)
  จึงถามหา Inbox ซึ่งทุก account มี (`Api::stands`) หนึ่งครั้ง: ได้ → ล้มเฉพาะฉบับนั้น ที่เหลือไปต่อ, ไม่ได้ → ทั้ง account ด้วยเหตุผลของคำตอบนั้น.
  เมลเสียฉบับเดียวจึงหยุดทั้ง account ไม่ได้ และผู้ใช้ไม่ถูกขอให้ sign in ใหม่เพราะเมลฉบับเดียว
- **200 ที่อ่านไม่ออก = ล้ม** (`Api::read`) — Graph ตอบ 200 ก่อนเตรียมรายการเสร็จ แล้ว[เขียน error ลงกลาง JSON](https://techcommunity.microsoft.com/discussions/officegraph/incomplete-json-result-from-graph-api-after-an-error-cuts-in/4105784)
  เมื่อล้มระหว่างทาง: ขอใหม่หลัง 1 และ 3 s เหมือน 5xx
- **อีโมจิครึ่งตัว** — Exchange นับข้อความเป็น UTF-16 และ `bodyPreview` ถูกตัดที่ 255 หน่วย ครึ่งหนึ่งของคู่ surrogate จึงค้างอยู่ท้ายได้ (`\ud83c`) ซึ่ง String ของ Rust เก็บไม่ได้และ JSON ทั้งก้อนอ่านไม่ออก:
  `api::read` อ่านครึ่งนั้นเป็น U+FFFD. ยังไม่เคยเห็นจากของจริง แต่ถ้าเกิด เมลฉบับเดียวทำให้ทั้งหน้าหาย
- **หน้าว่างไม่ใช่จบ** — รายการมาทีละหน้า และ[หน้าหนึ่งมีกี่รายการก็ได้ รวมถึงไม่มีเลย](https://learn.microsoft.com/en-us/graph/paging): หน้าสุดท้ายคือหน้าที่ไม่มี `@odata.nextLink` เท่านั้น.
  ใครที่ต้องรู้ว่า "ไม่มี" จึงถามผ่าน `Api::list` ซึ่งตามไปจนครบเท่าที่ต้องการหรือหมดจริง: การหาว่าฉบับที่ส่งอยู่ใน Sent หรือยัง ถ้าเชื่อหน้าว่าง เมลจะถูกส่งซ้ำ
- **แต่ละ request ใน batch มีคำตอบของตัวเอง** (`Api::each`): บอกผลทีละฉบับทันทีที่รู้ สิ่งที่ได้คำตอบแล้วจึงไม่หายเมื่อ batch ถัดไปขาด; `batch` ใช้ทางเดียวกันแต่รอครบ
- **คำขอที่ทำซ้ำไม่ได้** (`Api::create`: draft, ไฟล์; `Api::entrust`: สั่งส่ง) ขอใหม่เฉพาะเมื่อ Graph บอกว่ายังไม่ได้ทำ (ปัด, ถูกขวาง). ไม่มีคำตอบ หรือ 5xx → `SendError::Uncertain`.
  สั่งส่งได้คำตอบอื่นที่ไม่ใช่ 202 (แม้เป็น 2xx) ก็ `Uncertain`: มีแต่ 202 ที่เป็นคำของ Outlook ว่ารับเมลไว้แล้ว
