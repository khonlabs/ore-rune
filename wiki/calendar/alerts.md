---
sources:
  - crates/ore-calendar/src/alert.rs
  - apps/desktop/src/app/alerts.rs
---

# แจ้งเตือนก่อน event (`ore_calendar::alert`, `app/alerts`)

เกี่ยวข้อง: [เมลใหม่](../sync/new-mail.md)

reminder แบบ pop-up ของปฏิทินที่แสดงอยู่ ถูกบอกใน notifications ของระบบตอนนาฬิกาเดินผ่าน ขณะ Ore เปิดอยู่ (ไม่ตั้งเวลาล่วงหน้า
กับระบบ — rune-notify post ได้อย่างเดียว); reminder ที่ถึงเวลาตอน Ore ปิดไม่ถูกบอกทีหลัง (อุปกรณ์อื่นของปฏิทินบอกไปแล้ว)

- **กฎ (`ore_calendar::alert`)**
  - `CalendarStore::reminders(window, zone)` = reminder ที่ถึงเวลาใน `window` (อ่าน occurrence เลยปลาย window ไป
    `LONGEST_LEAD` = 4 สัปดาห์), เร็วสุดก่อน; ของ event เองหรือ default ของปฏิทิน, แบบ pop-up เท่านั้น, lead ซ้ำนับครั้งเดียว;
    ของ event ทั้งวันนับถอยบนนาฬิกาจากเที่ยงคืนแรก ("1 day before at 09:00" คือ 09:00 แม้คืนนั้นนาฬิกาเลื่อน)
  - ไม่เตือน: ปฏิทินที่ไม่แสดง, event ที่ยกเลิกหรือ decline, คำเชิญที่ยังไม่ตอบเมื่อ account ตั้งให้เตือนเฉพาะที่ตอบแล้ว;
    `alerting(id, zone)` = occurrence ที่ยังเตือนอยู่ (ใช้กับ Snooze และการเก็บคืน)
  - event เดียวกันบนหลายปฏิทินเตือนครั้งเดียว ในชื่อของสำเนาที่ปฏิทินแสดง (`merging_copies`) ตาม reminder ของ**ทุก**สำเนาที่ยังเตือน
    รวมกัน: ประชุมที่สร้างบนปฏิทินของทีมแสดงเป็นสำเนาของทีม ซึ่งมักไม่มี reminder เลย ส่วนคำเชิญบนปฏิทินหลักมี — ดูแต่สำเนาที่แสดงแล้วไม่มีใครเตือน.
    สำเนาอื่นขึ้นมาแทน (อันแรกถูกซ่อนหรือ decline) → alert เปลี่ยนชื่อ: อันเก่าถูกเก็บคืน อันใหม่ถูกบอก
  - `look(reminders, now, zone) -> Look { due, next }`: `due` = ที่ถึงเวลาก่อน `now`, occurrence ละอัน (อันที่ถึงเวลาล่าสุด
    ใกล้เวลาเริ่มที่สุด) และไม่เอา occurrence ที่จบแล้ว — look ที่มาช้าหลังเครื่องหลับจึงไม่ท่วม; `next` = reminder ถัดไป.
    event ที่สั้นมากหรือยาวศูนย์ยังถูกบอกได้อีก `A_MOMENT` (5 นาที) หลังเริ่ม: look มาหลังเวลาเริ่มเสี้ยววินาทีเสมอ ไม่งั้น reminder
    "ตอนเริ่ม" ของมันไม่เคยถูกบอก
  - `lead(occurrence, now, zone) -> Lead`: `Minutes(n)` (ปัดเป็นนาทีใกล้สุด, ติดลบเมื่อเริ่มแล้ว) | `Days(n)` (all-day: วันถึงวันแรก)
    — คำนวณตอนที่แสดง ไม่ใช่จาก lead ของ reminder: alert ที่มาช้าหรือ Snooze จึงบอกถูก
- **app (`app/alerts`)** — `Alerts { following, told }`: `told` มี occurrence ละรายการ — `Showing` หรือ `PutOff { until }`
  - `Following`: `Off` | `On { began, looked, due, revision, zone }` — `follow(store, on, now, zone) -> Followed { post,
    take_back, next }` ดูปฏิทินเมื่อถึง `due`, `store.revision()` หรือ zone เปลี่ยน หรือนาฬิกาถูกตั้งถอยหลัง (`now` ก่อน `looked`:
    สิ่งที่นาฬิกาเก่าผ่านไปแล้วจะบอกอีกครั้งเมื่อถึงเวลาจริง), หา `next` ภายใน `AHEAD` (1 ชม.); เปิดครั้งแรกบอกตั้งแต่ตอนนั้น; ปิด → ลืมทุกอย่าง
  - บอกสองกรณี: reminder ที่ถึงเวลาตั้งแต่ look ก่อน และ reminder ที่ถึงเวลาไปแล้วไม่เกิน `LATE` (1 ชม.) ของ occurrence ที่ยังไม่เริ่ม
    และยังไม่เคยบอก — ประชุมที่คนอื่นเพิ่ม ย้าย หรือ sync มาถึงไม่กี่นาทีก่อนเริ่มจึงถูกบอกเสมอ ไม่ขึ้นกับว่ามีอะไรทำให้ดูปฏิทินไปก่อนหน้านั้นหรือไม่
  - Snooze: `snooze(occurrence, now)` → แสดงอีกครั้งใน `SNOOZE` (5 นาที) ถ้า occurrence ยังเตือนอยู่ เริ่มเวลาเดิม และยังไม่จบ
    (ยาวศูนย์ไม่มีวันจบ: กำหนดส่งที่เลื่อนออกไปต้องกลับมาเสมอ); ชื่อเดิมจึงแทนอันแรก. reminder อีกอันที่ถึงเวลาก่อนแสดงแทนไปเลย ไม่ดังซ้ำสองครั้งติดกัน.
    `told` อยู่ใน memory เท่านั้น: เปิด Ore ใหม่บอกเฉพาะที่ถึงเวลาหลัง `began` จึงไม่บอกซ้ำสิ่งที่บอกไปแล้วก่อนปิด แม้ยังไม่พ้น `LATE`; Snooze ที่ค้างหายไป
  - เก็บคืน: alert ที่แสดงอยู่ของ occurrence ที่ยังไม่เริ่ม แต่หาย/decline/ปฏิทินถูกซ่อน หรือเริ่มเวลาอื่น (`InstanceStart` — all-day ที่ย้าย
    zone ยังเป็นวันเดิม) → `Remove`; ที่เริ่มแล้วอยู่ต่อ. ชื่อที่กำลัง post ไม่อยู่ใน `take_back`: ระบบลบแบบ async อาจลบอันใหม่แทน
  - เนื้อหา (`alerts/content`): ชื่อ `event.<calendar>.<instance key | ->.<event id>` (`alert_of` อ่านกลับ); title = ชื่อ event
    ("(No title)" ถ้าว่าง), body = `when::range` ของปฏิทิน + " · " + "Starting now" / "In 10 minutes" / "In 1 hour 30 minutes" /
    "Started 5 minutes ago" / "Today" / "Tomorrow" / "In 3 days" แล้วสถานที่บรรทัดถัดไป; เสียง; ปุ่ม Join (เมื่อมี video link)
    และ Snooze 5 Minutes
  - ใน `poll`: `poll_alerts` หลัง `poll_calendar` → `Notifications::alert` (post เมื่อระบบอนุญาต แม้หน้าต่าง focus อยู่ — event
    เริ่มอยู่ดี), `remove`, `wake_at_key(ALERT_DUE)` ที่ `next`; ขออนุญาต (`want`) เมื่อเปิดแจ้งเตือนและมีปฏิทินที่แสดง
  - click (`answer_click` ส่ง `event.*` ให้ `answer_alert`): ตัว alert → ปิด Settings, ไปครึ่ง Calendar,
    `ore_feature_calendar::reveal_event` (ทางเดียวกับกดผลค้น: จบการค้น, เก็บ view ที่เปลี่ยนไป, event ที่หายแล้วไม่เปลี่ยนอะไร)
    event ในวันของมันพร้อมรายละเอียดและอยู่ในจอ, `bring_to_front`; Join → `App::open_link` ของ video link โดย Ore อยู่ที่เดิม (พังบอกใน notice); Snooze → `snooze`
- **Settings › General › Notifications** — สวิตช์ Alert before events (`Choice::EventAlerts`, เก็บเป็น
  `notifications.event-alerts`, ค่าเริ่มเปิด) ใต้ Notify about new mail; แถวเตือนเมื่อระบบปิดของ Ore แสดงเมื่อเปิดอันใดอันหนึ่ง
  และบอกว่าเปิดเพื่ออะไร ("to be told of new mail and alerted before events")
