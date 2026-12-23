---
sources:
  - crates/ore-core/src/filename.rs
  - crates/ore-core/src/file_risk.rs
  - features/reader/src/files.rs
  - apps/desktop/src/app/files.rs
---

# ไฟล์แนบ (`reader/files`, `app/files`)

bytes ของไฟล์อยู่ในตาราง `file` ของ mail file (หรือใน save ที่ยังไม่ได้เขียน) ซึ่งมีแต่ disk thread ที่อ่าน: เปิดหรือบันทึก
จึงเริ่มด้วย disk thread เขียนไฟล์ออกมาก่อนเสมอ

- **ชื่อที่แสดง** — `filename::sanitized` ตัดแค่ตัวที่มองไม่เห็นหรือหลอกตา ชื่อยาวได้ 255 ตัวอักษร
- **ชื่อบน disk** — `Attachment::file_name(Platform)` (`filename::on_disk`): ไม่มีชื่อ → "attachment",
  บน Windows แทนตัวที่ file system ไม่รับ (`<>"|?*`) ด้วย `-` และใส่ `_` หน้าชื่อ device (`CON`, `nul.txt`); chip,
  การประเมินความเสี่ยง และไฟล์ที่เขียนใช้ชื่อเดียวกันนี้ เพราะนามสกุลของมันคือสิ่งที่ระบบใช้เลือก app ที่เปิด
  - ยาวได้เท่าที่ file system รับจริง: 255 bytes บน Linux และ macOS (`NAME_MAX`; อักษรไทยตัวละ 3 bytes จึงได้ 85 ตัว), 255 หน่วย UTF-16
    บน Windows. ยาวกว่านั้นตัด**กลาง**ชื่อเป็น "…" เพราะครั้งที่, วันที่ และเลขที่ที่แยกไฟล์ออกจากกันอยู่ท้ายชื่อ
  - ไฟล์ใหม่ที่ต้องไม่ซ้ำใคร (Forward as Attachment หลายฉบับ) ใช้ `filename::free`: เลข " (2)" อยู่นอกส่วนที่ถูกตัด ชื่อยาวแค่ไหนจึงหาชื่อที่ว่างได้เสมอ
- **ชนิดของไฟล์** (`file_risk/kinds.rs`) — ตารางเดียวใช้สามอย่าง: type ที่ไฟล์ถูกส่งออกไป (ที่ไม่รู้จักไปเป็น `application/octet-stream`
  ซึ่งปลายทางได้แค่ให้ดาวน์โหลด ไม่แสดงหรือเล่น), นามสกุลของชื่อที่ไม่มี และคำเตือนว่าไฟล์ไม่ใช่ชนิดที่ผู้ส่งบอก. type มีหลายชื่อในเมลจริง
  (`ALIASES`); ชื่อที่ไม่อยู่ในตารางแปลว่า "ไม่รู้" จึงไม่เตือน. จะเพิ่มชนิดใหม่ให้ดูก่อนว่าผู้ส่งเรียกมันด้วยชื่อของสื่ออื่นหรือไม่ (`.dwg` เป็น
  `application/acad`) ไม่งั้นไฟล์ปกติจะถูกเตือน
- **reader** — chip ต่อไฟล์ (ไอคอน · ชื่อ · ขนาด · ปุ่ม Save; tooltip บอกชื่อตามที่ส่งมาเมื่อการ clean เปลี่ยนมัน):
  กด chip = เปิด, ปุ่ม = บันทึก, context menu มีทั้งสอง และ Add to Assistant เมื่อผู้ช่วยอ่านไฟล์ชนิดนั้นได้ (ดู [แชตกับผู้ช่วย](../app/assistant-chat.md));
  ระหว่างบันทึก `Loader` ขนาดเท่าปุ่มแทนที่ปุ่ม (เปิดเขียน copy
  ใน disk เครื่องเองเสร็จในไม่กี่ ms จึงไม่แสดง); ไฟล์ที่ `file_risk::assess` บอกว่าเสี่ยง (run code, ไม่ใช่ชนิดที่ผู้ส่งบอก,
  เปิดเป็นหน้าเว็บ) ขึ้น dialog บอกเหตุผล — Cancel เป็น default เปิดได้ต้องกด Open Anyway เท่านั้น
  (`reader::ask_before_opening` เปิดคำถามโดยไม่เปิดไฟล์ สำหรับ scene `open-file`)
- **`Transfers`** (`app/files.rs`) — state machine ต่อการเปิด/บันทึก/พิมพ์หนึ่งครั้ง (`TransferId`; การพิมพ์คือการเปิดหน้า
  ของ printout ที่ disk เขียน, `Effect::Print`):
  `step(&mut Transfers, Event) -> Effect`
  - เปิด: `Opening { copy }` → disk เขียน `<cache>/Files/Opened/<message>-<part>/<ชื่อ>` → `Effect::Open` →
    `tx.open_path`; เปิดซ้ำระหว่างกำลังเปิดไม่ทำอะไร, เปิดอีกครั้งเขียนทับ copy เดิม (ไฟล์หนึ่งมี copy เดียว)
  - บันทึก: ถามที่ก่อน (`tx.save_file`, เริ่มที่ Downloads, dialog ถามเรื่องเขียนทับเอง) → `Writing` → disk เขียน
    `<cache>/Files/Saving/<id>` → `Moving` → thread ของมันเอง (`rune::task::spawn`) ย้ายไปที่ที่เลือก: rename ใน disk
    เดียวกัน, copy เมื่อข้าม disk — share ที่ช้าหรือค้างจึงไม่ถ่วง thread ที่เก็บเมล; บันทึกไฟล์เดียวกันสองที่คือสองครั้ง
  - ผิดพลาด (ไม่มีไฟล์ในเครื่อง, เขียนไม่ได้, ไม่มี folder ของผู้ใช้) → `Effect::Tell` เป็น notice "Couldn’t open/save “ชื่อ”: …"
- **เขียนทั้งก้อนหรือไม่เขียนเลย** (`files/write.rs`) — ไฟล์ใหม่ (`.ore-*.part`, permission ตาม umask แบบไฟล์ทั่วไป)
  ข้างปลายทางแล้ว rename ทับ: app ที่เปิด copy เดิมอยู่ยังเห็นของเดิม และไม่มีไฟล์ครึ่ง ๆ
- **mark ของระบบ** (`files/quarantine.rs`) — ทุกไฟล์ที่เขียนติด mark ว่ามาจากที่อื่น: `com.apple.quarantine` บน macOS
  (Gatekeeper ถามก่อน app/script จากไฟล์นี้ run), Mark of the Web (`Zone.Identifier`, zone 3) บน Windows; Linux ไม่มี;
  disk ที่เก็บ mark ไม่ได้ก็ยังเก็บไฟล์ได้
- **ล้างตอนเริ่ม** — `Disk::empty` เป็น job แรกหลังเปิด: ลบ `Opened` และ `Saving` ที่ run ก่อนเขียนไว้ ก่อนเขียนอะไรใหม่
  (copy มีไว้ดู ไฟล์ที่จะเก็บต้อง Save…)
