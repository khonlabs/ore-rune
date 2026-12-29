---
sources:
  - crates/ore-sync/src/google.rs
  - crates/ore-sync/src/quota.rs
  - crates/ore-sync/src/gmail/api.rs
  - crates/ore-sync/src/google/batch.rs
  - crates/ore-sync/src/standing.rs
  - crates/ore-sync/src/web.rs
---

# การถาม Gmail API

เกี่ยวข้อง: [Gmail API](gmail.md), [อ่านเมลจาก Gmail](gmail-reading.md), [ส่งผ่าน Gmail](gmail-sending.md), [การถาม Microsoft Graph](outlook-api.md),
[Google Calendar](../calendar/google-calendar.md), [Sign in ผ่านเว็บ](../accounts/web-sign-in.md)

ทุกอย่างที่ Ore ขอ Gmail ไปทาง `google::Google` ซึ่ง Gmail กับ Google Calendar ใช้ร่วมกัน: access token, quota และการแปลคำตอบ. session, transport และ watch ของ
account เดียวกันถือ clone เดียวกัน จึงใช้ token และ quota ชุดเดียว; ข้อความที่ผู้ใช้เห็นเป็นคำของ API ที่ขอ (`Service`: ชื่อ, สิ่งที่เข้าถึง, สิ่งที่ผู้ใช้อนุญาต, `Budget`)

## คำตอบแปลว่าอะไร

กฎที่ต้องจริงเสมอ: **ปฏิเสธ (`Refused`) คือคำของ API เองเท่านั้น** เพราะการปฏิเสธถอนสิ่งที่ผู้ใช้ทำ. คำตอบที่อ่านเหตุผลของ API ไม่ออก และหน้าเว็บที่มาแทนคำตอบ
(`is_page`: proxy, network ที่ต้อง sign in) = `Unavailable` ไม่ว่า status ใด. **204 ไม่มีวันเป็นหน้าเว็บ** แม้ติดป้าย `text/html`: server หน้าบ้านของ Google ติดป้ายนั้นให้คำตอบที่ว่าง
(เห็นจาก `OPTIONS` ของ `batchModify` และของ event วันที่ 25 ธ.ค. 2026) และ 204 คือคำตอบของ `batchModify`, `drafts.delete` กับการลบใน Google Calendar.
นับเป็นหน้าเว็บเมื่อไร สิ่งที่ทำสำเร็จแล้วจะถูกขอซ้ำไม่จบ และทั้ง account หยุดพัก

| คำตอบ | แปลว่า |
|---|---|
| 401 | token ใช้ไม่ได้แล้ว: แลกใหม่แล้วขออีกครั้งเดียว (`AccessTokens::rejected`) → `SignInRefused` |
| 403 `insufficientPermissions` / `ACCESS_TOKEN_SCOPE_INSUFFICIENT` (ใน `errors` หรือ `details`) | ขออีกครั้งเฉพาะเมื่อผู้ใช้ sign in ใหม่หลังได้ token นั้น (`AccessTokens::renewed_since`: token ของการ sign in ก่อนหน้าไม่มีสิ่งที่เพิ่งอนุญาต) → `SignInRefused` |
| 403 ที่ไม่ให้ Ore เข้า account เลย (`SHUT_OUT`: ผู้ดูแล domain, API ที่ไม่เปิดให้ client) | `Unavailable` ด้วยคำของ Google: sign in ใหม่ไม่เปลี่ยนอะไร |
| 429, 403 `rateLimitExceeded` / `userRateLimitExceeded` … | เร็วเกินไป: ทั้ง account รอ แล้วขอใหม่ (ด้านล่าง) |
| 429 ที่ข้อความมี `(Mail sending)` | ส่งเมลเกินจำนวนของวัน: `RateLimited` ของเมลฉบับนั้น ไม่ขอซ้ำทันที และอย่างอื่นไปต่อตามปกติ |
| 409 `ABORTED` | ชนกับการเปลี่ยนอื่นที่ทำพร้อมกัน ไม่ใช่คำตัดสินของคำขอนี้: `Unavailable`. 409 อื่น (`duplicate` ของปฏิทิน) = ปฏิเสธ |
| 404 | ไม่มี: ผู้ขอตีความเอง |
| 408, 5xx | `Unavailable`. เมลทั้งฉบับที่กำลังให้ Gmail → [ถามว่าได้ถึงไหน](gmail-sending.md) |
| 413 | `Refused`: ใหญ่เกิน |
| ที่เหลือ | `Refused` ด้วยข้อความของ Google |
| ไม่มีคำตอบ | `Unavailable` ด้วยประโยคของ `FetchError::told`: ไปไม่ถึงใคร และเพราะอะไร |

คำขอที่ถูกปฏิเสธไม่ได้ทำ การขออีกครั้งหลัง 401 และ 403 จึงทำอย่างมากครั้งเดียว

## quota (`quota`)

- Google ให้แต่ละ account ใช้ได้กี่ unit ต่อนาที นับในนาทีที่เพิ่งผ่านไป (sliding window): Gmail
  [6,000 unit](https://developers.google.com/workspace/gmail/api/reference/quota) โดยแต่ละ method ราคาไม่เท่ากัน (ตาราง `gmail::api::cost`), Google Calendar 600 request.
  batch = ผลรวมของ request ข้างใน. Ore ใช้ 9/10 (`Budget::under`)
- ทุก request ของ account จากทุก worker หักจาก `Quota` เดียว: ไม่มีที่ว่าง → รอบน worker ที่ขอ (`Timer::wait`) จนส่วนเก่าพ้นนาที. `Timer` บอกว่าผ่านไปนานเท่าไร ไม่ใช่กี่โมง
  (app ให้ `WorkerTimer`: `rune::time::now`): นาฬิกาที่ถูกตั้งย้อนจะทำให้ account รอเป็นชั่วโมง
- ผู้ขอบอกว่าทำให้ใคร (`Priority`): ปกติของผู้ใช้; ที่ Ore อ่านเองและยาว (อ่านครั้งแรก, ช่องว่าง, survey, เมลที่สงสัย, history ที่ดึงเกิน batch เดียว) ขอผ่าน `Api::in_background` ซึ่งไปได้เฉพาะ
  เมื่อใช้ไปไม่เกินสองในสาม: เมลที่เปิดและเมลใหม่จึงมีที่ว่างทันทีแม้ Ore กำลังไล่อ่านหลายสัปดาห์. การดึงล่วงหน้านับเป็นของผู้ใช้ เพราะเมลที่ผู้ใช้เปิดต่อจากนั้นรอ worker เดียวกัน (และมีไม่กี่ฉบับ)
- ที่รออยู่ไปตามตา: ของผู้ใช้ก่อน แล้วตามลำดับที่ขอ; ที่ขอทีหลังแซงได้เฉพาะเมื่อมีที่ว่างพอสำหรับที่รอก่อนมันด้วย batch ใหญ่จึงไม่ต้องรอ request เล็ก ๆ ที่ลงช่องได้เรื่อย ๆ
- ข้อจำกัด: worker ของ sync รอ quota อยู่กลาง batch → สิ่งที่ผู้ใช้ทำตอนนั้นส่งหลัง batch นั้น (ไม่เกินราวหนึ่งนาที)
- ถูกปัดเพราะเร็วเกินทั้งที่คุมแล้ว (copy อื่นของ Ore ใช้ quota เดียวกัน) → ทุก request ของ account รอ 1 วินาที เท่าตัวทุกครั้งที่ติดกัน (สูงสุด 64 วิ + เศษวินาทีตามเวลาที่ถูกปัด), request ที่ส่งไปก่อน
  ช่วงรอไม่เพิ่มมัน, request ที่ส่งหลังจากนั้นแล้วผ่าน → เลิกรอ (`Standing`); request ที่ถูกปัดขออีกครั้งหลังรอ รวมไม่เกิน `TRIES` (6) ครั้ง แล้วจึงเป็น `RateLimited` ให้ account หยุดพัก
- **Google บอกว่าเมื่อไร → รอถึงตอนนั้น** ([คู่มือ error](https://developers.google.com/workspace/gmail/api/guides/handle-errors)): `Retry-After` หรือในข้อความ (`User-rate limit exceeded.  Retry after 2026-12-24T09:30:00.123Z`). นานกว่า 65 s (`LONGEST_WAIT`)
  ไม่มีใครรอ → `RateLimited` ทันที และไม่มี request ไหนออกจนกว่าจะครบ. เวลานั้นเทียบกับนาฬิกาของเครื่องซึ่งอาจผิด จึงเชื่อครั้งละไม่เกิน 10 นาที (`LONGEST_ASKED`) แล้วลองหนึ่ง request

## batch (`google::batch`)

- ใช้ร่วมกับ [Google Calendar](../calendar/google-calendar.md); ที่อยู่ของ batch เป็นของแต่ละ API (`Service`)
- การอ่านหลายฉบับเป็น `multipart/mixed` ทีละ 20 จับคู่คำตอบด้วย Content-ID (Google ไม่รับประกันลำดับ)
- ฉบับที่ได้ 401 ขอเดี่ยวอีกครั้ง (แลก token), ที่ถูกจำกัดอัตราขออีกครั้งเป็น batch ของมันเองหลัง account รอ (รวมไม่เกิน `TRIES` รอบ), 5xx ของฉบับเดียวขออีกครั้งเดียวโดยไม่ให้ account รอ: Gmail บรรยายฉบับนั้นไม่ได้
  ไม่ใช่ถูกขอเร็วเกิน
- มีแต่ GET (`batch::Item` เป็นการอ่านเท่านั้น): Gmail ทำ request ใน batch พร้อมกัน แต่ละฉบับเห็น account อย่างที่เป็นก่อนฉบับอื่น การเปลี่ยนที่ทำพร้อมกันจึงทับกันเอง ([เปลี่ยน](gmail.md))
