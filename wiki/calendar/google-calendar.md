---
sources:
  - crates/ore-sync/src/google_calendar.rs
  - crates/ore-sync/src/google/batch.rs
---

# Google Calendar (`ore_sync::google_calendar`)

เกี่ยวข้อง: [Sync ปฏิทิน](sync.md), [แก้ทั้ง series](series-changes.md), [การถาม Gmail API](../sync/gmail-api.md)

ปฏิทินของ Google account ผ่าน Google Calendar API v3 โดยใช้ token ชุดเดียวกับ Gmail. หน้านี้คือสิ่งที่ Google ทำต่างจากที่คาด และที่ Ore ทำเพราะ
เหตุนั้น. ท้ายหน้าคือสิ่งที่เอกสารไม่บอกและ Ore ทำตามที่เชื่อ.

## Scope และ quota

ขอพร้อมของ Gmail ตอน sign in (`google::SCOPES`): event ทุกปฏิทิน, รายชื่อปฏิทิน, ค่าตั้ง (อ่านอย่างเดียว) และเวลาไม่ว่างของคน. แคบกว่า scope
`calendar` ที่แชร์และลบปฏิทินได้ด้วย.

account ที่ sign in ก่อนมี scope เหล่านี้ หรือผู้ใช้ไม่ติ๊ก ได้ 403:

- รายชื่อหรือ event → ปฏิทินของ account นั้นหยุดรอ sign in ขณะเมลทำงานต่อ
- ค่าตั้ง และเวลาไม่ว่าง → ปฏิเสธแค่สิ่งนั้น ปฏิทินทำงานต่อ

quota คือ [600 หน่วยต่อนาทีต่อ account](https://developers.google.com/workspace/calendar/api/guides/quotas): patch
[3 หน่วย](https://developers.google.com/workspace/calendar/api/v3/reference/events/patch) ที่เหลืออย่างละ 1.

หน้าแรกของหลายปฏิทินอ่านรวมกันผ่าน [batch](https://developers.google.com/workspace/calendar/api/guides/batch) (`/batch/calendar/v3`, ทีละ 20:
[batch ของ Google](../sync/gmail-api.md)). batch ลดรอบไปกลับ ไม่ลด quota: *n* คำถามนับเป็น *n*. ขณะผู้ใช้ดูปฏิทิน account ที่แสดง 40 ปฏิทินใช้ราว 164
หน่วยต่อนาที (รายชื่อ + ปฏิทินละ 1 ทุก 15 วินาที); มากกว่าราว 150 ปฏิทินชนเพดาน แล้วช้าลงเองที่ `Budget` แทนที่จะถูกปฏิเสธ.

## คำตอบที่แปลความ (`api`)

- **404 และ 410 = ไม่มีแล้ว, 409 และ 412 = ชนกัน** เฉพาะเมื่อ Google พูดเองใน
  [รูปแบบ error ของมัน](https://developers.google.com/workspace/calendar/api/guides/errors). "ไม่มีแล้ว" ลบ event ที่นี่ด้วย 404 เปล่า ๆ ของ
  proxy หรือเครือข่ายจึงเป็นแค่ติดต่อไม่ได้
- **403 `quotaExceeded`** — account สร้างหรือเชิญเกินเพดานในช่วงหนึ่ง. เป็นเรื่องของการแก้นั้นอย่างเดียว คำขออื่นยังไปต่อ ไม่ใช่ขอถี่ไปที่หยุดทั้ง account
- **token ของ event ที่ใช้ไม่ได้** — 410 คือหมดอายุ และ 400 คืออ่านไม่ออก ซึ่งในการอ่านแบบนี้มีแต่ token ที่ผิดได้. ทั้งคู่คืออ่านใหม่ทั้งหมด ไม่งั้นปฏิทินค้างที่
  token เสียไปตลอด. 404 คือปฏิทินหายไป: ถูกข้ามพร้อมเหตุผล

## อ่าน

- series มาเป็น series (ไม่ขอ `singleEvents`) พร้อม instance ที่แก้หรือยกเลิกแยก. instance อื่นวางใน Ore
- token ของรายชื่อปฏิทินไม่บอกเมื่อเจ้าของเปลี่ยนชื่อหรือสิทธิ์
  ([`calendarList.list`](https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/list)) จึงต้องอ่านทั้งหมดเป็นระยะ
  ([Sync ปฏิทิน](sync.md))
- `writerWithoutPrivateAccess` เขียนได้ แต่ event ส่วนตัวเห็นแค่ว่าไม่ว่าง. บทบาทที่ไม่รู้จักคือไม่มีสิทธิ์
- **ปฏิทินที่แชร์ให้เห็นแค่ว่างหรือไม่ว่าง** (`free_busy`) มาเป็น event เดี่ยวทีละครั้งที่ไม่ว่าง ไม่มี series เพราะ series จะบอกว่านัดซ้ำอย่างไร
  และมาต่อไปหลายปีข้างหน้า ([Home Assistant เจอมาก่อน](https://github.com/home-assistant/core/pull/81894)). จึงอ่านไปข้างหน้าเท่าที่ถอยหลัง
  (หนึ่งปี) ไม่ใช่ไม่มีปลาย. ที่ที่อ่านต่อเก็บปลายนั้นไว้กับ token: เหลือไม่ถึง 180 วัน หรือสิทธิ์ของปฏิทินเปลี่ยนไปหรือมาจากแบบนี้ = อ่านใหม่ทั้งหมด
- วันที่เพิ่มใน series บางอันมาในชื่อของกฎ (`RRULE:DATE;TZID=…:20261214T093000`
  [ที่ gcal_sync แก้ให้เช่นกัน](https://github.com/allenporter/gcal_sync/blob/main/gcal_sync/model.py)): อ่านเป็น `RDATE`
- เวลาไม่ว่างถามได้ครั้งละ 50 คน. คนที่มี `errors` หรือไม่อยู่ในคำตอบคือไม่รู้ ไม่ใช่ว่าง

**แปล event** (`mapping`)

- event เดี่ยวหรือ series ที่ยกเลิกคือถูกลบ. instance ที่ยกเลิกเป็นแถวยกเลิก ที่ที่ series วางมัน
- ที่ยกเลิกโดยไม่บอกว่าอยู่ตรงไหนใน series คือถูกลบ และรู้แค่ id ของมันเอง: ของ event ที่ลบไปแล้ว Google
  [รับประกันแค่ id](https://developers.google.com/workspace/calendar/api/v3/reference/events#resource) และ instance ที่ series ไม่วางแล้วมาแบบนั้น
- สิ่งที่ขาดไม่ได้ (id, เวลา, ที่ใน series) แต่อ่านไม่ออก ทำให้การอ่านล้ม ไม่ข้ามเงียบ ๆ. ค่า enum ที่ไม่รู้จักเป็นค่าปกติของมัน

## เขียน

ทุกการแก้เป็น patch เฉพาะ field ที่เปลี่ยน. patch merge object จึงต้องส่ง `null` เพื่อเอาของเดิมออก:

- เวลาส่งพร้อม null ของอีกแบบ (วันที่หรือเวลา)
- การเตือนที่กลับไปใช้ของปฏิทินส่ง `overrides: null` ด้วย เพราะ Google
  [ไม่รับสองอย่างพร้อมกัน](https://github.com/googleapis/google-api-go-client/issues/281)

คำขอที่คำตอบหายอาจถูกทำไปแล้ว ทุกอันจึงทำซ้ำได้. "ไม่มีแล้ว" หมายถึงตัว event เองเท่านั้น: ปฏิทินปลายทางที่หายไปปฏิเสธการแก้แทน event จึงอยู่ที่เดิม.

- **สร้าง** — ใช้ id ของ Ore. ถ้าเคยถามแล้ว (`reached`) อ่าน id นั้นก่อน; 409 คือครั้งก่อนสร้างไปแล้ว
- **แก้** — คำตอบที่เป็น event ยกเลิกคือถูกลบไปแล้ว: Google เก็บสิ่งที่เหลือของ event ที่ลบไว้ระยะหนึ่ง และอาจรับการแก้ของมัน
- **แก้แขก** — Google เก็บรายชื่อทั้งชุด จึงอ่านฉบับล่าสุด แก้บนนั้น แล้วเขียนพร้อม `If-Match`. มีคนแก้ชนกันก็ทำใหม่ ไม่เกิน 3 ครั้ง
- **ตอบคำเชิญ** — ส่งแขกที่เป็นปฏิทินนี้คนเดียวพร้อม `attendeesOmitted: true`: คำตอบของคนอื่นไม่ถูกเขียนทับ
- **ย้าย** — สั่งย้ายก่อนเสมอ แล้วดูปลายทางเมื่อไม่รับ. ดูก่อนบอกอะไรไม่ได้: ปฏิทินที่ event เคยอยู่มีสำเนาที่ยกเลิก และปฏิทินที่ถูกเชิญมีสำเนาของคำเชิญ.
  เมื่อคำตอบหายและต้นทางถูกอ่านก่อนลองใหม่ event ไม่แสดงที่ไหนจนกว่าจะอ่านปลายทาง: ไม่เดาว่ามันอยู่ที่นั่น เพราะเครื่องอื่นอาจลบมันแล้ว และสำเนาที่เดาไว้จะค้าง
- **Split** — สาม request ที่อันไหนก็อาจเป็นอันสุดท้ายที่ไปถึง: สร้าง series ที่ต่อ → จบ series เดิม → ลบ instance ที่แก้แยกหลังจุด split.
  ค้างกลางทางจึงเห็น event ซ้ำชั่วคราว แทนที่จะเสียส่วนที่เหลือของ series. ไม่เหลืออะไรก่อนจุด split (เครื่องอื่นเพิ่งย้าย series) = ลบ series เดิม
- **เอาการลบคืน** — event เดี่ยวหรือ series ส่งแค่ `status`: Google เก็บรายละเอียดไว้
  [ให้กู้คืน](https://developers.google.com/workspace/calendar/api/v3/reference/events#resource). ของ instance ที่ยกเลิกเก็บแค่ที่ของมัน จึงส่งทั้ง
  เนื้อหา. ไม่มีสำเนาแล้วก็สร้างใหม่ตามที่ Ore มี
- **เพิ่มปฏิทินลงรายชื่อ** — Google เพิ่มแบบไม่แสดง event ถ้าไม่บอก จึงบอกเสมอ. 409 คืออยู่แล้วแต่อาจซ่อน → ให้แสดง
- **series ต้องบอก zone** ที่มันนับ ไม่งั้นถูกปฏิเสธ ("Missing time zone definition for start time."): store เติมให้
  ([แก้ปฏิทิน](changing-events.md))

**ใครได้เมล** — `sendUpdates` เป็น `all` หรือ `none` ตามที่ผู้ใช้เลือก แต่คำตอบคำเชิญเป็น `externalOnly` เสมอ: คำตอบ
[ไปถึงผู้จัดบน Google Calendar เอง](https://developers.google.com/workspace/calendar/api/concepts/inviting-attendees-to-events) ส่วนผู้จัดนอก
Google รู้ได้ทางเมลเท่านั้น.

## สิ่งที่ Ore เชื่อแต่เอกสารไม่ได้เขียน

ลองกับ service จริงเมื่อมีโอกาส แล้วแก้ที่นี่และใน `testing::GoogleCalendar`:

- คำตอบต่อทั้ง series ไปถึงทุก instance ที่ยังอยู่ รวมที่ตอบแยกไว้
- series ที่เปลี่ยนทิ้งแถวของ instance ที่มันไม่วางแล้ว และเขียน field ที่แก้ทับแถวที่เหลือ ([แก้ทั้ง series](series-changes.md))
- การอ่านที่มีปลาย (`timeMax`) จบด้วย token ที่บอกการแก้ในช่วงนั้นต่อ. ถ้าไม่ให้ token ปฏิทินที่เห็นแค่ว่างหรือไม่ว่างจะถูกอ่านใหม่ทั้งหมดทุกครั้ง
- `externalOnly` ส่งเมลถึงผู้จัดด้วย: เอกสารพูดถึง "guests" ไม่ได้พูดถึงผู้จัดตรง ๆ

## Google Calendar ใน test

`testing::GoogleCalendar` อยู่หลัง `Http` และตั้งใจให้เข้มเท่าของจริง: ปฏิเสธ event ที่ Google ไม่รับด้วยเหตุผลของมัน และทำทุกข้อข้างบนรวมถึงที่ Ore เชื่อ.
ทุก request ที่ test ขอถูกเทียบกับ [discovery document](https://calendar-json.googleapis.com/$discovery/rest?version=v3) ของ Google
(`testing/discovery.json`: เฉพาะ method ที่ Ore ขอ กับ field ที่เขียนได้): method, parameter หรือ field ที่ API ไม่มี หรือค่าผิดชนิด ทำให้ test ล้มตรงนั้น.

`calendar/syncing/tests/in_step.rs` เล่นการแก้แบบสุ่มจากหนึ่งหรือสองเครื่อง ผ่านทางที่ล้มเป็นระยะ กับ service นี้และ `DemoCalendar`: นิ่งแล้วทุกเครื่องต้อง
เท่ากับเครื่องที่อ่านใหม่หมด. กฎใหม่ของการเขียนควรผ่านมัน.
