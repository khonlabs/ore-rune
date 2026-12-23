---
sources:
  - apps/desktop/src/app/notices.rs
  - apps/desktop/src/shell/notices.rs
---

# Notices (`app/notices`, `shell/notices`)

- **ชนิด** — `Changed { what, change }` ("Archived", "Moved to Japan 2027" จาก `what_changed` เฉพาะ action ที่ย้ายเมล
  — read/flag เห็นอยู่แล้วที่แถว; ปฏิทิน: "Event added", "Event moved", "Event changed", "Events changed", "Event deleted",
  "Events deleted", "Event moved to Team", "Calendar removed" จาก `Notice` ของ `ore_calendar::Change` — คำตอบคำเชิญ
  และค่าของ Calendar Settings เห็นอยู่แล้วที่ event และในรายชื่อ) ปิดเองหลัง
  8 วินาที; `Problem(why)` อยู่จนปิด (role `alert`); ชนิดละอันเดียว อันใหม่แทนที่ — ยกเว้นปัญหาที่พูดในรอบ poll เดียวกัน (สอง account ล้มพร้อมกัน)
  รวมเป็นอันเดียว (`told_together`) ไม่งั้นผู้ใช้เห็นแค่อันสุดท้าย.
  `Ready { name, path }` ("“Plan.pdf” is ready" + Open) คือไฟล์ที่มาถึงหลังผู้ใช้ไปที่อื่นแล้ว: อยู่จนเปิดหรือปิด และนับชนิดต่อไฟล์
  อันหนึ่งจึงไม่แทนอีกอัน (ดู [ไฟล์แนบ](../mail/attachments.md))
- **เวลา** — rune-kit `ToastStack` (key = ชนิด): หยุดเดินขณะ pointer อยู่บน notice หรือหน้าต่างถูกซ่อน
  (`tx.window_visible()`), เดินต่อจากที่เหลือ; `App::poll` ปลุกหน้าต่างด้วย `tx.wake_at_key` ตอน `next_due` (ไม่มีก็ยกเลิก)
- **พูดได้ทุกที่** — `Notices::say` เก็บไว้ แล้ว `poll` (ซึ่ง rune เรียกหลังทุก handler ก่อนวาด) แสดงด้วยนาฬิกาของ frame นั้น
  โค้ดที่ไม่มี `Tx` (เช่น error ใน `open_message`) จึงบอกได้โดยไม่ต้องลากนาฬิกาผ่านทุกชั้น
- **เอาคืน** — การเปลี่ยนที่ถูก undo (⌘Z หรือปุ่ม) ปิด notice ของมันด้วย (`withdraw`) แม้ยังไม่ทันแสดง; การเปลี่ยนที่เอาคืนไม่ได้แล้วออกจาก
  `History` และปิด notice เช่นกัน (เมลที่ออกไปแล้ว, การเปลี่ยนปฏิทินที่ service ถูกขอแล้วและไม่มี reversal — `is_past_undo` — ที่ service
  ปฏิเสธ/หาไม่พบ หรืออันใหม่สุดที่ event ของมันถูกลบไปแล้ว — `can_undo`): Undo ที่เห็นต้องทำได้จริง และ ⌘Z ไม่เสียไปกับอันที่ทำไม่ได้; ปุ่ม Undo บอกคีย์
  (`keys::UNDO`: ⌘Z / Ctrl+Z) เฉพาะเมื่อการเปลี่ยนนั้นเป็นอันใหม่สุด เพราะคีย์เอาคืนอันใหม่สุดเสมอ
- **วาง** — ลอยกลางล่างของที่ที่ pane อยู่ (ไม่ใช่ทั้งหน้าต่าง) ใต้ dialog; มีแต่ตัว notice ที่รับ pointer
