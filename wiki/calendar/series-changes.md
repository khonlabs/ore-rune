---
sources:
  - crates/ore-calendar/src/store/series.rs
  - crates/ore-calendar/src/store/overlay.rs
  - crates/ore-calendar/src/store/listing.rs
  - crates/ore-calendar/src/intent.rs
---

# แก้ทั้ง series กับ instance ที่แก้แยก

เกี่ยวข้อง: [แก้ปฏิทิน](changing-events.md), [การซ้ำของ event](recurrence.md), [Google Calendar API](google-calendar.md)

Instance ที่ผู้ใช้แก้หรือลบแยกจาก series เป็นแถวของตัวเอง ผูกกับ series ด้วยตำแหน่งที่ series วางมันไว้
(`InstanceStart`, Google เรียก `originalStartTime`). เมื่อเวลาหรือการซ้ำของ series เปลี่ยน ตำแหน่งนั้นอาจไม่มีอยู่แล้ว
หน้านี้คือสิ่งที่เกิดกับแถวเหล่านั้น

## Google ทำอะไร

ไม่มีในเอกสารของ API; มาจากที่คนอื่นลองกับ API จริงและหน้าเว็บ
([devbrain #300](https://github.com/MitchellMarkGeorge/devbrain/pull/300),
[goCasa #4](https://github.com/DeRusto/goCasa/issues/4)):

- แถวที่ series ใหม่**ยังวาง** instance ไว้ที่ตำแหน่งเดิมอยู่ต่อ; ที่**ไม่วางแล้ว**ถูกทิ้ง รวมถึงแถวที่จำว่าลบไปแล้ว — ย้าย series
  จาก 9:00 เป็น 11:00 แล้ว instance ที่เคยลบ**กลับมา**ที่ 11:00 และที่เคยเปลี่ยนชื่อกลับเป็นชื่อของ series
- แถวที่ถูกทิ้งมาในหน้า sync เป็น `cancelled` ภายใต้ id ของ instance เอง **โดยไม่มี** `recurringEventId` และ
  `originalStartTime`: `remove_copies` จึงหาแถวจาก `remote` เมื่อ id ไม่ใช่ของ family ใด ไม่อย่างนั้นสำเนาเก่าค้างแสดงซ้ำกับที่ใหม่
- ชื่อ ที่ ความยาว ฯลฯ ที่แก้กับ series เขียนทับแถวที่อยู่ต่อทุกแถว (เฉพาะ field ที่แก้); แถวที่ย้ายด้วยมือคงเวลาเริ่มของมัน
- เปลี่ยนเฉพาะ zone โดยเวลาจริงเท่าเดิม, หรือเลื่อนเฉพาะวันจบของกฎ: แถวที่ยังอยู่ในช่วงอยู่ต่อ; "Does not repeat" ทิ้งทั้งหมด

`overlay::change_whole` ทำแบบเดียวกันนี้เป๊ะ เพราะสิ่งที่แสดงก่อน service ตอบต้องเท่ากับสิ่งที่เหลือหลังตอบ
(`store::made_over` ให้ demo ใช้กฎเดียวกันนี้เป็น service ของมัน). งานที่แตะ instance ที่ series ไม่วางแล้วจึงไม่ทำอะไร
ไม่สร้างแถวที่ไม่มีใน series. ความยาวเปลี่ยนหรือไม่ เทียบกันบนวันเดียว: ทั้งวันในคืนที่นาฬิกาเปลี่ยนยาวไม่เท่าวันอื่น

## Ore ทำอะไรให้ผู้ใช้

สิ่งที่ผู้ใช้แก้หรือลบแยกไว้ต้องไม่หายเพราะเลื่อน series ดังนั้น *All events* วางแผนเป็นสองครึ่ง (`store/series.rs`):

1. `wanted` — family ที่ควรเป็นหลังแก้: series ใหม่ และแถวของแต่ละ instance ที่ตำแหน่งใหม่ของมัน (`SeriesMove::place`) ยังชื่อ
   เดิม ยังถูกลบ — แม้ series ยังวาง instance ที่ตำแหน่งเดิมด้วย (จ พ ศ เลื่อนสองวัน: ของวันจันทร์ไปวันพุธ ของวันพุธไปวันศุกร์)
   ไม่มีอันไหนทับอันไหนหาย. occurrence ที่ผู้ใช้แก้อยู่ตรงที่เขาวางเสมอ; แถวที่ series ใหม่ไม่วางที่ไหนเลยหายไป.
   แถวที่ย้ายตำแหน่งไม่มีชื่อของ service (`unnamed`) — service ให้ id ใหม่กับ instance ที่นั่น
2. `steps` — คำขอที่พา service จากที่เป็นอยู่ไปถึงนั่น: `Update` ของ series ก่อน แล้ว `Update` ของแต่ละ instance ที่ service ทิ้ง.
   ที่ลบไว้ไม่ส่ง delete ทีละอัน แต่ให้ series เว้นมันด้วย `EXDATE` ในคำขอเดียวกับการย้าย (`leaving_out_deleted`) จึงไม่มีช่วงที่มัน
   โผล่กลับมา และแขกไม่ได้ยินเรื่องการลบซ้ำ. ย้าย series อีกครั้ง `EXDATE` ที่มีอยู่ย้ายตาม (`SeriesMove::recurrence`) — ไม่งั้นที่
   ลบไว้กลับมาในการย้ายครั้งที่สอง

`steps` ทางกลับกันคือ reversal ของทั้งชุด: `Restore` ปลุก instance ที่ถูกลบอยู่ก่อน `Update` ให้เหมือนเดิม. ทั้งชุดเอาคืนด้วย step แรก
(step ที่เหลือมี reversal ว่าง). แขกถูกบอกเฉพาะเรื่องของ series ไม่ใช่การวาง instance คืนที่

- *This and following* ใช้แผนเดียวกันกับ series ที่ต่อ: `carried_on` ยกแถวตั้งแต่จุด split ไป series ใหม่ แล้ว `wanted`/`steps` ทำต่อ;
  series ที่เพิ่งสร้างไม่มีอะไรถูกลบ จึงเว้นวันที่ลบไว้ด้วย `EXDATE` ตั้งแต่สร้าง. ชนิดและสถานะ (tentative) ของ event ไปด้วย.
  แถวของ series เดิมตั้งแต่จุด split ออกไปเลย ไม่เหลือเครื่องหมายว่าลบ: เครื่องหมายที่ค้างไว้จะซ่อน instance เมื่อ series เดิมยาว
  กลับมาถึงตรงนั้น
- จุด split หาใน series อย่างที่มันเป็นตอนทำ (`Event::found_at`): เครื่องอื่นเลื่อน series ไปแล้วจน instance ที่ผู้ใช้ชี้ไม่อยู่ที่เดิม
  = เวลาใหม่ของ series ในวันนั้น; ไม่เหลือ instance ก่อนจุดนั้นเลย = ลบทั้ง series. ไม่อย่างนั้นที่ลบไปแล้วอยู่ต่อ หรือซ้อนกับ
  series ที่ต่อ
- ย้ายปฏิทินพร้อมแก้: วางแผนกับ family ที่ย้ายไปแล้ว. แถวที่แก้แยกไปด้วยแบบไม่มีชื่อ และที่ service ไม่บอกว่ามีที่ปฏิทินใหม่เมื่อ
  listing จบก็ไป ([แถวที่ไม่มีชื่อ](changing-events.md)) — เครื่องอื่นอาจเพิ่งย้าย series จนมันไม่มีอยู่แล้ว
- หยุดซ้ำ (`RecurrenceChange::Once`) ที่ occurrence ใด event เดี่ยวที่เหลือคือ occurrence นั้น ไม่ใช่อันแรกของ series
- เลือกการซ้ำใหม่ที่ occurrence กลาง series แบบทุก 2 สัปดาห์ขึ้นไป: จุดเริ่มเลื่อนมาให้ occurrence นั้นอยู่ในจังหวะ
  (`starting_in_step`) ไม่อย่างนั้นวันที่ผู้ใช้เพิ่งพูดถึงถูกข้าม
