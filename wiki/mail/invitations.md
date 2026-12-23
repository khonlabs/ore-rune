---
sources:
  - features/reader/src/invitation.rs
  - apps/desktop/src/app/invitations.rs
  - crates/ore-calendar/src/invitation.rs
---

# คำเชิญในเมล (`reader/invitation`, `app/invitations`)

เกี่ยวข้อง: [iCalendar และคำเชิญ](../calendar/icalendar.md), [แก้ปฏิทิน](../calendar/changing-events.md)

เมลที่มีไฟล์ปฏิทิน (`Attachments::invitation`: `text/calendar` ก่อน แล้ว `application/ics` หรือชื่อ `.ics`, เล็กกว่า
`LARGEST_INVITATION` 1 MiB) แสดงการ์ดเหนือเนื้อหา: หัวเรื่อง (ชื่อ event; "Cancelled: …" ขีดฆ่าชื่อ; คำตอบของแขก "Nok
accepted: …" / "might come" / "declined"; "… proposes another time" ของ COUNTER และ "New time declined: …" ที่ผู้จัดตอบกลับด้วย DECLINECOUNTER), เมื่อไร (`words::when` ใน zone ของผู้ใช้
· การซ้ำแบบ `describe`), "On your calendar: …" เมื่อปฏิทินมี event นั้นคนละเวลากับเมล (`Standing::moved`: เมลเก่ากว่าการย้าย, เวลาที่แขกเสนอ,
หรือปฏิทินยังไม่ได้รับการแก้ล่าสุด), สถานที่, "Organized by …" (ไม่ใช่ใน REPLY/COUNTER ที่ส่งถึงผู้จัดเอง), "Clashes with A, B and 3
more" (event ของผู้ใช้เองที่ทับ, สี warning ของ Scheme; ไม่ใช่ใน REPLY), "2 more events in this file" (ไฟล์จองที่มีหลาย event แสดงอันแรก)
แล้วแถวท้าย: คำเชิญให้มา (REQUEST ที่ไม่ยกเลิก) ที่
ปฏิทินมีและตอบได้ = "Going?" + Yes / Maybe / No (SegmentedControl แบบเดียวกับรายละเอียดของปฏิทิน, คำตอบเดิมถูกเลือก) →
`ReaderHost::answer_invitation(target, response)` → `CalendarIntent::Respond` (ไม่มี notice: คำตอบแสดงเองบนการ์ดและปฏิทิน);
ปฏิทินไม่มี = "Not on your calendar" (ยังมาไม่ถึง หรือผู้จัดยกเลิกไปแล้วหลังเมลนี้: เมลเดียวบอกไม่ได้ว่าอันไหน); มีแต่ตอบไม่ได้ = ไม่มีแถว.
key `reader-invitation-{id}` (+ `-headline`, `-when`, `-moved`, `-location`, `-organizer`, `-clashes`, `-others`, `-going`,
`-missing`)

- **อ่าน** (`app/invitations`, `Invitations`) — เริ่มเมื่อ body ของเมลที่แสดงอ่านแล้วเท่านั้น (ไฟล์ของเมลที่อ่านทั้งฉบับมาพร้อม body
  จึงอยู่บน disk หรือใน journal แล้ว): `Kept::{Fetching, Reading, Shown, Unreadable}` ต่อเมล; ไฟล์ขอจาก disk thread
  (`Job::Invitation` → `Done::Invitation`), อ่านเป็น `Invitation` บน worker (`Workers`, "ore-read-invitation"; `ical::text_of`) หรือทันทีเมื่อ worker เริ่มไม่ได้; disk อ่านไม่ได้ = บอกเหตุผลใน notice
- **ตรงกับปฏิทิน** — `standing` คำนวณตอนแสดงและใหม่ทุกครั้งที่ `calendars.revision()` เปลี่ยน (ไม่มีการรอแล้วดูซ้ำ: ตอบไปแล้ว,
  sync เอาสำเนามา หรือ event ที่ทับเปลี่ยน การ์ดก็ตามเอง); คำเชิญให้มาที่ปฏิทินยังไม่มีหรือมีคนละเวลา ทำให้ account ของมันถูก "รอ" ครั้งเดียว
  (`take_awaited` → `App::await_invitation` → `Event::Invited` ของ worker ปฏิทิน: full pass ทันที)
- **ข้อจำกัด** — account ที่ไม่มีปฏิทินใน Ore (IMAP, iCloud, Outlook) ตอบจากการ์ดไม่ได้: `Invitation::reply` เขียน iTIP REPLY ได้แล้ว
  แต่ยังไม่มีใครส่งมันเป็นเมล
- **ปล่อย** — เมลที่ reader ไม่แสดงและ `Bodies` ไม่เก็บ body แล้วถูกลืม; zone ของครึ่งปฏิทินเปลี่ยน = อ่านใหม่ทั้งหมดใน zone ใหม่
- demo: เมล "Invitation: Sprint review" ของ account demo (`demo::SPRINT_REVIEW`, `SPRINT_REVIEW_AT`) มีสำเนาที่ยังไม่ตอบบน
  ปฏิทินของ account; scene `reading-invitation`
