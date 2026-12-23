---
sources:
  - crates/ore-calendar/src/ical.rs
  - crates/ore-calendar/src/invitation.rs
---

# ไฟล์ iCalendar และคำเชิญ (`ical`, `Invitation`)

เกี่ยวข้อง: [Event](events.md), [การซ้ำของ event](recurrence.md), [คำเชิญในเมล](../mail/invitations.md)

`ical` อ่าน/เขียน RFC 5545 และอ่านสิ่งที่ปฏิทินจริงเขียนผิดไปบ้างด้วย เพราะไฟล์มาจากโปรแกรมทุกชนิด: บรรทัดพังใน
component ถูกข้าม, BOM ถูกข้าม, `VALUE=DATE` ที่ติดเวลามาอ่านเป็นวัน; `text_of(bytes)` unfold เป็น octet ก่อน decode ตัวอักษรที่
fold ตัดกลางจึงกลับมาครบ แล้วอ่านเป็น UTF-8 ถ้ามีส่วนไหนเป็น UTF-8 (ที่ผู้ส่งตัดขาดเสียแค่ตัวนั้น ไทยทั้งไฟล์ไม่กลายเป็นอักขระมั่ว) ไม่งั้น
Latin-1; parameter ใช้ RFC 6868 (`^'` `^n` `^^`) ทั้งอ่านและเขียน ชื่อที่มี `"` จึงไม่หาย; ค่าที่เขียนไม่มีอักขระควบคุมเลย — การขึ้น
บรรทัดที่ซ่อนมาในค่าของคนอื่นจะกลายเป็น property ใหม่ในคำตอบของผู้ใช้. ทุกอย่างอ่านรอบเดียว (linear) เพราะใครก็ส่งไฟล์มาได้

## Zone ของเวลาหนึ่ง

ตามลำดับ: ชื่อ IANA ใน TZID (ทั้งตัว หรือท้าย id แบบสากล `/freeassociation.sourceforge.net/America/New_York`),
`X-LIC-LOCATION` ในนิยาม, `defined_zone(VTIMEZONE, เวลานั้น)`, แล้วชื่อของ Windows ("SE Asia Standard Time", `ical::windows`
ตามตาราง windowsZones ของ CLDR) ที่ Outlook เขียนโดยไม่มีนิยาม; ไม่มีเลย = `X-WR-TIMEZONE` ของไฟล์ แล้วจึงเป็น zone ของผู้ใช้.
นิยามมาก่อนชื่อ Windows เพราะเป็นสิ่งที่ผู้ส่งหมายถึงจริง และชื่อเดียวกันมีคนใช้กับกฎของตัวเอง.
`defined_zone` หา observance ที่เริ่มล่าสุดก่อนเวลานั้น (ไม่ใช่อันล่าสุดในไฟล์): ถ้าทั้งสองแบบเป็นกฎทุกปี ได้ zone จริงผ่านกฎ POSIX
ไม่งั้นได้ offset ของวันนั้น — ผู้ส่งบางรายเขียน STANDARD กับ DAYLIGHT ไว้ปีเดียวไม่มี RRULE และ Lotus Notes ใส่ `BYHOUR` ซ้ำกับ
DTSTART

## สิ่งที่เมลบอก

- `Invitation::read` — เวลา: DURATION ชนะ DTEND, นับวันบนนาฬิกาแล้วเวลาจริง, จำกัด 3,660 วัน และ DTEND ที่ไกลกว่านั้นถูกข้ามแบบ
  เดียวกัน; ไม่มี DTSTART (CANCEL กับ REPLY ไม่ต้องมี ตาม RFC 5546) ใช้ RECURRENCE-ID; เที่ยงคืนถึงเที่ยงคืนของ event ที่ Exchange
  บอกว่า `X-MICROSOFT-CDO-ALLDAYEVENT:TRUE` คือทั้งวัน. `zone` คือที่ที่ series นับวัน (นิยามเองก็ได้) เพราะ `EventTime` จำได้แค่
  ชื่อ IANA; `others` นับ event อื่นในไฟล์เดียวกัน (ตั๋วไป–กลับ) ไม่นับ instance ที่แก้แยกของ series เดียวกัน
- `Invitation::reply` เขียน iTIP REPLY สำหรับส่งคำตอบทางเมลให้ปฏิทินที่รับคำตอบแบบนั้น

## อยู่ตรงไหนบนปฏิทินของผู้ใช้

`Invitation::standing(store, account, display)` → `Standing { event, moved, clashes }` คือคำเชิญอยู่ตรงไหนบนปฏิทินของผู้ใช้.
`event: OnCalendar::{Missing, Answerable { answer, target }, Held(id)}`: สำเนาหาด้วย UID **เฉพาะบนปฏิทิน primary** (ของ
ผู้ใช้เอง: ปฏิทินของเพื่อนร่วมงานที่แชร์มาไม่ใช่ที่ตอบได้) และ**organizer ต้องตรงกัน** (`same_email`; สำเนาที่ไม่มี organizer
คือของผู้ใช้เอง) — เมลจากใครก็ใส่ UID ของประชุมจริงได้ คำตอบจากการ์ดจึงไม่ไปถึง event ของคนอื่น; เลือกของ account ที่เมลมาถึง
ก่อน แล้วที่ผู้ใช้เป็นแขก; instance หาผ่าน
`occurrence` (instance ที่ series ไม่สร้างจริง = `Missing`; RECURRENCE-ID เป็นวันของ series ที่มีเวลา หรือกลับกัน ก็หาเจอ); `target` คือทั้ง series เมื่อคำเชิญเป็นของ series
(`is_series`); ตอบได้เมื่อ `Permissions::of(..).respond` ไม่งั้น `Held` (ผู้ใช้จัดเอง, ปฏิทินอ่านได้อย่างเดียว).
`moved` = เวลาบนปฏิทินเมื่อไม่ตรงกับที่เมลบอก: เมลเก่าไม่เปลี่ยนตาม event และคำตอบไปถึง event ตามที่ปฏิทินมี จึงต้องบอกเวลานั้น
(บอกแค่ว่าต่าง ไม่บอกว่าฝั่งไหนใหม่กว่า: Ore ไม่ได้เก็บ `sequence` ของ event ที่ Google ให้มา). `clashes` = event ของผู้ใช้เอง (`own_occurrences`) ที่มีเวลา ไม่ว่าง
(`takes_time`) UID อื่น และทับเวลาบนปฏิทินนั้น (หรือเวลาในเมลเมื่อปฏิทินไม่มี); event ทั้งวันหรือที่ยกเลิกไม่มี
