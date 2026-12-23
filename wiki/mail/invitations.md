---
sources:
  - features/reader/src/invitation.rs
  - apps/desktop/src/app/invitations.rs
  - crates/ore-calendar/src/invitation.rs
---

# คำเชิญในเมล (`reader/invitation`, `app/invitations`)

เกี่ยวข้อง: [iCalendar และคำเชิญ](../calendar/icalendar.md), [แก้ปฏิทิน](../calendar/changing-events.md)

เมลที่มีไฟล์ปฏิทินเล็กกว่า `LARGEST_INVITATION` แสดงการ์ดเหนือเนื้อหา. มีหลายไฟล์ใช้ `text/calendar` ก่อน `application/ics` หรือชื่อ `.ics`

## การ์ดบอกอะไร

- **หัวเรื่อง** ตามที่เมลขอ: ชื่อ event เฉย ๆ สำหรับคำเชิญให้มา; "Cancelled: …" ขีดฆ่าชื่อ; คำตอบของแขกและเวลาใหม่ที่แขกเสนอขึ้นต้นด้วยชื่อเขา;
  "New time declined: …" เมื่อผู้จัดไม่รับเวลาที่เสนอ (DECLINECOUNTER)
- **"On your calendar: …"** เมื่อปฏิทินมี event นั้นคนละเวลากับเมล (`Standing::moved`): เมลเก่ากว่าการย้าย, เวลาที่แขกเสนอ หรือปฏิทินยังไม่ได้รับการแก้ล่าสุด
- **"Clashes with …"** คือ event ของผู้ใช้เองที่ทับ. ไม่มีบนคำตอบของแขก: ผู้จัดมี event นั้นบนปฏิทินอยู่แล้ว
- **"… more events in this file"** — ไฟล์จองที่มีหลาย event แสดงอันแรก
- **แถวท้าย** มีเฉพาะคำเชิญให้มาที่ยังไม่ยกเลิก:

  | ปฏิทินของผู้ใช้ | แถวท้าย |
  |---|---|
  | มี และตอบได้ | "Going?" Yes / Maybe / No อย่างในรายละเอียดของปฏิทิน |
  | ไม่มี | "Not on your calendar" — ยังมาไม่ถึง หรือผู้จัดยกเลิกไปแล้วหลังเมลนี้ เมลเดียวบอกไม่ได้ว่าอันไหน |
  | มี แต่ตอบไม่ได้ | ไม่มีแถว |

- คำตอบไปทาง `CalendarIntent::Respond` และไม่มี notice: มันแสดงเองบนการ์ดและปฏิทิน

## อ่านเมื่อไร (`Invitations`)

- เริ่มเมื่อ body ของเมลที่แสดงอ่านแล้วเท่านั้น เพราะไฟล์ของเมลที่อ่านทั้งฉบับมาพร้อม body จึงอยู่บน disk แล้ว. ไฟล์ขอจาก disk thread แล้วอ่านบน worker
- เมลที่ reader ไม่แสดงและไม่เก็บ body แล้วถูกลืม. zone ของผู้ใช้เปลี่ยน อ่านใหม่ทั้งหมดใน zone ใหม่

## ตามปฏิทิน

- `standing` ([อยู่ตรงไหนบนปฏิทิน](../calendar/icalendar.md)) คำนวณใหม่ทุกครั้งที่ `calendars.revision()` เปลี่ยน การ์ดจึงตามคำตอบ, สำเนาที่ sync เอามา และ event
  ที่ทับเอง
- คำเชิญให้มาที่ปฏิทินยังไม่มีหรือมีคนละเวลา ทำให้ปฏิทินของ account นั้นถูกอ่านใหม่ทันที ครั้งเดียว (`take_awaited` → `App::await_invitation`)

## ข้อจำกัด

account ที่ไม่มีปฏิทินใน Ore (IMAP, iCloud, Outlook) ตอบจากการ์ดไม่ได้: `Invitation::reply` เขียน iTIP REPLY ได้ แต่ไม่มีใครส่งมันเป็นเมล
