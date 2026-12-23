---
sources:
  - crates/ore-sync/src/google_calendar.rs
---

# Google Calendar (`ore_sync::google_calendar`)

เกี่ยวข้อง: [Sync ปฏิทิน](sync.md), [Gmail API](../sync/gmail.md)

- **`google_calendar::GoogleCalendarSession`** — Google Calendar API v3 ผ่าน `google::Google` ชุดเดียวกับ Gmail (token เดียว,
  ข้อความเป็นคำของ "Google Calendar", quota [600 หน่วยต่อนาทีต่อ account](https://developers.google.com/workspace/calendar/api/guides/quotas): patch
  [3 หน่วย](https://developers.google.com/workspace/calendar/api/v3/reference/events/patch) ที่เหลืออย่างละ 1); 404/410 = `Gone`,
  409/412 = `Conflict` (`api::Reply`) ให้ผู้เรียกตีความ — เฉพาะเมื่อ Google พูดเองใน
  [รูปแบบ error ของมัน](https://developers.google.com/workspace/calendar/api/guides/errors): `Gone` ลบ event ที่นี่ด้วย
  404 เปล่า ๆ ของ proxy หรือเครือข่ายจึงเป็น `Unavailable` (ลองใหม่ทีหลัง) ไม่ใช่คำว่า event หายไป. 403 `quotaExceeded` คือ
  account สร้างหรือเชิญเกินเพดานของ Google ในช่วงหนึ่ง: เรื่องของการเปลี่ยนนั้นอย่างเดียว จึงเป็น `Unavailable` ที่คำขออื่นยังไปต่อ
  ไม่ใช่ขอถี่ไปที่หยุดทั้ง account
  - scope (`google::SCOPES`, ขอพร้อมของ Gmail ตอน sign in) — `calendar.events` (event ทุกปฏิทิน: อ่าน แก้ ย้าย ตอบ),
    `calendar.calendarlist` (รายชื่อ สี การซ่อน การแจ้งเตือนของปฏิทิน), `calendar.settings.readonly` (ความยาว event ตั้งต้น
    ฯลฯ), `calendar.events.freebusy` (เวลาไม่ว่างของคนที่เชิญ บนปฏิทินที่ account เห็นได้) — แคบกว่า `calendar` ที่แชร์และลบ
    ปฏิทินได้. account ที่ sign in ก่อนมี scope เหล่านี้ (หรือผู้ใช้ไม่ติ๊ก) ได้ 403 ที่ไม่
    อนุญาต: รายชื่อหรือ event → `SignInRefused` ("Google didn’t let Ore see and change this account’s calendars: sign in
    again, and allow it.") ปฏิทินของ account นั้นหยุดรอ sign in ขณะเมลทำงานต่อ (`calendar::Syncing` แยกจากของเมล);
    settings แค่เสริม → `Refused` ที่ไม่หยุดอะไร (`unless_refused`: ปฏิทินใช้ค่าเดิม). sign in ใหม่ → access token ที่ถืออยู่
    ถูกปล่อยเมื่อถูกปฏิเสธครั้งถัดไปและขออีกครั้งทันที (ดู [Gmail API](../sync/gmail.md)) + app `refresh_calendars(account)`
  - อ่าน — รายชื่อจาก `calendarList` (250 ต่อหน้า, `showDeleted` + `showHidden`: ที่ถูกลบหรือออกจากรายชื่อเป็น `removed`);
    event ด้วย `singleEvents=false` (series มาเป็น series, instance วางที่นี่) ทีละ 500 ตาม `timeMin`/`timeMax` หรือ `syncToken`;
    `Matching(words)` ส่ง `q=words` (Google ค้นชื่อ ที่ รายละเอียด และคน) ไม่จำกัดเวลา;
    `Between`/`Past`/`Matching` จบโดยไม่มี token, `Since`/`Changes` ต้องจบด้วย token (ไม่มี = `Garbled`); `api::Events` แยก token
    ของ `Changes` ที่ Google ไม่รับ (410 หมดอายุ; 400 = ค่าที่ส่งใช้ไม่ได้ ซึ่งใน read นี้มีแต่ token ที่เป็นค่าของ Google เอง:
    ทั้งคู่ = `Expired` ไม่งั้นปฏิทินนั้นค้างที่ token เสียไปตลอด; read ทั้งหมดที่ได้ 400 อีก = `Refused` จึงไม่วน) จาก 404
    (ปฏิทินหายจาก Google = `Refused`): ปฏิทินที่หายถูกข้ามพร้อมเหตุผล ไม่ถูกอ่านใหม่ทั้งหมด
  - token ของรายชื่อไม่บอกสิ่งที่เจ้าของเปลี่ยนที่ตัวปฏิทินเอง (ชื่อ, สิทธิ์ของ account บนมัน):
    [reference ของ `calendarList.list`](https://developers.google.com/workspace/calendar/api/v3/reference/calendarList/list)
    ว่าไว้อย่างนั้น รายชื่อจึงต้องอ่านทั้งหมดเป็นระยะด้วย (`WHOLE_EVERY`, ดู [Sync ปฏิทิน](sync.md)). `accessRole` มี
    `writerWithoutPrivateAccess` (เขียนได้ แต่ event ส่วนตัวเห็นแค่ว่าไม่ว่าง) นอกจากที่คุ้นกัน; บทบาทที่ไม่รู้จัก = ไม่มีสิทธิ์
  - แปล (`mapping`) — event เดี่ยวหรือ series ที่ยกเลิก = `Removed(id)`, instance ที่ยกเลิก = แถวที่ยกเลิก เวลาจาก
    `originalStartTime`; ที่ยกเลิกโดยไม่บอกทั้ง `recurringEventId` และ `originalStartTime` = `Removed(id ของมันเอง)`: ของ event
    ที่ลบไปแล้ว Google [รับประกันแค่ id](https://developers.google.com/workspace/calendar/api/v3/reference/events#resource) และ
    instance ที่ series ซึ่งเปลี่ยนไปไม่วางแล้วมาแบบนั้น (store หาแถวจาก `remote`); id, เวลา หรือ
    `updated` ที่ขาดหรืออ่านไม่ได้ = `Garbled` (ไม่ลบหรือข้ามเงียบ ๆ; store ใช้ `updated` เรียงสำเนา) ส่วนค่า enum ที่ไม่รู้จักเป็นค่าปกติ (kind, การมองเห็น, คำตอบ …); reminder แบบ sms ไม่นับ, ไฟล์แนบต้องมี
    `fileUrl`
  - เขียน (`body`) — event ใหม่เป็น body เต็มพร้อม id ของ Ore และขอ Google Meet (`createRequest`) เมื่อ call ยัง Pending;
    การแก้เป็น patch เฉพาะ field ที่เปลี่ยน (`null` = เอาออก: เวลาเขียน `date`/`dateTime` พร้อม null ของอีกแบบ, สีกลับเป็นของ
    ปฏิทิน = `colorId: null`, การเตือนกลับเป็นของปฏิทิน = `useDefault: true` พร้อม `overrides: null` เพราะ patch merge object และ
    Google [ไม่รับสองอย่างพร้อมกัน](https://github.com/googleapis/google-api-go-client/issues/281), instance ไม่ส่งการซ้ำ); kind พิเศษเขียน property ของมัน (working location บังคับ public +
    transparent)
  - ทำคำขอ (`performing`) — ทุกการเขียนส่ง `sendUpdates=all|none` ตาม `notify`, `conferenceDataVersion=1` และ
    `supportsAttachments=true`. `Gone` คือ event เองไม่อยู่แล้วเท่านั้น (มันถูกลบที่นี่ด้วย): ปฏิทินปลายทางที่หายไปหรือไม่ให้เขียน
    ปฏิเสธการเปลี่ยนแทน (`NO_CALENDAR`) event จึงอยู่ที่เดิม
    - create — เมื่อ `reached` อ่าน id ของ Ore ก่อน; 409 (id ถูกใช้โดยครั้งที่คำตอบหาย) → อ่าน event นั้น; ที่ถูกลบที่อื่นแล้ว
      = `Gone`
    - update — patch ตรง ๆ; คำตอบที่เป็น event ที่ยกเลิก = `Gone` (Google เก็บสิ่งที่เหลือของ event ที่ลบไว้ระยะหนึ่ง และอาจรับการ
      แก้ของมัน); การแก้แขกอ่านฉบับล่าสุด → `GuestChanges::applied_to` รายชื่อนั้น → patch พร้อม `If-Match: etag`,
      412 → ทำใหม่บนฉบับใหม่ (ไม่เกิน 3 ครั้ง แล้ว `Trouble`); รายชื่อไม่ครบ (`attendeesOmitted`) = `Refused`
    - instance ที่ยังไม่มี id ที่นี่หาจาก `instances?originalStart=…&showDeleted=true` (ไม่เดา id)
    - respond — patch `attendeesOmitted: true` กับแขกที่เป็นปฏิทินนี้คนเดียว: คำตอบของคนอื่นไม่ถูกเขียนทับ; ไม่มีแถวของ event
      เหลือที่นี่ = `Gone`. `sendUpdates=externalOnly` เสมอ: คำตอบ
      [ไปถึงผู้จัดบน Google Calendar เอง](https://developers.google.com/workspace/calendar/api/concepts/inviting-attendees-to-events)
      ส่วนผู้จัดที่อยู่นอก Google รู้ได้ทางเมลเท่านั้น และค่านี้ส่งเมลเฉพาะคนนอก Google
      ([reference](https://developers.google.com/workspace/calendar/api/v3/reference/events/patch)). เอกสารพูดถึง "guests" ไม่ได้พูดถึง
      ผู้จัดตรง ๆ: ที่เมลไปถึงผู้จัดด้วยเป็นสิ่งที่ Ore เชื่อ ไม่ใช่สิ่งที่ Google เขียนไว้
    - move — `move?destination=` ก่อนเสมอ: การดูปลายทางก่อนบอกอะไรไม่ได้ เพราะปฏิทินที่ event เคยอยู่มีสำเนาที่ยกเลิกของมัน
      และปฏิทินที่ถูกเชิญมีสำเนาของคำเชิญ. ไม่รับ → event ที่ยังอยู่และปลายทางเป็นผู้จัด = ครั้งก่อนย้ายไปแล้ว (คำตอบหาย);
      คำตอบ = สำเนาที่ปลายทาง + แถวต้นทางเป็น `removed`
      เมื่อคำตอบหายและต้นทางถูกอ่านก่อนลองใหม่ event ไม่แสดงที่ไหนจนกว่าจะอ่านปลายทาง: ไม่เดาว่ามันอยู่ที่นั่น เพราะเครื่องอื่นอาจลบมัน
      แล้วสำเนาที่เดาไว้ค้าง
    - split — สาม request ที่อันไหนก็อาจเป็นอันสุดท้ายที่ไปถึง ลำดับจึงเป็น: สร้าง series ที่ต่อ → patch การซ้ำของ series เดิมตามแถวของ
      call (แถวที่ถูกลบ = ลบ series: ไม่เหลืออะไรก่อนจุด split) → ลบ instance ที่แก้แยกตั้งแต่จุด split (เป็น `removed`). ค้างกลางทางจึงเห็น event ซ้ำชั่วคราวแทนที่จะเสียส่วนที่เหลือของ
      series; series เดิมถูกปฏิเสธ = series ที่ต่อถูกเอาออก และครั้งใหม่ทำให้มันกลับมา (patch ทั้ง body: id ที่เคยใช้สร้างใหม่ไม่ได้)
    - restore — event เดี่ยวหรือ series: patch แค่ `status` กลับเป็นที่มันมี (confirmed หรือ tentative) เพราะ Google เก็บรายละเอียดไว้
      [ให้กู้คืน](https://developers.google.com/workspace/calendar/api/v3/reference/events#resource) พร้อมสิ่งที่เครื่องอื่นเปลี่ยนก่อน
      มันถูกลบ. instance: patch ทั้งเนื้อหา เพราะของ instance ที่ยกเลิก Google เก็บแค่ที่ของมัน. ไม่มีสำเนา (404/410: ลบไปก่อนที่
      Google จะเคยได้ยิน หรือลบไปนานจนถูกทิ้ง) = สร้างใหม่ตามที่ Ore มี ไม่ใช่ "ถูกลบที่อื่น"
    - delete: 410 = `Gone`; เปลี่ยนรายชื่อ = patch `calendarList` (`colorRgbFormat=true`)
  - เพิ่มปฏิทิน (`subscribe`) — `POST users/me/calendarList` ด้วย `{ id, selected: true, hidden: false }` (Google เพิ่มแบบไม่แสดง
    event ถ้าไม่บอก); 409 = อยู่ในรายชื่อแล้ว (อาจซ่อนอยู่) → patch ให้แสดงอีกครั้ง; 404 = `Refused(NOT_FOUND)`. อยู่ใน scope
    `calendar.calendarlist` ที่ขออยู่แล้ว
  - เวลาว่าง (`busy`) — `POST freeBusy` ด้วย `timeMin`/`timeMax` + `items` ทีละ 50 คน (`BUSY_PER_QUERY`, ที่ Google ตอบได้ต่อ
    ครั้ง); `mapping::busy` อ่านคำตอบตาม id ที่ถาม (ไม่สนตัวพิมพ์): มี `errors` หรือไม่มีในคำตอบ = `Unknown`, เวลาที่อ่านไม่ได้ =
    `Garbled`. 403 ที่ไม่อนุญาต (sign in ก่อนมี scope) = `Refused("Google didn’t let Ore see when people are busy: sign in
    again, and allow it.")`: หยุดแค่คำถามนี้ ปฏิทินทำงานต่อ
  - event ที่ซ้ำต้องบอก zone ที่มันนับ (`timeZone` ของทั้งเริ่มและจบ) ไม่งั้น Google ปฏิเสธ ("Missing time zone definition for start
    time."): store เติมให้ตอน event เริ่มซ้ำหรือเปลี่ยนเวลา (ดู [แก้ปฏิทิน](changing-events.md))
  - สิ่งที่เอกสารไม่บอกและ Ore (กับ `testing::GoogleCalendar`) ทำตามที่เชื่อ — ลองกับ service จริงเมื่อมีโอกาส แล้วแก้ที่นี่: คำตอบต่อ
    ทั้ง series ไปถึงทุก instance ที่ยังอยู่ รวมที่ตอบแยกไว้; series ที่เปลี่ยนทิ้งแถวของ instance ที่มันไม่วางแล้ว และเขียน field ที่แก้ทับแถวที่
    เหลือ (ดู [แก้ปฏิทิน](changing-events.md)); `externalOnly` ไปถึงผู้จัดนอก Google ตามที่ว่าข้างบน
  - `testing::GoogleCalendar` (test เท่านั้น) — Google Calendar ใน memory หลัง `Http` ที่ตั้งใจให้เข้มเท่าของจริง: ปฏิเสธ event ที่ Google
    ไม่รับด้วยเหตุผลของมัน (`testing/checks.rs`: id, zone ของ series, ชนิดของ `UNTIL`, การเตือน, kind บนปฏิทินที่ไม่ใช่ primary …),
    token ของรายชื่อไม่บอกสิ่งที่เจ้าของเปลี่ยน (`change_calendar`), event ที่ยกเลิกมาแค่ id กับที่ของมัน, series ที่
    เปลี่ยนทิ้งแถวของ instance ที่ไม่วางแล้ว (มาเป็นยกเลิกที่มีแค่ id), หน้าของ list ชี้ตำแหน่ง และ sync token นับจากหน้าแรก.
    ของ test เอง: `answer_next(method, …)`, `lose_answer_to(method)` (ทำแล้วแต่คำตอบไม่มา), `forget_tokens`
  - `calendar/syncing/tests/in_step.rs` เล่นการแก้แบบสุ่มจากหนึ่งหรือสองเครื่องผ่านทางที่ล้มเป็นระยะกับ service นี้ (และ
    `DemoCalendar`): นิ่งแล้วทุกเครื่องเท่ากับเครื่องที่อ่านใหม่หมด และเครื่องเดียวต้องเห็นเท่ากับที่เห็นตอนแก้ — กฎใหม่ของการเขียนควรผ่านมัน
