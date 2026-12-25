---
sources:
  - features/outbox/src
---

# Outbox (`features/outbox`)

เกี่ยวข้อง: [ส่งเมล](sending.md), [เมลที่อาจไปแล้ว](outbox-phases.md) (`Phase` ของแต่ละฉบับ), [บอกผู้ใช้ว่าเมลไปถึงไหน](departures.md), [ตั้งเวลาส่ง](scheduling.md), [เขียนเมล: เนื้อหาและ draft](drafts.md)

ที่เดียวที่บอกผู้ใช้ว่าเมลหรือ draft ไหนยังไม่ถึง server และให้ทำอะไรกับมันได้. ปุ่มอยู่ที่ footer ของ sidebar เฉพาะเมื่อมีสิ่งที่รอ (`waiting` → `Entry`):
ฉบับที่ลองแล้วไม่ไป (`Phase::has_failed`), ฉบับที่ตั้งเวลาไว้ และ draft ที่ server ไม่ยอมเก็บ (`refused_drafts`). ฉบับที่กำลังไปตามปกติไม่อยู่ที่นี่: [notice ของมัน](departures.md)บอกอยู่แล้ว.
notice และ notification ที่บอกว่าเมลไม่ไปพามาที่นี่ (`outbox::open`)

เมื่อ sidebar ของเมลไม่อยู่ให้เห็น (ปิดไว้ หรืออยู่ในปฏิทิน) แถบบนมีไอคอนแทน (`stand_in`) ซึ่งเปิด sidebar พร้อมรายการ เว้นแต่เหลือแค่เมลที่ตั้งเวลาไว้: ไม่มีอะไรให้เตือน

## เรียงตามใครต้องทำอะไร (`Kind`)

ที่รอผู้ใช้อยู่บนสุด ที่ไปเองได้อยู่ล่าง. ฉบับที่*อาจไปแล้ว*เป็นชนิดของมันเอง (`Doubtful`, "1 Message to Check") ไม่ถูกนับเป็น Unsent: จำนวนที่ปุ่มบอกคือสิ่งที่ผู้ใช้เชื่อโดยไม่เปิดดู

| | แถวบอก | ปุ่ม |
|---|---|---|
| เมลที่ไม่ได้ส่ง (`Unsent`) | เหตุผลของ server | Send Again · Edit · Discard… |
| …ที่อาจไปแล้ว (`Doubtful`) | ว่าอาจไปแล้ว และเหตุผลล่าสุด | เพิ่ม Show Sent เมื่อ server เก็บสำเนาเอง, Mark as Sent เมื่อไม่เก็บ (iCloud, IMAP อื่น: `keeps_sent`) |
| draft ที่ไม่ได้ save | เหตุผลของ server | Open · Discard… |
| เมลที่ Ore กำลังถามว่าไปหรือยัง (`Settling`) | "Checking whether it was sent…" | ไม่มี |
| …ก่อนส่งอีกครั้ง แต่ server ยังบอกไม่ได้ (`Earlier::Untold`) | ว่าอาจไปแล้ว เหตุผล และ "Checking again at …" | Send Again… · Edit · Discard… และ Show Sent |
| เมลที่ Ore ยังลองอยู่ (`Retrying`) | เหตุผล และเวลาที่จะลองใหม่ (`format::time_of_day`) | Try Now · Edit · Discard… |
| เมลที่ตั้งเวลาไว้ (`Scheduled`) เวลาใกล้สุดก่อน | "Sends …" | Send Now · Edit · Discard… |
| …สองแบบบนนี้ที่ถึงเวลาแล้วแต่ต่อคิวอยู่ | "Goes after the message before it." | Edit · Discard… |

- **`Settling` ไม่มีปุ่ม** — แก้ ทิ้ง หรือส่งซ้ำฉบับที่อาจไปแล้วไม่ช่วยใคร และทำให้มันไปสองครั้งได้. Ore มักรู้เองในไม่กี่นาที ช้าสุดราวหนึ่งวันจึงยกให้ผู้ใช้เป็น `maybe_sent` พร้อมทุกปุ่ม
- **ต่อคิวอยู่ไม่มีปุ่มส่ง** — Try Now และ Send Now แค่ทำให้ถึงเวลา: server ของ account ทำ[ทีละอย่าง](sending.md) ปุ่มที่กดซ้ำได้โดยไม่มีอะไรเกิดขึ้นแย่กว่าไม่มี. ยังแก้และทิ้งได้เพราะมันยังไม่ได้เริ่ม
- **คำเตือนว่าอาจไปแล้วหายขณะที่กำลังส่งอีกครั้ง** — ผู้ใช้ตัดสินใจไปแล้วตอนตอบคำถามของ Send Again
- **Mark as Sent** มีเฉพาะที่ Sent ของ server ไม่มีวันบอกอะไร: ผู้รับเท่านั้นที่รู้
- **ฉบับที่ server ยังบอกไม่ได้มีปุ่มทั้งที่ Ore ยังหาอยู่** — ต่างจาก `Settling` ตรงที่มันไม่ได้กำลังไป และ server อาจไม่มีวันบอก. Send Again ถามก่อนเสมอ ตอบแล้วคือยอมเสี่ยง ([`Risked`](outbox-phases.md)): ไปเลยโดยไม่รอคำตอบ
- **ว่าอาจไปแล้วบอกอยู่แม้ตอนที่ Ore ลองอีกครั้งเอง** — ฉบับที่อาจถึงไปแล้วครั้งหนึ่งไม่กลับเป็น "ยังไม่ไป" เพราะ try ถัดไปล้ม
- draft ที่รอเพราะต่อ server ไม่ได้ชั่วคราวไม่อยู่ในรายการ: สถานะของ account ใน sidebar บอกอยู่แล้ว และมันไปเองเมื่อ server กลับมา
- ไอคอนของปุ่มเตือนเมื่อสิ่งแรกรอผู้ใช้ ไม่งั้นนาฬิกา, label คือจำนวนที่สำคัญสุด, accessible name คือทั้งหมด
  ("1 Unsent Message, 1 Message to Check, 1 Draft Not Saved, 2 Messages Waiting to Send, 1 Scheduled Message")
- popover ของ rune-kit (Escape ปิด): ประโยคที่บอกสิ่งที่ทุกแถวมีร่วมกันครั้งเดียว ตามที่มีจริงในรายการ (`summary`: ไม่ได้ส่ง, หาไม่พบว่าไปหรือยัง, หรือทั้งสอง) แล้วแต่ละแถว: หัวเรื่อง ผู้รับ เหตุผล ปุ่ม และคลิปกับขนาดรวมของไฟล์เมื่อมีไฟล์ เพราะไฟล์ใหญ่
  คือเหตุที่ server ไม่รับหรือส่งช้าบ่อยที่สุด

## state machine (`Outbox`)

`Closed` | `Open` | `Asking(Question)` โดย `Question` = `SendAgain(id)` (เมื่ออาจส่งไปแล้ว) | `Discard(Listed)` และ `Listed` = `Message(OutboxId)` | `Draft(MessageId)`

- คำถามเป็น Dialog ที่ Cancel เป็น default; คำถามทิ้ง draft บอกว่าลบจาก Drafts ของ server ด้วยหรือไม่ (มีสำเนาเก่าบน server หรือไม่)
- `Event::Waiting(listed)` จาก `outbox::refresh` ซึ่ง app เรียกทุก poll (คืนว่าเปลี่ยนสิ่งที่เห็นไหม): คำถามของสิ่งที่ไปแล้ว หรือกำลังไปอีกครั้ง จบเอง (ตอบไปก็ไม่มีผล), ไม่เหลืออะไรก็ปิด
- เปิดอยู่ = คีย์ของหน้าต่างไม่ทำงาน (`Outbox::is_open`); Edit, Open และ Show Sent ปิด popover ก่อน (`Event::Leave`)
- `OutboxHost::open_unsaved` → `composer::open(Request::Edit)` (draft ยังรอจน save ใหม่); `discard_unsaved` → `composer::discard_draft` ซึ่งปิด composer ที่เขียน draft นั้นอยู่โดยไม่ save
  ก่อนทิ้ง: ไม่มีใคร save มันกลับมา
